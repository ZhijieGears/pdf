package ops

import (
	"context"
	"strings"
	"unicode/utf16"
	"unicode/utf8"

	"github.com/pdfcpu/pdfcpu/pkg/font"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"
)

// decodeTextString reads a text string (ISO 32000-1 7.9.2.2, ISO 32000-2 7.9.2.2): UTF-16BE or UTF-8 after their
// byte order marks, else PDFDocEncoding.
func decodeTextString(b []byte) string {
	if len(b) >= 2 && b[0] == 0xFE && b[1] == 0xFF {
		return utf16BE(b[2:])
	}
	if len(b) >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF && utf8.Valid(b[3:]) {
		return string(b[3:])
	}
	r := make([]rune, 0, len(b))
	for _, c := range b {
		r = append(r, pdfDocEncoding[c])
	}
	return string(r)
}

func utf16BE(b []byte) string {
	u := make([]uint16, 0, len(b)/2)
	for i := 0; i+1 < len(b); i += 2 {
		u = append(u, uint16(b[i])<<8|uint16(b[i+1]))
	}
	return string(utf16.Decode(u))
}

// glyph is one character code of a shown string (ISO 32000-1 9.4.4): w0 and w1y per unit font size.
type glyph struct {
	text    string
	mapped  bool
	width   float64
	vadv    float64
	isSpace bool // single-byte code 32, to which word spacing applies (ISO 32000-1 9.3.3)
}

// fontInfo is what text extraction needs of a font dictionary (ISO 32000-1 9.5 to 9.10).
type fontInfo struct {
	name     string
	subtype  string
	embedded bool
	mapping  string

	composite bool
	vertical  bool
	codespace []codeRange
	cidOf     func(code uint32, n int) (uint32, bool)
	cidUni    bool
	cidText   func(cid uint32) (rune, bool)

	toUnicode *cmap
	simple    [256]string
	simpleOK  [256]bool
	widths    map[uint32]float64
	dw        float64
	dw2y      float64
	coreName  string
	ascent    float64
	descent   float64
	fontMat   [6]float64
	type3     bool
}

type codeRange struct {
	n      int
	lo, hi uint32
}

func baseFontName(s string) string {
	if len(s) > 7 && s[6] == '+' && strings.ToUpper(s[:6]) == s[:6] {
		return s[7:]
	}
	return s
}

func (d *Doc) loadFont(fd types.Dict) *fontInfo {
	f := &fontInfo{
		subtype: d.Name(fd["Subtype"]), name: baseFontName(d.Name(fd["BaseFont"])),
		dw: 1, widths: map[uint32]float64{}, ascent: 0.8, descent: -0.2, mapping: "none",
	}
	desc := fd
	if f.subtype == "Type0" {
		f.composite = true
		if a := d.Array(fd["DescendantFonts"]); len(a) > 0 {
			desc = d.Dict(a[0])
		}
		if desc == nil {
			desc = types.Dict{}
		}
		d.loadComposite(f, fd, desc)
	} else {
		d.loadSimple(f, fd)
	}
	if a, dsc, ok := coreAscent(f.name); ok {
		f.ascent, f.descent = a, dsc
	}
	if fdesc := d.Dict(desc["FontDescriptor"]); fdesc != nil {
		for _, k := range []string{"FontFile", "FontFile2", "FontFile3"} {
			if fdesc[k] != nil {
				f.embedded = true
			}
		}
		a, okA := d.Number(fdesc["Ascent"])
		dsc, okD := d.Number(fdesc["Descent"])
		if okA && okD && a > dsc && a > 0 && a < 3000 && dsc > -3000 {
			f.ascent, f.descent = a/1000, min(dsc, 0)/1000
		}
	}
	if tu, ok := d.Stream(fd["ToUnicode"]); ok {
		if cm := parseCMap(tu); len(cm.single) > 0 || len(cm.ranges) > 0 {
			f.toUnicode = cm
			if !f.composite && len(cm.codespace) == 0 {
				cm.codespace = []codeRange{{1, 0, 0xFF}}
			}
			f.mapping = "to_unicode"
		}
	}
	return f
}

