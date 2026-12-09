package main

import (
	"fmt"
	"strings"
)

// helvetica is the advance width of the Helvetica glyphs the cases use, from Adobe's Helvetica.afm (Core 14 AFM files (1997),
// "C 32 ; WX 278 ; N space"): space, digits, A to Z and a to z.
func helvetica(r rune) float64 {
	upper := []float64{667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611}
	lower := []float64{556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500}
	switch {
	case r == ' ':
		return 278
	case r >= '0' && r <= '9':
		return 556
	case r >= 'A' && r <= 'Z':
		return upper[r-'A']
	case r >= 'a' && r <= 'z':
		return lower[r-'a']
	}
	panic(fmt.Sprintf("no Helvetica width for %q", r))
}

// cjkFile shows 中文 in a CID font with Identity-H and a ToUnicode CMap (the text case of that name) (contract/openapi.yaml).
func cjkFile() []byte {
	p := newPDF()
	fd := p.add("<< /Type /FontDescriptor /FontName /SimSun /Flags 4 /FontBBox [0 -120 1000 880] /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 700 /StemV 80 >>")
	cid := p.add(fmt.Sprintf("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /SimSun /CIDSystemInfo << /Registry (Adobe) /Ordering (GB1) /Supplement 2 >> /FontDescriptor %s /DW 1000 >>", ref(fd)))
	cmap := "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Adobe-Identity-UCS def /CMapType 2 def\n" +
		"1 begincodespacerange <0000> <FFFF> endcodespacerange\n2 beginbfchar <0001> <4E2D> <0002> <6587> endbfchar\nendcmap CMapName currentdict /CMap defineresource pop end end"
	font := fmt.Sprintf("<< /Type /Font /Subtype /Type0 /BaseFont /SimSun /Encoding /Identity-H /DescendantFonts [%s] /ToUnicode %s >>", ref(cid), ref(p.stream("", []byte(cmap))))
	root, _ := p.doc("", page{res: "/Font << /F1 " + font + " >>", content: "BT /F1 20 Tf 50 700 Td <00010002> Tj ET"})
	return p.bytes("/Root " + ref(root))
}

// helvAscent and helvDescent are Helvetica's Ascender 718 and Descender -207 in Adobe's Helvetica.afm (Core 14 AFM
// files (1997)): a standard font without a font descriptor spans these (contract/openapi.yaml extractText).
const helvAscent, helvDescent = 0.718, -0.207

// hline (rule of contract/openapi.yaml extractText) is the expected line of text shown in one string at x on baseline y of an unrotated page of height h:
// each glyph spans its advance and descent to ascent (the contract's rule for boxes), spaces split words.
type hline struct {
	h, x, y, size, asc, desc float64
	text                     string
	width                    func(rune) float64
	font                     string
}

func (l hline) end() float64 {
	x := l.x
	for _, r := range l.text {
		x += l.width(r) / 1000 * l.size
	}
	return x
}

func (l hline) words() []obj {
	var out []obj
	x := l.x
	top, bottom := l.h-(l.y+l.asc*l.size), l.h-(l.y+l.desc*l.size)
	start, in := 0.0, false
	for _, r := range l.text {
		w := l.width(r) / 1000 * l.size
		if r == ' ' {
			in = false
			x += w
			continue
		}
		if !in {
			start, in = x, true
			out = append(out, obj{"box": nil})
		}
		x += w
		out[len(out)-1]["box"] = box(start, top, x, bottom)
	}
	for i, w := range strings.Fields(l.text) {
		out[i]["text"] = w
	}
	return out
}

func (l hline) top() float64    { return l.h - (l.y + l.asc*l.size) }
func (l hline) bottom() float64 { return l.h - (l.y + l.desc*l.size) }

func (l hline) box() obj { return box(l.x, l.top(), l.end(), l.bottom()) }

