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
	objs    []string // object n is objs[n-1]; "" until set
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

// stream adds a stream object with its Length; dict is the dictionary's entries without the brackets.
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

// bytes writes the file; trailer holds the trailer's entries besides Size.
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

// page is one page to write.
type page struct {
	media   string // MediaBox entries, default "0 0 612 792"
	extra   string // more page dictionary entries (CropBox, Rotate, Annots)
	res     string // Resources entries
	content string
}

// doc writes a catalog, a page tree and the pages; catalog holds more catalog entries. It returns the writer
// so callers can add objects and the trailer.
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

var pad = []byte{0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
	0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A}

func padded(pw string) []byte { return append([]byte(pw), pad...)[:32] }

func newRC4(user, owner string, perms int32) *rc4crypt {
	c := &rc4crypt{P: perms, ID: []byte("0123456789abcdef")}
	// Algorithm 3: O from the owner password.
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
	// Algorithm 2: the file key.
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
	// Algorithm 5: U.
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

// apply is algorithm 1: RC4 with the file key extended by the object number and generation 0.
func (c *rc4crypt) apply(obj int, data []byte) []byte {
	k := append(append([]byte(nil), c.key...), byte(obj), byte(obj>>8), byte(obj>>16), 0, 0)
	s := md5.Sum(k)
	ci, _ := rc4.NewCipher(s[:min(len(k), 16)])
	out := make([]byte, len(data))
	ci.XORKeyStream(out, data)
	return out
}

// str is an encrypted hexadecimal string in object obj.
func (c *rc4crypt) str(obj int, s string) string {
	return "<" + hex.EncodeToString(c.apply(obj, []byte(s))) + ">"
}

func (c *rc4crypt) dict() string {
	return fmt.Sprintf("<< /Filter /Standard /V 2 /R 3 /Length 128 /O <%x> /U <%x> /P %d >>", c.O, c.U, c.P)
}

func (c *rc4crypt) trailerID() string {
	return fmt.Sprintf("/ID [<%x> <%x>]", c.ID, c.ID)
}
