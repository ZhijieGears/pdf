package ops

import (
	"crypto/sha256"
	"fmt"
	"slices"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/model"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"
)

// Fonts are the fonts the Gear writes text with beyond the standard 14 (contract/openapi.yaml, the font of
// stamps and form fields), from its raw files.
type Fonts struct {
	// Get gives a font by its name in the contract (noto_sans_sc), loading its raw file on first use; the error
	// is datapack.ErrMissing when the file is not installed (contract/openapi.yaml).
	Get func(name string) (*TTF, error)
}

// embeddedFont is a font written into a document for the text it shows: a Type 0 font with Identity-H over a
// CIDFontType2 whose CIDs are the glyphs of the embedded subset (ISO 32000-1 9.7.4, 9.9, 9.10.3).
type embeddedFont struct {
	ref   types.IndirectRef
	ttf   *TTF
	cid   map[rune]uint16
	width map[rune]float64
}

// MissingRunes are the characters of text the font has no glyph for; line breaks are not characters shown (contract/openapi.yaml).
func MissingRunes(f *TTF, text string) []rune {
	var out []rune
	for _, r := range text {
		if r != '\n' && f.GlyphOf(r) == 0 && !slices.Contains(out, r) {
			out = append(out, r)
		}
	}
	return out
}

// embedFont writes the subset of f that shows text into the document (contract/openapi.yaml).
func embedFont(ctx *model.Context, f *TTF, text string) (*embeddedFont, error) {
	var runes []rune
	for _, r := range text {
		if r != '\n' && !slices.Contains(runes, r) {
			runes = append(runes, r)
		}
	}
	slices.Sort(runes)
	glyphs := make([]uint16, len(runes))
	for i, r := range runes {
		glyphs[i] = f.GlyphOf(r)
	}
	program, index := f.Subset(glyphs)
	e := &embeddedFont{ttf: f, cid: map[rune]uint16{}, width: map[rune]float64{}}
	var w types.Array
	var tu strings.Builder
	for i, r := range runes {
		cid := index[glyphs[i]]
		e.cid[r] = cid
		e.width[r] = f.Advance(glyphs[i])
		w = append(w, types.Integer(cid), types.Array{types.Float(round3(e.width[r]))})
		fmt.Fprintf(&tu, "<%04X> <%s>\n", cid, utf16Hex(r))
	}
	// The subset tag is six capital letters (ISO 32000-1 9.6.4), here from the glyphs, so the same text gives
	// the same file.
	sum := sha256.Sum256(program)
	tag := make([]byte, 6)
	for i := range tag {
		tag[i] = 'A' + sum[i]%26
	}
	name := types.Name(string(tag) + "+" + f.PostScriptName)
	file, err := stream(ctx, program, types.Dict{"Length1": types.Integer(len(program))})
	if err != nil {
		return nil, err
	}
	desc, err := ctx.IndRefForNewObject(types.Dict{
		"Type": types.Name("FontDescriptor"), "FontName": name, "Flags": types.Integer(4),
		"FontBBox":    types.Array{types.Float(round3(f.BBox[0])), types.Float(round3(f.BBox[1])), types.Float(round3(f.BBox[2])), types.Float(round3(f.BBox[3]))},
		"ItalicAngle": types.Integer(0), "Ascent": types.Float(round3(f.Ascent)), "Descent": types.Float(round3(f.Descent)),
		"CapHeight": types.Float(round3(f.CapHeight)), "StemV": types.Integer(80), "FontFile2": *file,
	})
	if err != nil {
		return nil, err
	}
	cidFont, err := ctx.IndRefForNewObject(types.Dict{
		"Type": types.Name("Font"), "Subtype": types.Name("CIDFontType2"), "BaseFont": name,
		"CIDSystemInfo":  types.Dict{"Registry": types.StringLiteral("Adobe"), "Ordering": types.StringLiteral("Identity"), "Supplement": types.Integer(0)},
		"FontDescriptor": *desc, "DW": types.Integer(1000), "W": w, "CIDToGIDMap": types.Name("Identity"),
	})
	if err != nil {
		return nil, err
	}
	toUnicode, err := toUnicodeCMap(ctx, "<0000> <FFFF>", len(runes), tu.String())
	if err != nil {
		return nil, err
	}
	ref, err := ctx.IndRefForNewObject(types.Dict{
		"Type": types.Name("Font"), "Subtype": types.Name("Type0"), "BaseFont": name, "Encoding": types.Name("Identity-H"),
		"DescendantFonts": types.Array{*cidFont}, "ToUnicode": *toUnicode,
	})
	if err != nil {
		return nil, err
	}
	e.ref = *ref
	return e, nil
}

// show is a hexadecimal string of the CIDs of s, for Tj (ISO 32000-1 9.4.3), and its width in units of 1/1000 em.
func (e *embeddedFont) show(s string) (string, float64) {
	var b strings.Builder
	w := 0.0
	b.WriteByte('<')
	for _, r := range s {
		fmt.Fprintf(&b, "%04X", e.cid[r])
		w += e.width[r]
	}
	b.WriteByte('>')
	return b.String(), w
}

func utf16Hex(r rune) string {
	if r > 0xFFFF {
		r -= 0x10000
		return fmt.Sprintf("%04X%04X", 0xD800+(r>>10), 0xDC00+(r&0x3FF))
	}
	return fmt.Sprintf("%04X", r)
}

// toUnicodeCMap writes a ToUnicode CMap stream (ISO 32000-1 9.10.3) over the code space given with the bfchar
// lines given ("<code> <UTF-16BE>").
func toUnicodeCMap(ctx *model.Context, codespace string, n int, bfchar string) (*types.IndirectRef, error) {
	cmap := "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n" +
		"/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n" + codespace + "\nendcodespacerange\n" +
		fmt.Sprintf("%d beginbfchar\n%sendbfchar\n", n, bfchar) +
		"endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
	return stream(ctx, []byte(cmap), nil)
}

// stream writes a Flate-compressed stream with the entries given (ISO 32000-1 7.3.8).
func stream(ctx *model.Context, data []byte, entries types.Dict) (*types.IndirectRef, error) {
	sd, err := ctx.NewStreamDictForBuf(data)
	if err != nil {
		return nil, err
	}
	for k, v := range entries {
		sd.Insert(k, v)
	}
	if err := sd.Encode(); err != nil {
		return nil, err
	}
	return ctx.IndRefForNewObject(*sd)
}
