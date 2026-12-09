package main

import (
	"encoding/binary"
	"fmt"
)

// iccHeader is an ICC profile of its header and an empty tag table (ICC.1:2001-12 section 6.1): the profile class
// (mntr, a display), the data colour space (RGB) and the version (2.1) are what the PDF/A output intent rules read
// (ISO 19005-1 6.2.2, ISO 19005-2 6.2.3); the Gear reads nothing else of a profile.
func iccHeader() []byte {
	h := make([]byte, 132)
	binary.BigEndian.PutUint32(h[0:], 132)
	copy(h[8:], []byte{2, 0x10, 0, 0})
	copy(h[12:], "mntrRGB XYZ ")
	copy(h[36:], "acsp")
	return h
}

// pdfaXMP is XMP metadata with the PDF/A identification of part and conformance B (ISO 19005-2 6.6.4), or none
// when part is 0.
func pdfaXMP(part int) []byte {
	id := ""
	if part > 0 {
		id = fmt.Sprintf(` xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/" pdfaid:part="%d" pdfaid:conformance="B"`, part)
	}
	return []byte(`<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about=""` + id + `/></rdf:RDF></x:xmpmeta><?xpacket end="w"?>`)
}

const fixedID = "/ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]"

// pdfaGood (contract/openapi.yaml checkPdfA) claims PDF/A-2b in its XMP metadata and meets every requirement the
// Gear checks: the binary comment after the header (pdfw), an ID, an output intent with an RGB display profile
// for its DeviceRGB, no fonts.
func pdfaGood() []byte { return pdfaWithProfile(iccHeader()) }

// pdfaWithProfile is pdfaGood with profile as its output intent's profile (contract/openapi.yaml).
func pdfaWithProfile(profile []byte) []byte {
	p := newPDF()
	xmp := p.stream("/Type /Metadata /Subtype /XML", pdfaXMP(2))
	icc := p.stream("/N 3", profile)
	root, _ := p.doc(fmt.Sprintf("/Metadata %s /OutputIntents [<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (sRGB) /DestOutputProfile %s >>]", ref(xmp), ref(icc)),
		page{content: "0 0 1 rg 72 72 100 100 re f"})
	return p.bytes("/Root " + ref(root) + " " + fixedID)
}

// pdfaFonts has XMP metadata without the PDF/A identification, a valid output intent and an ID, and shows text
// in three TrueType fonts that are not embedded: a non-symbolic one whose Differences name a glyph the Adobe Glyph
// List has (Aacute), a non-symbolic one whose Differences name one it has not (foo), and a symbolic one with an
// Encoding (ISO 19005-1 6.3.7, ISO 19005-2 6.2.11.6).
func pdfaFonts() []byte {
	p := newPDF()
	xmp := p.stream("/Type /Metadata /Subtype /XML", pdfaXMP(0))
	icc := p.stream("/N 3", iccHeader())
	font := func(flags int, enc string) string {
		return fmt.Sprintf("<< /Type /Font /Subtype /TrueType /BaseFont /Arial /FirstChar 65 /LastChar 65 /Widths [667] /Encoding %s /FontDescriptor << /Type /FontDescriptor /FontName /Arial /Flags %d /FontBBox [0 0 1000 1000] /ItalicAngle 0 /Ascent 900 /Descent -200 /CapHeight 700 /StemV 80 >> >>", enc, flags)
	}
	diffs := func(name string) string {
		return "<< /Type /Encoding /BaseEncoding /WinAnsiEncoding /Differences [65 /" + name + "] >>"
	}
	res := fmt.Sprintf("/Font << /F1 %s /F2 %s /F3 %s >>", font(32, diffs("Aacute")), font(32, diffs("foo")), font(4, "/WinAnsiEncoding"))
	root, _ := p.doc(fmt.Sprintf("/Metadata %s /OutputIntents [<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (sRGB) /DestOutputProfile %s >>]", ref(xmp), ref(icc)),
		page{res: res, content: "BT /F1 12 Tf 72 700 Td (A) Tj /F2 12 Tf (A) Tj /F3 12 Tf (A) Tj ET"})
	return p.bytes("/Root " + ref(root) + " " + fixedID)
}

