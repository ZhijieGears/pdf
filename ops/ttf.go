package ops

import (
	"bytes"
	"encoding/binary"
	"errors"
	"slices"
	"sort"
)

// TTF reads a TrueType font (the OpenType specification 1.9, https://learn.microsoft.com/typography/opentype/spec/)
// in place: the tables it needs to map characters to glyphs, measure them and cut a subset to embed (ISO 32000-1
// 9.9, FontFile2). Loading reads only the table directory and the cmap subtable; nothing is built per glyph.
type TTF struct {
	b               []byte
	tables          map[string][]byte
	cmap            []byte // format 4 or 12 subtable (OpenType 1.9)
	cmap12          bool
	numGlyphs       int
	numHMetrics     int
	UnitsPerEm      float64
	Ascent, Descent float64 // hhea, in units of 1/1000 em (PDF glyph space) (OpenType 1.9)
	CapHeight       float64
	BBox            [4]float64
	PostScriptName  string
	longLoca        bool
}

var errTTF = errors.New("not a TrueType font the Gear can embed")

func LoadTTF(b []byte) (*TTF, error) {
	be := binary.BigEndian
	if len(b) < 12 || (be.Uint32(b) != 0x00010000 && string(b[:4]) != "true") {
		return nil, errTTF
	}
	f := &TTF{b: b, tables: map[string][]byte{}}
	n := int(be.Uint16(b[4:]))
	for i := range n {
		p := 12 + 16*i
		if p+16 > len(b) {
			return nil, errTTF
		}
		off, length := int(be.Uint32(b[p+8:])), int(be.Uint32(b[p+12:]))
		if off < 0 || length < 0 || off+length > len(b) {
			return nil, errTTF
		}
		f.tables[string(b[p:p+4])] = b[off : off+length]
	}
	for _, t := range []string{"head", "hhea", "maxp", "hmtx", "loca", "glyf", "cmap"} {
		if f.tables[t] == nil {
			return nil, errTTF
		}
	}
	head, hhea := f.tables["head"], f.tables["hhea"]
	if len(head) < 54 || len(hhea) < 36 || len(f.tables["maxp"]) < 6 {
		return nil, errTTF
	}
	f.UnitsPerEm = float64(be.Uint16(head[18:]))
	if f.UnitsPerEm == 0 {
		return nil, errTTF
	}
	em := func(v int16) float64 { return float64(v) * 1000 / f.UnitsPerEm }
	f.BBox = [4]float64{em(int16(be.Uint16(head[36:]))), em(int16(be.Uint16(head[38:]))), em(int16(be.Uint16(head[40:]))), em(int16(be.Uint16(head[42:])))} //nolint:gosec // signed FWORDs
	f.longLoca = be.Uint16(head[50:]) == 1
	f.Ascent, f.Descent = em(int16(be.Uint16(hhea[4:]))), em(int16(be.Uint16(hhea[6:]))) //nolint:gosec // signed FWORDs
	f.numHMetrics = int(be.Uint16(hhea[34:]))
	f.numGlyphs = int(be.Uint16(f.tables["maxp"][4:]))
	f.CapHeight = f.Ascent
	if os2 := f.tables["OS/2"]; len(os2) >= 90 && be.Uint16(os2) >= 2 {
		f.CapHeight = em(int16(be.Uint16(os2[88:]))) //nolint:gosec // signed FWORD
	}
	f.PostScriptName = f.name(6)
	if err := f.pickCmap(); err != nil {
		return nil, err
	}
	return f, nil
}

