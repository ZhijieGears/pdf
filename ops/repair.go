package ops

import (
	"bytes"
	"compress/zlib"
	"encoding/binary"
	"fmt"
	"io"
	"regexp"
	"slices"
	"strconv"
	"sync"

	"github.com/ZhijieGears/pdf/gen"
)

// Repair kinds (contract/openapi.yaml Repaired).
const (
	RepairXref         = "xref"
	RepairStreamLength = "stream_length"
	RepairTruncated    = "truncated"
)

// rx are the patterns repair reads a damaged file with, compiled on first use (nothing is built at package
// initialization: launchpad docs/platform/performance.md section 2).
var rx = sync.OnceValue(func() *repairPatterns {
	return &repairPatterns{
		objHead:     regexp.MustCompile(`(?:^|[\r\n\s])(\d{1,10})\s+(\d{1,5})\s+obj\b`),
		streamKw:    regexp.MustCompile(`>>\s*stream(\r\n|\n|\r)`),
		directLen:   regexp.MustCompile(`/Length\s+(\d+)(\s+\d+\s+R)?`),
		trailerRoot: regexp.MustCompile(`/Root\s+(\d+)\s+(\d+)\s+R`),
		trailerInfo: regexp.MustCompile(`/Info\s+(\d+)\s+(\d+)\s+R`),
		catalogType: regexp.MustCompile(`/Type\s*/Catalog\b`),
		startXref:   regexp.MustCompile(`startxref\s+(\d+)`),
	}
})

type repairPatterns struct {
	objHead, streamKw, directLen, trailerRoot, trailerInfo, catalogType, startXref *regexp.Regexp
}

// The keywords that end an object and a stream's data (ISO 32000-1 7.3.10, 7.3.8.1).
const (
	endObj    = "endobj"
	endStream = "endstream"
)

type scannedObj struct {
	num, gen   int
	start, end int // from "N G obj" to after "endobj" (or the end of the file) (contract/openapi.yaml repair)
	body       []byte
	fixedLen   bool
	truncated  bool
	objStm     bool
}

// scanObjects finds every indirect object by its "N G obj" keyword (ISO 32000-1 7.3.10), the last definition of a
// number winning as an incremental update's does (7.5.6); a stream's Length is checked against its endstream
// keyword (7.3.8.1) and rewritten when they disagree.
func scanObjects(b []byte) []scannedObj {
	var out []scannedObj
	locs := rx().objHead.FindAllSubmatchIndex(b, -1)
	skip := 0 // the end of the last stream's data: "N G obj" inside it is data, not an object (contract/openapi.yaml repair)
	for i, m := range locs {
		if m[2] < skip {
			continue
		}
		num, _ := strconv.Atoi(string(b[m[2]:m[3]]))
		g, _ := strconv.Atoi(string(b[m[4]:m[5]]))
		start := m[2]
		limit := len(b)
		if i+1 < len(locs) {
			limit = locs[i+1][2]
		}
		o := scannedObj{num: num, gen: g, start: start}
		head := m[1]
		region := b[head:limit]
		if sm := rx().streamKw.FindIndex(region); sm != nil && !bytes.Contains(region[:sm[0]], []byte(endObj)) {
			dataStart := head + sm[1]
			es := bytes.Index(b[dataStart:], []byte(endStream))
			if es < 0 {
				// The file ends inside the stream: its data is what is there (contract/openapi.yaml repair).
				es = len(b) - dataStart
				o.truncated = true
			}
			if eo := bytes.Index(b[dataStart+es:], []byte(endObj)); eo >= 0 {
				limit = dataStart + es + eo + len(endObj)
			} else {
				limit = len(b)
			}
			skip = dataStart + es
			dataEnd := dataStart + es
			for dataEnd > dataStart && (b[dataEnd-1] == '\n' || b[dataEnd-1] == '\r') {
				dataEnd--
			}
			dict := b[head : head+sm[0]+2]
			actual := dataEnd - dataStart
			lm := rx().directLen.FindSubmatchIndex(dict)
			if lm == nil || lm[4] >= 0 {
				o.fixedLen = lm != nil && lm[4] >= 0 && !lengthMatches(b, lm, dict, actual)
				if lm == nil {
					o.fixedLen = true
				}
			} else if n, _ := strconv.Atoi(string(dict[lm[2]:lm[3]])); n != actual {
				o.fixedLen = true
			}
			newDict := dict
			if o.fixedLen {
				if lm != nil {
					newDict = append(append(slices.Clone(dict[:lm[0]]), []byte("/Length "+strconv.Itoa(actual))...), dict[lm[1]:]...)
				} else {
					newDict = append(slices.Clone(dict[:len(dict)-2]), []byte(" /Length "+strconv.Itoa(actual)+" >>")...)
				}
			}
			o.objStm = bytes.Contains(dict, []byte("/ObjStm"))
			var body bytes.Buffer
			body.Write(newDict)
			body.WriteString("\nstream\n")
			body.Write(b[dataStart:dataEnd])
			body.WriteString("\nendstream\n")
			o.body = body.Bytes()
			after := min(dataStart+es+len(endStream), len(b))
			if eo := bytes.Index(b[after:limit], []byte(endObj)); eo >= 0 {
				o.end = after + eo + len(endObj)
			} else {
				o.end, o.truncated = limit, true
			}
			out = append(out, o)
			continue
		}
		eo := bytes.Index(region, []byte(endObj))
		if eo < 0 {
			o.truncated = true
			o.body = slices.Clone(region)
			o.end = limit
		} else {
			o.body = slices.Clone(region[:eo])
			o.end = head + eo + len(endObj)
		}
		out = append(out, o)
	}
	return out
}

