package main

import "fmt"

// formFile (contract/openapi.yaml fillForm) has on its Letter page the text "Form" and the fields name (text, auto
// size, MaxLen 10), agree (check box), choice (radio buttons A and B), country (combo box ES, CN) and sig
// (signature); with outline, also a bookmark to the page and the title Application.
func formFile(outline bool) []byte {
	p := newPDF()
	root := p.reserve()
	tree := p.reserve()
	page := p.reserve()
	onOff := func(on string) string {
		y := p.stream("/Type /XObject /Subtype /Form /BBox [0 0 20 20]", []byte("0 0 20 20 re f"))
		o := p.stream("/Type /XObject /Subtype /Form /BBox [0 0 20 20]", []byte(""))
		return fmt.Sprintf("/AP << /N << /%s %s /Off %s >> >>", on, ref(y), ref(o))
	}
	name := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Widget /T (name) /FT /Tx /MaxLen 10 /DA (/Helv 0 Tf 0 g) /Rect [72 600 272 620] /P %s >>", ref(page)))
	agree := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Widget /T (agree) /FT /Btn /V /Off /AS /Off /Rect [72 550 92 570] %s >>", onOff("Yes")))
	choice := p.reserve()
	ra := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Widget /Parent %s /AS /Off /Rect [72 500 92 520] %s >>", ref(choice), onOff("A")))
	rb := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Widget /Parent %s /AS /B /Rect [100 500 120 520] %s >>", ref(choice), onOff("B")))
	p.set(choice, fmt.Sprintf("<< /T (choice) /FT /Btn /Ff 49152 /V /B /Kids [%s %s] >>", ref(ra), ref(rb)))
	country := p.add("<< /Type /Annot /Subtype /Widget /T (country) /FT /Ch /Ff 131072 /Opt [(ES) (CN)] /V (CN) /DA (/Helv 10 Tf 0 g) /Rect [72 450 172 470] >>")
	sig := p.add("<< /Type /Annot /Subtype /Widget /T (sig) /FT /Sig /Rect [72 400 172 420] >>")
	c := p.stream("", []byte("BT /F1 12 Tf 72 700 Td (Form) Tj ET"))
	p.set(page, fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [0 0 612 792] /Resources << %s >> /Contents %s /Annots [%s %s %s %s %s %s] >>",
		ref(tree), helvRes, ref(c), ref(name), ref(agree), ref(ra), ref(rb), ref(country), ref(sig)))
	p.set(tree, fmt.Sprintf("<< /Type /Pages /Kids [%s] /Count 1 >>", ref(page)))
	extra, trailer := "", ""
	if outline {
		o := p.reserve()
		item := p.add(fmt.Sprintf("<< /Title (Form) /Parent %s /Dest [%s /Fit] >>", ref(o), ref(page)))
		p.set(o, fmt.Sprintf("<< /Type /Outlines /First %s /Last %s /Count 1 >>", ref(item), ref(item)))
		extra = " /Outlines " + ref(o)
		trailer = fmt.Sprintf(" /Info %s", ref(p.add("<< /Title (Application) >>")))
	}
	p.set(root, fmt.Sprintf("<< /Type /Catalog /Pages %s /AcroForm << /Fields [%s %s %s %s %s] /DA (/Helv 0 Tf 0 g) /NeedAppearances true >>%s >>",
		ref(tree), ref(name), ref(agree), ref(choice), ref(country), ref(sig), extra))
	return p.bytes("/Root " + ref(root) + trailer)
}