func (d *Doc) loadSimple(f *fontInfo, fd types.Dict) {
	f.type3 = f.subtype == "Type3"
	if f.type3 {
		f.fontMat = [6]float64{0.001, 0, 0, 0.001, 0, 0}
		if m := d.Array(fd["FontMatrix"]); len(m) == 6 {
			for i := range m {
				f.fontMat[i], _ = d.Number(m[i])
			}
		}
	}
	first, _ := d.Int(fd["FirstChar"])
	if w := d.Array(fd["Widths"]); w != nil {
		for i := range w {
			v, _ := d.Number(w[i])
			if f.type3 {
				v *= f.fontMat[0]
			} else {
				v /= 1000
			}
			f.widths[uint32(first+i)] = v //nolint:gosec // a code wraps like the uint32 it is keyed by; codes past 255 are never looked up
		}
	} else if font.IsCoreFont(f.name) {
		f.coreName = f.name
	} else if alias := coreAlias(f.name); alias != "" {
		f.coreName = alias
	}
	// The base encoding: the Encoding name or BaseEncoding, else the font's built-in one, which for a
	// non-symbolic standard font is StandardEncoding (ISO 32000-1 9.6.6.1, 9.6.6.2).
	var enc types.Dict
	base := ""
	switch e := d.Deref(fd["Encoding"]).(type) {
	case types.Name:
		base = string(e)
	case types.Dict:
		enc = e
		base = d.Name(e["BaseEncoding"])
	}
	table := baseEncoding(base)
	if table == nil && !f.type3 && f.name != "Symbol" && f.name != "ZapfDingbats" && !strings.HasPrefix(f.name, "Symbol,") {
		table = standardEncoding
		if f.subtype == "TrueType" {
			table = func(c byte) rune { return winAnsiEncoding[c] }
		}
	}
	if table != nil {
		for c := range 256 {
			if r := table(byte(c)); r != noRune {
				f.simple[c] = string(r)
				f.simpleOK[c] = true
			}
		}
	}
	if enc != nil {
		code := 0
		for _, o := range d.Array(enc["Differences"]) {
			if n, ok := d.Int(o); ok {
				code = n
				continue
			}
			name := d.Name(o)
			if name == "" || code < 0 || code > 255 {
				code++
				continue
			}
			if s, ok := glyphRunes(name); ok {
				f.simple[code], f.simpleOK[code] = s, true
			} else {
				f.simple[code], f.simpleOK[code] = "", false
			}
			code++
		}
	}
	for c := range 256 {
		if f.simpleOK[c] {
			f.mapping = "encoding"
			break
		}
	}
}

// coreAscent is the Ascender and Descender of a standard 14 text font (or a name coreAlias maps to one), from
// Adobe's Core 14 AFM files (1997): Courier 629 and -157, Helvetica 718 and -207, Times 683 and -217 in every
// style. A font descriptor's Ascent and Descent take precedence; Symbol and ZapfDingbats have none in their AFM.
func coreAscent(name string) (float64, float64, bool) {
	if !font.IsCoreFont(name) {
		name = coreAlias(name)
	}
	switch {
	case strings.HasPrefix(name, "Courier"):
		return 0.629, -0.157, true
	case strings.HasPrefix(name, "Helvetica"):
		return 0.718, -0.207, true
	case strings.HasPrefix(name, "Times-"):
		return 0.683, -0.217, true
	}
	return 0, 0, false
}

