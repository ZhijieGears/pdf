// Package seehuhn runs seehuhn.de/go/pdf v0.8.0 (https://github.com/seehuhn/go-pdf, BSD-3-Clause) as a candidate
// for the text and structure parts (candidates.yaml). It decodes the file, the fonts and the content streams with
// the library and gives the result in the Gear's contract; where the contract asks for more than the library
// gives (the layer signal, lines and blocks), the adapter hands the library's glyphs to the Gear's own assembly,
// ops.AssembleText, so the comparison is of what differs: reading the file, the fonts and the content.
package seehuhn

import (
	"bytes"
	"errors"
	"iter"
	"math"
	"strings"

	"seehuhn.de/go/geom/matrix"
	sp "seehuhn.de/go/pdf"
	"seehuhn.de/go/pdf/font"
	"seehuhn.de/go/pdf/font/dict"
	"seehuhn.de/go/pdf/graphics"
	"seehuhn.de/go/pdf/graphics/content"
	"seehuhn.de/go/pdf/graphics/form"
	"seehuhn.de/go/pdf/page"
	"seehuhn.de/go/pdf/pagetree"
	"seehuhn.de/go/pdf/reader"
	"seehuhn.de/go/postscript/cid"

	"github.com/ZhijieGears/pdf/bench/adapt/casein"
	"github.com/ZhijieGears/pdf/gen"
	"github.com/ZhijieGears/pdf/ops"
)

type TextInput struct {
	File     []byte
	Password string
	Opts     ops.TextOptions
}

// open reads a file with the library; the problems are those of the contract (contract/openapi.yaml FileProblem),
// found the way the Gear finds them where the library has no such notion (the header test of ops.Open).
func open(b []byte, password string) (*sp.Reader, gen.FileProblem) {
	if !bytes.Contains(b[:min(len(b), 1024)], []byte("%PDF-")) {
		return nil, ops.ProblemNotPDF
	}
	r, err := sp.NewReader(bytes.NewReader(b), int64(len(b)), &sp.ReaderOptions{Password: password})
	if err != nil {
		var auth *sp.AuthenticationError
		if errors.As(err, &auth) {
			return nil, ops.ProblemPassword
		}
		return nil, ops.ProblemMalformed
	}
	return r, ""
}

type fontReport struct {
	gen         gen.Font
	ascent, dsc float64
	type3       bool
}

// report classifies a font as the contract does (contract/openapi.yaml FontMapping) from the library's decoded
// font dictionary.
func report(f font.Instance) fontReport {
	out := fontReport{gen: gen.Font{Name: f.PostScriptName(), Mapping: "none"}, ascent: 0.8, dsc: -0.2}
	var desc *font.Descriptor
	g, ok := f.(interface{ GetDict() dict.Dict })
	if !ok {
		return out
	}
	switch d := g.GetDict().(type) {
	case *dict.Type1:
		out.gen.Subtype, desc, out.gen.Embedded = "Type1", d.Descriptor, d.FontFile != nil
		out.gen.Mapping = simpleMapping(d.ToUnicode != nil, d.Encoding)
		if d.MultipleMaster {
			out.gen.Subtype = "MMType1"
		}
	case *dict.TrueType:
		out.gen.Subtype, desc, out.gen.Embedded = "TrueType", d.Descriptor, d.FontFile != nil
		out.gen.Mapping = simpleMapping(d.ToUnicode != nil, d.Encoding)
	case *dict.Type3:
		out.gen.Subtype, desc, out.type3 = "Type3", d.Descriptor, true
		out.gen.Name = string(d.Name)
		out.gen.Mapping = simpleMapping(d.ToUnicode != nil, d.Encoding)
	case *dict.CIDFontType0:
		out.gen.Subtype, desc, out.gen.Embedded = "Type0", d.Descriptor, d.FontFile != nil
		out.gen.Mapping = cidMapping(d.ToUnicode != nil, d.ROS)
	case *dict.CIDFontType2:
		out.gen.Subtype, desc, out.gen.Embedded = "Type0", d.Descriptor, d.FontFile != nil
		out.gen.Mapping = cidMapping(d.ToUnicode != nil, d.ROS)
	}
	if desc != nil && desc.Ascent > desc.Descent && desc.Ascent > 0 && desc.Ascent < 3000 && desc.Descent > -3000 {
		out.ascent, out.dsc = desc.Ascent/1000, min(desc.Descent, 0)/1000
	}
	return out
}

func simpleMapping(toUnicode bool, enc any) gen.FontMapping {
	switch {
	case toUnicode:
		return "to_unicode"
	case enc != nil:
		return "encoding"
	}
	return "none"
}

