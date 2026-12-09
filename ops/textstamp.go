package ops

import (
	"bytes"
	"errors"
	"fmt"
	"strconv"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"
)

// TarEntry is the content of a file in a tar archive (POSIX ustar), read in place: the raw files ship a font
// with its licence this way (contract/openapi.yaml).
func TarEntry(b []byte, name string) ([]byte, error) {
	for p := 0; p+512 <= len(b); {
		h := b[p : p+512]
		if h[0] == 0 {
			break
		}
		n := string(bytes.TrimRight(h[:100], "\x00"))
		size, err := strconv.ParseInt(strings.TrimSpace(string(bytes.Trim(h[124:136], "\x00 "))), 8, 64)
		if err != nil || size < 0 || p+512+int(size) > len(b) {
			return nil, fmt.Errorf("tar: bad header for %q", n)
		}
		if n == name {
			return b[p+512 : p+512+int(size)], nil
		}
		p += 512 + int((size+511)/512*512)
	}
	return nil, fmt.Errorf("tar: no %s", name)
}

// textPages writes a PDF with one page per entry of texts, each page just large enough for its lines, set in the
// font at size, centred, in the colour (#RRGGBB): the stamp pdfcpu v0.16.4 places like its own text stamps when
// the text needs a font other than the standard 14 (contract/openapi.yaml stamp).
func textPages(f *TTF, texts []string, size float64, color string) ([]byte, error) {
	var skel bytes.Buffer
	skel.WriteString("%PDF-1.7\n")
	type box struct{ w, h float64 }
	boxes := make([]box, len(texts))
	lineH := (f.Ascent - f.Descent) / 1000 * size
	all := strings.Join(texts, "\n")
	for i, t := range texts {
		w := 1.0
		for _, line := range strings.Split(t, "\n") {
			lw := 0.0
			for _, r := range line {
				lw += f.Advance(f.GlyphOf(r))
			}
			w = max(w, lw/1000*size)
		}
		boxes[i] = box{w, lineH * float64(strings.Count(t, "\n")+1)}
	}
	offsets := []int{}
	obj := func(body string) {
		offsets = append(offsets, skel.Len())
		fmt.Fprintf(&skel, "%d 0 obj\n%s\nendobj\n", len(offsets), body)
	}
	kids := make([]string, len(texts))
	for i := range texts {
		kids[i] = fmt.Sprintf("%d 0 R", 3+i)
	}
	obj("<< /Type /Catalog /Pages 2 0 R >>")
	obj(fmt.Sprintf("<< /Type /Pages /Kids [%s] /Count %d >>", strings.Join(kids, " "), len(texts)))
	for _, b := range boxes {
		obj(fmt.Sprintf("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %s %s] >>", num(b.w), num(b.h)))
	}
	xref := skel.Len()
	fmt.Fprintf(&skel, "xref\n0 %d\n0000000000 65535 f\r\n", len(offsets)+1)
	for _, o := range offsets {
		fmt.Fprintf(&skel, "%010d 00000 n\r\n", o)
	}
	fmt.Fprintf(&skel, "trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n", len(offsets)+1, xref)
	d, p := Open(skel.Bytes(), "", DefaultLimits())
	if p != "" {
		return nil, errors.New("text stamp: " + string(p))
	}
	ctx := d.Ctx
	font, err := embedFont(ctx, f, all)
	if err != nil {
		return nil, err
	}
	rgb := [3]float64{}
	for k := range rgb {
		v, _ := strconv.ParseUint(color[1+2*k:3+2*k], 16, 8)
		rgb[k] = float64(v) / 255
	}
	for i, t := range texts {
		var c strings.Builder
		fmt.Fprintf(&c, "BT /F1 %s Tf %s %s %s rg\n", num(size), num(rgb[0]), num(rgb[1]), num(rgb[2]))
		for k, line := range strings.Split(t, "\n") {
			hex, w := font.show(line)
			x := (boxes[i].w - w/1000*size) / 2
			y := boxes[i].h - float64(k)*lineH - f.Ascent/1000*size
			fmt.Fprintf(&c, "1 0 0 1 %s %s Tm %s Tj\n", num(x), num(y), hex)
		}
		c.WriteString("ET\n")
		content, err := stream(ctx, []byte(c.String()), nil)
		if err != nil {
			return nil, err
		}
		pg, err := d.Page(i+1, false)
		if err != nil {
			return nil, err
		}
		pg.Dict["Contents"] = *content
		pg.Dict["Resources"] = types.Dict{"Font": types.Dict{"F1": font.ref}}
	}
	var out []byte
	out, p = d.Write()
	if p != "" {
		return nil, errors.New("text stamp: " + string(p))
	}
	return out, nil
}
