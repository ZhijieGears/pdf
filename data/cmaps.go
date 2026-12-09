package data

import (
	"archive/tar"
	"bufio"
	"bytes"
	"compress/gzip"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"os"
	"path"
	"slices"
	"strconv"
	"strings"

	"golang.org/x/text/unicode/norm"
)

// The raw file adobe-cmaps (README.md, "Adobe CMaps") holds, from Adobe's cmap-resources (BSD-3-Clause), what
// ISO 32000-1 9.7.5.2 and 9.10.2 need to read the text of CID fonts without a ToUnicode CMap:
//
//   - the predefined CMaps of ISO 32000-1 table 118 (of the Adobe-GB1, Adobe-CNS1, Adobe-Japan1 and Adobe-Korea1
//     character collections) as code to CID ranges, with usecmap resolved;
//   - for each of these collections, CID to Unicode, the inverse of its Uni…-UTF32-H CMap, keeping for each CID
//     the lowest code point NFKC leaves unchanged (the Adobe-…-UCS2 CMaps of 9.10.2 step d, which cmap-resources no longer ships).
//
// Layout, little-endian: "PDFCMAPS", u32 table count; per table a directory entry (u8 name length, name, u8 kind
// 0 for code to CID or 1 for CID to Unicode, u8 writing mode, u8 ordering length, ordering, u32 offset, u32 code
// space ranges, u32 ranges); at the offset the code space ranges (u32 bytes, u32 low, u32 high) and then the ranges,
// sorted: code to CID as u32 bytes, u32 low code, u32 high code, u32 first CID; CID to Unicode as u32 low CID,
// u32 high CID, u32 first code point. ops/cmaps.go reads it by binary search in place.

// predefined are the CMaps of ISO 32000-1 table 118 besides Identity-H and Identity-V, which need no data.
var predefined = []string{
	"GB-EUC-H", "GB-EUC-V", "GBpc-EUC-H", "GBpc-EUC-V", "GBK-EUC-H", "GBK-EUC-V", "GBKp-EUC-H", "GBKp-EUC-V", "GBK2K-H", "GBK2K-V",
	"UniGB-UCS2-H", "UniGB-UCS2-V", "UniGB-UTF16-H", "UniGB-UTF16-V",
	"B5pc-H", "B5pc-V", "HKscs-B5-H", "HKscs-B5-V", "ETen-B5-H", "ETen-B5-V", "ETenms-B5-H", "ETenms-B5-V", "CNS-EUC-H", "CNS-EUC-V",
	"UniCNS-UCS2-H", "UniCNS-UCS2-V", "UniCNS-UTF16-H", "UniCNS-UTF16-V",
	"83pv-RKSJ-H", "90ms-RKSJ-H", "90ms-RKSJ-V", "90msp-RKSJ-H", "90msp-RKSJ-V", "90pv-RKSJ-H", "Add-RKSJ-H", "Add-RKSJ-V",
	"EUC-H", "EUC-V", "Ext-RKSJ-H", "Ext-RKSJ-V", "H", "V", "UniJIS-UCS2-H", "UniJIS-UCS2-V", "UniJIS-UCS2-HW-H", "UniJIS-UCS2-HW-V",
	"UniJIS-UTF16-H", "UniJIS-UTF16-V",
	"KSC-EUC-H", "KSC-EUC-V", "KSCms-UHC-H", "KSCms-UHC-V", "KSCms-UHC-HW-H", "KSCms-UHC-HW-V", "KSCpc-EUC-H", "UniKS-UCS2-H",
	"UniKS-UCS2-V", "UniKS-UTF16-H", "UniKS-UTF16-V",
}

var collections = []struct{ dir, ordering, unicode string }{
	{"Adobe-GB1-6", "GB1", "UniGB-UTF32-H"},
	{"Adobe-CNS1-7", "CNS1", "UniCNS-UTF32-H"},
	{"Adobe-Japan1-7", "Japan1", "UniJIS-UTF32-H"},
	{"Adobe-Korea1-2", "Korea1", "UniKS-UTF32-H"},
}

type cmapFile struct {
	name, ordering, use string
	wmode               int
	codespace           [][3]uint32
	cids                map[uint64]uint32 // bytes<<32 | code (Adobe Technical Note #5014, CMap and CIDFont Files Specification (1996))
}

