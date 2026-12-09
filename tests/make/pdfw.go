package main

import (
	"bytes"
	"crypto/md5"
	"crypto/rc4"
	"encoding/hex"
	"fmt"
	"strings"
)

// pdfw writes PDF files object by object (ISO 32000-1 7.5: header, body, cross-reference table, trailer), so
// every case file is written by hand here and its expected result follows from what was written, never from a
// PDF library.
type pdfw struct {
	version string
	objs    []string
	crypt   *rc4crypt
}

func newPDF() *pdfw { return &pdfw{version: "1.7"} }

func (p *pdfw) reserve() int {
	p.objs = append(p.objs, "")
	return len(p.objs)
}

func (p *pdfw) set(n int, body string) { p.objs[n-1] = body }

func (p *pdfw) add(body string) int {
	n := p.reserve()
	p.set(n, body)
	return n
}

// stream adds a stream object with its Length (ISO 32000-1 7.3.8).
func (p *pdfw) stream(dict string, data []byte) int {
	n := p.reserve()
	p.setStream(n, dict, data)
	return n
}

func (p *pdfw) setStream(n int, dict string, data []byte) {
	if p.crypt != nil {
		data = p.crypt.apply(n, data)
	}
	p.set(n, fmt.Sprintf("<< %s /Length %d >>\nstream\n%s\nendstream", dict, len(data), data))
}

func ref(n int) string { return fmt.Sprintf("%d 0 R", n) }

