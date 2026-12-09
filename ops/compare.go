package ops

import (
	"context"
	"image"
	"math"
	"sort"

	"github.com/ZhijieGears/pdf/gen"
)

// CompareOptions are compareLayout's parameters (contract/openapi.yaml CompareRequest).
type CompareOptions struct {
	DPI       float64
	Threshold int     // a pixel differs when a channel differs by more than this (0 to 255) (contract/openapi.yaml compareLayout)
	Merge     float64 // differing pixels closer than this, in pt, are one region (contract/openapi.yaml compareLayout)
}

// CompareLayout is compareLayout (contract/openapi.yaml): both files rendered at the same dpi, page against page;
// the pixels that differ grouped into regions, given as boxes on the page as displayed.
func CompareLayout(ctx context.Context, a, b gen.Input, l Limits, o CompareOptions, rr func() (*Renderer, error)) (gen.CompareResult, error) {
	var r gen.CompareResult
	_, ia, pa, err := renderPages(ctx, a.File, a.Password.Or(""), l, RenderOptions{DPI: o.DPI}, rr)
	if err != nil {
		return r, err
	}
	_, ib, pb, err := renderPages(ctx, b.File, b.Password.Or(""), l, RenderOptions{DPI: o.DPI}, rr)
	if err != nil {
		return r, err
	}
	if pa != "" {
		r.Problems = append(r.Problems, gen.InputProblem{File: 0, Problem: pa})
	}
	if pb != "" {
		r.Problems = append(r.Problems, gen.InputProblem{File: 1, Problem: pb})
	}
	if len(r.Problems) > 0 {
		return r, nil
	}
	r.PagesA, r.PagesB = gen.NewOptInt(len(ia)), gen.NewOptInt(len(ib))
	r.Pages = []gen.PageDiff{}
	scale := o.DPI / 72
	for n := 0; n < min(len(ia), len(ib)); n++ {
		pa, pb := ia[n], ib[n]
		d := gen.PageDiff{Page: n + 1, Regions: []gen.Box{}}
		if pa.Bounds() != pb.Bounds() {
			d.SizeChanged = gen.NewOptBool(true)
		}
		w, h := max(pa.Bounds().Dx(), pb.Bounds().Dx()), max(pa.Bounds().Dy(), pb.Bounds().Dy())
		diff := make([]bool, w*h)
		count := 0
		at := func(img *image.RGBA, x, y int) [3]int {
			if x >= img.Bounds().Dx() || y >= img.Bounds().Dy() {
				return [3]int{255, 255, 255}
			}
			i := img.PixOffset(x, y)
			return [3]int{int(img.Pix[i]), int(img.Pix[i+1]), int(img.Pix[i+2])}
		}
		for y := range h {
			for x := range w {
				ca, cb := at(pa, x, y), at(pb, x, y)
				for k := range 3 {
					if abs(ca[k]-cb[k]) > o.Threshold {
						diff[y*w+x] = true
						count++
						break
					}
				}
			}
		}
		d.Changed = math.Round(float64(count)/float64(w*h)*1e6) / 1e6
		for _, rg := range regions(diff, w, h, int(math.Ceil(o.Merge*scale))) {
			d.Regions = append(d.Regions, gen.Box{
				X0: round3(float64(rg.Min.X) / scale), Y0: round3(float64(rg.Min.Y) / scale),
				X1: round3(float64(rg.Max.X) / scale), Y1: round3(float64(rg.Max.Y) / scale),
			})
		}
		if count > 0 || d.SizeChanged.Set {
			r.Pages = append(r.Pages, d)
		}
	}
	return r, nil
}

func abs(v int) int {
	if v < 0 {
		return -v
	}
	return v
}

// regions groups set cells into the bounding boxes of the groups whose members are within gap cells of each other
// (in x and in y), in reading order: top to bottom, then left to right. Boxes that then overlap or come within gap
// are joined too (contract/openapi.yaml compareLayout).
func regions(set []bool, w, h, gap int) []image.Rectangle {
	// Runs of set cells per row, joined across gaps of up to gap cells; then runs of nearby rows into boxes (contract/openapi.yaml compareLayout).
	var boxes []image.Rectangle
	for y := range h {
		x := 0
		for x < w {
			if !set[y*w+x] {
				x++
				continue
			}
			start, end := x, x+1
			for k := x + 1; k < w && k <= end+gap; k++ {
				if set[y*w+k] {
					end = k + 1
				}
			}
			boxes = append(boxes, image.Rect(start, y, end, y+1))
			x = end
		}
	}
	near := func(a, b image.Rectangle) bool {
		return a.Min.X <= b.Max.X+gap && b.Min.X <= a.Max.X+gap && a.Min.Y <= b.Max.Y+gap && b.Min.Y <= a.Max.Y+gap
	}
	for joined := true; joined; {
		joined = false
		var out []image.Rectangle
		for _, b := range boxes {
			merged := false
			for i := range out {
				if near(out[i], b) {
					out[i] = out[i].Union(b)
					merged, joined = true, true
					break
				}
			}
			if !merged {
				out = append(out, b)
			}
		}
		boxes = out
	}
	sort.Slice(boxes, func(i, j int) bool {
		if boxes[i].Min.Y != boxes[j].Min.Y {
			return boxes[i].Min.Y < boxes[j].Min.Y
		}
		return boxes[i].Min.X < boxes[j].Min.X
	})
	return boxes
}
