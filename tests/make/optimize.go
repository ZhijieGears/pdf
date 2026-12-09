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

// linearizeSource has four pages that inherit their MediaBox and Resources from the page tree: a font used by
// pages 1 and 3, a font used by pages 2, 3 and 4, an image used by page 2 only, and an outline whose item goes to
// page 3, and an information dictionary (ISO 32000-1 annex F: objects of the first page, of one other page, shared
// by other pages, and of the document).
func linearizeSource() []byte {
	p := newPDF()
	root := p.reserve()
	tree := p.reserve()
	pages := []int{p.reserve(), p.reserve(), p.reserve(), p.reserve()}
	fa := p.add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
	fb := p.add("<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >>")
	im := p.stream("/Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceGray /BitsPerComponent 8", []byte{0, 255, 255, 0})
	contents := []string{
		"BT /FA 12 Tf 72 750 Td (One) Tj ET",
		"BT /FB 12 Tf 72 750 Td (Two) Tj ET q 100 0 0 100 72 500 cm /Im Do Q",
		"BT /FA 12 Tf 72 750 Td (Three) Tj /FB 12 Tf 0 -20 Td (Three b) Tj ET",
		"BT /FB 12 Tf 72 750 Td (Four) Tj ET",
	}
	for i, pg := range pages {
		c := p.stream("", []byte(contents[i]))
		p.set(pg, fmt.Sprintf("<< /Type /Page /Parent %s /Contents %s >>", ref(tree), ref(c)))
	}
	kids := ""
	for _, pg := range pages {
		kids += ref(pg) + " "
	}
	p.set(tree, fmt.Sprintf("<< /Type /Pages /Kids [%s] /Count 4 /MediaBox [0 0 612 792] /Resources << /Font << /FA %s /FB %s >> /XObject << /Im %s >> >> >>",
		kids, ref(fa), ref(fb), ref(im)))
	outlines := p.reserve()
	item := p.add(fmt.Sprintf("<< /Title (Third) /Parent %s /Dest [%s /Fit] >>", ref(outlines), ref(pages[2])))
	p.set(outlines, fmt.Sprintf("<< /Type /Outlines /First %s /Last %s /Count 1 >>", ref(item), ref(item)))
	p.set(root, fmt.Sprintf("<< /Type /Catalog /Pages %s /Outlines %s >>", ref(tree), ref(outlines)))
	info := p.add("<< /Title (Four pages) >>")
	return p.bytes(fmt.Sprintf("/Root %s /Info %s", ref(root), ref(info)))
}

// noResources has two pages that draw a rectangle and have no Resources, their own or inherited, which ISO 32000-1
// table 30 requires of a page.
func noResources() []byte {
	p := newPDF()
	root := p.reserve()
	tree := p.reserve()
	a, b := p.reserve(), p.reserve()
	for _, pg := range []int{a, b} {
		c := p.stream("", []byte("0 0 1 rg 72 72 100 100 re f"))
		p.set(pg, fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [0 0 612 792] /Contents %s >>", ref(tree), ref(c)))
	}
	p.set(tree, fmt.Sprintf("<< /Type /Pages /Kids [%s %s] /Count 2 >>", ref(a), ref(b)))
	p.set(root, fmt.Sprintf("<< /Type /Catalog /Pages %s >>", ref(tree)))
	return p.bytes("/Root " + ref(root))
}

func optimizeCases() caseFile {
	src := optimizeSource()
	lin := linearizeSource()
	// The images keep their place (the unit square through cm, y as displayed 792 - y); only the JPEG, at 288 dpi,
	// is above 150 dpi. The size written is the implementation's own (echo) (contract/openapi.yaml).
	file := described(withImages(shown(612, 792, 0, "Photo"), box(72, 142, 172, 192), box(72, 292, 372, 392)), shown(612, 792, 0, "Text"))
	return caseFile{Operation: "optimize", Echo: []string{"bytes_after"}, Cases: []obj{
		{
			"note": "a JPEG at 288 dpi downsampled to 150, a gray image at 72 dpi kept, duplicate fonts merged", "input": input(src),
			"bytes_before": len(src), "downsampled": 1, "linearized": false, "file": file,
		},
		{"note": "no downsampling", "input": input(src), "params": obj{"max_dpi": 0}, "bytes_before": len(src), "downsampled": 0, "linearized": false, "file": file},
		{
			"note": "linearized: pages with inherited attributes, first-page, private and shared objects, an outline", "input": input(lin),
			"params": obj{"linearize": true}, "bytes_before": len(lin), "downsampled": 0, "linearized": true,
			"file": obj{
				"pages": []obj{
					shown(612, 792, 0, "One"), withImages(shown(612, 792, 0, "Two"), box(72, 192, 172, 292)), shown(612, 792, 0, "Three\nThree b"),
					shown(612, 792, 0, "Four"),
				},
				"bookmarks": []obj{{"title": "Third", "page": 3}},
				"metadata":  obj{"title": "Four pages", "xmp": false},
			},
		},
		// Each page gets the Resources it lacks, empty (qpdf --check, tests/sources/qpdf-linearization.json).
		{
			"note": "linearized: pages without resources get empty ones", "input": input(noResources()), "params": obj{"linearize": true},
			"bytes_before": len(noResources()), "downsampled": 0, "linearized": true,
			"file": obj{"pages": []obj{shown(612, 792, 0, ""), shown(612, 792, 0, "")}},
		},
		// An encrypted file keeps its encryption and is not linearized (contract/openapi.yaml optimize).
		{
			"note": "an encrypted file is not linearized", "input": inputPW(rc4File("", "o"), "o"), "params": obj{"linearize": true},
			"bytes_before": len(rc4File("", "o")), "downsampled": 0, "linearized": false,
			"file": obj{
				"pages": []obj{shown(612, 792, 0, "")}, "metadata": obj{"title": "Secret", "xmp": false},
				"encryption": obj{"method": "rc4", "key_bits": 128, "user_password": false, "permissions": permissions(true, false, false, false, true, true, false, false)},
			},
		},
		{"note": "not a PDF", "input": input([]byte("x")), "problems": []string{"not_pdf"}},
	}}
}
