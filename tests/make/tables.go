package main

import "strings"

// tableFile (contract/openapi.yaml extractTables) draws on page 1 a table of 3 rows and 3 columns, its outer border
// stroked with re, one inner horizontal rule as a filled rectangle 0.5 pt high and one stroked, the vertical rules
// stroked; the header row has no rule between its first two columns. Below it is text outside the table. Page 2
// has text and no rules.
func tableFile() []byte {
	p := newPDF()
	var c strings.Builder
	c.WriteString("0.5 w 72 628 450 72 re S 72 675.75 450 0.5 re f 72 652 m 522 652 l S 222 628 m 222 676 l S 372 628 m 372 700 l S\n")
	text := func(x, y, s string) { c.WriteString("BT /F1 10 Tf " + x + " " + y + " Td (" + s + ") Tj ET\n") }
	text("80", "684", "Item")
	text("380", "684", "Amount")
	text("80", "660", "Pen")
	text("230", "660", "Blue")
	text("380", "660", "1.50")
	text("80", "636", "Ink")
	text("230", "636", "Black")
	text("380", "636", "3.00")
	text("80", "600", "Total 4.50")
	root, _ := p.doc("", page{res: helvRes, content: c.String()}, page{res: helvRes, content: "BT /F1 10 Tf 72 700 Td (No table here) Tj ET"})
	return p.bytes("/Root " + ref(root))
}

func tablesCases() caseFile {
	f := tableFile()
	// y as displayed is 792 - y: the rules at 700, 676, 652 and 628 are at 92, 116, 140 and 164 (contract/openapi.yaml).
	cell := func(text string, x0, y0, x1, y1 float64, colSpan int) obj {
		o := obj{"type": "cell", "text": text, "box": box(x0, y0, x1, y1)}
		if colSpan > 1 {
			o["col_span"] = colSpan
		}
		return o
	}
	row := func(cells ...obj) obj { return obj{"type": "row", "children": cells} }
	table := obj{"type": "table", "id": "tables/1", "page": 1, "box": box(72, 92, 522, 164), "children": []obj{
		row(cell("Item", 72, 92, 372, 116, 2), cell("Amount", 372, 92, 522, 116, 1)),
		row(cell("Pen", 72, 116, 222, 140, 1), cell("Blue", 222, 116, 372, 140, 1), cell("1.50", 372, 116, 522, 140, 1)),
		row(cell("Ink", 72, 140, 222, 164, 1), cell("Black", 222, 140, 372, 164, 1), cell("3.00", 372, 140, 522, 164, 1)),
	}}
	pages := []obj{letter(), letter()}
	return caseFile{Operation: "extractTables", Cases: []obj{
		{
			"note": "a ruled table with a merged header cell, rules stroked and filled; text outside it; a page without rules", "input": input(f),
			"document": obj{"unit": "pt", "pages": pages, "elements": []obj{{"type": "group", "id": "pages/1", "page": 1, "children": []obj{table}}}},
		},
		{"note": "page 2 only: no table", "input": input(f), "params": obj{"pages": "2"}, "document": obj{"unit": "pt", "pages": pages, "elements": []obj{}}},
		{"note": "not a PDF", "input": input([]byte("x")), "problems": []string{"not_pdf"}},
	}}
}
