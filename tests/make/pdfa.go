package main

import "fmt"

// pdfaGood (contract/openapi.yaml checkPdfA) claims PDF/A-2b in its XMP metadata and meets every requirement the
// Gear checks: the binary comment after the header (pdfw), an ID, an output intent for its DeviceRGB, no fonts.
func pdfaGood() []byte {
	p := newPDF()
	xmp := p.stream("/Type /Metadata /Subtype /XML", []byte(`<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/" pdfaid:part="2" pdfaid:conformance="B"/></rdf:RDF></x:xmpmeta><?xpacket end="w"?>`))
	icc := p.stream("/N 3", []byte("an ICC profile; the Gear does not read it"))
	root, _ := p.doc(fmt.Sprintf("/Metadata %s /OutputIntents [<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (sRGB) /DestOutputProfile %s >>]", ref(xmp), ref(icc)),
		page{content: "0 0 1 rg 72 72 100 100 re f"})
	return p.bytes("/Root " + ref(root) + " /ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]")
}

// pdfaBad claims nothing and breaks: no ID, an embedded file, DeviceRGB without an output intent, Helvetica not
// embedded, an ExtGState with CA 0.5, a link without F, a JavaScript open action, no XMP metadata.
func pdfaBad() []byte {
	p := newPDF()
	data := p.stream("/Type /EmbeddedFile", []byte("x"))
	link := p.add("<< /Type /Annot /Subtype /Link /Rect [72 500 172 520] /A << /S /URI /URI (https://example.org/) >> >>")
	root, _ := p.doc(fmt.Sprintf("/OpenAction << /S /JavaScript /JS (app.alert(1)) >> /Names << /EmbeddedFiles << /Names [(a.txt) << /Type /Filespec /F (a.txt) /EF << /F %s >> >>] >> >>", ref(data)),
		page{res: helvRes + " /ExtGState << /GS1 << /Type /ExtGState /CA 0.5 >> >>", extra: fmt.Sprintf("/Annots [%s]", ref(link)),
			content: "BT /F1 12 Tf 72 700 Td (Bad) Tj ET 1 0 0 rg 72 600 50 50 re f /GS1 gs"})
	return p.bytes("/Root " + ref(root))
}

func pdfaCases() caseFile {
	fail := func(rule string) obj { return obj{"rule": rule, "count": 1} }
	return caseFile{Operation: "checkPdfA", Echo: []string{"failures.text"}, Cases: []obj{
		{"note": "a file that claims PDF/A-2b and meets the checked requirements", "input": input(pdfaGood()),
			"claimed": obj{"part": 2, "conformance": "B"}, "part": 2, "compliant": true, "failures": []obj{}},
		{"note": "a file that claims nothing and no part asked", "input": input(pdfaBad()), "failures": []obj{}},
		// The rule ids of veraPDF's PDFA-1B profile (https://github.com/veraPDF/veraPDF-validation-profiles).
		{"note": "the bad file against part 1", "input": input(pdfaBad()), "params": obj{"part": 1}, "part": 1, "compliant": false,
			"failures": []obj{fail("6.1.3-1"), fail("6.1.11-2"), fail("6.2.3.3-1"), fail("6.3.4-1"), fail("6.4-5"), fail("6.5.3-2"), fail("6.6.1-1"),
				fail("6.7.2-1"), fail("6.7.11-2"), fail("6.7.11-3")}},
		// PDFA-2B's ids: part 2 allows transparency and needs F only when the annotation is not a pop-up.
		{"note": "the bad file against part 2", "input": input(pdfaBad()), "params": obj{"part": 2}, "part": 2, "compliant": false,
			"failures": []obj{fail("6.1.3-1"), fail("6.2.4.3-2"), fail("6.2.11.4.1-1"), fail("6.3.2-1"), fail("6.5.1-1"),
				fail("6.6.2.1-1"), fail("6.6.4-2"), fail("6.6.4-3"), fail("6.8-5")}},
		{"note": "the good file against part 1: it claims part 2", "input": input(pdfaGood()), "params": obj{"part": 1},
			"claimed": obj{"part": 2, "conformance": "B"}, "part": 1, "compliant": false, "failures": []obj{fail("6.7.11-2")}},
		{"note": "not a PDF", "input": input([]byte("x")), "problems": []string{"not_pdf"}},
	}}
}