func cidMapping(toUnicode bool, ros *cid.SystemInfo) gen.FontMapping {
	o := ""
	if ros != nil {
		o = ros.Ordering
	}
	switch {
	case toUnicode:
		return "to_unicode"
	case o == "Identity" || o == "UCS":
		return "identity"
	case o == "GB1" || o == "CNS1" || o == "Japan1" || o == "Korea1":
		return "collection"
	}
	return "none"
}

// invisibleIter passes a content stream to the library's reader with rendering modes 3 and 7 changed to 0 and 4:
// the reader leaves out invisible glyphs (seehuhn.de/go/pdf v0.8.0 reader.processText), which the contract counts.
// The flag of the mode in effect follows q and Q, where the graphics state, and with it Tr, is saved and restored
// (ISO 32000-1 8.4.2, table 52).
type invisibleIter struct {
	it    content.Iter
	flags *[]bool
}

func (v invisibleIter) All() iter.Seq2[content.OpName, []sp.Object] {
	return func(yield func(content.OpName, []sp.Object) bool) {
		for name, args := range v.it.All() {
			s := *v.flags
			switch string(name) {
			case "q":
				*v.flags = append(s, s[len(s)-1])
			case "Q":
				if len(s) > 1 {
					*v.flags = s[:len(s)-1]
				}
			case "Tr":
				if len(args) == 1 {
					if n, ok := args[0].(sp.Integer); ok {
						s[len(s)-1] = n == 3 || n == 7
						if n == 3 || n == 7 {
							args = []sp.Object{n - 3}
						}
					}
				}
			default:
				// Other operators pass through unchanged (contract/openapi.yaml).
			}
			if !yield(name, args) {
				return
			}
		}
	}
}

func (v invisibleIter) Err() error { return v.it.Err() }

func RunText(in any) any {
	t, _ := in.(TextInput)
	r, p := open(t.File, t.Password)
	if p != "" {
		return &gen.TextResult{Problems: []gen.FileProblem{p}}
	}
	// The library opens a file with the most permissive access the password grants (seehuhn.de/go/pdf v0.8.0
	// ReaderOptions): with the owner password every permission is granted.
	if r.GetMeta().Permissions&sp.PermCopy == 0 && !t.Opts.IgnorePermissions {
		return &gen.TextResult{Problems: []gen.FileProblem{ops.ProblemExtraction}}
	}
	n, err := pagetree.NumPages(r)
	if err != nil || n < 1 {
		return &gen.TextResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
	}
	sel := ops.SelectPages(t.Opts.Pages, n)
	x := sp.NewExtractor(r)
	var pages []ops.PageGlyphs
	seen := map[font.Instance]fontReport{}
	for i := range n {
		_, pd, err := pagetree.GetPage(r, i)
		if err != nil {
			return &gen.TextResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
		}
		pg, err := sp.CursorAt(x, nil).Decode(pd, page.Decode)
		if err != nil {
			return &gen.TextResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
		}
		view := viewOf(pg)
		out := ops.PageGlyphs{Selected: sel[i+1]}
		out.Width, out.Height = view.Size()
		if sel[i+1] {
			glyphs, fonts := readPage(x, pg, view, seen)
			out.Glyphs, out.Fonts = glyphs, fonts
		}
		pages = append(pages, out)
	}
	res := ops.AssembleText(pages, t.Opts.Words)
	return &res
}

// viewOf is the page as the Gear's coordinates see it (contract/openapi.yaml, Coordinates): the crop box clipped
// to the media box, the rotation.
func viewOf(pg *page.Page) *ops.Page {
	v := &ops.Page{Media: ops.Rect{X0: 0, Y0: 0, X1: 612, Y1: 792}}
	if pg.MediaBox != nil {
		v.Media = ops.Rect{X0: pg.MediaBox.LLx, Y0: pg.MediaBox.LLy, X1: pg.MediaBox.URx, Y1: pg.MediaBox.URy}
	}
	v.Crop = v.Media
	if pg.CropBox != nil {
		c := pg.CropBox
		v.Crop = ops.Rect{X0: max(c.LLx, v.Media.X0), Y0: max(c.LLy, v.Media.Y0), X1: min(c.URx, v.Media.X1), Y1: min(c.URy, v.Media.Y1)}
		if v.Crop.W() <= 0 || v.Crop.H() <= 0 {
			v.Crop = v.Media
		}
	}
	v.Rotate = ((pg.Rotate.Degrees() % 360) + 360) % 360
	return v
}