// name is a name record of the name table, platform 3 (Windows, UTF-16BE) or 1 (Macintosh, Roman) (OpenType 1.9).
func (f *TTF) name(id uint16) string {
	be := binary.BigEndian
	t := f.tables["name"]
	if len(t) < 6 {
		return ""
	}
	count, strOff := int(be.Uint16(t[2:])), int(be.Uint16(t[4:]))
	for i := range count {
		p := 6 + 12*i
		if p+12 > len(t) {
			break
		}
		plat, nid := be.Uint16(t[p:]), be.Uint16(t[p+6:])
		length, off := int(be.Uint16(t[p+8:])), int(be.Uint16(t[p+10:]))
		if nid != id || strOff+off+length > len(t) {
			continue
		}
		s := t[strOff+off : strOff+off+length]
		switch plat {
		case 3:
			var r []rune
			for k := 0; k+1 < len(s); k += 2 {
				r = append(r, rune(be.Uint16(s[k:])))
			}
			return string(r)
		case 1:
			return string(s)
		}
	}
	return ""
}

// pickCmap takes the Unicode subtable: format 12 (full repertoire) before format 4 (BMP), platform 3 or 0 (OpenType 1.9).
func (f *TTF) pickCmap() error {
	be := binary.BigEndian
	t := f.tables["cmap"]
	if len(t) < 4 {
		return errTTF
	}
	var best []byte
	for i := range int(be.Uint16(t[2:])) {
		p := 4 + 8*i
		if p+8 > len(t) {
			break
		}
		plat, enc, off := be.Uint16(t[p:]), be.Uint16(t[p+2:]), int(be.Uint32(t[p+4:]))
		if off+4 > len(t) || (plat != 0 && (plat != 3 || (enc != 1 && enc != 10))) {
			continue
		}
		sub := t[off:]
		switch be.Uint16(sub) {
		case 12:
			f.cmap, f.cmap12 = sub, true
			return nil
		case 4:
			best = sub
		}
	}
	if best == nil {
		return errTTF
	}
	f.cmap = best
	return nil
}

// GlyphOf maps a character to its glyph (cmap formats 4 and 12); 0 is .notdef, a character the font lacks (OpenType 1.9).
func (f *TTF) GlyphOf(r rune) uint16 {
	be := binary.BigEndian
	c := f.cmap
	if f.cmap12 {
		if len(c) < 16 {
			return 0
		}
		n := int(be.Uint32(c[12:]))
		if 16+n*12 > len(c) {
			return 0
		}
		i := sort.Search(n, func(i int) bool { return rune(be.Uint32(c[16+i*12+4:])) >= r }) //nolint:gosec // code points
		if i == n || rune(be.Uint32(c[16+i*12:])) > r {                                      //nolint:gosec // code points
			return 0
		}
		return uint16(be.Uint32(c[16+i*12+8:]) + uint32(r) - be.Uint32(c[16+i*12:])) //nolint:gosec // glyph ids are 16 bits
	}
	if r > 0xFFFF || len(c) < 14 {
		return 0
	}
	segs := int(be.Uint16(c[6:])) / 2
	if 16+segs*8 > len(c) {
		return 0
	}
	ends, starts, deltas, offs := 14, 16+segs*2, 16+segs*4, 16+segs*6
	i := sort.Search(segs, func(i int) bool { return rune(be.Uint16(c[ends+i*2:])) >= r })
	if i == segs || rune(be.Uint16(c[starts+i*2:])) > r {
		return 0
	}
	delta, ro := be.Uint16(c[deltas+i*2:]), int(be.Uint16(c[offs+i*2:]))
	if ro == 0 {
		return uint16(r) + delta //nolint:gosec // modulo 65536 (cmap format 4)
	}
	p := offs + i*2 + ro + 2*int(r-rune(be.Uint16(c[starts+i*2:])))
	if p+2 > len(c) {
		return 0
	}
	g := be.Uint16(c[p:])
	if g == 0 {
		return 0
	}
	return g + delta
}

// Advance is a glyph's advance width in units of 1/1000 em (OpenType 1.9).
func (f *TTF) Advance(g uint16) float64 {
	h := f.tables["hmtx"]
	i := min(int(g), f.numHMetrics-1)
	if i < 0 || 4*i+2 > len(h) {
		return 0
	}
	return float64(binary.BigEndian.Uint16(h[4*i:])) * 1000 / f.UnitsPerEm
}

