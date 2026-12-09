package main

import (
	"bytes"
	"fmt"
	"image"
	"image/color"
	"image/jpeg"
)

// optimizeSource has on page 1 a 400 by 200 pixel JPEG placed 100 by 50 pt (288 dpi) and a 300 by 100 pixel gray
// image placed at 300 by 100 pt (72 dpi); pages 1 and 2 each use their own copy of the same Helvetica font
// dictionary (contract/openapi.yaml optimize).
func optimizeSource() []byte {
	img := image.NewRGBA(image.Rect(0, 0, 400, 200))
	for x := range 400 {
		for y := range 200 {
			img.Set(x, y, color.RGBA{uint8(x % 256), uint8(y), 128, 255})
		}
	}
	var jb bytes.Buffer
	if err := jpeg.Encode(&jb, img, &jpeg.Options{Quality: 90}); err != nil {
		panic(err)
	}
	gray := make([]byte, 300*100)
	for i := range gray {
		gray[i] = byte(i % 251)
	}
	p := newPDF()
	im := p.stream("/Type /XObject /Subtype /Image /Width 400 /Height 200 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode", jb.Bytes())
	g := p.stream("/Type /XObject /Subtype /Image /Width 300 /Height 100 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode", flate(gray))
	f1 := p.add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
	f2 := p.add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
	root, _ := p.doc("",
		page{
			res:     fmt.Sprintf("/Font << /F1 %s >> /XObject << /Im %s /G %s >>", ref(f1), ref(im), ref(g)),
			content: "BT /F1 12 Tf 72 750 Td (Photo) Tj ET q 100 0 0 50 72 600 cm /Im Do Q q 300 0 0 100 72 400 cm /G Do Q",
		},
		page{res: fmt.Sprintf("/Font << /F1 %s >>", ref(f2)), content: "BT /F1 12 Tf 72 750 Td (Text) Tj ET"})
	return p.bytes("/Root " + ref(root))
}

func optimizeCases() caseFile {
	src := optimizeSource()
	// The images keep their place (the unit square through cm, y as displayed 792 - y); only the JPEG, at 288 dpi,
	// is above 150 dpi. The size written is the implementation's own (echo) (contract/openapi.yaml).
	file := described(withImages(shown(612, 792, 0, "Photo"), box(72, 142, 172, 192), box(72, 292, 372, 392)), shown(612, 792, 0, "Text"))
	return caseFile{Operation: "optimize", Echo: []string{"bytes_after"}, Cases: []obj{
		{
			"note": "a JPEG at 288 dpi downsampled to 150, a gray image at 72 dpi kept, duplicate fonts merged", "input": input(src),
			"bytes_before": len(src), "downsampled": 1, "file": file,
		},
		{"note": "no downsampling", "input": input(src), "params": obj{"max_dpi": 0}, "bytes_before": len(src), "downsampled": 0, "file": file},
		{"note": "not a PDF", "input": input([]byte("x")), "problems": []string{"not_pdf"}},
	}}
}
