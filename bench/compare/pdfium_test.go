package compare

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"image"
	"io"
	"maps"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
	"unicode"

	gearkit "github.com/ZhijieGears/gearkit/go"
	"github.com/ZhijieGears/gearkit/go/datapack"
	"github.com/klippa-app/go-pdfium"
	"github.com/klippa-app/go-pdfium/enums"
	"github.com/klippa-app/go-pdfium/requests"
	"github.com/klippa-app/go-pdfium/webassembly"

	"github.com/ZhijieGears/pdf"
	"github.com/ZhijieGears/pdf/internal/casejson"
)

// PDFium (through go-pdfium v1.21.6 in wazero, the PDFium build that module embeds) is the differential reference
// (launchpad docs/platform/gears.md section 2.3): it reads every input of the text cases and every file the
// writing operations produce, and must find the pages, the sizes and the text the cases expect. PDFium's
// text has no lines, words or signals, so the text is compared with white space removed.

func pdfiumInstance(t *testing.T) pdfium.Pdfium {
	t.Helper()
	pool, err := webassembly.Init(webassembly.Config{MinIdle: 1, MaxIdle: 1, MaxTotal: 1})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = pool.Close() })
	inst, err := pool.GetInstance(time.Minute)
	if err != nil {
		t.Fatal(err)
	}
	return inst
}

type pdfiumPage struct {
	width, height float64
	text          string
}

// readWithPdfium gives the pages PDFium (go-pdfium v1.21.6) finds, or ok false when it cannot open the file.
func readWithPdfium(t *testing.T, p pdfium.Pdfium, file []byte, password string) ([]pdfiumPage, bool) {
	t.Helper()
	req := &requests.OpenDocument{File: &file}
	if password != "" {
		req.Password = &password
	}
	doc, err := p.OpenDocument(req)
	if err != nil {
		return nil, false
	}
	defer func() { _, _ = p.FPDF_CloseDocument(&requests.FPDF_CloseDocument{Document: doc.Document}) }()
	count, err := p.FPDF_GetPageCount(&requests.FPDF_GetPageCount{Document: doc.Document})
	if err != nil {
		return nil, false
	}
	var out []pdfiumPage
	for i := range count.PageCount {
		page := requests.Page{ByIndex: &requests.PageByIndex{Document: doc.Document, Index: i}}
		size, err := p.GetPageSize(&requests.GetPageSize{Page: page})
		if err != nil {
			return nil, false
		}
		text, err := p.GetPageText(&requests.GetPageText{Page: page})
		if err != nil {
			return nil, false
		}
		out = append(out, pdfiumPage{size.Width, size.Height, text.Text})
	}
	return out, true
}

func squeeze(s string) string {
	return strings.Map(func(r rune) rune {
		if unicode.IsSpace(r) || r == 0xFFFE || r == 0xFFFD || r == 0 {
			return -1
		}
		return r
	}, s)
}

func caseFile(t *testing.T, op string) []map[string]any {
	t.Helper()
	b, err := os.ReadFile(filepath.Join(root, "tests", "cases", op+".json"))
	if err != nil {
		t.Fatal(err)
	}
	var f struct{ Cases []map[string]any }
	if err := casejson.Decode(b, &f); err != nil {
		t.Fatal(err)
	}
	return f.Cases
}

func fileOf(t *testing.T, in any) ([]byte, string) {
	t.Helper()
	m, _ := in.(map[string]any)
	s, _ := m["file"].(string)
	b, err := base64.StdEncoding.DecodeString(s)
	if err != nil {
		t.Fatal(err)
	}
	pw, _ := m["password"].(string)
	return b, pw
}

var pdfiumDiffers = map[string]string{
	// Seen with go-pdfium v1.21.6: where nothing maps a glyph to Unicode PDFium guesses a character (the codes
	// 01 and 02 themselves for the two CIDs; the base encoding's C for the glyph name g123), where the contract gives U+FFFD and counts the
	// glyph unmapped.
	"CID font with Identity-H, no ToUnicode and an ordering no collection maps: garbled": "PDFium guesses unmapped glyphs",
	"Differences: AGL name, uniXXXX, unknown name; on a page rotated 90 degrees":         "PDFium guesses unmapped glyphs",
}