func (f *TTF) glyph(g uint16) []byte {
	be := binary.BigEndian
	loca, glyf := f.tables["loca"], f.tables["glyf"]
	var a, b int
	if f.longLoca {
		if 4*int(g)+8 > len(loca) {
			return nil
		}
		a, b = int(be.Uint32(loca[4*int(g):])), int(be.Uint32(loca[4*int(g)+4:]))
	} else {
		if 2*int(g)+4 > len(loca) {
			return nil
		}
		a, b = 2*int(be.Uint16(loca[2*int(g):])), 2*int(be.Uint16(loca[2*int(g)+2:]))
	}
	if a > b || b > len(glyf) {
		return nil
	}
	return glyf[a:b]
}

// components walks a composite glyph's component records (the glyf table, composite glyph description) and
// calls f with the offset of each component's glyph index (OpenType 1.9).
func components(g []byte, f func(at int)) {
	be := binary.BigEndian
	if len(g) < 10 || int16(be.Uint16(g)) >= 0 { //nolint:gosec // numberOfContours is signed
		return
	}
	for p := 10; p+4 <= len(g); {
		flags := be.Uint16(g[p:])
		f(p + 2)
		p += 4
		if flags&0x0001 != 0 { // ARG_1_AND_2_ARE_WORDS (OpenType 1.9)
			p += 4
		} else {
			p += 2
		}
		switch {
		case flags&0x0008 != 0: // WE_HAVE_A_SCALE (OpenType 1.9)
			p += 2
		case flags&0x0040 != 0: // WE_HAVE_AN_X_AND_Y_SCALE (OpenType 1.9)
			p += 4
		case flags&0x0080 != 0: // WE_HAVE_A_TWO_BY_TWO (OpenType 1.9)
			p += 8
		}
		if flags&0x0020 == 0 { // MORE_COMPONENTS (OpenType 1.9)
			return
		}
	}
}

// Subset writes a TrueType font with .notdef and the glyphs given, and the components of composite ones, as
// glyphs 0, 1, 2… in that order (the tables ISO 32000-1 9.9 table 126 lists for FontFile2: head, hhea, loca,
// maxp, cvt, prep, glyf, hmtx, fpgm). It returns the new index of each glyph given.
func (f *TTF) Subset(glyphs []uint16) ([]byte, map[uint16]uint16) {
	be := binary.BigEndian
	order := []uint16{0}
	index := map[uint16]uint16{0: 0}
	var add func(g uint16, depth int)
	add = func(g uint16, depth int) {
		if _, ok := index[g]; ok || int(g) >= f.numGlyphs || depth > 8 {
			return
		}
		index[g] = uint16(len(order)) //nolint:gosec // at most 65536 glyphs
		order = append(order, g)
		components(f.glyph(g), func(at int) { add(be.Uint16(f.glyph(g)[at:]), depth+1) })
	}
	for _, g := range glyphs {
		add(g, 0)
	}
	var glyf, loca, hmtx bytes.Buffer
	for _, g := range order {
		loca.Write(be.AppendUint32(nil, uint32(glyf.Len()))) //nolint:gosec // the subset is small
		data := slices.Clone(f.glyph(g))
		components(data, func(at int) { be.PutUint16(data[at:], index[be.Uint16(data[at:])]) })
		glyf.Write(data)
		for glyf.Len()%4 != 0 {
			glyf.WriteByte(0)
		}
		h := f.tables["hmtx"]
		i := min(int(g), f.numHMetrics-1)
		hmtx.Write(h[4*i : 4*i+2])
		lsb := []byte{0, 0}
		if 4*i+4 <= len(h) {
			lsb = h[4*i+2 : 4*i+4]
		}
		if int(g) >= f.numHMetrics {
			if p := 4*f.numHMetrics + 2*(int(g)-f.numHMetrics); p+2 <= len(h) {
				lsb = h[p : p+2]
			}
		}
		hmtx.Write(lsb)
	}
	loca.Write(be.AppendUint32(nil, uint32(glyf.Len()))) //nolint:gosec // the subset is small
	head := slices.Clone(f.tables["head"])
	be.PutUint32(head[8:], 0) // checkSumAdjustment, set below (OpenType 1.9)
	be.PutUint16(head[50:], 1)
	hhea := slices.Clone(f.tables["hhea"])
	be.PutUint16(hhea[34:], uint16(len(order))) //nolint:gosec // at most 65536 glyphs
	maxp := slices.Clone(f.tables["maxp"])
	be.PutUint16(maxp[4:], uint16(len(order))) //nolint:gosec // at most 65536 glyphs
	tables := map[string][]byte{"head": head, "hhea": hhea, "maxp": maxp, "hmtx": hmtx.Bytes(), "loca": loca.Bytes(), "glyf": glyf.Bytes()}
	for _, t := range []string{"cvt ", "fpgm", "prep"} {
		if f.tables[t] != nil {
			tables[t] = f.tables[t]
		}
	}
	out, at := writeSFNT(tables)
	sum := uint32(0)
	for i := 0; i+4 <= len(out); i += 4 {
		sum += be.Uint32(out[i:])
	}
	be.PutUint32(out[at["head"]+8:], 0xB1B0AFBA-sum)
	return out, index
}

