package ops

import (
	"fmt"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// LayerPage is one page of addTextLayer (contract/openapi.yaml LayerPage).
type LayerPage struct {
	Page          int
	Width, Height float64
	Words         []gen.LayerWord
}

// glyphLessWidth is the width of every glyph of the font with no glyphs, in 1/1000 em (DW), as Tesseract's PDF
// renderer writes its GlyphLessFont (tesseract 5, src/api/pdfrenderer.cpp) (contract/openapi.yaml addTextLayer).
const glyphLessWidth = 500

// AddTextLayer is addTextLayer (contract/openapi.yaml).
func AddTextLayer(b []byte, password string, l Limits, pages []LayerPage) (r gen.FileResult) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}
	}
	if !d.mayChange(b, password) {
		return gen.FileResult{Problems: []gen.FileProblem{ProblemPermissions}}
	}
	for _, lp := range pages {
		if lp.Page > d.Pages {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemPageRange}}
		}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	cid := map[rune]int{}
	var order []rune
	for _, lp := range pages {
		for _, w := range lp.Words {
			for _, r := range w.Text {
				if _, ok := cid[r]; !ok {
					cid[r] = len(order) + 1
					order = append(order, r)
				}
			}
		}
	}
	font, err := d.glyphLessFont(order)
	if err != nil {
		return gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}
	}
	// The displayed page's axes in user space: x to the right and y up as displayed (ISO 32000-1 7.7.3.3).
	axes := map[int][4]float64{0: {1, 0, 0, 1}, 90: {0, 1, -1, 0}, 180: {-1, 0, 0, -1}, 270: {0, -1, 1, 0}}
	for _, lp := range pages {
		pg, err := d.Page(lp.Page, false)
		if err != nil {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
		pw, ph := pg.Size()
		sx, sy := pw/lp.Width, ph/lp.Height
		ax := axes[pg.Rotate]
		var c strings.Builder
		c.WriteString("BT 3 Tr\n")
		for _, w := range lp.Words {
			x0, y1 := w.Box.X0*sx, w.Box.Y1*sy
			size := (w.Box.Y1 - w.Box.Y0) * sy
			width := (w.Box.X1 - w.Box.X0) * sx
			n := len([]rune(w.Text))
			if size <= 0 || width <= 0 || n == 0 {
				continue
			}
			ux, uy := pg.FromView(x0, y1)
			var hex strings.Builder
			for _, r := range w.Text {
				fmt.Fprintf(&hex, "%04X", cid[r])
			}
			tz := 100 * width / (float64(n) * glyphLessWidth / 1000 * size)
			fmt.Fprintf(&c, "/GlyphLess %s Tf %s Tz %s %s %s %s %s %s Tm <%s> Tj\n", num(round3(size)), num(round3(tz)),
				num(ax[0]), num(ax[1]), num(ax[2]), num(ax[3]), num(round3(ux)), num(round3(uy)), hex.String())
		}
		c.WriteString("ET\n")
		if err := d.appendContent(pg, "q\n", "Q\n"+c.String(), nil); err != nil {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
		res := d.Dict(pg.Dict["Resources"])
		fonts := d.Dict(res["Font"])
		if fonts == nil {
			fonts = types.Dict{}
		} else {
			fonts = cloneDict(fonts)
		}
		fonts["GlyphLess"] = font
		res["Font"] = fonts
	}
	out, p := d.Write()
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}
	}
	return gen.FileResult{File: out}
}

// glyphLessFont writes a Type 0 font over a CIDFontType2 with no font program (ISO 32000-1 9.7.4): every CID is
// glyphLessWidth wide and the ToUnicode CMap gives CID i the character order[i-1].
func (d *Doc) glyphLessFont(order []rune) (types.IndirectRef, error) {
	desc := types.Dict{
		"Type": types.Name("FontDescriptor"), "FontName": types.Name("GlyphLessFont"), "Flags": types.Integer(4),
		"FontBBox": types.Array{types.Integer(0), types.Integer(0), types.Integer(glyphLessWidth), types.Integer(1000)}, "ItalicAngle": types.Integer(0),
		"Ascent": types.Integer(1000), "Descent": types.Integer(0), "CapHeight": types.Integer(1000), "StemV": types.Integer(80),
	}
	cidFont := types.Dict{
		"Type": types.Name("Font"), "Subtype": types.Name("CIDFontType2"), "BaseFont": types.Name("GlyphLessFont"),
		"CIDSystemInfo":  types.Dict{"Registry": types.StringLiteral("Adobe"), "Ordering": types.StringLiteral("Identity"), "Supplement": types.Integer(0)},
		"FontDescriptor": desc, "DW": types.Integer(glyphLessWidth), "CIDToGIDMap": types.Name("Identity"),
	}
	var tu strings.Builder
	tu.WriteString("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n" +
		"/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n")
	for start := 0; start < len(order); start += 100 {
		end := min(start+100, len(order))
		fmt.Fprintf(&tu, "%d beginbfchar\n", end-start)
		for i := start; i < end; i++ {
			fmt.Fprintf(&tu, "<%04X> <%s>\n", i+1, utf16Hex(order[i]))
		}
		tu.WriteString("endbfchar\n")
	}
	tu.WriteString("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n")
	toUnicode, err := stream(d.Ctx, []byte(tu.String()), nil)
	if err != nil {
		return types.IndirectRef{}, err
	}
	ref, err := d.Ctx.IndRefForNewObject(types.Dict{
		"Type": types.Name("Font"), "Subtype": types.Name("Type0"), "BaseFont": types.Name("GlyphLessFont"), "Encoding": types.Name("Identity-H"),
		"DescendantFonts": types.Array{cidFont}, "ToUnicode": *toUnicode,
	})
	if err != nil {
		return types.IndirectRef{}, err
	}
	return *ref, nil
}