// parseCMapFile reads an Adobe CMap file (Adobe Technical Note #5014, CMap and CIDFont Files Specification (1996)):
// its code space, cidrange, cidchar, WMode, Ordering and usecmap.
func parseCMapFile(name string, b []byte) (*cmapFile, error) {
	f := &cmapFile{name: name, cids: map[uint64]uint32{}}
	block := ""
	sc := bufio.NewScanner(bytes.NewReader(b))
	sc.Buffer(make([]byte, 1<<16), 1<<20)
	for sc.Scan() {
		line := strings.TrimSpace(sc.Text())
		if line == "" || strings.HasPrefix(line, "%") {
			continue
		}
		fields := strings.Fields(line)
		switch {
		case strings.HasSuffix(line, "begincodespacerange"), strings.HasSuffix(line, "begincidrange"), strings.HasSuffix(line, "begincidchar"), strings.HasSuffix(line, "beginnotdefrange"):
			block = fields[len(fields)-1]
			continue
		case strings.HasPrefix(line, "end"):
			block = ""
			continue
		case len(fields) == 2 && fields[1] == "usecmap":
			f.use = strings.TrimPrefix(fields[0], "/")
			continue
		case len(fields) == 3 && fields[0] == "/WMode" && fields[2] == "def":
			f.wmode, _ = strconv.Atoi(fields[1])
			continue
		case len(fields) == 3 && fields[0] == "/Ordering" && fields[2] == "def":
			f.ordering = strings.Trim(fields[1], "()")
			continue
		}
		switch block {
		case "begincodespacerange":
			lo, n, err1 := hexCode(fields[0])
			hi, _, err2 := hexCode(fields[1])
			if err := errors.Join(err1, err2); err != nil {
				return nil, fmt.Errorf("%s: %q: %w", name, line, err)
			}
			f.codespace = append(f.codespace, [3]uint32{uint32(n), lo, hi}) //nolint:gosec // a code is 1 to 4 bytes
		case "begincidrange":
			lo, n, err1 := hexCode(fields[0])
			hi, _, err2 := hexCode(fields[1])
			cid, err3 := strconv.ParseUint(fields[2], 10, 32)
			if err := errors.Join(err1, err2, err3); err != nil || hi < lo {
				return nil, fmt.Errorf("%s: %q: %w", name, line, err)
			}
			for c := lo; ; c++ {
				f.cids[uint64(n)<<32|uint64(c)] = uint32(cid) + (c - lo) //nolint:gosec // bytes 1 to 4
				if c == hi {
					break
				}
			}
		case "begincidchar":
			c, n, err1 := hexCode(fields[0])
			cid, err2 := strconv.ParseUint(fields[1], 10, 32)
			if err := errors.Join(err1, err2); err != nil {
				return nil, fmt.Errorf("%s: %q: %w", name, line, err)
			}
			f.cids[uint64(n)<<32|uint64(c)] = uint32(cid) //nolint:gosec // bytes 1 to 4
		}
	}
	return f, sc.Err()
}

func hexCode(s string) (uint32, int, error) {
	h := strings.TrimSuffix(strings.TrimPrefix(s, "<"), ">")
	if len(h) == 0 || len(h)%2 != 0 || len(h) > 8 {
		return 0, 0, fmt.Errorf("not a code: %q", s)
	}
	v, err := strconv.ParseUint(h, 16, 32)
	return uint32(v), len(h) / 2, err
}

// resolve applies usecmap: the used CMap's code space and mappings, then this file's on top (Adobe Technical Note
// #5014, usecmap) (Adobe Technical Note #5014, CMap and CIDFont Files Specification (1996)).
func resolve(files map[string]*cmapFile, f *cmapFile, depth int) (*cmapFile, error) {
	if f.use == "" {
		return f, nil
	}
	base, ok := files[f.use]
	if !ok || depth > 8 {
		return nil, fmt.Errorf("%s: usecmap %s not found", f.name, f.use)
	}
	base, err := resolve(files, base, depth+1)
	if err != nil {
		return nil, err
	}
	out := &cmapFile{name: f.name, ordering: f.ordering, wmode: f.wmode, cids: map[uint64]uint32{}}
	out.codespace = append(slices.Clone(base.codespace), f.codespace...)
	for k, v := range base.cids {
		out.cids[k] = v
	}
	for k, v := range f.cids {
		out.cids[k] = v
	}
	if out.ordering == "" {
		out.ordering = base.ordering
	}
	return out, nil
}

type table struct {
	name, ordering string
	kind, wmode    byte
	codespace      [][3]uint32
	ranges         [][4]uint32 // code to CID: bytes, lo, hi, cid; CID to Unicode: lo, hi, code point, unused (Adobe Technical Note #5014, CMap and CIDFont Files Specification (1996))
}

func codeRanges(cids map[uint64]uint32) [][4]uint32 {
	keys := slices.Sorted(func(yield func(uint64) bool) {
		for k := range cids {
			if !yield(k) {
				return
			}
		}
	})
	var out [][4]uint32
	for _, k := range keys {
		n, c, cid := uint32(k>>32), uint32(k), cids[k] //nolint:gosec // the key packs bytes and a 32-bit code
		if l := len(out); l > 0 && out[l-1][0] == n && out[l-1][2]+1 == c && out[l-1][3]+(c-out[l-1][1]) == cid {
			out[l-1][2] = c
			continue
		}
		out = append(out, [4]uint32{n, c, c, cid})
	}
	return out
}

