package ops

import (
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"image"
	"image/png"
	"math"

	"github.com/ZhijieGears/gearkit/go/wasmpool"

	"github.com/ZhijieGears/pdf/gen"
)

// Renderer renders pages: hayro 0.10.0 built for WebAssembly (the raw file hayro, data/hayro/src/lib.rs) on
// gearkit's WebAssembly pool, which compiles through the process's cache (GEAR_WASM_CACHE) and returns a call's
// context error as soon as the context ends, the call finishing in the background on an instance then dropped.
type Renderer struct {
	pool *wasmpool.Pool
}

// NewRenderer compiles hayro.wasm and runs it on up to instances instances at once (contract/openapi.yaml render).
func NewRenderer(wasm []byte, instances int) (*Renderer, error) {
	p, err := wasmpool.New(wasm, wasmpool.Config{
		Name: "hayro", Alloc: "alloc", Free: "dealloc", FreeSized: true, Instances: instances,
		Exports: []string{"doc_open", "doc_pages", "render_page", "doc_close"},
	})
	if err != nil {
		return nil, err
	}
	return &Renderer{pool: p}, nil
}

func (r *Renderer) Close(ctx context.Context) error { return r.pool.Close(ctx) }

// errRenderPassword is the password not opening the file in hayro; errRenderOpen hayro not reading it (contract/openapi.yaml render).
var (
	errRenderPassword = errors.New("hayro: the password does not open the file")
	errRenderOpen     = errors.New("hayro: cannot read the file")
	errRenderPage     = errors.New("hayro: cannot render the page")
)

// pages renders the pages given (from 1), each at its scale in pixels per point (renderScale), each as an RGB image
// (contract/openapi.yaml render). The images are built inside the call and read only when it succeeded: a call
// whose context ended runs on in the background (wasmpool.Pool.With).
func (r *Renderer) pages(ctx context.Context, file []byte, password string, pages []int, scales []float32) ([]*image.RGBA, error) {
	var out []*image.RGBA
	err := r.pool.With(ctx, func(error) bool { return true }, func(in *wasmpool.Instance) error {
		data, err := in.Put(ctx, file, 0)
		if err != nil {
			return err
		}
		pw, err := in.Put(ctx, []byte(password), 0)
		if err != nil {
			in.Release(ctx, data)
			return err
		}
		res, err := in.Func("doc_open").Call(ctx, uint64(data.P), uint64(len(file)), uint64(pw.P), uint64(len(password)))
		in.Release(ctx, pw)
		if err != nil {
			return err
		}
		handle := int32(res[0]) //nolint:gosec // an isize of wasm32
		switch handle {
		case -1:
			return errRenderPassword
		case 0:
			return errRenderOpen
		}
		defer func() { _, _ = in.Func("doc_close").Call(ctx, uint64(uint32(handle))) }() //nolint:gosec // the handle as the module gave it
		for i, n := range pages {
			res, err := in.Func("render_page").Call(ctx, uint64(uint32(handle)), uint64(n-1), uint64(math.Float32bits(scales[i]))) //nolint:gosec // the handle as the module gave it
			if err != nil {
				return err
			}
			p := uint32(res[0]) //nolint:gosec // a wasm32 pointer
			if p == 0 {
				return errRenderPage
			}
			head, ok := in.Mod.Memory().Read(p, 8)
			if !ok {
				return errRenderPage
			}
			w, h := binary.LittleEndian.Uint32(head), binary.LittleEndian.Uint32(head[4:])
			size := 8 + w*h*3
			px, ok := in.Mod.Memory().Read(p+8, w*h*3)
			if !ok {
				return errRenderPage
			}
			img := image.NewRGBA(image.Rect(0, 0, int(w), int(h)))
			for i, k := 0, 0; i+2 < len(px); i, k = i+3, k+4 {
				img.Pix[k], img.Pix[k+1], img.Pix[k+2], img.Pix[k+3] = px[i], px[i+1], px[i+2], 255
			}
			in.Release(ctx, wasmpool.Buf{P: p, N: size})
			out = append(out, img)
		}
		return nil
	})
	if err != nil {
		return nil, err
	}
	return out, nil
}

// RenderOptions are render's parameters (contract/openapi.yaml RenderRequest).
type RenderOptions struct {
	Pages string
	DPI   float64
}

// renderPages renders the selected pages of a file: their numbers and images, or a problem of the file (contract/openapi.yaml render).
func renderPages(ctx context.Context, b []byte, password string, l Limits, o RenderOptions, rr func() (*Renderer, error)) ([]int, []*image.RGBA, gen.FileProblem, error) {
	d, p := Open(b, password, l)
	if p != "" {
		return nil, nil, p, nil
	}
	sel := SelectPages(o.Pages, d.Pages)
	var pages []int
	var scales []float32
	scale := o.DPI / 72
	for n := 1; n <= d.Pages; n++ {
		if !sel[n] {
			continue
		}
		pg, err := d.Page(n, false)
		if err != nil {
			return nil, nil, ProblemMalformed, nil
		}
		w, h := pg.Size()
		if w*scale*h*scale > float64(l.Pixels) {
			return nil, nil, ProblemTooLarge, nil
		}
		pages = append(pages, n)
		scales = append(scales, renderScale(w, h, scale))
	}
	rend, err := rr()
	if err != nil {
		return nil, nil, "", err
	}
	imgs, err := rend.pages(ctx, b, password, pages, scales)
	switch {
	case errors.Is(err, errRenderPassword):
		return nil, nil, ProblemPassword, nil
	case errors.Is(err, errRenderOpen), errors.Is(err, errRenderPage):
		return nil, nil, ProblemMalformed, nil
	case err != nil:
		return nil, nil, "", err
	}
	return pages, imgs, "", nil
}

// renderScale is the scale hayro 0.10.0 renders a page of w by h points at, for scale pixels per point: hayro
// truncates the page's size times the scale in single precision (hayro src/lib.rs, render), so 792 points at
// 150/72 give 1649.9999 and 1649 pixels; the scale rises by the least steps of a float32 until each side has the
// whole pixels of its exact size (contract/openapi.yaml render: floor of points times dpi/72).
func renderScale(w, h, scale float64) float32 {
	s := float32(scale)
	tw, th := float32(math.Floor(w*scale+1e-6)), float32(math.Floor(h*scale+1e-6))
	for range 64 {
		if float32(w)*s >= tw && float32(h)*s >= th {
			break
		}
		s = math.Nextafter32(s, math.MaxFloat32)
	}
	return s
}

// Render is render (contract/openapi.yaml). The error is that of the renderer's raw file when it is missing.
func Render(ctx context.Context, b []byte, password string, l Limits, o RenderOptions, rr func() (*Renderer, error)) (gen.RenderResult, error) {
	pages, imgs, p, err := renderPages(ctx, b, password, l, o, rr)
	if err != nil {
		return gen.RenderResult{}, err
	}
	if p != "" {
		return gen.RenderResult{Problems: []gen.FileProblem{p}}, nil
	}
	r := gen.RenderResult{Pages: []gen.RenderedPage{}}
	for i, img := range imgs {
		var buf bytes.Buffer
		if err := png.Encode(&buf, img); err != nil {
			return gen.RenderResult{}, err
		}
		r.Pages = append(r.Pages, gen.RenderedPage{Page: pages[i], Width: img.Bounds().Dx(), Height: img.Bounds().Dy(), Image: buf.Bytes()})
	}
	return r, nil
}
