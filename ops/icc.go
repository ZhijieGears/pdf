package ops

import (
	"encoding/binary"
	"math"
)

// srgbProfile is an ICC v2 display profile of sRGB (ICC.1:2001-04, matrix/TRC model): the sRGB primaries and white
// point of IEC 61966-2-1:1999 adapted to the D50 profile connection space by the Bradford transform (the colorant
// values ICC's sRGB profiles carry), and the sRGB tone curve as a 1024-entry table. The output intent of the files
// convertPdfA writes (ISO 19005-2 6.2.3).
func srgbProfile() []byte {
	be := binary.BigEndian
	s15 := func(v float64) []byte { return be.AppendUint32(nil, uint32(int32(math.Round(v*65536)))) } //nolint:gosec // s15Fixed16Number
	xyz := func(x, y, z float64) []byte {
		b := append([]byte("XYZ \x00\x00\x00\x00"), s15(x)...)
		return append(append(b, s15(y)...), s15(z)...)
	}
	curve := []byte("curv\x00\x00\x00\x00")
	curve = be.AppendUint32(curve, 1024)
	for i := range 1024 {
		v := float64(i) / 1023
		if v <= 0.04045 {
			v /= 12.92
		} else {
			v = math.Pow((v+0.055)/1.055, 2.4)
		}
		curve = be.AppendUint16(curve, uint16(math.Round(v*65535)))
	}
	text := func(sig, s string) []byte {
		b := append([]byte(sig), 0, 0, 0, 0)
		if sig == "desc" {
			b = be.AppendUint32(b, uint32(len(s)+1)) //nolint:gosec // a short text
			b = append(append(b, s...), 0)
			return append(b, make([]byte, 4+4+2+1+67)...) // no Unicode or ScriptCode description (ICC.1:2001-04, the ICC profile specification (2001))
		}
		return append(append(b, s...), 0)
	}
	tags := []struct {
		sig  string
		data []byte
	}{
		{"desc", text("desc", "sRGB IEC61966-2.1")},
		{"cprt", text("text", "No copyright, use freely")},
		{"wtpt", xyz(0.9642, 1.0, 0.82491)},
		{"rXYZ", xyz(0.43607, 0.22249, 0.01392)},
		{"gXYZ", xyz(0.38515, 0.71687, 0.09708)},
		{"bXYZ", xyz(0.14307, 0.06061, 0.71410)},
		{"rTRC", curve},
		{"gTRC", curve},
		{"bTRC", curve},
	}
	off := 128 + 4 + 12*len(tags)
	var table, data []byte
	table = be.AppendUint32(table, uint32(len(tags))) //nolint:gosec // nine tags
	for _, t := range tags {
		for len(data)%4 != 0 {
			data = append(data, 0)
		}
		table = append(table, t.sig...)
		table = be.AppendUint32(table, uint32(off+len(data))) //nolint:gosec // small
		table = be.AppendUint32(table, uint32(len(t.data)))   //nolint:gosec // small
		data = append(data, t.data...)
	}
	head := make([]byte, 128)
	be.PutUint32(head[0:], uint32(128+len(table)+len(data))) //nolint:gosec // small
	be.PutUint32(head[8:], 0x02100000)                       // version 2.1 (ICC.1:2001-04, the ICC profile specification (2001))
	copy(head[12:], "mntr")
	copy(head[16:], "RGB ")
	copy(head[20:], "XYZ ")
	copy(head[36:], "acsp")
	// The D50 illuminant of the profile connection space (ICC.1:2001-04 7.1.16) (ICC.1:2001-04, the ICC profile specification (2001)).
	copy(head[68:], s15(0.9642))
	copy(head[72:], s15(1.0))
	copy(head[76:], s15(0.82491))
	return append(append(head, table...), data...)
}