// lit is a literal string, escaped (ISO 32000-1 7.3.4.2).
func lit(s string) string {
	r := strings.NewReplacer(`\`, `\\`, `(`, `\(`, `)`, `\)`)
	return "(" + r.Replace(s) + ")"
}

// utf16Text is a text string in UTF-16BE with its byte order mark, as hexadecimal (ISO 32000-1 7.9.2.2).
func utf16Text(s string) string {
	var b bytes.Buffer
	b.WriteString("FEFF")
	for _, r := range s {
		if r > 0xFFFF {
			r -= 0x10000
			fmt.Fprintf(&b, "%04X%04X", 0xD800+(r>>10), 0xDC00+(r&0x3FF))
		} else {
			fmt.Fprintf(&b, "%04X", r)
		}
	}
	return "<" + b.String() + ">"
}

// bytes writes the file (ISO 32000-1 7.5); trailer holds the trailer's entries besides Size.
func (p *pdfw) bytes(trailer string) []byte {
	var b bytes.Buffer
	fmt.Fprintf(&b, "%%PDF-%s\n%%\xe2\xe3\xcf\xd3\n", p.version)
	offsets := make([]int, len(p.objs))
	for i, o := range p.objs {
		offsets[i] = b.Len()
		fmt.Fprintf(&b, "%d 0 obj\n%s\nendobj\n", i+1, o)
	}
	xref := b.Len()
	fmt.Fprintf(&b, "xref\n0 %d\n0000000000 65535 f\r\n", len(p.objs)+1)
	for _, off := range offsets {
		fmt.Fprintf(&b, "%010d 00000 n\r\n", off)
	}
	fmt.Fprintf(&b, "trailer\n<< /Size %d %s >>\nstartxref\n%d\n%%%%EOF\n", len(p.objs)+1, trailer, xref)
	return b.Bytes()
}

// compressedBytes writes the file with every object that is not a stream in one object stream, unfiltered, and a
// cross-reference stream (ISO 32000-1 7.5.7, 7.5.8; PDF 1.5): readers decode those objects only from the stream.
func (p *pdfw) compressedBytes(trailer string) []byte {
	var b bytes.Buffer
	fmt.Fprintf(&b, "%%PDF-1.5\n%%\xe2\xe3\xcf\xd3\n")
	n := len(p.objs)
	stm, xrefObj := n+1, n+2
	type entry struct{ kind, a, b int }
	entries := make([]entry, n+3)
	entries[0] = entry{0, 0, 65535}
	var header, body bytes.Buffer
	idx := 0
	for i, o := range p.objs {
		if strings.Contains(o, "\nstream\n") {
			entries[i+1] = entry{1, b.Len(), 0}
			fmt.Fprintf(&b, "%d 0 obj\n%s\nendobj\n", i+1, o)
			continue
		}
		fmt.Fprintf(&header, "%d %d ", i+1, body.Len())
		body.WriteString(o + "\n")
		entries[i+1] = entry{2, stm, idx}
		idx++
	}
	entries[stm] = entry{1, b.Len(), 0}
	fmt.Fprintf(&b, "%d 0 obj\n<< /Type /ObjStm /N %d /First %d /Length %d >>\nstream\n%s%s\nendstream\nendobj\n",
		stm, idx, header.Len(), header.Len()+body.Len(), header.Bytes(), body.Bytes())
	entries[xrefObj] = entry{1, b.Len(), 0}
	var rows bytes.Buffer
	for _, e := range entries {
		rows.Write([]byte{byte(e.kind), byte(e.a >> 24), byte(e.a >> 16), byte(e.a >> 8), byte(e.a), byte(e.b >> 8), byte(e.b)})
	}
	at := b.Len()
	fmt.Fprintf(&b, "%d 0 obj\n<< /Type /XRef /Size %d /W [1 4 2] %s /Length %d >>\nstream\n%s\nendstream\nendobj\nstartxref\n%d\n%%%%EOF\n",
		xrefObj, len(entries), trailer, rows.Len(), rows.Bytes(), at)
	return b.Bytes()
}

type page struct {
	media   string
	extra   string
	res     string
	content string
}

// doc writes a catalog, a page tree and the pages (ISO 32000-1 7.7.2, 7.7.3); catalog holds more catalog entries.
func (p *pdfw) doc(catalog string, pages ...page) (root int, pageRefs []int) {
	root = p.reserve()
	tree := p.reserve()
	kids := []string{}
	for range pages {
		n := p.reserve()
		pageRefs = append(pageRefs, n)
		kids = append(kids, ref(n))
	}
	for i, pg := range pages {
		media := pg.media
		if media == "" {
			media = "0 0 612 792"
		}
		c := p.stream("", []byte(pg.content))
		p.set(pageRefs[i], fmt.Sprintf("<< /Type /Page /Parent %s /MediaBox [%s] /Resources << %s >> /Contents %s %s >>", ref(tree), media, pg.res, ref(c), pg.extra))
	}
	p.set(tree, fmt.Sprintf("<< /Type /Pages /Kids [%s] /Count %d >>", strings.Join(kids, " "), len(pages)))
	p.set(root, fmt.Sprintf("<< /Type /Catalog /Pages %s %s >>", ref(tree), catalog))
	return root, pageRefs
}

// rc4crypt is the standard security handler, revision 3, 128-bit RC4 (ISO 32000-1 7.6.3.3 algorithms 2, 3, 5
// and 7.6.2 algorithm 1), with a fixed file ID so the output is the same every run.
type rc4crypt struct {
	key []byte
	O   []byte
	U   []byte
	P   int32
	ID  []byte
}

var pad = []byte{
	0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
	0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
}

func padded(pw string) []byte { return append([]byte(pw), pad...)[:32] }

func newRC4(user, owner string, perms int32) *rc4crypt {
	c := &rc4crypt{P: perms, ID: []byte("0123456789abcdef")}
	// ISO 32000-1 7.6.3.4 algorithm 3: O from the owner password.
	h := md5.Sum(padded(owner))
	ok := h[:]
	for range 50 {
		s := md5.Sum(ok)
		ok = s[:]
	}
	o := padded(user)
	for i := range 20 {
		k := make([]byte, 16)
		for j := range k {
			k[j] = ok[j] ^ byte(i)
		}
		ci, _ := rc4.NewCipher(k)
		ci.XORKeyStream(o, o)
	}
	c.O = o
	// ISO 32000-1 7.6.3.3 algorithm 2: the file key.
	m := md5.New()
	m.Write(padded(user))
	m.Write(c.O)
	m.Write([]byte{byte(perms), byte(perms >> 8), byte(perms >> 16), byte(perms >> 24)})
	m.Write(c.ID)
	key := m.Sum(nil)
	for range 50 {
		s := md5.Sum(key[:16])
		key = s[:]
	}
	c.key = key[:16]
	// ISO 32000-1 7.6.3.4 algorithm 5: U.
	m = md5.New()
	m.Write(pad)
	m.Write(c.ID)
	u := m.Sum(nil)
	for i := range 20 {
		k := make([]byte, 16)
		for j := range k {
			k[j] = c.key[j] ^ byte(i)
		}
		ci, _ := rc4.NewCipher(k)
		ci.XORKeyStream(u, u)
	}
	c.U = append(u, make([]byte, 16)...)
	return c
}

// apply is ISO 32000-1 7.6.2 algorithm 1: RC4 with the file key extended by the object number and generation 0.
func (c *rc4crypt) apply(obj int, data []byte) []byte {
	k := append(append([]byte(nil), c.key...), byte(obj), byte(obj>>8), byte(obj>>16), 0, 0)
	s := md5.Sum(k)
	ci, _ := rc4.NewCipher(s[:min(len(k), 16)])
	out := make([]byte, len(data))
	ci.XORKeyStream(out, data)
	return out
}

func (c *rc4crypt) str(obj int, s string) string {
	return "<" + hex.EncodeToString(c.apply(obj, []byte(s))) + ">"
}

func (c *rc4crypt) dict() string {
	return fmt.Sprintf("<< /Filter /Standard /V 2 /R 3 /Length 128 /O <%x> /U <%x> /P %d >>", c.O, c.U, c.P)
}

func (c *rc4crypt) trailerID() string {
	return fmt.Sprintf("/ID [<%x> <%x>]", c.ID, c.ID)
}
