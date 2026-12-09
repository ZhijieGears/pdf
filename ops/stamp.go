package ops

import (
	"bytes"
	"context"
	"fmt"
	"image"
	"image/draw"
	_ "image/jpeg" // stamp and seal images may be JPEG (contract/openapi.yaml stamp)
	"image/png"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/api"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/model"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// StampSpec is one stamp of the request (contract/openapi.yaml Stamp).
type StampSpec struct {
	Text     string
	Font     string
	Size     float64
	Color    string
	Image    []byte
	Width    float64
	Pages    string
	Position string
	X, Y     float64
	Rotate   float64
	Opacity  float64
	Behind   bool
}

// SealSpec is the seal of the request (contract/openapi.yaml Seal).
type SealSpec struct {
	Image []byte
	Width float64
	Pages string
	Left  bool
	Top   *float64
}

// WinAnsi says whether every character of s is in WinAnsiEncoding (ISO 32000-1 annex D), the encoding pdfcpu
// v0.16.4 writes the standard 14 fonts with; a line break separates lines.
func WinAnsi(s string) bool {
	for _, r := range s {
		if r == '\n' {
			continue
		}
		found := false
		for _, w := range winAnsiEncoding[32:] {
			if w == r {
				found = true
				break
			}
		}
		if !found {
			return false
		}
	}
	return true
}

// description is pdfcpu v0.16.4's watermark description (pdfcpu/stamp.go parameters): absolute scale, the
// offset with y upwards.
func (s StampSpec) description(scale float64) string {
	parts := []string{
		"position:" + s.Position,
		fmt.Sprintf("offset:%s %s", num(s.X), num(-s.Y)),
		"rotation:" + num(s.Rotate),
		"opacity:" + num(s.Opacity),
		"scalefactor:" + num(scale) + " abs",
	}
	if s.Text != "" {
		parts = append(parts, "fontname:"+s.Font, "points:"+num(s.Size), "fillcolor:"+s.Color, "aligntext:center")
	}
	return strings.Join(parts, ", ")
}

// Stamp is stamp (contract/openapi.yaml).
func Stamp(b []byte, password string, l Limits, stamps []StampSpec, seal *SealSpec) (r gen.FileResult) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}
	}
	if !d.mayChange(b, password) {
		return gen.FileResult{Problems: []gen.FileProblem{ProblemPermissions}}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	c := context.Background()
	m := map[int][]*model.Watermark{}
	for _, s := range stamps {
		var wm *model.Watermark
		var err error
		if s.Text != "" {
			text := strings.NewReplacer("{page}", "%p", "{pages}", "%P").Replace(s.Text)
			wm, err = api.TextWatermark(c, text, s.description(1), !s.Behind, false, types.POINTS, d.Ctx.Configuration)
		} else {
			cfg, _, cerr := image.DecodeConfig(bytes.NewReader(s.Image))
			if cerr != nil || cfg.Width == 0 {
				return gen.FileResult{Problems: []gen.FileProblem{ProblemImage}}
			}
			scale := 1.0
			if s.Width > 0 {
				scale = s.Width / float64(cfg.Width)
			}
			wm, err = api.ImageWatermarkForReader(c, bytes.NewReader(s.Image), s.description(scale), !s.Behind, false, types.POINTS)
		}
		if err != nil {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemImage}}
		}
		for n := range SelectPages(s.Pages, d.Pages) {
			m[n] = append(m[n], wm)
		}
	}
	if seal != nil {
		pages, ok := pageList(seal.Pages, d.Pages)
		if !ok || len(pages) < 2 {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemPageRange}}
		}
		strips, err := sealStrips(seal.Image, len(pages))
		if err != nil {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemImage}}
		}
		stripW := seal.Width / float64(len(pages))
		for i, n := range pages {
			pg, err := d.Page(n, false)
			if err != nil {
				return gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}
			}
			bounds := strips[i].Bounds()
			scale := stripW / float64(bounds.Dx())
			s := StampSpec{Position: "r", Opacity: 1}
			if seal.Left {
				s.Position = "l"
			}
			if seal.Top != nil {
				_, h := pg.Size()
				sealH := float64(bounds.Dy()) * scale
				s.Y = *seal.Top + sealH/2 - h/2
			}
			var png bytes.Buffer
			if err := encodePNG(&png, strips[i]); err != nil {
				return gen.FileResult{Problems: []gen.FileProblem{ProblemImage}}
			}
			wm, err := api.ImageWatermarkForReader(c, &png, s.description(scale), true, false, types.POINTS)
			if err != nil {
				return gen.FileResult{Problems: []gen.FileProblem{ProblemImage}}
			}
			m[n] = append(m[n], wm)
		}
	}
	if err := pdfcpu.AddWatermarksSliceMap(c, d.Ctx, m); err != nil {
		return gen.FileResult{Problems: []gen.FileProblem{problemOf(err)}}
	}
	out, p := d.Write()
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}
	}
	return gen.FileResult{File: out}
}

// sealStrips cuts an image into n vertical strips of equal width, the last taking the remainder (contract/openapi.yaml stamp).
func sealStrips(b []byte, n int) ([]image.Image, error) {
	img, _, err := image.Decode(bytes.NewReader(b))
	if err != nil {
		return nil, err
	}
	bounds := img.Bounds()
	if bounds.Dx() < n {
		return nil, fmt.Errorf("seal: %d pixels wide for %d pages", bounds.Dx(), n)
	}
	w := bounds.Dx() / n
	out := make([]image.Image, n)
	for i := range n {
		x0 := bounds.Min.X + i*w
		x1 := x0 + w
		if i == n-1 {
			x1 = bounds.Max.X
		}
		strip := image.NewNRGBA(image.Rect(0, 0, x1-x0, bounds.Dy()))
		draw.Draw(strip, strip.Bounds(), img, image.Pt(x0, bounds.Min.Y), draw.Src)
		out[i] = strip
	}
	return out, nil
}

func encodePNG(w *bytes.Buffer, img image.Image) error { return png.Encode(w, img) }
