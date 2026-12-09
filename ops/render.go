package ops

import (
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"image"
	"image/png"
	"math"

	"github.com/ZhijieGears/pdf/gen"
	"github.com/ZhijieGears/pdf/internal/wasmpool"
)

// Renderer renders pages: hayro 0.10.0 built for WebAssembly (the raw file hayro, data/hayro/src/lib.rs) on
// wazero instances.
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

// errRenderPassword is the password not opening the file in hayro; errRenderOpen hayro not reading it (contract/openapi.yaml render).
var (
	errRenderPassword = errors.New("hayro: the password does not open the file")
	errRenderOpen     = errors.New("hayro: cannot read the file")
	errRenderPage     = errors.New("hayro: cannot render the page")
)

// pages renders the pages given (from 1) at scale pixels per point, each as an RGB image (contract/openapi.yaml render).
func (r *Renderer) pages(ctx context.Context, file []byte, password string, pages []int, scale float64) ([]*image.RGBA, error) {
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
		for _, n := range pages {
			res, err := in.Func("render_page").Call(ctx, uint64(uint32(handle)), uint64(n-1), uint64(math.Float32bits(float32(scale)))) //nolint:gosec // the handle as the module gave it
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
	return out, err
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
	}
	rend, err := rr()
	if err != nil {
		return nil, nil, "", err
	}
	imgs, err := rend.pages(ctx, b, password, pages, scale)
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
