package ops

import (
	"context"
	"fmt"
	"strconv"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/model"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// pageList reads a selection such as 1-3,7 into page numbers in that order, keeping repeats; an empty selection
// is every page (contract/openapi.yaml PageSource).
func pageList(sel string, count int) ([]int, bool) {
	if sel == "" {
		out := make([]int, count)
		for i := range out {
			out[i] = i + 1
		}
		return out, true
	}
	var out []int
	for _, part := range strings.Split(sel, ",") {
		a, b, isRange := strings.Cut(part, "-")
		lo, _ := strconv.Atoi(a)
		hi := lo
		if isRange {
			hi, _ = strconv.Atoi(b)
		}
		if hi > count {
			return nil, false
		}
		for n := lo; n <= hi; n++ {
			out = append(out, n)
		}
	}
	return out, true
}

// blankPDF is a file with one empty page of the given size (ISO 32000-1 7.5, 7.7.3).
func blankPDF(w, h float64) []byte {
	objs := []string{
		"<< /Type /Catalog /Pages 2 0 R >>",
		"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
		fmt.Sprintf("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %s %s] /Resources << >> >>", num(w), num(h)),
	}
	var b strings.Builder
	b.WriteString("%PDF-1.7\n")
	offs := make([]int, len(objs))
	for i, o := range objs {
		offs[i] = b.Len()
		fmt.Fprintf(&b, "%d 0 obj\n%s\nendobj\n", i+1, o)
	}
	x := b.Len()
	fmt.Fprintf(&b, "xref\n0 %d\n0000000000 65535 f\r\n", len(objs)+1)
	for _, o := range offs {
		fmt.Fprintf(&b, "%010d 00000 n\r\n", o)
	}
	fmt.Fprintf(&b, "trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n", len(objs)+1, x)
	return []byte(b.String())
}

func num(f float64) string { return strconv.FormatFloat(f, 'f', -1, 64) }

// PagesSource is one entry of a document of editPages (contract/openapi.yaml PageSource).
type PagesSource struct {
	File   int
	Pages  string
	Rotate int
	Crop   *gen.Box
	Blank  *gen.PageSourceBlank
}

// EditPages is editPages (contract/openapi.yaml).
func EditPages(files []gen.Input, documents [][]PagesSource, l Limits) (r gen.PagesResult) {
	docs := make([]*Doc, len(files))
	for i, f := range files {
		d, p := Open(f.File, f.Password.Or(""), l)
		if p != "" {
			r.Problems = append(r.Problems, gen.InputProblem{File: i, Problem: p})
			continue
		}
		if !d.mayChange(f.File, f.Password.Or("")) {
			r.Problems = append(r.Problems, gen.InputProblem{File: i, Problem: ProblemPermissions})
			continue
		}
		docs[i] = d
	}
	for _, doc := range documents {
		for _, s := range doc {
			if s.Blank != nil || docs[s.File] == nil {
				continue
			}
			if _, ok := pageList(s.Pages, docs[s.File].Pages); !ok {
				r.Problems = append(r.Problems, gen.InputProblem{File: s.File, Problem: ProblemPageRange})
			}
		}
	}
	if len(r.Problems) > 0 {
		return gen.PagesResult{Problems: r.Problems}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.PagesResult{Problems: []gen.InputProblem{{File: 0, Problem: ProblemMalformed}}}
		}
	}()
	r.Documents = []gen.File{}
	for _, doc := range documents {
		out, p, file := buildDocument(files, docs, doc, l)
		if p != "" {
			return gen.PagesResult{Problems: []gen.InputProblem{{File: file, Problem: p}}}
		}
		r.Documents = append(r.Documents, out)
	}
	return r
}

func buildDocument(files []gen.Input, docs []*Doc, doc []PagesSource, l Limits) ([]byte, gen.FileProblem, int) {
	c := context.Background()
	var dest *model.Context
	for _, s := range doc {
		var src *Doc
		var nrs []int
		file := s.File
		if s.Blank != nil {
			var p gen.FileProblem
			src, p = Open(blankPDF(s.Blank.Width, s.Blank.Height), "", l)
			if p != "" {
				return nil, p, 0
			}
			nrs = []int{1}
		} else {
			// Each segment starts from the file's bytes again: pdfcpu v0.16.4 AddPages marks the objects it copies
			// in the source context, so a context is extracted from once.
			var p gen.FileProblem
			src, p = Open(files[file].File, files[file].Password.Or(""), l)
			if p != "" {
				return nil, p, file
			}
			nrs, _ = pageList(s.Pages, docs[file].Pages)
		}
		for _, n := range nrs {
			if err := src.adjust(n, s.Rotate, s.Crop); err != nil {
				return nil, ProblemMalformed, file
			}
		}
		extracted, err := pdfcpu.ExtractPages(c, src.Ctx, nrs, false)
		if err != nil {
			return nil, problemOf(err), file
		}
		extracted.Configuration = Config(l, "")
		// pdfcpu v0.16.4 MergeXRefTables needs read contexts on both sides, which ExtractPages does not make
		// (merge.go patchSourceObjectNumbers), so the extracted pages are written and read again.
		seg, p := (&Doc{Ctx: extracted, l: l}).Reopen("")
		if p != "" {
			return nil, p, file
		}
		if dest == nil {
			dest = seg.Ctx
			continue
		}
		if err := pdfcpu.MergeXRefTables(c, "", seg.Ctx, dest, false, false); err != nil {
			return nil, problemOf(err), file
		}
	}
	dest.Configuration = Config(l, "")
	out := &Doc{Ctx: dest, l: l}
	b, p := out.Write()
	return b, p, 0
}

// adjust turns page n clockwise and sets its crop box from a box on the page as displayed (ISO 32000-1 7.7.3.3).
func (d *Doc) adjust(n, rotate int, crop *gen.Box) error {
	if rotate == 0 && crop == nil {
		return nil
	}
	pg, err := d.Page(n, false)
	if err != nil {
		return err
	}
	if crop != nil {
		x0, y0 := pg.FromView(crop.X0, crop.Y0)
		x1, y1 := pg.FromView(crop.X1, crop.Y1)
		r := Rect{max(min(x0, x1), pg.Media.X0), max(min(y0, y1), pg.Media.Y0), min(max(x0, x1), pg.Media.X1), min(max(y0, y1), pg.Media.Y1)}
		if r.W() > 0 && r.H() > 0 {
			pg.Dict["CropBox"] = types.NewNumberArray(r.X0, r.Y0, r.X1, r.Y1)
		}
	}
	if rotate != 0 {
		pg.Dict["Rotate"] = types.Integer((pg.Rotate + rotate) % 360)
	}
	return nil
}
