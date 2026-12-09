package ops

// cmap is a CMap (Adobe Technical Note #5014, #5099; ISO 32000-1 9.7.5, 9.10.3): code space ranges and the
// mappings of a ToUnicode CMap (bfchar, bfrange) or of an embedded encoding CMap (cidchar, cidrange).
type cmap struct {
	codespace []codeRange
	single    map[uint64]string
	ranges    []uniRange
	cids      map[uint64]uint32
	cidRanges []cidRange
}

type uniRange struct {
	n      int
	lo, hi uint32
	base   []byte
	list   []string
}

type cidRange struct {
	n      int
	lo, hi uint32
	cid    uint32
}

const cmapMaxEntries = 1 << 20

func codeOf(b []byte) (uint32, int) {
	var v uint32
	for _, c := range b[:min(len(b), 4)] {
		v = v<<8 | uint32(c)
	}
	return v, min(len(b), 4)
}

func parseCMap(b []byte) *cmap {
	cm := &cmap{single: map[uint64]string{}, cids: map[uint64]uint32{}}
	entries := 0
	eachOpMax(b, cmapArgs, func(op string, a []tok) bool {
		switch op {
		case "endcodespacerange":
			for i := 0; i+1 < len(a); i += 2 {
				if a[i].kind != tokString || a[i+1].kind != tokString || len(a[i].str) == 0 {
					continue
				}
				lo, n := codeOf(a[i].str)
				hi, _ := codeOf(a[i+1].str)
				cm.codespace = append(cm.codespace, codeRange{n, lo, hi})
			}
		case "endbfchar":
			for i := 0; i+1 < len(a) && entries < cmapMaxEntries; i += 2 {
				if a[i].kind != tokString || len(a[i].str) == 0 {
					continue
				}
				c, n := codeOf(a[i].str)
				if a[i+1].kind == tokString {
					cm.single[cmKey(n, c)] = utf16BE(a[i+1].str)
				} else if s, ok := glyphRunes(a[i+1].name()); ok && a[i+1].kind == tokName {
					cm.single[cmKey(n, c)] = s
				}
				entries++
			}
		case "endbfrange":
			for i := 0; i+2 < len(a) && entries < cmapMaxEntries; i += 3 {
				if a[i].kind != tokString || a[i+1].kind != tokString || len(a[i].str) == 0 {
					continue
				}
				lo, n := codeOf(a[i].str)
				hi, _ := codeOf(a[i+1].str)
				if hi < lo || hi-lo > 65535 {
					continue
				}
				r := uniRange{n: n, lo: lo, hi: hi}
				switch a[i+2].kind { //nolint:exhaustive // a bfrange destination is a string or an array (Adobe CMap and CIDFont Files Specification (1996))
				case tokString:
					r.base = a[i+2].str
				case tokArray:
					for _, t := range a[i+2].arr {
						r.list = append(r.list, utf16BE(t.str))
					}
				default:
					continue
				}
				cm.ranges = append(cm.ranges, r)
				entries++
			}
		case "endcidchar":
			for i := 0; i+1 < len(a) && entries < cmapMaxEntries; i += 2 {
				if a[i].kind != tokString || a[i+1].kind != tokNumber || len(a[i].str) == 0 {
					continue
				}
				c, n := codeOf(a[i].str)
				cm.cids[cmKey(n, c)] = uint32(a[i+1].num)
				entries++
			}
		case "endcidrange":
			for i := 0; i+2 < len(a) && entries < cmapMaxEntries; i += 3 {
				if a[i].kind != tokString || a[i+1].kind != tokString || a[i+2].kind != tokNumber || len(a[i].str) == 0 {
					continue
				}
				lo, n := codeOf(a[i].str)
				hi, _ := codeOf(a[i+1].str)
				if hi >= lo {
					cm.cidRanges = append(cm.cidRanges, cidRange{n, lo, hi, uint32(a[i+2].num)})
				}
				entries++
			}
		}
		return true
	})
	return cm
}

func (cm *cmap) lookup(code uint32, n int) (string, bool) {
	if s, ok := cm.single[cmKey(n, code)]; ok {
		return s, true
	}
	// Later ranges win where ranges overlap, as a reader applying them in order would (Adobe CMap and CIDFont Files Specification (1996)).
	for i := len(cm.ranges) - 1; i >= 0; i-- {
		r := cm.ranges[i]
		if r.n != n || code < r.lo || code > r.hi {
			continue
		}
		off := code - r.lo
		if r.list != nil {
			if int(off) < len(r.list) {
				return r.list[off], true
			}
			return "", false
		}
		if len(r.base) == 0 {
			return "", false
		}
		// The last byte steps with the code, carrying into the byte before it (Adobe CMap and CIDFont Files Specification (1996), bfrange).
		b := append([]byte(nil), r.base...)
		v := uint32(b[len(b)-1]) + off
		b[len(b)-1] = low8(v)
		if v > 0xFF && len(b) >= 2 {
			b[len(b)-2] += low8(v >> 8)
		}
		return utf16BE(b), true
	}
	return "", false
}

func (cm *cmap) cid(code uint32, n int) (uint32, bool) {
	if c, ok := cm.cids[cmKey(n, code)]; ok {
		return c, true
	}
	for i := len(cm.cidRanges) - 1; i >= 0; i-- {
		r := cm.cidRanges[i]
		if r.n == n && code >= r.lo && code <= r.hi {
			return r.cid + code - r.lo, true
		}
	}
	return 0, false
}

func cmKey(n int, code uint32) uint64 {
	return uint64(code) | uint64(n&0xF)<<32
}

func low8(v uint32) byte { return byte(v & 0xFF) }
