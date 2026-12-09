package main

import "fmt"

// annotatedFile (contract/openapi.yaml readAnnotations) has on its Letter page 1 a text note with its reply and
// pop-up, a highlight, a widget and a link; on page 2, turned 90 degrees, a square; page 3 has none.
func annotatedFile() []byte {
	p := newPDF()
	root := p.reserve()
	tree := p.reserve()
	p1, p2, p3 := p.reserve(), p.reserve(), p.reserve()
	note := p.reserve()
	popup := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Popup /Parent %s /Rect [120 600 300 700] >>", ref(note)))
	p.set(note, fmt.Sprintf("<< /Type /Annot /Subtype /Text /P %s /Rect [100 700 120 720] /Contents (Please check) /T (Ann) /Subj (Note) /M (D:20240131120000+08'00') /C [1 0 0] /NM (n1) /Popup %s >>", ref(p1), ref(popup)))
	reply := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Text /P %s /Rect [100 700 120 720] /Contents (OK) /T (Bob) /IRT %s /State (Accepted) /StateModel (Review) >>", ref(p1), ref(note)))
	high := p.add("<< /Type /Annot /Subtype /Highlight /Rect [72 600 300 620] /QuadPoints [72 620 300 620 72 600 300 600] /C [0 0 1 0] >>")
	widget := p.add("<< /Type /Annot /Subtype /Widget /FT /Tx /T (x) /Rect [300 300 400 320] >>")
	link := p.add("<< /Type /Annot /Subtype /Link /Rect [72 500 172 520] /A << /S /URI /URI (https://example.org/) >> >>")
	square := p.add("<< /Type /Annot /Subtype /Square /Rect [100 100 200 150] /C [0.5] >>")
	c := p.stream("", []byte(""))
	p.set(p1, fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [0 0 612 792] /Contents %s /Annots [%s %s %s %s %s %s] >>", ref(tree), ref(c), ref(note), ref(popup), ref(reply), ref(high), ref(widget), ref(link)))
	p.set(p2, fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [0 0 612 792] /Rotate 90 /Contents %s /Annots [%s] >>", ref(tree), ref(c), ref(square)))
	p.set(p3, fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [0 0 612 792] /Contents %s >>", ref(tree), ref(c)))
	p.set(tree, fmt.Sprintf("<< /Type /Pages /Kids [%s %s %s] /Count 3 >>", ref(p1), ref(p2), ref(p3)))
	p.set(root, fmt.Sprintf("<< /Type /Catalog /Pages %s /AcroForm << /Fields [%s] >> >>", ref(tree), ref(widget)))
	return p.bytes("/Root " + ref(root))
}

func annotsCases() (caseFile, caseFile) {
	file := annotatedFile()
	// Boxes on page 1 (unrotated Letter): y as displayed is 792 - y (contract/openapi.yaml, Coordinates). On page 2,
	// turned 90 degrees clockwise, a point (x, y) of user space shows at (y, x) (ISO 32000-1 7.7.3.3).
	noteA := obj{
		"page": 1, "type": "Text", "box": box(100, 72, 120, 92), "contents": "Please check", "author": "Ann", "subject": "Note",
		"modified": "2024-01-31T12:00:00+08:00", "color": "#FF0000", "name": "n1",
	}
	replyA := obj{"page": 1, "type": "Text", "box": box(100, 72, 120, 92), "contents": "OK", "author": "Bob", "reply_to": 0, "state": "Accepted"}
	// C [0 0 1 0] is CMYK yellow: R = 1 - (c + k), G = 1 - (m + k), B = 1 - (y + k) (contract/openapi.yaml Annotation color).
	highA := obj{"page": 1, "type": "Highlight", "box": box(72, 172, 300, 192), "color": "#FFFF00", "quads": []obj{box(72, 172, 300, 192)}}
	linkA := obj{"page": 1, "type": "Link", "box": box(72, 272, 172, 292), "uri": "https://example.org/"}
	squareA := obj{"page": 2, "type": "Square", "box": box(100, 100, 150, 200), "color": "#808080"}
	read := caseFile{Operation: "readAnnotations", Cases: []obj{
		{
			"note": "notes with a reply and a pop-up, a highlight in CMYK, a link, a widget; a square on a page turned 90 degrees", "input": input(file),
			"annotations": []obj{noteA, replyA, highA, linkA, squareA},
		},
		{"note": "page 2 only", "input": input(file), "params": obj{"pages": "2"}, "annotations": []obj{squareA}},
		{"note": "not a PDF", "input": input([]byte("x")), "problems": []string{"not_pdf"}},
	}}

	a, b := sourceA(), sourceB()
	letterA := func(n int) obj { return shown(612, 792, 0, fmt.Sprintf("Page A%d", n)) }
	withAnnots := func(pages []obj, annots ...obj) obj { return obj{"pages": pages, "annotations": annots} }
	add := []obj{
		{"page": 1, "type": "text", "box": obj{"x0": 50, "y0": 50, "x1": 70, "y1": 70}, "contents": "Check the total", "author": "Ann"},
		{"page": 1, "type": "highlight", "box": obj{"x0": 72, "y0": 80, "x1": 120, "y1": 94}, "quads": []obj{{"x0": 72, "y0": 80, "x1": 120, "y1": 94}, {"x0": 72, "y0": 100, "x1": 100, "y1": 114}}, "color": "#00FF00"},
		{"page": 2, "type": "square", "box": obj{"x0": 300, "y0": 300, "x1": 400, "y1": 350}, "color": "#FF0000"},
		{"page": 2, "type": "free_text", "box": obj{"x0": 300, "y0": 400, "x1": 500, "y1": 450}, "contents": "Approved by the board", "size": 10},
		{"page": 3, "type": "link", "box": obj{"x0": 72, "y0": 72, "x1": 172, "y1": 92}, "target": 1},
	}
	// Added: the text note's colour is the default #FFFF00; the highlight's box is the union of its quads; free text
	// and links carry no colour (contract/openapi.yaml annotate).
	written := withAnnots([]obj{letterA(1), letterA(2), letterA(3)},
		obj{"page": 1, "type": "Text", "box": box(50, 50, 70, 70), "contents": "Check the total", "author": "Ann", "color": "#FFFF00"},
		obj{"page": 1, "type": "Highlight", "box": box(72, 80, 120, 114), "color": "#00FF00", "quads": []obj{box(72, 80, 120, 94), box(72, 100, 100, 114)}},
		obj{"page": 2, "type": "Square", "box": box(300, 300, 400, 350), "color": "#FF0000"},
		obj{"page": 2, "type": "FreeText", "box": box(300, 400, 500, 450), "contents": "Approved by the board"},
	)
	written["links"] = []obj{{"page": 3, "box": box(72, 72, 172, 92), "target": 1}}
	rotated := []obj{{"page": 1, "type": "square", "box": obj{"x0": 100, "y0": 200, "x1": 300, "y1": 260}, "color": "#0000FF"}}
	cjk := []obj{{"page": 1, "type": "free_text", "box": obj{"x0": 72, "y0": 72, "x1": 272, "y1": 122}, "contents": "审核意见：同意", "font": "noto_sans_sc", "size": 12}}
	annotate := caseFile{Operation: "annotate", Cases: []obj{
		{"note": "a note, a highlight over two quads, a square, free text and a link to page 1", "input": input(a), "params": obj{"add": add}, "file": written},
		{
			"note": "a square on a page turned 90 degrees keeps its box as displayed", "input": input(b), "params": obj{"add": rotated},
			"file": withAnnots([]obj{shown(842, 595, 90, "Page B1")}, obj{"page": 1, "type": "Square", "box": box(100, 200, 300, 260), "color": "#0000FF"}),
		},
		{
			"note": "Chinese free text in noto_sans_sc", "input": input(a), "params": obj{"add": cjk},
			"file": withAnnots([]obj{letterA(1), letterA(2), letterA(3)}, obj{"page": 1, "type": "FreeText", "box": box(72, 72, 272, 122), "contents": "审核意见：同意"}),
		},
		// Removing Text takes the note, its reply (IRT) and its pop-up (Parent); the widget stays a field (contract/openapi.yaml).
		{
			"note": "remove the text notes with their replies and pop-ups", "input": input(file), "params": obj{"remove": []string{"Text"}},
			"file": obj{
				"pages":       []obj{shown(612, 792, 0, ""), shown(792, 612, 90, ""), shown(612, 792, 0, "")},
				"annotations": []obj{highA, squareA}, "links": []obj{{"page": 1, "box": box(72, 272, 172, 292), "uri": "https://example.org/"}},
				"fields": []obj{{"name": "x", "type": "text", "page": 1, "box": box(300, 472, 400, 492)}},
			},
		},
		{"note": "a page past the end", "input": input(a), "params": obj{"add": []obj{{"page": 4, "type": "square", "box": obj{"x0": 1, "y0": 1, "x1": 2, "y1": 2}}}}, "problems": []string{"page_range"}},
		// rc4File allows no annotating (ISO 32000-1 table 22, bit 6 clear) and opens without a password.
		{"note": "a file whose permissions forbid annotating, without the owner password", "input": input(rc4File("", "o")), "params": obj{"remove": []string{"Text"}}, "problems": []string{"permissions"}},
	}}
	return read, annotate
}
