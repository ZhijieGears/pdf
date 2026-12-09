package main

import "fmt"

// riskyFile (contract/openapi.yaml sanitize) has a JavaScript open action, a JavaScript name tree, page and field additional actions, an XFA
// form, a URI link, a launch link, a go-to link, a file attachment annotation and an EmbeddedFiles entry.
func riskyFile() []byte {
	p := riskyObjects()
	return p.bytes("/Root 1 0 R")
}

// riskyCompressed is riskyFile with its dictionaries in an object stream (pdfw compressedBytes) (contract/openapi.yaml).
func riskyCompressed() []byte { return riskyObjects().compressedBytes("/Root 1 0 R") }

func riskyObjects() *pdfw {
	p := newPDF()
	root := p.reserve()
	tree := p.reserve()
	pg := p.reserve()
	content := p.stream("", []byte("BT /F1 12 Tf 72 700 Td (Risky) Tj ET"))
	uri := p.add("<< /Type /Annot /Subtype /Link /Rect [72 72 172 92] /A << /S /URI /URI (https://example.org/) >> >>")
	launch := p.add("<< /Type /Annot /Subtype /Link /Rect [72 100 172 120] /A << /S /Launch /F (calc.exe) >> >>")
	goTo := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Link /Rect [72 130 172 150] /Dest [%s /Fit] >>", ref(pg)))
	data := p.stream("/Type /EmbeddedFile", []byte("payload"))
	attach := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /FileAttachment /Rect [10 10 30 30] /FS << /Type /Filespec /F (p.bin) /EF << /F %s >> >> >>", ref(data)))
	field := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Widget /T (amount) /FT /Tx /V (1) /Rect [300 700 400 720] /P %s /AA << /K << /S /JavaScript /JS (AFNumber_Keystroke) >> >> >>", ref(pg)))
	xfa := p.stream("", []byte("<xdp:xdp xmlns:xdp=\"http://ns.adobe.com/xdp/\"/>"))
	p.set(pg, fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [0 0 612 792] /Resources << %s >> /Contents %s /AA << /O << /S /JavaScript /JS (y) >> >> /Annots [%s %s %s %s %s] >>",
		ref(tree), helvRes, ref(content), ref(uri), ref(launch), ref(goTo), ref(attach), ref(field)))
	p.set(tree, fmt.Sprintf("<< /Type /Pages /Kids [%s] /Count 1 >>", ref(pg)))
	p.set(root, fmt.Sprintf("<< /Type /Catalog /Pages %s /OpenAction << /S /JavaScript /JS (app.alert(1)) >> "+
		"/Names << /JavaScript << /Names [(init) << /S /JavaScript /JS (x) >>] >> /EmbeddedFiles << /Names [(a.txt) << /Type /Filespec /F (a.txt) /EF << /F %s >> >>] >> >> "+
		"/AcroForm << /Fields [%s] /XFA %s >> >>", ref(tree), ref(data), ref(field), ref(xfa)))
	return p
}

// hiddenFile (contract/openapi.yaml removeHidden) has two metadata entries, XMP, page PieceInfo, a layer turned off by default, invisible text, a
// text annotation (a comment), a link and a page thumbnail.
func hiddenFile() []byte {
	p := newPDF()
	root := p.reserve()
	tree := p.reserve()
	pg := p.reserve()
	l1 := p.add("<< /Type /OCG /Name (Shown) >>")
	l2 := p.add("<< /Type /OCG /Name (Hidden) >>")
	content := p.stream("", []byte("BT /F1 12 Tf 72 700 Td (Visible) Tj ET /OC /L2 BDC BT /F1 12 Tf 72 650 Td (Hidden layer) Tj ET EMC BT 3 Tr /F1 12 Tf 72 600 Td (OCR text) Tj ET"))
	note := p.add("<< /Type /Annot /Subtype /Text /Rect [10 10 30 30] /Contents (reviewer's note) >>")
	link := p.add("<< /Type /Annot /Subtype /Link /Rect [72 72 172 92] /A << /S /URI /URI (https://example.org/) >> >>")
	thumb := p.stream("/Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8", []byte{0})
	xmp := p.stream("/Type /Metadata /Subtype /XML", []byte(`<x:xmpmeta xmlns:x="adobe:ns:meta/"/>`))
	p.set(pg, fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [0 0 612 792] /Resources << %s /Properties << /L1 %s /L2 %s >> >> /Contents %s /Annots [%s %s] /Thumb %s /PieceInfo << /App << /LastModified (D:2024) /Private (x) >> >> >>",
		ref(tree), helvRes, ref(l1), ref(l2), ref(content), ref(note), ref(link), ref(thumb)))
	p.set(tree, fmt.Sprintf("<< /Type /Pages /Kids [%s] /Count 1 >>", ref(pg)))
	p.set(root, fmt.Sprintf("<< /Type /Catalog /Pages %s /Metadata %s /OCProperties << /OCGs [%s %s] /D << /Order [%s %s] /OFF [%s] >> >> >>",
		ref(tree), ref(xmp), ref(l1), ref(l2), ref(l1), ref(l2), ref(l2)))
	info := p.add("<< /Title (Draft) /Author (Ann) >>")
	return p.bytes(fmt.Sprintf("/Root %s /Info %s", ref(root), ref(info)))
}

