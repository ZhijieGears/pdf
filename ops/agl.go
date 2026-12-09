package ops

import (
	_ "embed"
	"strings"
)

// glyphList is the Adobe Glyph List 2.0 (https://github.com/adobe-type-tools/agl-aglfn, glyphlist.txt at
// 4036a9ca, BSD-3-Clause, notice kept at its top) with its entries sorted by name in byte order, so a lookup is a
// binary search over the embedded bytes and nothing is built at start-up.
//
//go:embed glyphlist.txt
var glyphList string

func aglLookup(name string) ([]rune, bool) {
	body := glyphList
	if i := strings.LastIndex(body, "\n#"); i >= 0 {
		body = body[i+1:]
		body = body[strings.IndexByte(body, '\n')+1:]
	}
	lo, hi := 0, len(body)
	for lo < hi {
		mid := (lo + hi) / 2
		start := strings.LastIndexByte(body[:mid], '\n') + 1
		end := strings.IndexByte(body[start:], '\n')
		if end < 0 {
			end = len(body) - start
		}
		line := body[start : start+end]
		semi := strings.IndexByte(line, ';')
		if semi < 0 {
			return nil, false
		}
		switch k := line[:semi]; {
		case k == name:
			var out []rune
			for _, h := range strings.Fields(line[semi+1:]) {
				v, ok := hexValue(h)
				if !ok {
					return nil, false
				}
				out = append(out, rune(v)) //nolint:gosec // at most 4 hexadecimal digits
			}
			return out, true
		case k < name:
			lo = start + end + 1
		default:
			hi = start
		}
	}
	return nil, false
}

// aglListed reports whether a glyph name, without a suffix after a period, is in the Adobe Glyph List (the Adobe
// Glyph List Specification, mapping a name to a character, step 1); uniXXXX and uXXXX names are not in the list (https://github.com/adobe-type-tools/agl-specification).
func aglListed(name string) bool {
	if i := strings.IndexByte(name, '.'); i >= 0 {
		name = name[:i]
	}
	_, ok := aglLookup(name)
	return ok
}
