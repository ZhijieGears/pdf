package ops

import (
	"encoding/binary"
	"errors"
	"sort"
)

// CMaps reads the raw file adobe-cmaps (its layout in data/cmaps.go) in place: the predefined CMaps of ISO 32000-1
// table 118 and the CID to Unicode maps of the Adobe-GB1, Adobe-CNS1, Adobe-Japan1 and Adobe-Korea1 collections
// (9.10.2). Loading reads only the directory; lookups are binary searches in the file's bytes.
type CMaps struct {
	b      []byte
	tables map[string]cmapTable
}

type cmapTable struct {
	kind, wmode byte
	ordering    string
	codespace   []codeRange
	off, n      int
}

var errCMaps = errors.New("adobe-cmaps: not the layout of data/cmaps.go")

func LoadCMaps(b []byte) (*CMaps, error) {
	le := binary.LittleEndian
	if len(b) < 12 || string(b[:8]) != "PDFCMAPS" {
		return nil, errCMaps
	}
	c := &CMaps{b: b, tables: map[string]cmapTable{}}
	count := int(le.Uint32(b[8:]))
	p := 12
	str := func() (string, bool) {
		if p >= len(b) || p+1+int(b[p]) > len(b) {
			return "", false
		}
		s := string(b[p+1 : p+1+int(b[p])])
		p += 1 + int(b[p])
		return s, true
	}
	for range count {
		name, ok := str()
		if !ok || p+2 > len(b) {
			return nil, errCMaps
		}
		t := cmapTable{kind: b[p], wmode: b[p+1]}
		p += 2
		if t.ordering, ok = str(); !ok || p+12 > len(b) {
			return nil, errCMaps
		}
		off, ncs, n := int(le.Uint32(b[p:])), int(le.Uint32(b[p+4:])), int(le.Uint32(b[p+8:]))
		p += 12
		width := 16
		if t.kind == 1 {
			width = 12
		}
		if off+ncs*12+n*width > len(b) {
			return nil, errCMaps
		}
		for i := range ncs {
			q := off + i*12
			t.codespace = append(t.codespace, codeRange{int(le.Uint32(b[q:])), le.Uint32(b[q+4:]), le.Uint32(b[q+8:])})
		}
		t.off, t.n = off+ncs*12, n
		c.tables[name] = t
	}
	return c, nil
}

// cid gives the CID of a code of n bytes in a predefined CMap; codes in no range are not mapped (ISO 32000-1
// 9.7.6.3 gives them the notdef glyph).
func (c *CMaps) cid(t cmapTable, code uint32, n int) (uint32, bool) {
	le := binary.LittleEndian
	key := uint64(n)<<32 | uint64(code) //nolint:gosec // n is 1 to 4
	i := sort.Search(t.n, func(i int) bool {
		q := t.off + i*16
		return uint64(le.Uint32(c.b[q:]))<<32|uint64(le.Uint32(c.b[q+8:])) >= key
	})
	if i == t.n {
		return 0, false
	}
	q := t.off + i*16
	if le.Uint32(c.b[q:]) != uint32(n) || le.Uint32(c.b[q+4:]) > code { //nolint:gosec // n is 1 to 4
		return 0, false
	}
	return le.Uint32(c.b[q+12:]) + code - le.Uint32(c.b[q+4:]), true
}

// unicode gives the code point of a CID of a collection (ISO 32000-1 9.10.2 steps b to e).
func (c *CMaps) unicode(t cmapTable, cid uint32) (rune, bool) {
	le := binary.LittleEndian
	i := sort.Search(t.n, func(i int) bool { return le.Uint32(c.b[t.off+i*12+4:]) >= cid })
	if i == t.n {
		return 0, false
	}
	q := t.off + i*12
	if le.Uint32(c.b[q:]) > cid {
		return 0, false
	}
	return rune(le.Uint32(c.b[q+8:]) + cid - le.Uint32(c.b[q:])), true //nolint:gosec // code points fit a rune
}

// collection is the CID to Unicode table of an ordering, nil when the file has none (contract/openapi.yaml).
func (c *CMaps) collection(ordering string) *cmapTable {
	if c == nil {
		return nil
	}
	if t, ok := c.tables["Adobe-"+ordering]; ok && t.kind == 1 {
		return &t
	}
	return nil
}

func (c *CMaps) predefined(name string) (cmapTable, bool) {
	if c == nil {
		return cmapTable{}, false
	}
	t, ok := c.tables[name]
	return t, ok && t.kind == 0
}