// coreAlias maps the names writers use for the standard 14 fonts (Arial for Helvetica, Times New Roman for
// Times-Roman; ISO 32000-1 9.6.2.2 lets a reader substitute them) to the font whose metrics apply.
func coreAlias(name string) string {
	n := strings.ReplaceAll(name, " ", "")
	style := ""
	if i := strings.IndexAny(n, ",-"); i >= 0 {
		style = strings.ToLower(n[i+1:])
		n = n[:i]
	}
	bold := strings.Contains(style, "bold")
	italic := strings.Contains(style, "italic") || strings.Contains(style, "oblique")
	switch n {
	case "Arial", "ArialMT", "Helvetica":
		switch {
		case bold && italic:
			return "Helvetica-BoldOblique"
		case bold:
			return "Helvetica-Bold"
		case italic:
			return "Helvetica-Oblique"
		}
		return "Helvetica"
	case "TimesNewRoman", "TimesNewRomanPSMT", "Times":
		switch {
		case bold && italic:
			return "Times-BoldItalic"
		case bold:
			return "Times-Bold"
		case italic:
			return "Times-Italic"
		}
		return "Times-Roman"
	case "CourierNew", "CourierNewPSMT", "Courier":
		switch {
		case bold && italic:
			return "Courier-BoldOblique"
		case bold:
			return "Courier-Bold"
		case italic:
			return "Courier-Oblique"
		}
		return "Courier"
	}
	return ""
}

func (d *Doc) loadComposite(f *fontInfo, fd, desc types.Dict) {
	f.dw = 1
	if v, ok := d.Number(desc["DW"]); ok {
		f.dw = v / 1000
	}
	f.dw2y = -1
	if a := d.Array(desc["DW2"]); len(a) == 2 {
		if v, ok := d.Number(a[1]); ok {
			f.dw2y = v / 1000
		}
	}
	w := d.Array(desc["W"])
	for i := 0; i < len(w); {
		c1, ok := d.Int(w[i])
		if !ok || i+1 >= len(w) {
			break
		}
		if arr := d.Array(w[i+1]); arr != nil {
			for k := range arr {
				v, _ := d.Number(arr[k])
				f.widths[uint32(c1+k)] = v / 1000 //nolint:gosec // a CID past 2^32 is never looked up
			}
			i += 2
			continue
		}
		c2, ok := d.Int(w[i+1])
		if !ok || i+2 >= len(w) || c2-c1 > 65535 || c2 < c1 {
			break
		}
		v, _ := d.Number(w[i+2])
		for c := c1; c <= c2; c++ {
			f.widths[uint32(c)] = v / 1000 //nolint:gosec // a CID past 2^32 is never looked up
		}
		i += 3
	}
	ordering := ""
	if si := d.Dict(desc["CIDSystemInfo"]); si != nil {
		o, _ := d.Text(si["Ordering"])
		ordering = o
	}
	two := []codeRange{{2, 0, 0xFFFF}}
	switch e := d.Deref(fd["Encoding"]).(type) {
	case types.Name:
		name := string(e)
		f.vertical = strings.HasSuffix(name, "-V")
		if name == "Identity-H" || name == "Identity-V" {
			f.codespace = two
			f.cidOf = func(c uint32, _ int) (uint32, bool) { return c, true }
			f.cidUni = ordering == "Identity" || ordering == "UCS"
			break
		}
		// A predefined CMap of ISO 32000-1 table 118 (9.7.5.2), from the raw file adobe-cmaps.
		t, ok := d.adobe().predefined(name)
		if !ok {
			f.codespace = two
			f.cidOf = func(uint32, int) (uint32, bool) { return 0, false }
			break
		}
		cm := d.adobe()
		f.codespace, f.vertical = t.codespace, t.wmode == 1
		f.cidOf = func(c uint32, n int) (uint32, bool) { return cm.cid(t, c, n) }
		// Uni…-UCS2 and Uni…-UTF16: the codes are UTF-16 (ISO 32000-1 table 118), so the text is the code itself.
		f.cidUni = strings.Contains(name, "UCS2") || strings.Contains(name, "UTF16")
		ordering = t.ordering
	case types.StreamDict:
		if b, ok := d.Stream(e); ok {
			cm := parseCMap(b)
			f.codespace = cm.codespace
			f.cidOf = cm.cid
			if wm, ok := d.Int(e.Dict["WMode"]); ok && wm == 1 {
				f.vertical = true
			}
		}
	}
	// Without a ToUnicode CMap, the CIDs of the Adobe-GB1, Adobe-CNS1, Adobe-Japan1 and Adobe-Korea1 collections
	// map to Unicode through the collection (ISO 32000-1 9.10.2).
	// The raw file is read on the first glyph that needs it, so a font with a ToUnicode CMap never does.
	if !f.cidUni && (ordering == "GB1" || ordering == "CNS1" || ordering == "Japan1" || ordering == "Korea1") {
		f.cidText = func(cid uint32) (rune, bool) {
			cm := d.adobe()
			t := cm.collection(ordering)
			if t == nil {
				return 0, false
			}
			return cm.unicode(*t, cid)
		}
	}
	if len(f.codespace) == 0 {
		f.codespace = two
	}
	if f.cidOf == nil {
		f.cidOf = func(c uint32, _ int) (uint32, bool) { return c, true }
	}
	switch {
	case f.cidUni:
		f.mapping = "identity"
	case f.cidText != nil:
		f.mapping = "collection"
	}
}