func removed(kv ...any) []obj {
	var out []obj
	for i := 0; i+1 < len(kv); i += 2 {
		out = append(out, obj{"kind": kv[i], "count": kv[i+1]})
	}
	return out
}

func cleanCases() (caseFile, caseFile) {
	risky := riskyFile()
	link := func(y0, y1 float64, extra obj) obj {
		o := obj{"page": 1, "box": box(72, y0, 172, y1)}
		for k, v := range extra {
			o[k] = v
		}
		return o
	}
	field := obj{"name": "amount", "type": "text", "value": "1", "page": 1, "box": box(300, 72, 400, 92)}
	var san []obj
	san = append(san, obj{
		"note": "everything by default", "input": input(risky),
		"removed": removed("actions", 2, "embedded", 2, "scripts", 5),
		"file": obj{
			"pages": []obj{shown(612, 792, 0, "Risky")}, "fields": []obj{field},
			"links": []obj{link(700, 720, nil), link(672, 692, nil), link(642, 662, obj{"target": 1})},
		},
	})
	everything := san[0]
	san = append(san, obj{
		"note": "everything by default, the dictionaries in an object stream", "input": input(riskyCompressed()),
		"removed": everything["removed"], "file": everything["file"],
	})
	san = append(san, obj{
		"note": "scripts only", "input": input(risky), "params": obj{"remove": []string{"scripts"}},
		"removed": removed("scripts", 5),
		"file": obj{
			"pages": []obj{shown(612, 792, 0, "Risky")}, "fields": []obj{field},
			"links":       []obj{link(700, 720, obj{"uri": "https://example.org/"}), link(672, 692, obj{"file": "calc.exe"}), link(642, 662, obj{"target": 1})},
			"attachments": []obj{{"name": "p.bin", "size": 7, "page": 1}, {"name": "a.txt", "size": 7}},
			// The file attachment annotation stays with its file (Rect 10 10 30 30: y as displayed 762 to 782) (contract/openapi.yaml).
			"annotations": []obj{{"page": 1, "type": "FileAttachment", "box": box(10, 762, 30, 782)}},
		},
	})
	san = append(san, obj{"note": "not a PDF", "input": input([]byte("x")), "problems": []string{"not_pdf"}})

	hidden := hiddenFile()
	keptLink := []obj{link(700, 720, obj{"uri": "https://example.org/"})}
	var hid []obj
	hid = append(hid, obj{
		"note": "the default kinds keep the OCR text", "input": input(hidden),
		"removed": removed("comments", 1, "hidden_layers", 1, "metadata", 4, "thumbnails", 1),
		"file":    obj{"pages": []obj{shown(612, 792, 0, "Visible\nOCR text")}, "links": keptLink},
	})
	hid = append(hid, obj{
		"note": "invisible text only", "input": input(hidden), "params": obj{"remove": []string{"invisible_text"}},
		"removed": removed("invisible_text", 1),
		"file": obj{
			"pages": []obj{shown(612, 792, 0, "Visible\nHidden layer")}, "links": keptLink,
			"metadata":    obj{"title": "Draft", "author": "Ann", "xmp": true},
			"annotations": []obj{{"page": 1, "type": "Text", "box": box(10, 762, 30, 782), "contents": "reviewer's note"}},
		},
	})
	hid = append(hid, obj{"note": "a wrong password", "input": inputPW(rc4File("user", "owner"), "x"), "problems": []string{"password"}})
	return caseFile{Operation: "sanitize", Cases: san}, caseFile{Operation: "removeHidden", Cases: hid}
}