// pdfaBad claims nothing and breaks: no ID, an embedded file (its specification without UF), DeviceRGB and
// DeviceGray (the text, in the initial colour) without an output intent, Helvetica not embedded, an ExtGState
// with CA 0.5, a link without F, a JavaScript open action, no XMP metadata.
func pdfaBad() []byte {
	p := newPDF()
	data := p.stream("/Type /EmbeddedFile", []byte("x"))
	link := p.add("<< /Type /Annot /Subtype /Link /Rect [72 500 172 520] /A << /S /URI /URI (https://example.org/) >> >>")
	root, _ := p.doc(fmt.Sprintf("/OpenAction << /S /JavaScript /JS (app.alert(1)) >> /Names << /EmbeddedFiles << /Names [(a.txt) << /Type /Filespec /F (a.txt) /EF << /F %s >> >>] >> >>", ref(data)),
		page{
			res: helvRes + " /ExtGState << /GS1 << /Type /ExtGState /CA 0.5 >> >>", extra: fmt.Sprintf("/Annots [%s]", ref(link)),
			content: "BT /F1 12 Tf 72 700 Td (Bad) Tj ET 1 0 0 rg 72 600 50 50 re f /GS1 gs",
		})
	return p.bytes("/Root " + ref(root))
}

func pdfaCases() caseFile {
	fail := func(rule string) obj { return obj{"rule": rule, "count": 1} }
	return caseFile{Operation: "checkPdfA", Echo: []string{"failures.text"}, Cases: []obj{
		{
			"note": "a file that claims PDF/A-2b and meets the checked requirements", "input": input(pdfaGood()),
			"claimed": obj{"part": 2, "conformance": "B"}, "part": 2, "compliant": true, "failures": []obj{},
		},
		{"note": "a file that claims nothing and no part asked", "input": input(pdfaBad()), "failures": []obj{}},
		// The rule ids of veraPDF's PDFA-1B profile (https://github.com/veraPDF/veraPDF-validation-profiles). Without
		// XMP metadata there is no PDF/A identification to check (6.7.2-1 fails instead of 6.7.11).
		{
			"note": "the bad file against part 1", "input": input(pdfaBad()), "params": obj{"part": 1}, "part": 1, "compliant": false,
			"failures": []obj{
				fail("6.1.3-1"), fail("6.1.11-1"), fail("6.1.11-2"), fail("6.2.3.3-1"), fail("6.2.3.3-3"), fail("6.3.4-1"), fail("6.4-5"),
				fail("6.5.3-2"), fail("6.6.1-1"), fail("6.7.2-1"),
			},
		},
		// PDFA-2B's ids: part 2 allows transparency and needs F only when the annotation is not a pop-up.
		{
			"note": "the bad file against part 2", "input": input(pdfaBad()), "params": obj{"part": 2}, "part": 2, "compliant": false,
			"failures": []obj{
				fail("6.1.3-1"), fail("6.2.4.3-2"), fail("6.2.4.3-4"), fail("6.2.11.4.1-1"), fail("6.3.2-1"), fail("6.5.1-1"),
				fail("6.6.2.1-1"), fail("6.8-2"), fail("6.8-5"),
			},
		},
		{
			"note": "the good file against part 1: it claims part 2", "input": input(pdfaGood()), "params": obj{"part": 1},
			"claimed": obj{"part": 2, "conformance": "B"}, "part": 1, "compliant": false, "failures": []obj{fail("6.7.11-2")},
		},
		// An output intent whose profile is not an ICC profile names no colour space, so DeviceRGB has none to rely on (veraPDF 1.30.4).
		{
			"note": "an output profile that is not an ICC profile, against part 1", "input": input(pdfaWithProfile([]byte("not an ICC profile"))),
			"params": obj{"part": 1}, "claimed": obj{"part": 2, "conformance": "B"}, "part": 1, "compliant": false,
			"failures": []obj{fail("6.2.2-1"), fail("6.2.3.2-2"), fail("6.2.3.3-1"), fail("6.7.11-2")},
		},
		{
			"note": "an output profile that is not an ICC profile, against part 2", "input": input(pdfaWithProfile([]byte("not an ICC profile"))),
			"claimed": obj{"part": 2, "conformance": "B"}, "part": 2, "compliant": false,
			"failures": []obj{fail("6.2.3-1"), fail("6.2.4.3-2")},
		},
		// Part 1 allows no Differences in a non-symbolic TrueType font; part 2 allows, in an embedded one, those naming
		// Adobe Glyph List glyphs, and has nothing to check of a font that is not embedded. Neither allows a symbolic
		// TrueType font an Encoding (ISO 19005-1 6.3.7, ISO 19005-2 6.2.11.6).
		{
			"note": "TrueType encodings against part 1", "input": input(pdfaFonts()), "params": obj{"part": 1}, "part": 1, "compliant": false,
			"failures": []obj{{"rule": "6.3.4-1", "count": 3}, {"rule": "6.3.7-1", "count": 2}, fail("6.3.7-2"), fail("6.7.11-1")},
		},
		{
			"note": "TrueType encodings against part 2", "input": input(pdfaFonts()), "params": obj{"part": 2}, "part": 2, "compliant": false,
			"failures": []obj{{"rule": "6.2.11.4.1-1", "count": 3}, fail("6.2.11.6-3"), fail("6.6.4-1")},
		},
		{"note": "not a PDF", "input": input([]byte("x")), "problems": []string{"not_pdf"}},
	}}
}