// lengthMatches says whether an indirect Length's object holds the actual length (contract/openapi.yaml repair).
func lengthMatches(b []byte, lm []int, dict []byte, actual int) bool {
	num := string(dict[lm[2]:lm[3]])
	re := regexp.MustCompile(`(?:^|[\r\n\s])` + num + `\s+\d+\s+obj\s+(\d+)\s+endobj`)
	m := re.FindSubmatch(b)
	if m == nil {
		return false
	}
	n, _ := strconv.Atoi(string(m[1]))
	return n == actual
}

// objStmMembers are the object numbers an object stream holds (ISO 32000-1 7.5.7), when its data is Flate or
// not filtered and not encrypted.
func objStmMembers(body []byte) []int {
	dictEnd := bytes.Index(body, []byte("\nstream\n"))
	if dictEnd < 0 {
		return nil
	}
	dict, data := body[:dictEnd], body[dictEnd+len("\nstream\n"):len(body)-len("\nendstream\n")]
	if bytes.Contains(dict, []byte("/FlateDecode")) {
		r, err := zlib.NewReader(bytes.NewReader(data))
		if err != nil {
			return nil
		}
		dec, err := io.ReadAll(io.LimitReader(r, 64<<20))
		if err != nil && len(dec) == 0 {
			return nil
		}
		data = dec
	} else if bytes.Contains(dict, []byte("/Filter")) {
		return nil
	}
	nm := regexp.MustCompile(`/N\s+(\d+)`).FindSubmatch(dict)
	if nm == nil {
		return nil
	}
	n, _ := strconv.Atoi(string(nm[1]))
	fields := bytes.Fields(data)
	var out []int
	for i := 0; i+1 < len(fields) && len(out) < n; i += 2 {
		v, err := strconv.Atoi(string(fields[i]))
		if err != nil {
			return nil
		}
		out = append(out, v)
	}
	return out
}

