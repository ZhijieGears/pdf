package main

import (
	"bytes"
	"compress/zlib"
	"fmt"
	"image"
	"image/color"
	"image/jpeg"
)

// tinyJPEG is a 4 x 2 baseline JPEG written by Go's image/jpeg (Go 1.27), the same bytes every run.
func tinyJPEG() []byte {
	img := image.NewRGBA(image.Rect(0, 0, 4, 2))
	for x := range 4 {
		for y := range 2 {
			img.Set(x, y, color.RGBA{uint8(60 * x), uint8(100 * y), 200, 255})
		}
	}
	var b bytes.Buffer
	if err := jpeg.Encode(&b, img, &jpeg.Options{Quality: 90}); err != nil {
		panic(err)
	}
	return b.Bytes()
}

func flate(b []byte) []byte {
	var out bytes.Buffer
	w := zlib.NewWriter(&out)
	_, _ = w.Write(b)
	_ = w.Close()
	return out.Bytes()
}

func imagesCases() caseFile {
	jpg := tinyJPEG()
	p := newPDF()
	im := p.stream("/Type /XObject /Subtype /Image /Width 4 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode", jpg)
	gray := p.stream("/Type /XObject /Subtype /Image /Width 3 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode", flate([]byte{0, 128, 255}))
	form := p.stream(fmt.Sprintf("/Type /XObject /Subtype /Form /BBox [0 0 1 1] /Matrix [10 0 0 10 0 0] /Resources << /XObject << /Inner %s >> >>", ref(im)), []byte("/Inner Do"))
	root, _ := p.doc("", page{
		res:     fmt.Sprintf("/XObject << /Im1 %s /G %s /F1 %s >>", ref(im), ref(gray), ref(form)),
		content: "q 200 0 0 100 50 600 cm /Im1 Do Q q 30 0 0 10 300 300 cm /G Do Q q 1 0 0 1 400 100 cm /F1 Do Q",
	})
	file := p.bytes("/Root " + ref(root))
	// Boxes: the unit square through cm (ISO 32000-1 8.3.4), y from the top of the 792 pt page; the form's
	// Matrix scales by 10 after the cm that moves it to 400, 100.
	jpegAt := func(name string, b obj, content bool) obj {
		o := obj{"page": 1, "name": name, "object": im, "width": 4, "height": 2, "bits": 8, "color_space": "DeviceRGB", "format": "jpeg", "box": b}
		if content {
			o["content"] = b64(jpg)
		}
		return o
	}
	grayAt := obj{"page": 1, "name": "G", "object": gray, "width": 3, "height": 1, "bits": 8, "color_space": "DeviceGray", "format": "png", "box": box(300, 482, 330, 492)}
	cases := []obj{
		{
			"note": "a JPEG as stored, painted on the page", "input": input(file), "params": obj{"pages": "1"},
			"images": []obj{jpegAt("Im1", box(50, 92, 250, 192), true), withContent(grayAt), jpegAt("Inner", box(400, 682, 410, 692), true)},
		},
		{
			"note": "where and what without content", "input": input(file), "params": obj{"content": false},
			"images": []obj{jpegAt("Im1", box(50, 92, 250, 192), false), grayAt, jpegAt("Inner", box(400, 682, 410, 692), false)},
		},
		{"note": "not a PDF", "input": input([]byte("GIF89a")), "params": obj{"content": false}, "problems": []string{"not_pdf"}},
		{
			"note": "a file that forbids extraction (ISO 32000-1 table 22, bit 5), opened with the user password", "params": obj{"content": false},
			"input": inputPW(rc4Page("u", "o", "", ""), "u"), "problems": []string{"extraction_denied"},
		},
	}
	return caseFile{Operation: "extractImages", Cases: cases}
}

// withContent (https://github.com/ZhijieGears/pdf/blob/main/README.md) is the gray image with its PNG, compared as the decoded pixels 0, 128 and 255 in RGBA because the
// PNG bytes depend on the encoder (gear_test.go pngPixels).
func withContent(o obj) obj {
	c := obj{}
	for k, v := range o {
		c[k] = v
	}
	c["content"] = obj{"png_rgba": []int{0, 0, 0, 255, 128, 128, 128, 255, 255, 255, 255, 255}}
	return c
}
