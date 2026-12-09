package main

import (
	"bytes"
	"fmt"
	"regexp"
	"strconv"
)

// repairSource is a one-page file showing "Hello Repair", with the parts the cases damage: its cross-reference
// offsets, its content stream's Length, its end (contract/openapi.yaml repair).
func repairSource() []byte {
	p := newPDF()
	root, _ := p.doc("", page{res: helvRes, content: "BT /F1 12 Tf 72 700 Td (Hello Repair) Tj ET"})
	return p.bytes("/Root " + ref(root))
}

// objStmFile keeps its catalog and page tree in an object stream and has a cross-reference stream (ISO 32000-1
// 7.5.7, 7.5.8), but its startxref points nowhere: rebuilt, the objects of the object stream must be found again.
func objStmFile() []byte {
	var b bytes.Buffer
	b.WriteString("%PDF-1.7\n")
	offs := map[int]int{}
	obj := func(n int, body string) {
		offs[n] = b.Len()
		fmt.Fprintf(&b, "%d 0 obj\n%s\nendobj\n", n, body)
	}
	content := "BT /F1 12 Tf 72 700 Td (Hello Repair) Tj ET"
	obj(3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << "+helvRes+" >> /Contents 4 0 R >>")
	obj(4, fmt.Sprintf("<< /Length %d >>\nstream\n%s\nendstream", len(content), content))
	o1, o2 := "<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"
	head := fmt.Sprintf("1 0 2 %d ", len(o1)+1)
	data := head + o1 + " " + o2
	obj(5, fmt.Sprintf("<< /Type /ObjStm /N 2 /First %d /Length %d >>\nstream\n%s\nendstream", len(head), len(data), data))
	var rows bytes.Buffer
	row := func(kind byte, f2, f3 int) {
		rows.WriteByte(kind)
		rows.Write([]byte{byte(f2 >> 24), byte(f2 >> 16), byte(f2 >> 8), byte(f2)})
		rows.Write([]byte{byte(f3 >> 8), byte(f3)})
	}
	row(0, 0, 65535)
	row(2, 5, 0)
	row(2, 5, 1)
	row(1, offs[3], 0)
	row(1, offs[4], 0)
	row(1, offs[5], 0)
	row(1, b.Len(), 0)
	fmt.Fprintf(&b, "6 0 obj\n<< /Type /XRef /Size 7 /W [1 4 2] /Root 1 0 R /Length %d >>\nstream\n", rows.Len())
	b.Write(rows.Bytes())
	b.WriteString("\nendstream\nendobj\nstartxref\n9999\n%%EOF\n")
	return b.Bytes()
}

func repairCases() caseFile {
	good := repairSource()
	// Every cross-reference offset moved 7 bytes past its object (ISO 32000-1 7.5.4).
	shifted := regexp.MustCompile(`(?m)^(\d{10}) 00000 n`).ReplaceAllFunc(good, func(m []byte) []byte {
		n, _ := strconv.Atoi(string(m[:10]))
		if n == 0 {
			return m
		}
		return []byte(fmt.Sprintf("%010d 00000 n", n+7))
	})
	noXref := good[:bytes.Index(good, []byte("xref\n"))]
	content := "BT /F1 12 Tf 72 700 Td (Hello Repair) Tj ET"
	short := bytes.Replace(good, []byte(fmt.Sprintf("/Length %d", len(content))), []byte("/Length 20"), 1)
	cut := good[:bytes.Index(good, []byte(" ET\nendstream"))]
	page := func(text string) obj { return described(shown(612, 792, 0, text)) }
	return caseFile{Operation: "repair", Cases: []obj{
		{"note": "an intact file is rewritten, nothing repaired", "input": input(good), "repaired": []string{}, "file": page("Hello Repair")},
		{"note": "cross-reference offsets that miss their objects", "input": input(shifted), "repaired": []string{"xref"}, "file": page("Hello Repair")},
		{"note": "no cross-reference table, trailer or %%EOF", "input": input(noXref), "repaired": []string{"truncated", "xref"}, "file": page("Hello Repair")},
		{"note": "a content stream whose Length is too short", "input": input(short), "repaired": []string{"stream_length"}, "file": page("Hello Repair")},
		// Cut inside the content stream, before its ET: the stream keeps what is there, which still shows the text (contract/openapi.yaml).
		{"note": "a file cut inside its content stream", "input": input(cut), "repaired": []string{"stream_length", "truncated", "xref"}, "file": page("Hello Repair")},
		{"note": "an object stream behind a cross-reference stream that startxref misses", "input": input(objStmFile()), "repaired": []string{"xref"}, "file": page("Hello Repair")},
		{"note": "a header and nothing to rebuild from", "input": input([]byte("%PDF-1.7\n1 0 obj\n<< >>\nendobj\n")), "problems": []string{"malformed"}},
		{"note": "not a PDF", "input": input([]byte("nope")), "problems": []string{"not_pdf"}},
	}}
}