func convertPdfaCases() caseFile {
	bad := pdfaBad()
	// What convertPdfA leaves of pdfaBad: its text (Helvetica now embedded as Liberation Sans), the link (now
	// printed), the XMP metadata it writes; the JavaScript and the embedded file are gone (contract/openapi.yaml
	// convertPdfA).
	file := obj{
		"pages": []obj{shown(612, 792, 0, "Bad")}, "links": []obj{{"page": 1, "box": box(72, 272, 172, 292), "uri": "https://example.org/"}},
		"metadata": obj{"xmp": true},
	}
	return caseFile{Operation: "convertPdfA", Cases: []obj{
		{"note": "the bad file to PDF/A-2b: nothing left", "input": input(bad), "part": 2, "remaining": []obj{}, "file": file},
		// Part 1 forbids transparency, which the Gear does not take out: the ExtGState's CA 0.5 stays.
		{
			"note": "the bad file to PDF/A-1b: its transparency is left", "input": input(bad), "params": obj{"part": 1}, "part": 1,
			"remaining": []obj{{"rule": "6.4-5", "count": 1}}, "file": file,
		},
		{
			"note": "an encrypted file opened with its owner password", "input": inputPW(rc4File("", "o"), "o"), "part": 2, "remaining": []obj{},
			"file": obj{"pages": []obj{shown(612, 792, 0, "")}, "metadata": obj{"title": "Secret", "xmp": true}},
		},
		{"note": "not a PDF", "input": input([]byte("x")), "problems": []string{"not_pdf"}},
	}, Echo: []string{"remaining.text"}}
}

func largePrintCases() caseFile {
	a := sourceA()
	cjk := cjkFile()
	a4 := func(text string) obj { return shown(595.276, 841.89, 0, text) }
	return caseFile{Operation: "largePrint", Cases: []obj{
		{"note": "three pages of one line each become one page of three paragraphs", "input": input(a), "file": described(a4("Page A1\nPage A2\nPage A3"))},
		{"note": "Chinese text", "input": input(cjk), "params": obj{"size": 24}, "file": described(a4("中文"))},
		{"note": "not a PDF", "input": input([]byte("x")), "problems": []string{"not_pdf"}},
	}}
}