func formsCases() (caseFile, caseFile) {
	file := formFile(false)
	// The fields as readStructure gives them (y as displayed is 792 - y) (contract/openapi.yaml).
	field := func(name, typ, value string, options []string, b obj) obj {
		o := obj{"name": name, "type": typ, "page": 1, "box": b}
		if value != "" {
			o["value"] = value
		}
		if options != nil {
			o["options"] = options
		}
		return o
	}
	fields := func(name, agree, choice, country string) []obj {
		nameF := field("name", "text", name, nil, box(72, 172, 272, 192))
		nameF["max_length"] = 10
		return []obj{
			nameF, field("agree", "checkbox", agree, []string{"Yes"}, box(72, 222, 92, 242)),
			field("choice", "radio", choice, []string{"A", "B"}, box(72, 272, 92, 292)),
			field("country", "combo", country, []string{"ES", "CN"}, box(72, 322, 172, 342)), field("sig", "signature", "", nil, box(72, 372, 172, 392)),
		}
	}
	page := func(text string) []obj { return []obj{shown(612, 792, 0, text)} }
	values := []obj{{"name": "name", "value": "Bob"}, {"name": "agree", "value": "Yes"}, {"name": "choice", "value": "A"}, {"name": "country", "value": "ES"}}
	fill := caseFile{Operation: "fillForm", Cases: []obj{
		{
			"note": "a text field, a check box, a radio button and a combo box", "input": input(file), "params": obj{"values": values},
			"file": obj{"pages": page("Form"), "fields": fields("Bob", "Yes", "A", "ES")},
		},
		{
			"note": "Chinese in a text field, set in noto_sans_sc", "input": input(file), "params": obj{"values": []obj{{"name": "name", "value": "张三"}}},
			"file": obj{"pages": page("Form"), "fields": fields("张三", "Off", "B", "CN")},
		},
		// Flattened, the form goes and the appearances become page content: the text and combo values read as text
		// after the page's own; the check mark and the radio dot are paths, the signature has no appearance (contract/openapi.yaml).
		{
			"note": "fill and flatten", "input": input(file), "params": obj{"values": values, "flatten": true},
			"file": obj{"pages": page("Form\nBob\nES")},
		},
		// Flattening changes only the form: the document's bookmarks and information stay (contract/openapi.yaml fillForm).
		{
			"note": "fill and flatten keep the bookmark and the title", "input": input(formFile(true)), "params": obj{"values": values, "flatten": true},
			"file": obj{"pages": page("Form\nBob\nES"), "bookmarks": []obj{{"title": "Form", "page": 1}}, "metadata": obj{"title": "Application", "xmp": false}},
		},
		{"note": "a field the file does not have", "input": input(file), "params": obj{"values": []obj{{"name": "nope", "value": "x"}}}, "problems": []string{"form_value"}},
		{"note": "a check box state it does not have", "input": input(file), "params": obj{"values": []obj{{"name": "agree", "value": "Maybe"}}}, "problems": []string{"form_value"}},
		{"note": "text past MaxLen", "input": input(file), "params": obj{"values": []obj{{"name": "name", "value": "Bartholomew Jr"}}}, "problems": []string{"form_value"}},
		{"note": "an option the combo box does not have", "input": input(file), "params": obj{"values": []obj{{"name": "country", "value": "FR"}}}, "problems": []string{"form_value"}},
	}}

	a, b := sourceA(), sourceB()
	letterA := func(n int) obj { return shown(612, 792, 0, fmt.Sprintf("Page A%d", n)) }
	bx := func(x0, y0, x1, y1 float64) obj { return obj{"x0": x0, "y0": y0, "x1": x1, "y1": y1} }
	newFields := []obj{
		{"name": "email", "type": "text", "page": 1, "box": bx(72, 100, 272, 120), "value": "a@example.com", "required": true},
		{"name": "subscribe", "type": "checkbox", "page": 1, "box": bx(72, 130, 90, 148), "value": "Yes"},
		{"name": "size", "type": "radio", "page": 2, "boxes": []obj{bx(72, 100, 90, 118), bx(100, 100, 118, 118)}, "options": []string{"S", "M"}, "value": "M"},
		{"name": "city", "type": "combo", "page": 2, "box": bx(72, 130, 200, 150), "options": []string{"Madrid", "北京"}, "value": "北京"},
		{"name": "sign", "type": "signature", "page": 3, "box": bx(72, 600, 272, 650)},
	}
	email := obj{"name": "email", "type": "text", "value": "a@example.com", "required": true, "page": 1, "box": box(72, 100, 272, 120)}
	add := caseFile{Operation: "addFields", Cases: []obj{
		{
			"note": "a text field, a check box, radio buttons, a combo box with a Chinese option and a signature field", "input": input(a), "params": obj{"fields": newFields},
			"file": obj{"pages": []obj{letterA(1), letterA(2), letterA(3)}, "fields": []obj{
				email,
				{"name": "subscribe", "type": "checkbox", "value": "Yes", "options": []string{"Yes"}, "page": 1, "box": box(72, 130, 90, 148)},
				// readStructure lists a button's on states sorted (contract/openapi.yaml Field options).
				{"name": "size", "type": "radio", "value": "M", "options": []string{"M", "S"}, "page": 2, "box": box(72, 100, 90, 118)},
				{"name": "city", "type": "combo", "value": "北京", "options": []string{"Madrid", "北京"}, "page": 2, "box": box(72, 130, 200, 150)},
				{"name": "sign", "type": "signature", "page": 3, "box": box(72, 600, 272, 650)},
			}},
		},
		{
			"note": "a text field on a page turned 90 degrees keeps its box as displayed", "input": input(b),
			"params": obj{"fields": []obj{{"name": "email", "type": "text", "page": 1, "box": bx(72, 100, 272, 120), "value": "a@example.com", "required": true}}},
			"file":   obj{"pages": []obj{shown(842, 595, 90, "Page B1")}, "fields": []obj{email}},
		},
		{"note": "a name the file already has", "input": input(file), "params": obj{"fields": []obj{{"name": "name", "type": "text", "page": 1, "box": bx(1, 1, 2, 2)}}}, "problems": []string{"form_value"}},
		{"note": "a page past the end", "input": input(a), "params": obj{"fields": []obj{{"name": "x", "type": "text", "page": 4, "box": bx(1, 1, 2, 2)}}}, "problems": []string{"page_range"}},
	}}
	return fill, add
}
