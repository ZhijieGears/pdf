package ops

import (
	"bytes"
	"regexp"
	"slices"
	"sort"
	"strconv"
	"sync"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// PDF/A checks (ISO 19005-1:2005, -2:2011, -3:2012, the B conformance level): the requirements a program can decide
// from the file, each with the clause of the part it comes from. Clauses are those of part 1 and of parts 2 and 3
// (which share their numbering), as veraPDF's validation profiles name them.

// pdfaRule is one requirement: the clause of part 1 and of parts 2 and 3 ("" where the part has no such rule), what
// it asks, and the objects that break it (contract/openapi.yaml checkPdfA).
type pdfaRule struct {
	clause1, clause23 string
	text              string
	check             func(c *pdfaCheck) int
}

type pdfaCheck struct {
	d       *Doc
	b       []byte
	part    int
	objs    []types.Object
	dicts   []types.Dict
	devices map[string]int // the device colour spaces used (deviceUse), found on first use (veraPDF 1.30.4)
}

// each calls f on every dictionary of the file (a stream's dictionary too), each indirect object once (contract/openapi.yaml checkPdfA).
func (c *pdfaCheck) each(f func(types.Dict) bool) int {
	n := 0
	for _, d := range c.dicts {
		if f(d) {
			n++
		}
	}
	return n
}

// pdfaRx are the patterns the check reads metadata and content with, compiled on first use (nothing is built at
// package initialization: launchpad docs/platform/performance.md section 2).
var pdfaRx = sync.OnceValue(func() *pdfaPatterns {
	return &pdfaPatterns{
		identification: regexp.MustCompile(`pdfaid:part\s*(?:=\s*["']|>)\s*(\d)`),
		conformance:    regexp.MustCompile(`pdfaid:conformance\s*(?:=\s*["']|>)\s*([ABUabu])`),
		number:         regexp.MustCompile(`\d+`),
	}
})

type pdfaPatterns struct {
	identification, conformance, number *regexp.Regexp
}

// pdfaRules are the requirements checked, under the rule ids of veraPDF's validation profiles PDFA-1B, PDFA-2B and
// PDFA-3B (https://github.com/veraPDF/veraPDF-validation-profiles, PDF_A/): clause and test number.
var pdfaRules = []pdfaRule{
	{"6.1.2-1", "6.1.2-1", "The file begins with the header %PDF-1.n", func(c *pdfaCheck) int {
		if !bytes.HasPrefix(c.b, []byte("%PDF-1.")) {
			return 1
		}
		return 0
	}},
	{"6.1.2-2", "", "The header is followed by a comment line of at least four bytes above 127", func(c *pdfaCheck) int {
		lines := bytes.SplitN(c.b[:min(len(c.b), 1024)], []byte("\n"), 3)
		if len(lines) < 2 || len(lines[1]) < 5 || lines[1][0] != '%' {
			return 1
		}
		high := 0
		for _, ch := range lines[1][1:] {
			if ch > 127 {
				high++
			}
		}
		if high < 4 {
			return 1
		}
		return 0
	}},
	{"6.1.3-1", "6.1.3-1", "The trailer has an ID", func(c *pdfaCheck) int {
		if c.d.Ctx.ID == nil {
			return 1
		}
		return 0
	}},
	{"6.1.3-2", "6.1.3-2", "The file is not encrypted (no Encrypt in the trailer)", func(c *pdfaCheck) int {
		if c.d.Ctx.E != nil {
			return 1
		}
		return 0
	}},
	{"6.1.10-1", "6.1.7.2-1", "No stream uses the LZWDecode filter (from part 2 nor Crypt)", func(c *pdfaCheck) int {
		return c.eachStreamFilter(func(f string) bool { return f == "LZWDecode" || (c.part > 1 && f == "Crypt") })
	}},
	{"6.1.11-1", "", "No file specification has EF (an embedded file)", func(c *pdfaCheck) int {
		return c.eachEmbedded(func(_, _ types.Dict) bool { return true })
	}},
	{"6.1.11-2", "", "The name dictionary has no EmbeddedFiles", func(c *pdfaCheck) int {
		if names := c.d.Dict(c.d.Catalog()["Names"]); names != nil && names["EmbeddedFiles"] != nil {
			return 1
		}
		return 0
	}},
	{"6.1.13-1", "", "The catalog has no OCProperties (optional content)", func(c *pdfaCheck) int {
		if c.d.Catalog()["OCProperties"] != nil {
			return 1
		}
		return 0
	}},
	{"6.2.2-1", "6.2.3-1", "The PDF/A output intent's profile is an ICC output (prtr) or display (mntr) profile in GRAY, RGB or CMYK, of a version below 3 (part 1) or 5", func(c *pdfaCheck) int {
		o, ok := c.outputProfile()
		if !ok {
			return 0
		}
		b, _ := c.d.Stream(o)
		if p, ok := readICC(b); ok && c.validOutput(p) {
			return 0
		}
		return 1
	}},
	{"6.2.3.2-2", "", "An ICC profile's N matches its colour space (1 GRAY, 3 RGB or Lab, 4 CMYK)", func(c *pdfaCheck) int {
		n := 0
		for _, sd := range c.iccProfiles() {
			p, _ := readICC(sd.Content)
			comps, _ := c.d.Int(sd.Dict["N"])
			matches := (comps == 1 && p.space == "GRAY") || (comps == 3 && (p.space == "RGB " || p.space == "Lab ")) || (comps == 4 && p.space == "CMYK")
			if !matches {
				n++
			}
		}
		return n
	}},
	{"6.2.3.3-1", "6.2.4.3-2", "DeviceRGB only with a PDF/A output intent whose profile is RGB (from part 2 or a DefaultRGB colour space)", func(c *pdfaCheck) int {
		return c.deviceColour("RGB", "RGB ")
	}},
	{"6.2.3.3-2", "6.2.4.3-3", "DeviceCMYK only with a PDF/A output intent whose profile is CMYK (from part 2 or a DefaultCMYK colour space)", func(c *pdfaCheck) int {
		return c.deviceColour("CMYK", "CMYK")
	}},
	{"6.2.3.3-3", "6.2.4.3-4", "DeviceGray (the initial colour space) only with a PDF/A output intent (from part 2 or a DefaultGray colour space)", func(c *pdfaCheck) int {
		return c.deviceColour("Gray", "")
	}},
	{"6.3.4-1", "6.2.11.4.1-1", "Every font program is embedded (FontFile, FontFile2 or FontFile3 in its descriptor)", func(c *pdfaCheck) int {
		return c.each(func(d types.Dict) bool {
			if c.d.Name(d["Type"]) != "Font" {
				return false
			}
			switch c.d.Name(d["Subtype"]) {
			case "Type1", "MMType1", "TrueType", "CIDFontType0", "CIDFontType2":
			default:
				return false
			}
			fd := c.d.Dict(d["FontDescriptor"])
			return fd == nil || (fd["FontFile"] == nil && fd["FontFile2"] == nil && fd["FontFile3"] == nil)
		})
	}},
	{"6.3.7-1", "6.2.11.6-2", "A non-symbolic TrueType font's encoding is MacRomanEncoding or WinAnsiEncoding (as Encoding or its BaseEncoding), with no Differences in part 1 and from part 2, in an embedded font, Differences naming only Adobe Glyph List glyphs", func(c *pdfaCheck) int {
		return c.eachTrueType(func(fd types.Dict, symbolic bool) bool {
			if symbolic {
				return false
			}
			enc := c.d.Deref(fd["Encoding"])
			base := c.d.Name(enc)
			ed, isDict := enc.(types.Dict)
			if isDict {
				base = c.d.Name(ed["BaseEncoding"])
			}
			if base != "MacRomanEncoding" && base != "WinAnsiEncoding" {
				return true
			}
			diffs := c.d.Array(ed["Differences"])
			if !isDict || diffs == nil {
				return false
			}
			if c.part == 1 {
				return true
			}
			desc := c.d.Dict(fd["FontDescriptor"])
			if desc == nil || desc["FontFile2"] == nil {
				return false
			}
			for _, o := range diffs {
				if n, ok := c.d.Deref(o).(types.Name); ok && !aglListed(string(n)) {
					return true
				}
			}
			return false
		})
	}},
	{"6.3.7-2", "6.2.11.6-3", "A symbolic TrueType font has no Encoding", func(c *pdfaCheck) int {
		return c.eachTrueType(func(fd types.Dict, symbolic bool) bool { return symbolic && fd["Encoding"] != nil })
	}},
	{"6.4-1", "", "An ExtGState's SMask is None", func(c *pdfaCheck) int {
		return c.each(func(d types.Dict) bool {
			return c.d.Name(d["Type"]) == "ExtGState" && d["SMask"] != nil && c.d.Name(d["SMask"]) != "None"
		})
	}},
	{"6.4-2", "", "No XObject has an SMask", func(c *pdfaCheck) int {
		return c.each(func(d types.Dict) bool { return c.d.Name(d["Type"]) == "XObject" && d["SMask"] != nil })
	}},
	{"6.4-3", "", "No transparency group (Group with S Transparency)", func(c *pdfaCheck) int {
		return c.each(func(d types.Dict) bool {
			g := c.d.Dict(d["Group"])
			return g != nil && c.d.Name(g["S"]) == "Transparency"
		})
	}},
	{"6.4-5", "", "An ExtGState's CA is 1.0", func(c *pdfaCheck) int {
		return c.each(func(d types.Dict) bool {
			v, ok := c.d.Number(d["CA"])
			return c.d.Name(d["Type"]) == "ExtGState" && ok && v != 1
		})
	}},
	{"6.5.2-1", "6.3.1-1", "No annotation of a forbidden type (part 1: FileAttachment, Sound, Movie; from part 2: 3D, Sound, Screen, Movie)", func(c *pdfaCheck) int {
		forbidden := []string{"3D", "Sound", "Screen", "Movie"}
		if c.part == 1 {
			forbidden = []string{"FileAttachment", "Sound", "Movie"}
		}
		return c.eachAnnot(func(d types.Dict) bool { return slices.Contains(forbidden, c.d.Name(d["Subtype"])) })
	}},
	{"", "6.3.2-1", "Every annotation but a pop-up has F", func(c *pdfaCheck) int {
		return c.eachAnnot(func(d types.Dict) bool { return c.d.Name(d["Subtype"]) != "Popup" && d["F"] == nil })
	}},
	{"6.5.3-2", "6.3.2-2", "An annotation's F has Print and no Hidden, Invisible or NoView (from part 2 nor ToggleNoView); part 1 also requires F", func(c *pdfaCheck) int {
		return c.eachAnnot(func(d types.Dict) bool {
			if c.d.Name(d["Subtype"]) == "Popup" {
				return false
			}
			f, ok := c.d.Int(d["F"])
			if !ok {
				return c.part == 1
			}
			return f&4 == 0 || f&(1|2|32|256) != 0
		})
	}},
	{"6.6.1-1", "6.5.1-1", "No forbidden action: Launch, Sound, Movie, ResetForm, ImportData, JavaScript (from part 2 also Hide, SetOCGState, Rendition, Trans, GoTo3DView)", func(c *pdfaCheck) int {
		forbidden := []string{"Launch", "Sound", "Movie", "ResetForm", "ImportData", "JavaScript"}
		if c.part > 1 {
			forbidden = append(forbidden, "Hide", "SetOCGState", "Rendition", "Trans", "GoTo3DView")
		}
		return c.each(func(d types.Dict) bool { return d["S"] != nil && slices.Contains(forbidden, c.d.Name(d["S"])) })
	}},
	{"6.6.2-1", "6.4.1-1", "A widget has no AA (from part 2 nor A)", func(c *pdfaCheck) int {
		return c.eachAnnot(func(d types.Dict) bool {
			return c.d.Name(d["Subtype"]) == "Widget" && (d["AA"] != nil || (c.part > 1 && d["A"] != nil))
		})
	}},
	{"6.6.2-3", "6.5.2-1", "The catalog has no AA", func(c *pdfaCheck) int {
		if c.d.Catalog()["AA"] != nil {
			return 1
		}
		return 0
	}},
	{"", "6.5.2-2", "No page has AA", func(c *pdfaCheck) int {
		return c.each(func(d types.Dict) bool { return c.d.Name(d["Type"]) == "Page" && d["AA"] != nil })
	}},
	{"6.7.2-1", "6.6.2.1-1", "The catalog has an XMP metadata stream", func(c *pdfaCheck) int {
		if _, ok := c.d.Deref(c.d.Catalog()["Metadata"]).(types.StreamDict); !ok {
			return 1
		}
		return 0
	}},
	{"6.7.11-1", "6.6.4-1", "The XMP metadata has the PDF/A identification (pdfaid)", func(c *pdfaCheck) int {
		if x := c.xmp(); x != nil && pdfaRx().identification.Find(x) == nil && pdfaRx().conformance.Find(x) == nil {
			return 1
		}
		return 0
	}},
	{"6.7.11-2", "6.6.4-2", "The XMP metadata's pdfaid:part is the part checked", func(c *pdfaCheck) int {
		x := c.xmp()
		m := pdfaRx().identification.FindSubmatch(x)
		if (m != nil && string(m[1]) != strconv.Itoa(c.part)) || (m == nil && pdfaRx().conformance.Find(x) != nil) {
			return 1
		}
		return 0
	}},
	{"6.7.11-3", "6.6.4-3", "The XMP metadata's pdfaid:conformance is A or B (for level B; part 2 and 3 also U)", func(c *pdfaCheck) int {
		x := c.xmp()
		if pdfaRx().identification.Find(x) == nil {
			return 0
		}
		m := pdfaRx().conformance.FindSubmatch(x)
		if m == nil || (c.part == 1 && bytes.EqualFold(m[1], []byte("U"))) {
			return 1
		}
		return 0
	}},
	{"6.9-1", "6.4.1-3", "The form's NeedAppearances is not true", func(c *pdfaCheck) int {
		af := c.d.Dict(c.d.Catalog()["AcroForm"])
		if b, ok := c.d.Deref(af["NeedAppearances"]).(types.Boolean); ok && bool(b) {
			return 1
		}
		return 0
	}},
	{"", "6.4.2-1", "The form has no XFA", func(c *pdfaCheck) int {
		if af := c.d.Dict(c.d.Catalog()["AcroForm"]); af != nil && af["XFA"] != nil {
			return 1
		}
		return 0
	}},
	{"", "6.8-2", "An embedded file's specification has F and UF", func(c *pdfaCheck) int {
		return c.eachEmbedded(func(fs, _ types.Dict) bool { return fs["F"] == nil || fs["UF"] == nil })
	}},
	{"", "6.8-5", "Part 2: an embedded file is a PDF/A file (here: its Subtype is application/pdf); part 3: (6.8-3 instead)", func(c *pdfaCheck) int {
		if c.part != 2 {
			return 0
		}
		return c.eachEmbedded(func(fs, ef types.Dict) bool { return c.d.Name(ef["Subtype"]) != "application/pdf" })
	}},
	{"", "6.8-3", "Part 3: an embedded file's specification has AFRelationship", func(c *pdfaCheck) int {
		if c.part != 3 {
			return 0
		}
		return c.eachEmbedded(func(fs, _ types.Dict) bool { return fs["AFRelationship"] == nil })
	}},
}

func (c *pdfaCheck) eachAnnot(f func(types.Dict) bool) int {
	n := 0
	for p := 1; p <= c.d.Pages; p++ {
		pg, err := c.d.Page(p, false)
		if err != nil {
			continue
		}
		for _, o := range c.d.Array(pg.Dict["Annots"]) {
			if a := c.d.Dict(o); a != nil && f(a) {
				n++
			}
		}
	}
	return n
}

// eachEmbedded calls f on every file specification with an embedded file stream and that stream's dictionary (contract/openapi.yaml checkPdfA).
func (c *pdfaCheck) eachEmbedded(f func(fs, ef types.Dict) bool) int {
	return c.each(func(d types.Dict) bool {
		ef := c.d.Dict(d["EF"])
		if ef == nil {
			return false
		}
		return f(d, c.d.Dict(ef["F"]))
	})
}

func (c *pdfaCheck) eachStreamFilter(bad func(string) bool) int {
	n := 0
	for _, o := range c.objs {
		sd, ok := o.(types.StreamDict)
		if !ok {
			continue
		}
		filters := []string{c.d.Name(sd.Dict["Filter"])}
		for _, f := range c.d.Array(sd.Dict["Filter"]) {
			filters = append(filters, c.d.Name(f))
		}
		if slices.ContainsFunc(filters, bad) {
			n++
		}
	}
	return n
}

// deviceColour counts the content streams and images painting in a device colour space (deviceUse) that the
// PDF/A output intent does not cover: its profile must be in output ("RGB ", "CMYK"), or, for "", be any valid one
// (veraPDF 1.30.4 gOutputCS).
func (c *pdfaCheck) deviceColour(space, output string) int {
	out := c.outputSpace()
	if out != "" && (output == "" || out == output) {
		return 0
	}
	if c.devices == nil {
		c.devices = c.deviceUse()
	}
	return c.devices[space]
}

// eachTrueType calls f on every TrueType font dictionary with whether its descriptor flags it symbolic (ISO 32000-1
// 9.8.2 table 123, bit 3).
func (c *pdfaCheck) eachTrueType(f func(fd types.Dict, symbolic bool) bool) int {
	return c.each(func(d types.Dict) bool {
		if c.d.Name(d["Type"]) != "Font" || c.d.Name(d["Subtype"]) != "TrueType" {
			return false
		}
		flags, _ := c.d.Int(c.d.Dict(d["FontDescriptor"])["Flags"])
		return f(d, flags&4 != 0)
	})
}

func (c *pdfaCheck) xmp() []byte {
	b, _ := c.d.Stream(c.d.Catalog()["Metadata"])
	return b
}

// PDFAOptions are checkPdfA's parameters (contract/openapi.yaml PdfaRequest).
type PDFAOptions struct {
	Part int // 0: the part the file claims (contract/openapi.yaml checkPdfA)
}

// CheckPDFA is checkPdfA (contract/openapi.yaml).
func CheckPDFA(b []byte, password string, l Limits, o PDFAOptions) (r gen.PdfaResult) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.PdfaResult{Problems: []gen.FileProblem{p}}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.PdfaResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	c := &pdfaCheck{d: d, b: b}
	for n, e := range d.Ctx.Table {
		if n == 0 || e == nil || e.Free || e.Object == nil {
			continue
		}
		c.objs = append(c.objs, e.Object)
	}
	// Every dictionary, the direct ones inside objects too (a page's Resources, an annotation's action) (contract/openapi.yaml checkPdfA).
	var walk func(o types.Object, depth int)
	walk = func(o types.Object, depth int) {
		if depth > 16 {
			return
		}
		switch v := o.(type) {
		case types.Dict:
			c.dicts = append(c.dicts, v)
			for _, x := range v {
				walk(x, depth+1)
			}
		case types.StreamDict:
			c.dicts = append(c.dicts, v.Dict)
			for _, x := range v.Dict {
				walk(x, depth+1)
			}
		case types.Array:
			for _, x := range v {
				walk(x, depth+1)
			}
		}
	}
	for _, o := range c.objs {
		walk(o, 0)
	}
	x := c.xmp()
	if m := pdfaRx().identification.FindSubmatch(x); m != nil {
		part, _ := strconv.Atoi(string(m[1]))
		claim := gen.PdfaClaim{Part: part}
		if cm := pdfaRx().conformance.FindSubmatch(x); cm != nil {
			claim.Conformance = gen.NewOptString(string(bytes.ToUpper(cm[1])))
		}
		r.Claimed = gen.NewOptPdfaClaim(claim)
	}
	c.part = o.Part
	if c.part == 0 {
		if !r.Claimed.Set || r.Claimed.Value.Part < 1 || r.Claimed.Value.Part > 3 {
			r.Failures = []gen.PdfaFailure{}
			return r
		}
		c.part = r.Claimed.Value.Part
	}
	r.Part = gen.NewOptInt(c.part)
	r.Failures = []gen.PdfaFailure{}
	for _, rule := range pdfaRules {
		clause := rule.clause23
		if c.part == 1 {
			clause = rule.clause1
		}
		if clause == "" {
			continue
		}
		if n := rule.check(c); n > 0 {
			r.Failures = append(r.Failures, gen.PdfaFailure{Rule: clause, Text: rule.text, Count: n})
		}
	}
	sort.SliceStable(r.Failures, func(i, j int) bool { return clauseLess(r.Failures[i].Rule, r.Failures[j].Rule) })
	r.Compliant = gen.NewOptBool(len(r.Failures) == 0)
	return r
}

// clauseLess orders clauses as numbers part by part: 6.1.10 after 6.1.9.
func clauseLess(a, b string) bool {
	split := func(s string) []int {
		var out []int
		for _, p := range pdfaRx().number.FindAllString(s, -1) {
			n, _ := strconv.Atoi(p)
			out = append(out, n)
		}
		return out
	}
	return slices.Compare(split(a), split(b)) < 0
}
