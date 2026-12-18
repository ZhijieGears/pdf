package ops_test

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"math/rand/v2"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/ZhijieGears/gearkit/go/datapack"

	"github.com/ZhijieGears/pdf"
	"github.com/ZhijieGears/pdf/ops"
)

func renderer(t *testing.T) *ops.Renderer {
	t.Helper()
	dir := t.TempDir()
	if err := datapack.Install(dir, pdf.Manifest); err != nil {
		t.Fatal(err)
	}
	wasm, err := os.ReadFile(filepath.Join(dir, "hayro.wasm"))
	if err != nil {
		t.Fatal(err)
	}
	r, err := ops.NewRenderer(wasm, 1)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = r.Close(context.Background()) })
	return r
}

// onePage is a PDF of one page with an uncompressed content stream and a classic cross-reference table (ISO
// 32000-1:2008 7.5).
func onePage(content string) []byte {
	var b bytes.Buffer
	var offsets []int
	obj := func(s string) {
		offsets = append(offsets, b.Len())
		fmt.Fprintf(&b, "%d 0 obj\n%s\nendobj\n", len(offsets), s)
	}
	b.WriteString("%PDF-1.7\n")
	obj("<< /Type /Catalog /Pages 2 0 R >>")
	obj("<< /Type /Pages /Kids [3 0 R] /Count 1 >>")
	obj("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << >> /Contents 4 0 R >>")
	obj(fmt.Sprintf("<< /Length %d >>\nstream\n%s\nendstream", len(content)+1, content))
	xref := b.Len()
	fmt.Fprintf(&b, "xref\n0 %d\n0000000000 65535 f\r\n", len(offsets)+1)
	for _, o := range offsets {
		fmt.Fprintf(&b, "%010d 00000 n\r\n", o)
	}
	fmt.Fprintf(&b, "trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n", len(offsets)+1, xref)
	return b.Bytes()
}

// curves is a page of n translucent filled Bézier shapes across the whole page, which hayro paints at 150 dpi in about
// 0.9 s (development machine, wazero v1.12.0).
func curves(n int) []byte {
	rng := rand.New(rand.NewPCG(1, 2))
	pt := func() string { return fmt.Sprintf("%.1f %.1f", rng.Float64()*612, rng.Float64()*792) }
	var c bytes.Buffer
	for range n {
		fmt.Fprintf(&c, "%.2f %.2f %.2f rg %s m %s %s %s c %s %s %s c f\n",
			rng.Float64(), rng.Float64(), rng.Float64(), pt(), pt(), pt(), pt(), pt(), pt(), pt())
	}
	return onePage(c.String())
}

// TestRenderAnswersAtItsDeadline: a render whose deadline passes returns context.DeadlineExceeded at once, not a
// problem of the file, while hayro finishes in the background on an instance the pool then drops; the next render works
// (gearkit/go v0.9.0 wasmpool.Pool.With).
func TestRenderAnswersAtItsDeadline(t *testing.T) {
	r := renderer(t)
	rr := func() (*ops.Renderer, error) { return r, nil }
	l := ops.DefaultLimits()
	small := onePage("0 g 72 600 144 72 re f")
	render := func(ctx context.Context, file []byte, dpi float64) error {
		res, err := ops.Render(ctx, file, "", l, ops.RenderOptions{DPI: dpi}, rr)
		if err == nil && (len(res.Problems) != 0 || len(res.Pages) != 1) {
			err = fmt.Errorf("problems %v, %d pages", res.Problems, len(res.Pages))
		}
		return err
	}
	if err := render(context.Background(), small, 72); err != nil {
		t.Fatal(err)
	}
	expired, cancel := context.WithDeadline(context.Background(), time.Now().Add(-time.Second))
	defer cancel()
	if err := render(expired, small, 72); !errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("render past the deadline: %v, want context.DeadlineExceeded", err)
	}
	if err := render(context.Background(), small, 72); err != nil {
		t.Fatalf("render after an expired deadline: %v", err)
	}
	long := curves(1000)
	start := time.Now()
	if err := render(context.Background(), long, 150); err != nil {
		t.Fatal(err)
	}
	whole := time.Since(start)
	t.Logf("a whole render of the curves took %v", whole)
	ctx, cancel := context.WithTimeout(context.Background(), whole/20)
	defer cancel()
	start = time.Now()
	if err := render(ctx, long, 150); !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("render of %v under a deadline of %v: %v, want context.DeadlineExceeded", whole, whole/20, err)
	}
	if took := time.Since(start); took > whole/2 {
		t.Errorf("the render answered after %v under a deadline of %v; a whole render takes %v", took, whole/20, whole)
	}
	if err := render(context.Background(), small, 72); err != nil {
		t.Errorf("render after a render past its deadline: %v", err)
	}
}