// rebuild writes the scanned objects with a new cross-reference stream (ISO 32000-1 7.5.8) that also lists the
// objects of object streams, and a trailer naming the catalog (the last trailer's Root, else the last object
// typed Catalog) and the information dictionary.
func rebuild(b []byte, objs []scannedObj) ([]byte, bool) {
	last := map[int]scannedObj{}
	members := map[int]bool{}
	xrefType := regexp.MustCompile(`/Type\s*/XRef\b`)
	for _, o := range objs {
		if xrefType.Match(o.body) {
			continue // the old cross-reference streams; the rebuilt file has its own (contract/openapi.yaml repair)
		}
		last[o.num] = o
		if o.objStm {
			for _, m := range objStmMembers(o.body) {
				members[m] = true
			}
		}
	}
	nums := make([]int, 0, len(last))
	for n := range last {
		nums = append(nums, n)
	}
	slices.Sort(nums)
	root, info := "", ""
	if ms := rx().trailerRoot.FindAllSubmatch(b, -1); len(ms) > 0 {
		m := ms[len(ms)-1]
		if _, ok := last[atoi(m[1])]; ok || members[atoi(m[1])] {
			root = string(m[1]) + " " + string(m[2]) + " R"
		}
	}
	if root == "" {
		for _, n := range nums {
			if rx().catalogType.Match(last[n].body) {
				root = fmt.Sprintf("%d %d R", n, last[n].gen)
			}
		}
	}
	if root == "" {
		return nil, false
	}
	if ms := rx().trailerInfo.FindAllSubmatch(b, -1); len(ms) > 0 {
		m := ms[len(ms)-1]
		if _, ok := last[atoi(m[1])]; ok {
			info = " /Info " + string(m[1]) + " " + string(m[2]) + " R"
		}
	}
	var out bytes.Buffer
	out.WriteString("%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
	type entry struct {
		kind   byte
		f2, f3 int
	}
	entries := map[int]entry{}
	maxNum := 0
	for _, n := range nums {
		o := last[n]
		entries[n] = entry{1, out.Len(), o.gen}
		fmt.Fprintf(&out, "%d %d obj\n", n, o.gen)
		out.Write(bytes.TrimSpace(o.body))
		out.WriteString("\nendobj\n")
		maxNum = max(maxNum, n)
		if o.objStm {
			for i, m := range objStmMembers(o.body) {
				if _, defined := last[m]; !defined {
					entries[m] = entry{2, n, i}
					maxNum = max(maxNum, m)
				}
			}
		}
	}
	xrefNum := maxNum + 1
	entries[xrefNum] = entry{1, out.Len(), 0}
	var rows bytes.Buffer
	for i := 0; i <= xrefNum; i++ {
		e, ok := entries[i]
		if !ok {
			e = entry{0, 0, 65535 * boolInt(i == 0)}
		}
		rows.WriteByte(e.kind)
		rows.Write(binary.BigEndian.AppendUint32(nil, uint32(e.f2))) //nolint:gosec // offsets of a file within file_bytes
		rows.Write(binary.BigEndian.AppendUint16(nil, uint16(e.f3))) //nolint:gosec // generations and indexes fit 16 bits
	}
	fmt.Fprintf(&out, "%d 0 obj\n<< /Type /XRef /Size %d /W [1 4 2] /Root %s%s /Length %d >>\nstream\n", xrefNum, xrefNum+1, root, info, rows.Len())
	out.Write(rows.Bytes())
	fmt.Fprintf(&out, "\nendstream\nendobj\nstartxref\n%d\n%%%%EOF\n", entries[xrefNum].f2)
	return out.Bytes(), true
}

func boolInt(b bool) int {
	if b {
		return 1
	}
	return 0
}

func atoi(b []byte) int { n, _ := strconv.Atoi(string(b)); return n }

// xrefMatches says whether the file's own cross-reference information, as pdfcpu v0.16.4 read it, points each
// object to its "N G obj" keyword (ISO 32000-1 7.5.4).
func xrefMatches(d *Doc, b []byte) bool {
	for n, e := range d.Ctx.Table {
		if n == 0 || e == nil || e.Free || e.Offset == nil || e.Compressed {
			continue
		}
		off := int(*e.Offset)
		if off < 0 || off >= len(b) {
			return false
		}
		m := rx().objHead.FindSubmatchIndex(b[max(off-1, 0):min(off+32, len(b))])
		if m == nil || m[2] > 1 || atoi(b[max(off-1, 0)+m[2]:max(off-1, 0)+m[3]]) != n {
			return false
		}
	}
	return true
}

// hasXref says whether the last startxref points to a cross-reference table or stream (ISO 32000-1 7.5.5, 7.5.8).
func hasXref(b []byte) bool {
	ms := rx().startXref.FindAllSubmatch(b, -1)
	if len(ms) == 0 {
		return false
	}
	off := atoi(ms[len(ms)-1][1])
	if off <= 0 || off >= len(b) {
		return false
	}
	at := b[off:min(off+64, len(b))]
	if bytes.HasPrefix(at, []byte("xref")) {
		return true
	}
	return rx().objHead.Match(append([]byte{' '}, at...)) && bytes.Contains(b[off:min(off+1024, len(b))], []byte("/XRef"))
}

// Repair is repair (contract/openapi.yaml): what was found wrong, and the file rewritten with what could be read.
func Repair(b []byte, password string, l Limits) (r gen.RepairResult) {
	if int64(len(b)) > l.FileBytes {
		return gen.RepairResult{Problems: []gen.FileProblem{ProblemTooLarge}}
	}
	if !bytes.Contains(b[:min(len(b), 1024)], []byte("%PDF-")) {
		return gen.RepairResult{Problems: []gen.FileProblem{ProblemNotPDF}}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.RepairResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	objs := scanObjects(b)
	var found []string
	for _, o := range objs {
		if o.fixedLen && !slices.Contains(found, RepairStreamLength) {
			found = append(found, RepairStreamLength)
		}
	}
	tail := b[max(len(b)-1024, 0):]
	if !bytes.Contains(tail, []byte("%%EOF")) || slices.ContainsFunc(objs, func(o scannedObj) bool { return o.truncated }) {
		found = append(found, RepairTruncated)
	}
	d, p := Open(b, password, l)
	if p == ProblemPassword || p == ProblemTooManyPages || p == ProblemTooLarge {
		return gen.RepairResult{Problems: []gen.FileProblem{p}}
	}
	if p != "" || !hasXref(b) || !xrefMatches(d, b) {
		found = append(found, RepairXref)
	}
	if len(found) > 0 {
		fixed, ok := rebuild(b, objs)
		if !ok {
			return gen.RepairResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
		if d, p = Open(fixed, password, l); p != "" {
			return gen.RepairResult{Problems: []gen.FileProblem{p}}
		}
	}
	out, p := d.Write()
	if p != "" {
		return gen.RepairResult{Problems: []gen.FileProblem{p}}
	}
	slices.Sort(found)
	r.File = out
	r.Repaired = []gen.Repaired{}
	for _, k := range found {
		r.Repaired = append(r.Repaired, gen.Repaired(k))
	}
	return r
}