func (l hline) line(words bool) obj {
	o := obj{"text": strings.Join(strings.Fields(l.text), " "), "box": l.box(), "size": l.size, "font": l.font}
	if words {
		o["words"] = l.words()
	}
	return o
}

func glyphCount(s string) int { return len([]rune(strings.ReplaceAll(s, " ", ""))) }

const helvRes = "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >>"

func helvFont() obj {
	return obj{"name": "Helvetica", "subtype": "Type1", "embedded": false, "mapping": "encoding"}
}

func textPage(n int, layer string, glyphs, unmapped, private, invisible int, lines ...obj) obj {
	if lines == nil {
		lines = []obj{}
	}
	return obj{"page": n, "layer": layer, "glyphs": glyphs, "unmapped": unmapped, "private_use": private, "invisible": invisible, "lines": lines}
}

func para(text string, b obj) obj { return obj{"type": "paragraph", "text": text, "box": b} }

func group(n int, children ...obj) obj {
	return obj{"type": "group", "id": fmt.Sprintf("pages/%d", n), "page": n, "children": children}
}

func document(pages []obj, elements ...obj) obj {
	if elements == nil {
		elements = []obj{}
	}
	return obj{"unit": "pt", "pages": pages, "elements": elements}
}

func letter() obj { return obj{"width": 612, "height": 792} }

