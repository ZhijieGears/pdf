package main

// textLayerCases (contract/openapi.yaml addTextLayer): words read from a 1224 by 1584 image of a Letter page (two
// image pixels a point), and from an image of a page turned 90 degrees. The words read back as text.
func textLayerCases() caseFile {
	a, b := sourceA(), sourceB()
	bx := func(x0, y0, x1, y1 float64) obj { return obj{"x0": x0, "y0": y0, "x1": x1, "y1": y1} }
	words := []obj{
		{"text": "Invoice", "box": bx(144, 200, 300, 230)},
		{"text": "2024-001", "box": bx(320, 200, 480, 230)},
		{"text": "合计", "box": bx(144, 300, 204, 330)},
		{"text": "¥1,280.00", "box": bx(224, 300, 400, 330)},
	}
	withLayer := func(file []byte, pages ...obj) obj {
		in := input(file)
		in["pages"] = pages
		return in
	}
	return caseFile{Operation: "addTextLayer", Cases: []obj{
		// The page's own text comes first; the layer's words follow, a line per row of boxes (contract/openapi.yaml).
		{
			"note": "words of two lines, Latin and Chinese, on page 2", "input": withLayer(a, obj{"page": 2, "width": 1224, "height": 1584, "words": words}),
			"file": described(shown(612, 792, 0, "Page A1"), shown(612, 792, 0, "Page A2\nInvoice 2024-001\n合计 ¥1,280.00"), shown(612, 792, 0, "Page A3")),
		},
		{
			"note": "words on a page turned 90 degrees, from an image as the page is displayed", "input": withLayer(b, obj{"page": 1, "width": 842, "height": 595, "words": words[:2]}),
			"file": described(shown(842, 595, 90, "Page B1\nInvoice 2024-001")),
		},
		{"note": "a page past the end", "input": withLayer(a, obj{"page": 4, "width": 10, "height": 10, "words": words[:1]}), "problems": []string{"page_range"}},
	}}
}