func TestPdfiumReadsTheTextCases(t *testing.T) {
	p := pdfiumInstance(t)
	compared := 0
	for _, c := range caseFile(t, "extractText") {
		note, _ := c["note"].(string)
		if _, problem := c["problems"]; problem || pdfiumDiffers[note] != "" {
			continue
		}
		file, pw := fileOf(t, c["input"])
		pages, ok := readWithPdfium(t, p, file, pw)
		if !ok {
			t.Errorf("%s: PDFium cannot open it", note)
			continue
		}
		tp, _ := c["pages"].([]any)
		for _, pg := range tp {
			pm, _ := pg.(map[string]any)
			n, _ := number(pm["page"])
			lines, _ := pm["lines"].([]any)
			var text strings.Builder
			for _, l := range lines {
				lm, _ := l.(map[string]any)
				s, _ := lm["text"].(string)
				text.WriteString(s)
			}
			if got := squeeze(pages[int(n)-1].text); got != squeeze(text.String()) {
				t.Errorf("%s page %.0f: PDFium reads %q, the case expects %q", note, n, got, squeeze(text.String()))
			}
		}
		compared++
	}
	t.Logf("PDFium agrees on %d text cases", compared)
}

// TestPdfiumReadsWhatTheGearWrites (launchpad docs/platform/gears.md section 2.4) runs the writing operations' cases on the Gear and opens every file it writes
// with PDFium: the page count, each page's size as displayed and its text must be what the case describes.
func TestPdfiumReadsWhatTheGearWrites(t *testing.T) {
	p := pdfiumInstance(t)
	dir := t.TempDir()
	if err := datapack.Install(dir, pdf.Manifest); err != nil {
		t.Fatal(err)
	}
	h, err := pdf.Open(dir, gearkit.Config{})
	if err != nil {
		t.Fatal(err)
	}
	s := httptest.NewServer(h)
	defer s.Close()
	paths := map[string]string{"editPages": "/pages", "encrypt": "/encrypt", "decrypt": "/decrypt", "stamp": "/stamp", "sanitize": "/sanitize", "removeHidden": "/remove-hidden", "annotate": "/annotate", "fillForm": "/form/fill", "addFields": "/form/fields", "addTextLayer": "/text-layer", "repair": "/repair", "optimize": "/optimize", "convertPdfA": "/pdfa/convert", "largePrint": "/large-print"}
	checked := 0
	for op, path := range paths {
		for _, c := range caseFile(t, op) {
			note, _ := c["note"].(string)
			req, ok := c["request"].(map[string]any)
			if !ok {
				req = map[string]any{}
				if params, ok := c["params"].(map[string]any); ok {
					maps.Copy(req, params)
				}
				req["files"] = []any{c["input"]}
			}
			body, _ := json.Marshal(req)
			resp, err := http.Post(s.URL+path, "application/json", bytes.NewReader(body))
			if err != nil {
				t.Fatal(err)
			}
			out, _ := io.ReadAll(resp.Body)
			_ = resp.Body.Close()
			if resp.StatusCode != http.StatusOK {
				t.Errorf("%s %s: status %d %s", op, note, resp.StatusCode, out)
				continue
			}
			var got map[string]any
			if err := casejson.Decode(out, &got); err != nil {
				t.Fatalf("%s %s: %v", op, note, err)
			}
			if res, ok := got["results"].([]any); ok {
				got, _ = res[0].(map[string]any)
			}
			var files []any
			var wants []any
			if f, ok := got["file"]; ok {
				files, wants = []any{f}, []any{c["file"]}
			} else if d, ok := got["documents"].([]any); ok {
				files = d
				wants, _ = c["documents"].([]any)
			}
			pw, _ := req["owner_password"].(string)
			for i, f := range files {
				b, _ := base64.StdEncoding.DecodeString(f.(string)) //nolint:forcetypeassert // files in a result are base64 strings (contract/openapi.yaml File)
				pages, ok := readWithPdfium(t, p, b, pw)
				if !ok {
					t.Errorf("%s %s: PDFium cannot open file %d", op, note, i)
					continue
				}
				want, _ := wants[i].(map[string]any)
				wp, _ := want["pages"].([]any)
				if len(pages) != len(wp) {
					t.Errorf("%s %s: PDFium finds %d pages, the case %d", op, note, len(pages), len(wp))
					continue
				}
				for k, pg := range wp {
					pm, _ := pg.(map[string]any)
					w, _ := number(pm["width"])
					hgt, _ := number(pm["height"])
					text, _ := pm["text"].(string)
					if abs(pages[k].width-w) > 0.01 || abs(pages[k].height-hgt) > 0.01 || squeeze(pages[k].text) != squeeze(text) {
						t.Errorf("%s %s page %d: PDFium %.2f x %.2f %q, the case %.2f x %.2f %q", op, note, k+1, pages[k].width, pages[k].height, squeeze(pages[k].text), w, hgt, squeeze(text))
					}
				}
				checked++
			}
		}
	}
	t.Logf("PDFium agrees on %d written files", checked)
}