// SubsetSimple writes a subset for a simple TrueType font with a non-symbolic encoding (ISO 32000-1 9.6.6.4): the
// glyphs of the characters given, with a cmap table (platform 3, encoding 1, format 4) mapping each character to
// its glyph, as ISO 19005-2 6.2.11.6 requires of non-symbolic TrueType fonts. It returns each character's glyph's
// advance width in units of 1/1000 em.
func (f *TTF) SubsetSimple(runes []rune) ([]byte, map[rune]float64) {
	runes = slices.Clone(runes)
	slices.Sort(runes)
	runes = slices.Compact(runes)
	var keys []uint16
	var keep []rune
	for _, r := range runes {
		if f.GlyphOf(r) != 0 && r <= 0xFFFF {
			keys = append(keys, uint16(r)) //nolint:gosec // BMP characters
			keep = append(keep, r)
		}
	}
	program, widths := f.subsetMapped(keys, keep, 1)
	out := map[rune]float64{}
	for i, r := range keep {
		out[r] = widths[i]
	}
	return program, out
}

// SubsetSymbolic writes a subset for a simple TrueType font flagged symbolic, with no Encoding (ISO 32000-1
// 9.6.6.4): its only cmap table is (3, 0), mapping each code c of the font to the glyph of its character at
// 0xF000 + c, as ISO 19005-1 6.3.7 and ISO 19005-2 6.2.11.6 require of symbolic TrueType fonts. codes are sorted;
// it returns the advance width of each code's glyph in units of 1/1000 em.
func (f *TTF) SubsetSymbolic(codes []byte, runes []rune) ([]byte, []float64) {
	keys := make([]uint16, len(codes))
	for i, c := range codes {
		keys[i] = 0xF000 + uint16(c)
	}
	return f.subsetMapped(keys, runes, 0)
}