// unicodeRanges inverts a Uni…-UTF32-H CMap: for each CID the lowest code point mapped to it that NFKC leaves
// unchanged (Unicode Standard Annex #15), so a CID reached from both U+6587 and the Kangxi radical U+2F42 maps to
// U+6587; the lowest code point when every one changes (Adobe Technical Note #5014, CMap and CIDFont Files Specification (1996)).
func unicodeRanges(f *cmapFile) [][4]uint32 {
	low := map[uint32]uint32{}
	plain := func(cp uint32) bool { s := string(rune(cp)); return norm.NFKC.String(s) == s } //nolint:gosec // code points of a UTF-32 CMap
	for k, cid := range f.cids {
		cp := uint32(k) //nolint:gosec // the code of a UTF-32 CMap fits 32 bits
		old, ok := low[cid]
		if !ok || (plain(cp) && (!plain(old) || cp < old)) || (!plain(cp) && !plain(old) && cp < old) {
			low[cid] = cp
		}
	}
	cids := slices.Sorted(func(yield func(uint32) bool) {
		for c := range low {
			if !yield(c) {
				return
			}
		}
	})
	var out [][4]uint32
	for _, cid := range cids {
		cp := low[cid]
		if l := len(out); l > 0 && out[l-1][1]+1 == cid && out[l-1][2]+(cid-out[l-1][0]) == cp {
			out[l-1][1] = cid
			continue
		}
		out = append(out, [4]uint32{cid, cid, cp, 0})
	}
	return out
}

// buildCMaps writes adobe-cmaps from the cmap-resources archive (Adobe Technical Note #5014, CMap and CIDFont Files Specification (1996)).
func buildCMaps(archive, out string) error {
	raw, err := os.ReadFile(archive) //nolint:gosec // the input gearkit fetched by sha256
	if err != nil {
		return err
	}
	zr, err := gzip.NewReader(bytes.NewReader(raw))
	if err != nil {
		return err
	}
	files := map[string]*cmapFile{}
	tr := tar.NewReader(zr)
	for {
		h, err := tr.Next()
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			return err
		}
		parts := strings.Split(h.Name, "/")
		if h.Typeflag != tar.TypeReg || len(parts) != 4 || parts[2] != "CMap" || !slices.ContainsFunc(collections, func(c struct{ dir, ordering, unicode string }) bool { return c.dir == parts[1] }) {
			continue
		}
		name := path.Base(h.Name)
		if strings.HasPrefix(name, "Adobe-") {
			continue
		}
		b, err := io.ReadAll(tr)
		if err != nil {
			return err
		}
		f, err := parseCMapFile(name, b)
		if err != nil {
			return err
		}
		files[name] = f
	}
	var tables []table
	for _, name := range slices.Sorted(slices.Values(predefined)) {
		if files[name] == nil {
			return fmt.Errorf("no %s in the archive", name)
		}
		f, err := resolve(files, files[name], 0)
		if err != nil {
			return err
		}
		if len(f.codespace) == 0 || f.ordering == "" {
			return fmt.Errorf("%s: no code space or ordering", name)
		}
		tables = append(tables, table{name: name, ordering: f.ordering, kind: 0, wmode: byte(f.wmode), codespace: f.codespace, ranges: codeRanges(f.cids)}) //nolint:gosec // WMode is 0 or 1
	}
	for _, c := range collections {
		f, ok := files[c.unicode]
		if !ok {
			return fmt.Errorf("no %s in the archive", c.unicode)
		}
		tables = append(tables, table{name: "Adobe-" + c.ordering, ordering: c.ordering, kind: 1, ranges: unicodeRanges(f)})
	}
	return os.WriteFile(out, encodeCMaps(tables), 0o600)
}

func encodeCMaps(tables []table) []byte {
	var dir, body bytes.Buffer
	le := binary.LittleEndian
	dirSize := 12
	for _, t := range tables {
		dirSize += 1 + len(t.name) + 3 + len(t.ordering) + 12
	}
	for _, t := range tables {
		dir.WriteByte(byte(len(t.name))) //nolint:gosec // CMap names are short
		dir.WriteString(t.name)
		dir.WriteByte(t.kind)
		dir.WriteByte(t.wmode)
		dir.WriteByte(byte(len(t.ordering))) //nolint:gosec // orderings are short
		dir.WriteString(t.ordering)
		dir.Write(le.AppendUint32(nil, uint32(dirSize+body.Len()))) //nolint:gosec // the file is a few MB
		dir.Write(le.AppendUint32(nil, uint32(len(t.codespace))))   //nolint:gosec // a few ranges
		dir.Write(le.AppendUint32(nil, uint32(len(t.ranges))))      //nolint:gosec // tens of thousands at most
		for _, c := range t.codespace {
			for _, v := range c {
				body.Write(le.AppendUint32(nil, v))
			}
		}
		for _, r := range t.ranges {
			n := 4
			if t.kind == 1 {
				n = 3
			}
			for _, v := range r[:n] {
				body.Write(le.AppendUint32(nil, v))
			}
		}
	}
	out := append([]byte("PDFCMAPS"), le.AppendUint32(nil, uint32(len(tables)))...) //nolint:gosec // about 150 tables
	out = append(out, dir.Bytes()...)
	return append(out, body.Bytes()...)
}