func abs(f float64) float64 {
	if f < 0 {
		return -f
	}
	return f
}

// TestPdfiumReadsTheStructureCases (launchpad docs/platform/gears.md section 2.4) compares the page count and the displayed page sizes of the readStructure
// cases with PDFium's.
func TestPdfiumReadsTheStructureCases(t *testing.T) {
	p := pdfiumInstance(t)
	compared := 0
	for _, c := range caseFile(t, "readStructure") {
		note, _ := c["note"].(string)
		if _, problem := c["problems"]; problem {
			continue
		}
		file, pw := fileOf(t, c["input"])
		pages, ok := readWithPdfium(t, p, file, pw)
		want, _ := c["pages"].([]any)
		if !ok || len(pages) != len(want) {
			t.Errorf("%s: PDFium finds %d pages (opened %t), the case %d", note, len(pages), ok, len(want))
			continue
		}
		for i, pg := range want {
			pm, _ := pg.(map[string]any)
			w, _ := number(pm["width"])
			h, _ := number(pm["height"])
			if abs(pages[i].width-w) > 0.01 || abs(pages[i].height-h) > 0.01 {
				t.Errorf("%s page %d: PDFium %.2f x %.2f, the case %.2f x %.2f", note, i+1, pages[i].width, pages[i].height, w, h)
			}
		}
		compared++
	}
	t.Logf("PDFium agrees on %d structure cases", compared)
}

// TestPdfiumFindsTheImages (go-pdfium v1.21.6 FPDFPageObj_GetBounds) compares the boxes of the images painted directly on the page (PDFium lists images
// inside form XObjects under the form object, so those are left out) with the extractImages cases.
func TestPdfiumFindsTheImages(t *testing.T) {
	p := pdfiumInstance(t)
	for _, c := range caseFile(t, "extractImages") {
		note, _ := c["note"].(string)
		if _, problem := c["problems"]; problem {
			continue
		}
		file, _ := fileOf(t, c["input"])
		doc, err := p.OpenDocument(&requests.OpenDocument{File: &file})
		if err != nil {
			t.Fatalf("%s: %v", note, err)
		}
		page := requests.Page{ByIndex: &requests.PageByIndex{Document: doc.Document, Index: 0}}
		size, err := p.GetPageSize(&requests.GetPageSize{Page: page})
		if err != nil {
			t.Fatal(err)
		}
		count, err := p.FPDFPage_CountObjects(&requests.FPDFPage_CountObjects{Page: page})
		if err != nil {
			t.Fatal(err)
		}
		var got []string
		for i := range count.Count {
			o, err := p.FPDFPage_GetObject(&requests.FPDFPage_GetObject{Page: page, Index: i})
			if err != nil {
				t.Fatal(err)
			}
			typ, err := p.FPDFPageObj_GetType(&requests.FPDFPageObj_GetType{PageObject: o.PageObject})
			if err != nil || typ.Type != enums.FPDF_PAGEOBJ_IMAGE {
				continue
			}
			b, err := p.FPDFPageObj_GetBounds(&requests.FPDFPageObj_GetBounds{PageObject: o.PageObject})
			if err != nil {
				t.Fatal(err)
			}
			got = append(got, fmt.Sprintf("%.1f %.1f %.1f %.1f", b.Left, size.Height-float64(b.Top), b.Right, size.Height-float64(b.Bottom)))
		}
		var want []string
		ims, _ := c["images"].([]any)
		for _, im := range ims {
			m, _ := im.(map[string]any)
			if m["name"] == "Inner" {
				continue
			}
			bx, _ := m["box"].(map[string]any)
			f := func(k string) float64 { v, _ := number(bx[k]); return v }
			want = append(want, fmt.Sprintf("%.1f %.1f %.1f %.1f", f("x0"), f("y0"), f("x1"), f("y1")))
		}
		if strings.Join(got, "; ") != strings.Join(want, "; ") {
			t.Errorf("%s: PDFium finds images at %v, the case %v", note, got, want)
		}
		_, _ = p.FPDF_CloseDocument(&requests.FPDF_CloseDocument{Document: doc.Document})
	}
}

func number(v any) (float64, error) {
	n, ok := v.(json.Number)
	if !ok {
		return 0, fmt.Errorf("not a number: %v", v)
	}
	return n.Float64()
}