func readPage(x *sp.Extractor, pg *page.Page, view *ops.Page, seen map[font.Instance]fontReport) ([]ops.Glyph, []gen.Font) {
	rd := reader.New(x)
	flags := []bool{false}
	var glyphs []ops.Glyph
	var fonts []gen.Font
	depth := 0
	rd.Character = func(c font.Code) error {
		f := rd.State.GState.TextFont
		rep, ok := seen[f]
		if !ok {
			rep = report(f)
			seen[f] = rep
			fonts = append(fonts, rep.gen)
		}
		glyphs = append(glyphs, place(rd.State.GState, c, rep, f.WritingMode() == font.Vertical, flags[len(flags)-1], view))
		return nil
	}
	var run func(it content.Iter) error
	rd.XObject = func(obj graphics.XObject, ctm matrix.Matrix) error {
		fm, ok := obj.(*form.Form)
		if !ok || depth >= 12 || fm.Content == nil {
			return nil
		}
		saved := rd.State
		st := content.NewState(content.Form, fm.Res)
		if fm.Res == nil {
			st.Resources = saved.Resources
		}
		g := *saved.GState
		st.GState = &g
		st.GState.CTM = fm.Matrix.Mul(ctm)
		rd.State = st
		depth++
		err := run(fm.Content.NewIter())
		depth--
		rd.State = saved
		return err
	}
	run = func(it content.Iter) error {
		return rd.ProcessIter(invisibleIter{it: it, flags: &flags})
	}
	rd.State = content.NewState(content.Page, pg.Resources)
	_ = run(pg.NewIter())
	return glyphs, fonts
}

// place puts a glyph on the displayed page the way the contract describes a glyph's box (contract/openapi.yaml
// extractText): the advance along the baseline and the font's descent to ascent across it, through the text
// rendering matrix (ISO 32000-1 9.4.4).
func place(st *graphics.State, c font.Code, rep fontReport, vertical, invisible bool, view *ops.Page) ops.Glyph {
	trm := st.TextRenderingMatrix()
	apply := func(x, y float64) (float64, float64) {
		return view.ToView(x*trm[0]+y*trm[2]+trm[4], x*trm[1]+y*trm[3]+trm[5])
	}
	asc, dsc := rep.ascent, rep.dsc
	if rep.type3 {
		asc, dsc = 0.8, -0.2
	}
	w := c.Width
	vadv := c.VerticalAdvance
	if vertical && vadv == 0 {
		vadv = -1
	}
	corners := [4][2]float64{{0, dsc}, {w, dsc}, {w, asc}, {0, asc}}
	if vertical {
		corners = [4][2]float64{{-0.5, vadv}, {0.5, vadv}, {0.5, 0}, {-0.5, 0}}
	}
	var xs, ys [4]float64
	for i, k := range corners {
		xs[i], ys[i] = apply(k[0], k[1])
	}
	ox, oy := apply(0, 0)
	var ex, ey float64
	if vertical {
		ex, ey = apply(0, vadv)
	} else {
		ex, ey = apply(w, 0)
	}
	dx, dy := ex-ox, ey-oy
	if l := math.Hypot(dx, dy); l > 1e-9 {
		dx, dy = dx/l, dy/l
	} else {
		bx, by := apply(1, 0)
		dx, dy = bx-ox, by-oy
		if l := math.Hypot(dx, dy); l > 1e-9 {
			dx, dy = dx/l, dy/l
		} else {
			dx, dy = 1, 0
		}
	}
	size := math.Hypot(trm[2], trm[3])
	if vertical {
		size = math.Hypot(trm[0], trm[1])
	}
	text, mapped := c.Text, c.Text != ""
	if !mapped {
		text = "�"
	}
	return ops.Glyph{
		Text: text, Mapped: mapped, Invisible: invisible, Space: c.UseWordSpacing || text == " ",
		OX: ox, OY: oy, EX: ex, EY: ey,
		Box:  ops.Rect{X0: min(xs[0], xs[1], xs[2], xs[3]), Y0: min(ys[0], ys[1], ys[2], ys[3]), X1: max(xs[0], xs[1], xs[2], xs[3]), Y1: max(ys[0], ys[1], ys[2], ys[3])},
		Size: size, DirX: dx, DirY: dy, Font: strings.TrimSpace(rep.gen.Name),
	}
}

func PrepareText(c map[string]any) any {
	f := casein.Input(c)
	return TextInput{File: f.Bytes, Password: f.Password, Opts: casein.TextOptions(c)}
}
