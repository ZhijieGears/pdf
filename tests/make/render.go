package main

// renderFile (contract/openapi.yaml render) paints a black rectangle 144 by 72 pt at 72, 600 on Letter page 1, and
// one 72 by 144 pt at 100, 100 on A4 page 2 turned 90 degrees.
func renderFile() []byte {
	p := newPDF()
	root, _ := p.doc("", page{content: "0 g 72 600 144 72 re f"}, page{media: "0 0 595 842", extra: "/Rotate 90", content: "0 g 100 100 72 144 re f"})
	return p.bytes("/Root " + ref(root))
}

func renderCases() caseFile {
	f := renderFile()
	// At 72 dpi a point is a pixel: the rectangle shows at x 72 to 216 and, from the top, 792 - 672 = 120 to 192.
	// Page 2 turned 90 degrees clockwise shows 842 by 595 and a point (x, y) of user space at (y, x)
	// (ISO 32000-1 7.7.3.3): the rectangle at x 100 to 244 and y 100 to 172.
	p1 := obj{"page": 1, "width": 612, "height": 792, "ink": []int{72, 120, 216, 192}}
	p2 := obj{"page": 2, "width": 842, "height": 595, "ink": []int{100, 100, 244, 172}}
	enc := rc4Page("u", "o", "", "0 g 72 600 144 72 re f")
	return caseFile{Operation: "render", Cases: []obj{
		{"note": "both pages at 72 dpi", "input": input(f), "params": obj{"dpi": 72}, "pages": []obj{p1, p2}},
		{
			"note": "page 1 at 144 dpi: twice the pixels", "input": input(f), "params": obj{"dpi": 144, "pages": "1"},
			"pages": []obj{{"page": 1, "width": 1224, "height": 1584, "ink": []int{144, 240, 432, 384}}},
		},
		// 11 inches at 150 dpi are 1650 pixels, though 792 times 150/72 in single precision falls just short of it (IEEE 754).
		{
			"note": "page 1 at 150 dpi: 1275 by 1650 pixels", "input": input(f), "params": obj{"dpi": 150, "pages": "1"},
			"pages": []obj{{"page": 1, "width": 1275, "height": 1650, "ink": []int{150, 250, 450, 400}}},
		},
		{"note": "an encrypted file opened with its user password", "input": inputPW(enc, "u"), "params": obj{"dpi": 72}, "pages": []obj{p1}},
		{"note": "an encrypted file and a wrong password", "input": inputPW(enc, "x"), "params": obj{"dpi": 72}, "problems": []string{"password"}},
		// Letter at 2400 dpi is 20400 by 26400 pixels, past the default limit of 100000000 (contract/openapi.yaml).
		{"note": "more pixels than the limit", "input": input(f), "params": obj{"dpi": 2400, "pages": "1"}, "problems": []string{"too_large"}},
		{"note": "not a PDF", "input": input([]byte("x")), "params": obj{"dpi": 72}, "problems": []string{"not_pdf"}},
	}}
}

func compareCases() caseFile {
	a := renderFile()
	p := newPDF()
	root, _ := p.doc("", page{content: "0 g 300 600 144 72 re f"}, page{media: "0 0 595 842", extra: "/Rotate 90", content: "0 g 100 100 72 144 re f"})
	moved := p.bytes("/Root " + ref(root))
	p = newPDF()
	root, _ = p.doc("", page{content: "0 g 72 600 144 72 re f"}, page{media: "0 0 595 842", extra: "/Rotate 90", content: "0 g 100 100 72 144 re f"}, page{content: ""})
	longer := p.bytes("/Root " + ref(root))
	add := func(note string, b []byte, result obj) obj {
		c := obj{"note": note, "request": obj{"a": input(a), "b": input(b), "dpi": 72}}
		for k, v := range result {
			c[k] = v
		}
		return c
	}
	// At 72 dpi a point is a pixel (renderCases): the rectangle at x 72 to 216 moved to 300 to 444, y 120 to 192;
	// 2 * 144 * 72 of the 612 * 792 pixels differ (contract/openapi.yaml).
	return caseFile{Operation: "compareLayout", Cases: []obj{
		add("the same file", a, obj{"pages_a": 2, "pages_b": 2, "pages": []obj{}}),
		add("a rectangle moved on page 1: two regions", moved, obj{"pages_a": 2, "pages_b": 2, "pages": []obj{
			{"page": 1, "changed": 0.042781, "regions": []obj{box(72, 120, 216, 192), box(300, 120, 444, 192)}},
		}}),
		add("a page more in b", longer, obj{"pages_a": 2, "pages_b": 3, "pages": []obj{}}),
		add("b is not a PDF", []byte("x"), obj{"problems": []obj{{"file": 1, "problem": "not_pdf"}}}),
	}}
}
