package main

import "fmt"

func pageInfo(w, h float64, rotate int, media, crop []float64) obj {
	return obj{"width": w, "height": h, "rotate": rotate, "media_box": media, "crop_box": crop}
}

func letterInfo() obj {
	return pageInfo(612, 792, 0, []float64{0, 0, 612, 792}, []float64{0, 0, 612, 792})
}

func permissions(print, modify, copy, annotate, fill, access, assemble, high bool) obj {
	return obj{"print": print, "modify": modify, "copy": copy, "annotate": annotate, "fill_forms": fill, "accessibility": access, "assemble": assemble, "print_high": high}
}

func structureCases() caseFile {
	var cases []obj
	add := func(note string, in obj, params obj, result obj) {
		c := obj{"note": note, "input": in}
		if params != nil {
			c["params"] = params
		}
		for k, v := range result {
			c[k] = v
		}
		cases = append(cases, c)
	}

	{
		p := newPDF()
		root := p.reserve()
		tree := p.reserve()
		p1, p2, p3 := p.reserve(), p.reserve(), p.reserve()
		empty := p.stream("", []byte(""))
		on := p.stream("/Type /XObject /Subtype /Form /BBox [0 0 20 20]", []byte("0 0 20 20 re f"))
		off := p.stream("/Type /XObject /Subtype /Form /BBox [0 0 20 20]", []byte(""))
		ap := func(state string) string {
			return fmt.Sprintf("/AP << /N << /%s %s /Off %s >> >>", state, ref(on), ref(off))
		}
		uriLink := p.add("<< /Type /Annot /Subtype /Link /Rect [72 72 172 92] /A << /S /URI /URI (https://example.org/) >> >>")
		goLink := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Link /Rect [200 72 300 92] /Dest [%s /XYZ 0 0 0] >>", ref(p3)))
		remote := p.add("<< /Type /Annot /Subtype /Link /Rect [100 100 200 150] /A << /S /GoToR /F (other.pdf) /D [0 /Fit] >> >>")
		person := p.reserve()
		name := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Widget /Parent %s /T (name) /FT /Tx /V (Ann) /MaxLen 20 /Ff 2 /Rect [300 700 500 720] /P %s >>", ref(person), ref(p1)))
		p.set(person, fmt.Sprintf("<< /T (person) /Kids [%s] >>", ref(name)))
		agree := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Widget /T (agree) /FT /Btn /V /Yes /AS /Yes /Rect [300 650 320 670] %s >>", ap("Yes")))
		choice := p.reserve()
		ra := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Widget /Parent %s /AS /Off /Rect [300 600 320 620] %s >>", ref(choice), ap("A")))
		rb := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /Widget /Parent %s /AS /B /Rect [330 600 350 620] %s >>", ref(choice), ap("B")))
		p.set(choice, fmt.Sprintf("<< /T (choice) /FT /Btn /Ff 49152 /V /B /Kids [%s %s] >>", ref(ra), ref(rb)))
		country := p.add("<< /Type /Annot /Subtype /Widget /T (country) /FT /Ch /Ff 131073 /Opt [(ES) [(CN) (China)]] /V (CN) /Rect [300 550 400 570] >>")
		sig := p.add("<< /Type /Annot /Subtype /Widget /T (sig) /FT /Sig /Rect [0 0 0 0] >>")
		csv := p.stream("/Type /EmbeddedFile /Subtype /text#2Fcsv", []byte("a,b\n1,2\n"))
		notes := p.stream("/Type /EmbeddedFile", []byte("hi"))
		attach := p.add(fmt.Sprintf("<< /Type /Annot /Subtype /FileAttachment /Rect [10 10 30 30] /FS << /Type /Filespec /F (n.txt) /UF %s /EF << /F %s >> >> >>", utf16Text("notes.txt"), ref(notes)))
		xmp := p.stream("/Type /Metadata /Subtype /XML", []byte(`<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"/><?xpacket end="w"?>`))
		sec := p.reserve()
		web := p.reserve()
		ch1 := p.reserve()
		outlines := p.reserve()
		p.set(sec, fmt.Sprintf("<< /Title (Section 1.1) /Parent %s /A << /S /GoTo /D (sec) >> >>", ref(ch1)))
		p.set(ch1, fmt.Sprintf("<< /Title (Chapter 1) /Parent %s /Dest [%s /Fit] /First %s /Last %s /Count 1 /Next %s >>", ref(outlines), ref(p1), ref(sec), ref(sec), ref(web)))
		p.set(web, fmt.Sprintf("<< /Title %s /Parent %s /Prev %s /A << /S /URI /URI (https://example.com/) >> >>", utf16Text("网站"), ref(outlines), ref(ch1)))
		p.set(outlines, fmt.Sprintf("<< /Type /Outlines /First %s /Last %s /Count 2 >>", ref(ch1), ref(web)))
		res := ""
		p.set(p1, fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [0 0 612 792] /Resources << %s >> /Contents %s /Annots [%s %s %s %s %s %s %s] >>", ref(tree), res, ref(empty), ref(uriLink), ref(goLink), ref(name), ref(agree), ref(ra), ref(rb), ref(country)))
		p.set(p2, fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [0 0 600 800] /CropBox [50 50 550 750] /Rotate 90 /Contents %s /Annots [%s] >>", ref(tree), ref(empty), ref(remote)))
		p.set(p3, fmt.Sprintf("<< /Type /Page /Parent %s /Contents %s /Annots [%s %s] >>", ref(tree), ref(empty), ref(attach), ref(sig)))
		p.set(tree, fmt.Sprintf("<< /Type /Pages /Kids [%s %s %s] /Count 3 /MediaBox [0 0 595 842] >>", ref(p1), ref(p2), ref(p3)))
		p.set(root, fmt.Sprintf("<< /Type /Catalog /Pages %s /Outlines %s /Metadata %s "+
			"/PageLabels << /Nums [0 << /S /r >> 2 << /S /D /P (A-) /St 5 >>] >> "+
			"/Names << /Dests << /Names [(sec) [%s /Fit]] >> /EmbeddedFiles << /Names [(data.csv) << /Type /Filespec /F (data.csv) /Desc (numbers) /EF << /F %s >> >>] >> >> "+
			"/AcroForm << /Fields [%s %s %s %s %s] >> >>",
			ref(tree), ref(outlines), ref(xmp), ref(p2), ref(csv), ref(person), ref(agree), ref(choice), ref(country), ref(sig)))
		info := p.add(fmt.Sprintf("<< /Title %s /Author (Ann) /Producer (tests/make) /CreationDate (D:20240131120000+08'00') /ModDate (D:2024) >>", utf16Text("标题 Title")))
		file := p.bytes(fmt.Sprintf("/Root %s /Info %s", ref(root), ref(info)))
		pages := []obj{
			pageInfo(612, 792, 0, []float64{0, 0, 612, 792}, []float64{0, 0, 612, 792}),
			pageInfo(700, 500, 90, []float64{0, 0, 600, 800}, []float64{50, 50, 550, 750}),
			pageInfo(595, 842, 0, []float64{0, 0, 595, 842}, []float64{0, 0, 595, 842}),
		}
		pages[0]["label"], pages[1]["label"], pages[2]["label"] = "i", "ii", "A-5"
		add("pages, labels, metadata, outline, links, attachments and fields; attachment content given", input(file), obj{"attachments": true}, obj{
			"version": "1.7",
			"pages":   pages,
			"metadata": obj{
				"title": "标题 Title", "author": "Ann", "producer": "tests/make",
				"created": "2024-01-31T12:00:00+08:00", "modified": "2024-01-01T00:00:00", "xmp": true,
			},
			"bookmarks": []obj{
				{"title": "Chapter 1", "page": 1, "children": []obj{{"title": "Section 1.1", "page": 2}}},
				{"title": "网站", "uri": "https://example.com/"},
			},
			"links": []obj{
				{"page": 1, "box": box(72, 700, 172, 720), "uri": "https://example.org/"},
				{"page": 1, "box": box(200, 700, 300, 720), "target": 3},
				// Page 2: crop box from 50, 50 and turned 90 degrees (ISO 32000-1 7.7.3.3), so (x, y) shows at (y - 50, x - 50).
				{"page": 2, "box": box(50, 50, 100, 150), "file": "other.pdf"},
			},
			"attachments": []obj{
				{"name": "notes.txt", "size": 2, "page": 3, "content": b64([]byte("hi"))},
				{"name": "data.csv", "description": "numbers", "mime": "text/csv", "size": 8, "content": b64([]byte("a,b\n1,2\n"))},
			},
			"fields": []obj{
				{"name": "person.name", "type": "text", "value": "Ann", "required": true, "max_length": 20, "page": 1, "box": box(300, 72, 500, 92)},
				{"name": "agree", "type": "checkbox", "value": "Yes", "options": []string{"Yes"}, "page": 1, "box": box(300, 122, 320, 142)},
				{"name": "choice", "type": "radio", "value": "B", "options": []string{"A", "B"}, "page": 1, "box": box(300, 172, 320, 192)},
				{"name": "country", "type": "combo", "value": "CN", "options": []string{"ES", "CN"}, "read_only": true, "page": 1, "box": box(300, 222, 400, 242)},
				{"name": "sig", "type": "signature", "page": 3, "box": box(0, 842, 0, 842)},
			},
		})
	}

	{
		p := newPDF()
		p.version = "1.4"
		root, _ := p.doc("", page{content: ""})
		add("a bare file", input(p.bytes("/Root "+ref(root))), nil, obj{
			"version": "1.4", "pages": []obj{letterInfo()}, "metadata": obj{"xmp": false},
			"bookmarks": []obj{}, "links": []obj{}, "attachments": []obj{}, "fields": []obj{},
		})
	}

	encrypted := rc4File
	perms := permissions(true, false, false, false, true, true, false, false)
	secret := func(userPW bool) obj {
		return obj{
			"version": "1.7", "pages": []obj{letterInfo()}, "metadata": obj{"title": "Secret", "xmp": false},
			"bookmarks": []obj{}, "links": []obj{}, "attachments": []obj{}, "fields": []obj{},
			"encryption": obj{"method": "rc4", "key_bits": 128, "user_password": userPW, "permissions": perms},
		}
	}
	both := encrypted("user", "owner")
	add("RC4 128 with a user password, opened with it", inputPW(both, "user"), nil, secret(true))
	add("RC4 128 with a user password, opened with the owner password", inputPW(both, "owner"), nil, secret(true))
	add("RC4 128 with a user password, no password given", input(both), nil, obj{"problems": []string{"password"}})
	add("RC4 128 with a user password, a wrong password", inputPW(both, "guess"), nil, obj{"problems": []string{"password"}})
	add("RC4 128 with only an owner password opens without one", input(encrypted("", "owner")), nil, secret(false))
	add("not a PDF", input([]byte("hello")), nil, obj{"problems": []string{"not_pdf"}})
	return caseFile{Operation: "readStructure", Cases: cases}
}

// rc4File is one empty Letter page titled Secret, encrypted with RC4 128 (revision 3) and permissions print,
// fill forms and accessibility (P = 0xFFFFF0C0 | bits 3, 9, 10 of ISO 32000-1 table 22).
func rc4File(user, owner string) []byte { return rc4Page(user, owner, "", "") }

// rc4Page is rc4File with a page of the given resources and content: its permissions do not allow extracting
// text and graphics (ISO 32000-1 table 22, bit 5 clear).
func rc4Page(user, owner, res, content string) []byte {
	p := newPDF()
	p.crypt = newRC4(user, owner, -3132)
	root, _ := p.doc("", page{res: res, content: content})
	info := p.reserve()
	p.set(info, fmt.Sprintf("<< /Title %s >>", p.crypt.str(info, "Secret")))
	enc := p.add(p.crypt.dict())
	return p.bytes(fmt.Sprintf("/Root %s /Info %s /Encrypt %s %s", ref(root), ref(info), ref(enc), p.crypt.trailerID()))
}