// subsetMapped writes the subset of the glyphs of runes with a cmap table (platform 3, the encoding given, format
// 4) mapping keys[i], sorted, to the glyph of runes[i] (the OpenType specification, cmap) (OpenType 1.9). It
// returns each glyph's advance width.
func (f *TTF) subsetMapped(keys []uint16, runes []rune, encoding uint16) ([]byte, []float64) {
	be := binary.BigEndian
	glyphs := make([]uint16, len(runes))
	for i, r := range runes {
		glyphs[i] = f.GlyphOf(r)
	}
	program, index := f.Subset(glyphs)
	widths := make([]float64, len(keys))
	// one segment per key and the closing 0xFFFF segment (OpenType 1.9)
	segs := len(keys) + 1
	var sub []byte
	sub = be.AppendUint16(sub, 4)
	sub = be.AppendUint16(sub, uint16(16+segs*8)) //nolint:gosec // at most 256 characters of a simple font
	sub = be.AppendUint16(sub, 0)
	sub = be.AppendUint16(sub, uint16(segs*2)) //nolint:gosec // small
	es := 0
	for 1<<(es+1) <= segs {
		es++
	}
	sub = be.AppendUint16(sub, uint16(2<<es))
	sub = be.AppendUint16(sub, uint16(es))
	sub = be.AppendUint16(sub, uint16(2*segs-2<<es)) //nolint:gosec // small
	for _, k := range keys {
		sub = be.AppendUint16(sub, k)
	}
	sub = be.AppendUint16(sub, 0xFFFF)
	sub = be.AppendUint16(sub, 0)
	for _, k := range keys {
		sub = be.AppendUint16(sub, k)
	}
	sub = be.AppendUint16(sub, 0xFFFF)
	for i, k := range keys {
		sub = be.AppendUint16(sub, index[glyphs[i]]-k) // idDelta, modulo 65536 (OpenType 1.9)
		widths[i] = f.Advance(glyphs[i])
	}
	sub = be.AppendUint16(sub, 1)
	for range segs {
		sub = be.AppendUint16(sub, 0)
	}
	cmap := be.AppendUint16(nil, 0)
	cmap = be.AppendUint16(cmap, 1)
	cmap = be.AppendUint16(cmap, 3)
	cmap = be.AppendUint16(cmap, encoding)
	cmap = be.AppendUint32(cmap, 12)
	cmap = append(cmap, sub...)
	return addTable(program, "cmap", cmap), widths
}

// addTable writes a font again with one more table (OpenType 1.9).
func addTable(font []byte, tag string, data []byte) []byte {
	be := binary.BigEndian
	tables := map[string][]byte{tag: data}
	n := int(be.Uint16(font[4:]))
	for i := range n {
		p := 12 + 16*i
		off, length := int(be.Uint32(font[p+8:])), int(be.Uint32(font[p+12:]))
		tables[string(font[p:p+4])] = font[off : off+length]
	}
	head := slices.Clone(tables["head"])
	be.PutUint32(head[8:], 0)
	tables["head"] = head
	out, at := writeSFNT(tables)
	sum := uint32(0)
	for i := 0; i+4 <= len(out); i += 4 {
		sum += be.Uint32(out[i:])
	}
	be.PutUint32(out[at["head"]+8:], 0xB1B0AFBA-sum)
	return out
}

// writeSFNT writes the tables with their directory, each on a four-byte boundary with its checksum (OpenType
// specification, font file organization) (OpenType 1.9).
func writeSFNT(tables map[string][]byte) ([]byte, map[string]int) {
	be := binary.BigEndian
	tags := make([]string, 0, len(tables))
	for t := range tables {
		tags = append(tags, t)
	}
	slices.Sort(tags)
	n := len(tags)
	es := 0
	for 1<<(es+1) <= n {
		es++
	}
	out := be.AppendUint32(nil, 0x00010000)
	out = be.AppendUint16(out, uint16(n)) //nolint:gosec // ten tables
	out = be.AppendUint16(out, uint16(16<<es))
	out = be.AppendUint16(out, uint16(es))
	out = be.AppendUint16(out, uint16(16*n-16<<es)) //nolint:gosec // small
	off := 12 + 16*n
	at := map[string]int{}
	var body []byte
	for _, t := range tags {
		data := tables[t]
		sum := uint32(0)
		padded := append(slices.Clone(data), make([]byte, (4-len(data)%4)%4)...)
		for i := 0; i < len(padded); i += 4 {
			sum += be.Uint32(padded[i:])
		}
		at[t] = off + len(body)
		out = append(out, t...)
		out = be.AppendUint32(out, sum)
		out = be.AppendUint32(out, uint32(off+len(body))) //nolint:gosec // small
		out = be.AppendUint32(out, uint32(len(data)))     //nolint:gosec // small
		body = append(body, padded...)
	}
	return append(out, body...), at
}
