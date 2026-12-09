package main

import "fmt"

// sourceA (contract/openapi.yaml editPages) has three Letter pages with the text "Page A1" to "Page A3"; sourceB one A4 page turned 90 degrees
// with "Page B1".
func sourceA() []byte {
	p := newPDF()
	var pages []page
	for i := 1; i <= 3; i++ {
		pages = append(pages, page{res: helvRes, content: fmt.Sprintf("BT /F1 12 Tf 72 700 Td (Page A%d) Tj ET", i)})
	}
	root, _ := p.doc("", pages...)
	return p.bytes("/Root " + ref(root))
}

func sourceB() []byte {
	p := newPDF()
	root, _ := p.doc("", page{media: "0 0 595 842", extra: "/Rotate 90", res: helvRes, content: "BT /F1 12 Tf 72 700 Td (Page B1) Tj ET"})
	return p.bytes("/Root " + ref(root))
}

func shown(w, h float64, rotate int, text string) obj {
	return obj{"width": w, "height": h, "rotate": rotate, "text": text}
}

func described(pages ...obj) obj { return obj{"pages": pages} }

func pagesCases() caseFile {
	a, b := input(sourceA()), input(sourceB())
	letterA := func(n int) obj { return shown(612, 792, 0, fmt.Sprintf("Page A%d", n)) }
	var cases []obj
	add := func(note string, files []obj, docs []any, result obj) {
		c := obj{"note": note, "request": obj{"files": files, "documents": docs}}
		for k, v := range result {
			c[k] = v
		}
		cases = append(cases, c)
	}
	doc := func(sources ...obj) obj { return obj{"pages": sources} }
	add("merge two files", []obj{a, b}, []any{doc(obj{"file": 0}, obj{"file": 1})}, obj{
		"documents": []obj{described(letterA(1), letterA(2), letterA(3), shown(842, 595, 90, "Page B1"))},
	})
	add("split one file into two", []obj{a}, []any{doc(obj{"file": 0, "pages": "1"}), doc(obj{"file": 0, "pages": "2-3"})}, obj{
		"documents": []obj{described(letterA(1)), described(letterA(2), letterA(3))},
	})
	add("reorder, repeat and leave out pages", []obj{a}, []any{doc(obj{"file": 0, "pages": "3,1,1"})}, obj{
		"documents": []obj{described(letterA(3), letterA(1), letterA(1))},
	})
	// The crop box from the displayed box 72, 72 to 300, 400 of an unrotated Letter page is 72 392 300 720 in user
	// space (y = 792 - y); turned 90 degrees (ISO 32000-1 7.7.3.3) it shows 328 wide and 228 high.
	add("rotate and crop a page", []obj{a}, []any{doc(obj{"file": 0, "pages": "2", "rotate": 90, "crop": obj{"x0": 72, "y0": 72, "x1": 300, "y1": 400}})}, obj{
		"documents": []obj{described(shown(328, 228, 90, "Page A2"))},
	})
	add("rotate a page already turned 90 degrees by 270 more", []obj{b}, []any{doc(obj{"file": 0, "rotate": 270})}, obj{
		"documents": []obj{described(shown(595, 842, 0, "Page B1"))},
	})
	add("insert a blank page", []obj{a}, []any{doc(obj{"file": 0, "pages": "1"}, obj{"blank": obj{"width": 200, "height": 100}}, obj{"file": 0, "pages": "2"})}, obj{
		"documents": []obj{described(letterA(1), shown(200, 100, 0, ""), letterA(2))},
	})
	add("a page past the end", []obj{a}, []any{doc(obj{"file": 0, "pages": "2-4"})}, obj{
		"problems": []obj{{"file": 0, "problem": "page_range"}},
	})
	add("a file that is not a PDF", []obj{a, input([]byte("nope"))}, []any{doc(obj{"file": 0}, obj{"file": 1})}, obj{
		"problems": []obj{{"file": 1, "problem": "not_pdf"}},
	})
	return caseFile{Operation: "editPages", Cases: cases}
}
