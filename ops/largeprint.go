package ops

import (
	"bytes"
	"errors"
	"fmt"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// LargePrintOptions are largePrint's parameters (contract/openapi.yaml LargePrintRequest).
type LargePrintOptions struct {
	Size              float64
	Width, Height     float64
	Margin            float64
	Lang              string
	IgnorePermissions bool
}

// LargePrint is largePrint (contract/openapi.yaml): the text of the file, paragraph by paragraph in reading order
// (extractText's blocks), set again at size in noto_sans_sc on pages of width by height with the margin, wrapped
// to the width, a paragraph's lines 1.4 times the size apart and paragraphs half a line more; tagged, each
// paragraph a P element. Images and drawings are not carried over.
func LargePrint(b []byte, password string, l Limits, o LargePrintOptions, cmaps func() (*CMaps, error), font *TTF) (gen.FileResult, error) {
	tr, err := ExtractText(b, password, l, TextOptions{CMaps: cmaps, IgnorePermissions: o.IgnorePermissions})
	if err != nil {
		return gen.FileResult{}, err
	}
	if len(tr.Problems) > 0 {
		return gen.FileResult{Problems: tr.Problems}, nil
	}
	var paras []string
	for _, g := range tr.Document.Value.Elements {
		for _, p := range g.Children {
			if t := strings.Join(strings.Fields(strings.ReplaceAll(p.Text, "\n", " ")), " "); t != "" {
				paras = append(paras, t)
			}
		}
	}
	// Characters the font lacks are left out (they would show as .notdef boxes) (contract/openapi.yaml largePrint).
	var keep []string
	for _, p := range paras {
		keep = append(keep, strings.Map(func(r rune) rune {
			if font.GlyphOf(r) == 0 {
				return -1
			}
			return r
		}, p))
	}
	width := func(s string) float64 {
		w := 0.0
		for _, r := range s {
			w += font.Advance(font.GlyphOf(r))
		}
		return w / 1000 * o.Size
	}
	lineH := 1.4 * o.Size
	type placedLine struct {
		text string
		y    float64
		para int
	}
	var pages [][]placedLine
	var cur []placedLine
	y := o.Height - o.Margin - font.Ascent/1000*o.Size
	for i, p := range keep {
		for _, ln := range wrap(p, o.Width-2*o.Margin, width) {
			if y < o.Margin {
				pages, cur = append(pages, cur), nil
				y = o.Height - o.Margin - font.Ascent/1000*o.Size
			}
			cur = append(cur, placedLine{ln, y, i})
			y -= lineH
		}
		y -= lineH / 2
	}
	if len(cur) > 0 || len(pages) == 0 {
		pages = append(pages, cur)
	}
	var skel bytes.Buffer
	skel.WriteString("%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
	var offsets []int
	obj := func(body string) {
		offsets = append(offsets, skel.Len())
		fmt.Fprintf(&skel, "%d 0 obj\n%s\nendobj\n", len(offsets), body)
	}
	kids := make([]string, len(pages))
	for i := range pages {
		kids[i] = fmt.Sprintf("%d 0 R", 3+i)
	}
	obj("<< /Type /Catalog /Pages 2 0 R >>")
	obj(fmt.Sprintf("<< /Type /Pages /Kids [%s] /Count %d >>", strings.Join(kids, " "), len(pages)))
	for range pages {
		obj(fmt.Sprintf("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %s %s] >>", num(o.Width), num(o.Height)))
	}
	xref := skel.Len()
	fmt.Fprintf(&skel, "xref\n0 %d\n0000000000 65535 f\r\n", len(offsets)+1)
	for _, off := range offsets {
		fmt.Fprintf(&skel, "%010d 00000 n\r\n", off)
	}
	fmt.Fprintf(&skel, "trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n", len(offsets)+1, xref)
	d, p := Open(skel.Bytes(), "", l)
	if p != "" {
		return gen.FileResult{}, errors.New("large print: " + string(p))
	}
	ef, err := embedFont(d.Ctx, font, strings.Join(keep, ""))
	if err != nil {
		return gen.FileResult{}, err
	}
	for i, lines := range pages {
		var c strings.Builder
		for k, ln := range lines {
			if k == 0 || lines[k-1].para != ln.para {
				if k > 0 {
					c.WriteString("ET\n")
				}
				fmt.Fprintf(&c, "BT /F1 %s Tf 0 g\n", num(o.Size))
			}
			hex, _ := ef.show(ln.text)
			fmt.Fprintf(&c, "1 0 0 1 %s %s Tm %s Tj\n", num(o.Margin), num(round3(ln.y)), hex)
		}
		if len(lines) > 0 {
			c.WriteString("ET\n")
		}
		content, err := stream(d.Ctx, []byte(c.String()), nil)
		if err != nil {
			return gen.FileResult{}, err
		}
		pg, err := d.Page(i+1, false)
		if err != nil {
			return gen.FileResult{}, err
		}
		pg.Dict["Contents"] = *content
		pg.Dict["Resources"] = types.Dict{"Font": types.Dict{"F1": ef.ref}}
	}
	// Reopen, so tagging reads the pages' content as written (contract/openapi.yaml largePrint).
	d, p = d.Reopen("")
	if p != "" {
		return gen.FileResult{}, errors.New("large print: " + string(p))
	}
	if err := d.tag(o.Lang); err != nil {
		return gen.FileResult{}, err
	}
	out, p := d.Write()
	if p != "" {
		return gen.FileResult{}, errors.New("large print: " + string(p))
	}
	return gen.FileResult{File: out}, nil
}