func textCases() caseFile {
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
		root, _ := p.doc("", page{res: helvRes, content: "BT /F1 12 Tf 72 700 Td (Hello World) Tj ET"})
		l := hline{h: 792, x: 72, y: 700, size: 12, asc: helvAscent, desc: helvDescent, text: "Hello World", width: helvetica, font: "Helvetica"}
		add("standard 14 font without Widths, one line", input(p.bytes("/Root "+ref(root))), nil, obj{
			"document": document([]obj{letter()}, group(1, para("Hello World", l.box()))),
			"pages":    []obj{textPage(1, "text", glyphCount(l.text), 0, 0, 0, l.line(false))},
			"fonts":    []obj{helvFont()},
		})
	}
	{
		// rc4Page forbids extracting text (ISO 32000-1 table 22, bit 5): the user password alone does not allow it.
		file := rc4Page("u", "o", helvRes, "BT /F1 12 Tf 72 700 Td (Hello World) Tj ET")
		l := hline{h: 792, x: 72, y: 700, size: 12, asc: helvAscent, desc: helvDescent, text: "Hello World", width: helvetica, font: "Helvetica"}
		text := obj{
			"document": document([]obj{letter()}, group(1, para("Hello World", l.box()))),
			"pages":    []obj{textPage(1, "text", glyphCount(l.text), 0, 0, 0, l.line(false))},
			"fonts":    []obj{helvFont()},
		}
		add("a file that forbids extraction, opened with the user password", inputPW(file, "u"), nil, obj{"problems": []string{"extraction_denied"}})
		add("a file that forbids extraction, opened with the owner password", inputPW(file, "o"), nil, text)
		add("a file that forbids extraction, opened with the user password and ignore_permissions", inputPW(file, "u"), obj{"ignore_permissions": true}, text)
	}

	{
		p := newPDF()
		fd := p.add("<< /Type /FontDescriptor /FontName /ABCDEF+Arial /Flags 32 /FontBBox [0 -200 1000 900] /ItalicAngle 0 /Ascent 900 /Descent -300 /CapHeight 700 /StemV 80 >>")
		widths := make([]string, 0, 95)
		for c := 32; c <= 126; c++ {
			widths = append(widths, "500")
		}
		font := fmt.Sprintf("<< /Type /Font /Subtype /TrueType /BaseFont /ABCDEF+Arial /FirstChar 32 /LastChar 126 /Widths [%s] /Encoding /WinAnsiEncoding /FontDescriptor %s >>", strings.Join(widths, " "), ref(fd))
		root, _ := p.doc("", page{res: "/Font << /F1 " + font + " >>", content: "BT /F1 10 Tf 14 TL 100 600 Td (First line) Tj T* (Second line) Tj ET"})
		mono := func(rune) float64 { return 500 }
		a := hline{h: 792, x: 100, y: 600, size: 10, asc: 0.9, desc: -0.3, text: "First line", width: mono, font: "Arial"}
		b := hline{h: 792, x: 100, y: 586, size: 10, asc: 0.9, desc: -0.3, text: "Second line", width: mono, font: "Arial"}
		add("TrueType font with Widths and font descriptor, two lines in one block, words given", input(p.bytes("/Root "+ref(root))), obj{"words": true}, obj{
			"document": document([]obj{letter()}, group(1, para("First line\nSecond line", box(100, a.top(), b.end(), b.bottom())))),
			"pages":    []obj{textPage(1, "text", 9+10, 0, 0, 0, a.line(true), b.line(true))},
			"fonts":    []obj{{"name": "Arial", "subtype": "TrueType", "embedded": false, "mapping": "encoding"}},
		})
	}

	// cjk is a Type 0 font over a CIDFontType2 of the given collection (ISO 32000-1 9.7.3), with the encoding and
	// ToUnicode CMap given, showing the codes.
	cjk := func(registry, ordering, encoding, toUnicode, codes string) []byte {
		p := newPDF()
		fd := p.add("<< /Type /FontDescriptor /FontName /SimSun /Flags 4 /FontBBox [0 -120 1000 880] /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 700 /StemV 80 >>")
		cid := p.add(fmt.Sprintf("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /SimSun /CIDSystemInfo << /Registry (%s) /Ordering (%s) /Supplement 2 >> /FontDescriptor %s /DW 1000 >>", registry, ordering, ref(fd)))
		tu := ""
		if toUnicode != "" {
			cmap := "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Adobe-Identity-UCS def /CMapType 2 def\n" +
				"1 begincodespacerange <0000> <FFFF> endcodespacerange\n" + toUnicode + "\nendcmap CMapName currentdict /CMap defineresource pop end end"
			tu = " /ToUnicode " + ref(p.stream("", []byte(cmap)))
		}
		font := fmt.Sprintf("<< /Type /Font /Subtype /Type0 /BaseFont /SimSun /Encoding /%s /DescendantFonts [%s]%s >>", encoding, ref(cid), tu)
		root, _ := p.doc("", page{res: "/Font << /F1 " + font + " >>", content: "BT /F1 20 Tf 50 700 Td <" + codes + "> Tj ET"})
		return p.bytes("/Root " + ref(root))
	}
	{
		l := box(50, 792-(700+0.88*20), 90, 792-(700-0.12*20))
		chinese := func(mapping string) []obj {
			return []obj{{"name": "SimSun", "subtype": "Type0", "embedded": false, "mapping": mapping}}
		}
		add("CID font with Identity-H and ToUnicode", input(cjk("Adobe", "GB1", "Identity-H", "2 beginbfchar <0001> <4E2D> <0002> <6587> endbfchar", "00010002")), nil, obj{
			"document": document([]obj{letter()}, group(1, para("中文", l))),
			"pages":    []obj{textPage(1, "text", 2, 0, 0, 0, obj{"text": "中文", "box": l, "size": 20, "font": "SimSun"})},
			"fonts":    chinese("to_unicode"),
		})
		// Without ToUnicode the Adobe-GB1 CIDs map through the collection (ISO 32000-1 9.10.2): UniGB-UTF32-H maps
		// U+4E2D to CID 4559 and U+6587 to CID 3795.
		add("CID font with Identity-H and an Adobe-GB1 ordering, no ToUnicode: the collection maps the CIDs", input(cjk("Adobe", "GB1", "Identity-H", "", "11CF0ED3")), nil, obj{
			"document": document([]obj{letter()}, group(1, para("中文", l))),
			"pages":    []obj{textPage(1, "text", 2, 0, 0, 0, obj{"text": "中文", "box": l, "size": 20, "font": "SimSun"})},
			"fonts":    chinese("collection"),
			"source":   "https://github.com/adobe-type-tools/cmap-resources/blob/20231115/Adobe-GB1-6/CMap/UniGB-UTF32-H",
		})
		// GBK-EUC-H (ISO 32000-1 table 118) reads the GBK codes D6D0 and CEC4, which GBK gives to 中 and 文.
		add("the predefined CMap GBK-EUC-H, no ToUnicode", input(cjk("Adobe", "GB1", "GBK-EUC-H", "", "D6D0CEC4")), nil, obj{
			"document": document([]obj{letter()}, group(1, para("中文", l))),
			"pages":    []obj{textPage(1, "text", 2, 0, 0, 0, obj{"text": "中文", "box": l, "size": 20, "font": "SimSun"})},
			"fonts":    chinese("collection"),
			"source":   "https://github.com/adobe-type-tools/cmap-resources/blob/20231115/Adobe-GB1-6/CMap/GBK-EUC-H",
		})
		add("CID font with Identity-H, no ToUnicode and an ordering no collection maps: garbled", input(cjk("Foundry", "Custom", "Identity-H", "", "00010002")), nil, obj{
			"document": document([]obj{letter()}, group(1, para("\uFFFD\uFFFD", l))),
			"pages":    []obj{textPage(1, "garbled", 2, 2, 0, 0, obj{"text": "\uFFFD\uFFFD", "box": l, "size": 20, "font": "SimSun"})},
			"fonts":    chinese("none"),
		})
		// A ToUnicode CMap with one block of 100 entries (the most Adobe Technical Note #5014 allows in a block):
		// codes 0001 to 0064 to U+4E00 to U+4E63; the page shows the 80th and the 100th (contract/openapi.yaml).
		var block strings.Builder
		block.WriteString("100 beginbfchar")
		for i := 1; i <= 100; i++ {
			fmt.Fprintf(&block, " <%04X> <%04X>", i, 0x4E00+i-1)
		}
		block.WriteString(" endbfchar")
		add("a ToUnicode CMap with 100 entries in one block", input(cjk("Adobe", "Identity", "Identity-H", block.String(), "00500064")), nil, obj{
			"document": document([]obj{letter()}, group(1, para("\u4E4F\u4E63", l))),
			"pages":    []obj{textPage(1, "text", 2, 0, 0, 0, obj{"text": "\u4E4F\u4E63", "box": l, "size": 20, "font": "SimSun"})},
			"fonts":    chinese("to_unicode"),
		})
	}

	{
		p := newPDF()
		root, _ := p.doc("", page{res: helvRes, content: "BT 3 Tr /F1 12 Tf 72 700 Td (Scan) Tj ET"})
		l := hline{h: 792, x: 72, y: 700, size: 12, asc: helvAscent, desc: helvDescent, text: "Scan", width: helvetica, font: "Helvetica"}
		line := l.line(false)
		line["invisible"] = true
		add("only invisible text: an OCR layer", input(p.bytes("/Root "+ref(root))), nil, obj{
			"document": document([]obj{letter()}, group(1, para("Scan", l.box()))),
			"pages":    []obj{textPage(1, "invisible", 4, 0, 0, 4, line)},
			"fonts":    []obj{helvFont()},
		})
	}

	{
		p := newPDF()
		root, _ := p.doc("", page{media: "0 0 595 842", content: "0 0 m 100 100 l S"})
		add("a page with only a path: no text", input(p.bytes("/Root "+ref(root))), nil, obj{
			"document": document([]obj{{"width": 595, "height": 842}}),
			"pages":    []obj{textPage(1, "none", 0, 0, 0, 0)},
			"fonts":    []obj{},
		})
	}

	{
		p := newPDF()
		form := p.stream("/Type /XObject /Subtype /Form /BBox [0 0 300 100] /Resources << "+helvRes+" >>", []byte("BT /F1 10 Tf 0 0 Td [(A) 50 (B) -400 (C)] TJ ET"))
		root, _ := p.doc("", page{res: "/XObject << /X1 " + ref(form) + " >>", content: "q 2 0 0 2 100 500 cm /X1 Do Q"})
		// In the form (ISO 32000-1 9.4.3 for TJ): A at 0, B at 0.667*10 - 0.05*10, C after B plus 0.4*10; then times 2 and shifted by 100, 500.
		ax := 0.0
		bx := ax + 6.67 - 0.5
		cx := bx + 6.67 + 4
		top, bottom := 792-(500+2*10*helvAscent), 792-(500+2*10*helvDescent)
		ab := box(100+2*ax, top, 100+2*(bx+6.67), bottom)
		cb := box(100+2*cx, top, 100+2*(cx+7.22), bottom)
		lb := box(100, top, 100+2*(cx+7.22), bottom)
		add("text in a scaled form XObject; TJ kerning keeps or splits words", input(p.bytes("/Root "+ref(root))), obj{"words": true}, obj{
			"document": document([]obj{letter()}, group(1, para("AB C", lb))),
			"pages": []obj{textPage(1, "text", 3, 0, 0, 0, obj{
				"text": "AB C", "box": lb, "size": 20, "font": "Helvetica",
				"words": []obj{{"text": "AB", "box": ab}, {"text": "C", "box": cb}},
			})},
			"fonts": []obj{helvFont()},
		})
	}

	{
		p := newPDF()
		font := "<< /Type /Font /Subtype /Type1 /BaseFont /Custom /FirstChar 65 /LastChar 67 /Widths [600 600 600] /Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding /Differences [65 /Euro /uni4E2D /g123] >> >>"
		root, _ := p.doc("", page{extra: "/Rotate 90", res: "/Font << /F1 " + font + " >>", content: "BT /F1 10 Tf 100 200 Td (ABCD) Tj ET"})
		// Unrotated (ISO 32000-1 9.6.6.1 for the widths), the glyphs run from x 100 to 100 + 3 * 6 (D is WinAnsi D past LastChar: width 0) at y 198
		// to 208; turned 90 degrees clockwise (ISO 32000-1 7.7.3.3) a point (x, y) of user space shows at (y, x).
		b := box(198, 100, 208, 118)
		add("Differences: AGL name, uniXXXX, unknown name; on a page rotated 90 degrees", input(p.bytes("/Root "+ref(root))), nil, obj{
			"document": document([]obj{{"width": 792, "height": 612}}, group(1, para("€中�D", b))),
			"pages":    []obj{textPage(1, "garbled", 4, 1, 0, 0, obj{"text": "€中�D", "box": b, "size": 10, "font": "Custom"})},
			"fonts":    []obj{{"name": "Custom", "subtype": "Type1", "embedded": false, "mapping": "encoding"}},
		})
	}

	{
		p := newPDF()
		root, _ := p.doc("", page{res: helvRes, content: "BT /F1 12 Tf 72 700 Td (One) Tj ET"}, page{res: helvRes, content: "BT /F1 12 Tf 72 700 Td (Two) Tj ET"})
		l := hline{h: 792, x: 72, y: 700, size: 12, asc: helvAscent, desc: helvDescent, text: "Two", width: helvetica, font: "Helvetica"}
		add("pages 2-5 of two pages: page 2 only, both page sizes", input(p.bytes("/Root "+ref(root))), obj{"pages": "2-5"}, obj{
			"document": document([]obj{letter(), letter()}, group(2, para("Two", l.box()))),
			"pages":    []obj{textPage(2, "text", 3, 0, 0, 0, l.line(false))},
			"fonts":    []obj{helvFont()},
		})
	}

	add("not a PDF", input([]byte("PK\x03\x04 not a pdf")), nil, obj{"problems": []string{"not_pdf"}})
	add("a header and nothing else", input([]byte("%PDF-1.7\n%%EOF\n")), nil, obj{"problems": []string{"malformed"}})
	return caseFile{Operation: "extractText", Cases: cases}
}