// decode splits a shown string into glyphs (ISO 32000-1 9.4.3, 9.7.6.2).
func (f *fontInfo) decode(b []byte) []glyph {
	var out []glyph
	for len(b) > 0 {
		code, n := uint32(b[0]), 1
		if f.composite {
			code, n = matchCode(b, f.codespace)
		} else if f.toUnicode != nil && len(f.toUnicode.codespace) > 0 && f.toUnicode.codespace[0].n > 1 {
			code, n = matchCode(b, f.toUnicode.codespace)
		}
		b = b[n:]
		g := glyph{isSpace: n == 1 && code == 32}
		var cid uint32
		haveCID := false
		if f.composite {
			cid, haveCID = f.cidOf(code, n)
		}
		switch {
		case f.toUnicode != nil:
			if s, ok := f.toUnicode.lookup(code, n); ok {
				g.text, g.mapped = s, true
			}
		}
		if !g.mapped {
			switch {
			case f.composite && f.cidUni:
				if r := rune(code); utf8.ValidRune(r) && code != 0 { //nolint:gosec // codes are at most 4 bytes; ValidRune rejects the rest
					g.text, g.mapped = string(r), true
				}
			case f.composite && f.cidText != nil && haveCID:
				if r, ok := f.cidText(cid); ok && r != 0 {
					g.text, g.mapped = string(r), true
				}
			case !f.composite && code < 256 && f.simpleOK[code]:
				g.text, g.mapped = f.simple[code], true
			}
		}
		if !g.mapped {
			g.text = "�"
		}
		if f.composite {
			key := code
			if haveCID {
				key = cid
			}
			if w, ok := f.widths[key]; ok && haveCID {
				g.width = w
			} else {
				g.width = f.dw
			}
			if f.vertical {
				g.vadv = f.dw2y
			}
		} else if w, ok := f.widths[code]; ok {
			g.width = w
		} else if f.coreName != "" && g.mapped {
			if r, _ := utf8.DecodeRuneInString(g.text); r != utf8.RuneError {
				if w, err := font.CharWidth(context.Background(), f.coreName, r); err == nil {
					g.width = float64(w) / 1000
				}
			}
		}
		out = append(out, g)
	}
	return out
}

// matchCode takes the shortest code that is in a codespace range (ISO 32000-1 9.7.6.2); bytes that match none
// are read as one byte.
func matchCode(b []byte, ranges []codeRange) (uint32, int) {
	for n := 1; n <= 4 && n <= len(b); n++ {
		var v uint32
		for i := range n {
			v = v<<8 | uint32(b[i])
		}
		for _, r := range ranges {
			if r.n == n && v >= r.lo && v <= r.hi {
				return v, n
			}
		}
	}
	if len(b) >= 2 && len(ranges) > 0 && ranges[0].n == 2 {
		return uint32(b[0])<<8 | uint32(b[1]), 2
	}
	return uint32(b[0]), 1
}