// TestPdfiumRecoversTheDamagedFiles (launchpad docs/platform/gears.md section 2.4): PDFium's own recovery reads each
// damaged input of the repair cases to the text the case expects of the repaired file.
// pdfiumCannotRecover are the damaged inputs PDFium (go-pdfium v1.21.6) does not open: without any trailer it
// finds no catalog, where repair takes the object typed Catalog (contract/openapi.yaml repair).
var pdfiumCannotRecover = map[string]bool{
	"no cross-reference table, trailer or %%EOF": true,
	"a file cut inside its content stream":       true,
}

func TestPdfiumRecoversTheDamagedFiles(t *testing.T) {
	p := pdfiumInstance(t)
	compared := 0
	for _, c := range caseFile(t, "repair") {
		note, _ := c["note"].(string)
		f, ok := c["file"].(map[string]any)
		if !ok || pdfiumCannotRecover[note] {
			continue
		}
		file, pw := fileOf(t, c["input"])
		pages, ok := readWithPdfium(t, p, file, pw)
		if !ok {
			t.Errorf("%s: PDFium cannot open it", note)
			continue
		}
		want, _ := f["pages"].([]any)
		for i, w := range want {
			wm, _ := w.(map[string]any)
			text, _ := wm["text"].(string)
			if i >= len(pages) || squeeze(pages[i].text) != squeeze(text) {
				t.Errorf("%s page %d: PDFium reads %v, the case expects %q", note, i+1, pages, text)
			}
		}
		compared++
	}
	t.Logf("PDFium agrees on %d damaged files", compared)
}

// TestPdfiumRendersTheRenderCases (launchpad docs/platform/gears.md section 2.4): PDFium renders each page of the
// render cases, at the case's size in pixels, with the ink box the case expects (white pixels for transparent ones;
// the ink box as gear_test.go inkBox computes it). The size itself is the contract's floor(points × dpi / 72):
// go-pdfium v1.21.6's RenderPageInDPI rounds 792 points at 150 dpi up to 1651 pixels, a float error the
// contract's formula does not make.
func TestPdfiumRendersTheRenderCases(t *testing.T) {
	p := pdfiumInstance(t)
	compared := 0
	for _, c := range caseFile(t, "render") {
		note, _ := c["note"].(string)
		want, ok := c["pages"].([]any)
		if !ok {
			continue
		}
		file, pw := fileOf(t, c["input"])
		req := &requests.OpenDocument{File: &file}
		if pw != "" {
			req.Password = &pw
		}
		doc, err := p.OpenDocument(req)
		if err != nil {
			t.Errorf("%s: PDFium cannot open it", note)
			continue
		}
		for _, w := range want {
			wm, _ := w.(map[string]any)
			n, _ := number(wm["page"])
			pw, _ := number(wm["width"])
			ph, _ := number(wm["height"])
			r, err := p.RenderPageInPixels(&requests.RenderPageInPixels{Width: int(pw), Height: int(ph), Page: requests.Page{ByIndex: &requests.PageByIndex{Document: doc.Document, Index: int(n) - 1}}})
			if err != nil {
				t.Errorf("%s page %.0f: %v", note, n, err)
				continue
			}
			img, _ := r.Result.RenderedImage.(*image.RGBA)
			b := img.Bounds()
			x0, y0, x1, y1 := b.Max.X, b.Max.Y, b.Min.X, b.Min.Y
			for y := b.Min.Y; y < b.Max.Y; y++ {
				for x := b.Min.X; x < b.Max.X; x++ {
					px := img.RGBAAt(x, y)
					a := int(px.A)
					// PDFium leaves the page transparent; on white, a pixel is c + (255 - a) (contract/openapi.yaml).
					if (int(px.R)+int(px.G)+int(px.B)+3*(255-a))/3 < 128 {
						x0, y0, x1, y1 = min(x0, x), min(y0, y), max(x1, x+1), max(y1, y+1)
					}
				}
			}
			got := fmt.Sprintf("%dx%d %v", b.Dx(), b.Dy(), []int{x0, y0, x1, y1})
			wantS := fmt.Sprintf("%vx%v %v", wm["width"], wm["height"], wm["ink"])
			if got != wantS {
				t.Errorf("%s page %.0f: PDFium renders %s, the case expects %s", note, n, got, wantS)
			}
			r.Cleanup()
		}
		_, _ = p.FPDF_CloseDocument(&requests.FPDF_CloseDocument{Document: doc.Document})
		compared++
	}
	t.Logf("PDFium agrees on %d render cases", compared)
}
