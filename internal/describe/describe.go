// Package describe writes a file a result holds as what the Gear's readers find in it, so results compare
// whatever bytes a writer chose (https://github.com/ZhijieGears/pdf/blob/main/README.md): gear_test.go and the
// candidates of bench/compare use it.
package describe

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"image"
	"image/png"
	"strconv"
	"strings"

	"github.com/ZhijieGears/pdf/gen"
	"github.com/ZhijieGears/pdf/internal/casejson"
	"github.com/ZhijieGears/pdf/ops"
)

// Results replaces every file a result holds (file, documents) by what the Gear's readers find in it (https://github.com/ZhijieGears/pdf/blob/main/README.md): the
// pages with their size, rotation and text, and the structure sections that are not empty (https://github.com/ZhijieGears/pdf/blob/main/README.md).
func Results(r map[string]any, passwords []string) error {
	if f, ok := r["file"].(string); ok {
		d, err := describe(f, passwords)
		if err != nil {
			return err
		}
		r["file"] = d
	}
	if ims, ok := r["images"].([]any); ok {
		for _, im := range ims {
			m, _ := im.(map[string]any)
			if c, ok := m["content"].(string); ok && m["format"] == "png" {
				d, err := pngPixels(c)
				if err != nil {
					return err
				}
				m["content"] = d
			}
		}
	}
	if ps, ok := r["pages"].([]any); ok {
		for _, pg := range ps {
			m, _ := pg.(map[string]any)
			if img, ok := m["image"].(string); ok {
				ink, err := inkBox(img)
				if err != nil {
					return err
				}
				delete(m, "image")
				m["ink"] = ink
			}
		}
	}
	if fs, ok := r["documents"].([]any); ok {
		for i, f := range fs {
			s, ok := f.(string)
			if !ok {
				return fmt.Errorf("documents[%d]: %v", i, f)
			}
			d, err := describe(s, passwords)
			if err != nil {
				return err
			}
			fs[i] = d
		}
	}
	return nil
}

// inkBox is where a rendered page has ink (https://github.com/ZhijieGears/pdf/blob/main/README.md): the box of
// the pixels whose mean of red, green and blue is below 128, as left, top, right and bottom with right and bottom
// past the last such pixel; anti-aliased edges fall on either side of that line the same way in every renderer.
func inkBox(file string) ([]any, error) {
	data, err := base64.StdEncoding.DecodeString(file)
	if err != nil {
		return nil, err
	}
	img, err := png.Decode(bytes.NewReader(data))
	if err != nil {
		return nil, err
	}
	b := img.Bounds()
	x0, y0, x1, y1 := b.Max.X, b.Max.Y, b.Min.X, b.Min.Y
	for y := b.Min.Y; y < b.Max.Y; y++ {
		for x := b.Min.X; x < b.Max.X; x++ {
			r, g, bl, _ := img.At(x, y).RGBA()
			if (r+g+bl)/3>>8 < 128 {
				x0, y0, x1, y1 = min(x0, x), min(y0, y), max(x1, x+1), max(y1, y+1)
			}
		}
	}
	if x1 <= x0 {
		return []any{}, nil
	}
	return []any{json.Number(strconv.Itoa(x0)), json.Number(strconv.Itoa(y0)), json.Number(strconv.Itoa(x1)), json.Number(strconv.Itoa(y1))}, nil
}

// pngPixels gives a PNG's pixels (https://github.com/ZhijieGears/pdf/blob/main/README.md), since its bytes depend on the encoder: png_gray for gray images, else png_rgba.
func pngPixels(file string) (map[string]any, error) {
	data, err := base64.StdEncoding.DecodeString(file)
	if err != nil {
		return nil, err
	}
	img, err := png.Decode(bytes.NewReader(data))
	if err != nil {
		return nil, err
	}
	var vals []any
	_, gray := img.(*image.Gray)
	b := img.Bounds()
	for y := b.Min.Y; y < b.Max.Y; y++ {
		for x := b.Min.X; x < b.Max.X; x++ {
			if g, ok := img.(*image.Gray); ok {
				vals = append(vals, json.Number(strconv.Itoa(int(g.GrayAt(x, y).Y))))
				continue
			}
			r, g, bl, a := img.At(x, y).RGBA()
			for _, v := range []uint32{r, g, bl, a} {
				vals = append(vals, json.Number(strconv.Itoa(int(v>>8))))
			}
		}
	}
	if gray {
		return map[string]any{"png_gray": vals}, nil
	}
	return map[string]any{"png_rgba": vals}, nil
}

func describe(file string, passwords []string) (map[string]any, error) {
	data, err := base64.StdEncoding.DecodeString(file)
	if err != nil {
		return nil, err
	}
	l := ops.DefaultLimits()
	var st gen.StructureResult
	pw := ""
	for _, pw = range append([]string{""}, passwords...) {
		if st = ops.ReadStructure(data, pw, l, false); len(st.Problems) == 0 {
			break
		}
	}
	if len(st.Problems) > 0 {
		return map[string]any{"problems": st.Problems}, nil
	}
	tx, err := ops.ExtractText(data, pw, l, ops.TextOptions{IgnorePermissions: true})
	if err != nil {
		return nil, err
	}
	b, err := st.MarshalJSON()
	if err != nil {
		return nil, err
	}
	var got map[string]any
	if err := casejson.Decode(b, &got); err != nil {
		return nil, err
	}
	out := map[string]any{}
	var pages []any
	list, _ := got["pages"].([]any)
	for i, p := range list {
		pm, _ := p.(map[string]any)
		var lines []string
		for _, ln := range tx.Pages[i].Lines {
			lines = append(lines, ln.Text)
		}
		pages = append(pages, map[string]any{"width": pm["width"], "height": pm["height"], "rotate": pm["rotate"], "text": strings.Join(lines, "\n")})
	}
	ims := ops.ExtractImages(data, pw, l, ops.ImagesOptions{IgnorePermissions: true})
	for _, im := range ims.Images {
		pm, _ := pages[im.Page-1].(map[string]any)
		list, _ := pm["images"].([]any)
		pm["images"] = append(list, map[string]any{"x0": im.Box.X0, "y0": im.Box.Y0, "x1": im.Box.X1, "y1": im.Box.Y1})
	}
	out["pages"] = pages
	// Annotations other than links, which links describes (contract/openapi.yaml readAnnotations).
	var annots []any
	for _, an := range ops.ReadAnnotations(data, pw, l, "").Annotations {
		if an.Type == "Link" {
			continue
		}
		b, err := an.MarshalJSON()
		if err != nil {
			return nil, err
		}
		var m map[string]any
		if err := casejson.Decode(b, &m); err != nil {
			return nil, err
		}
		annots = append(annots, m)
	}
	if len(annots) > 0 {
		out["annotations"] = annots
	}
	for _, k := range []string{"bookmarks", "links", "attachments", "fields"} {
		if v, ok := got[k].([]any); ok && len(v) > 0 {
			out[k] = v
		}
	}
	if m, ok := got["metadata"].(map[string]any); ok && (len(m) > 1 || m["xmp"] == true) {
		out["metadata"] = m
	}
	if e, ok := got["encryption"]; ok {
		out["encryption"] = e
	}
	return out, nil
}

// Passwords are the passwords a case's params give for the files the Gear writes (https://github.com/ZhijieGears/pdf/blob/main/README.md).
func Passwords(c map[string]any) []string {
	p, _ := c["params"].(map[string]any)
	if r, ok := c["request"].(map[string]any); ok {
		p = r
	}
	var out []string
	for _, k := range []string{"owner_password", "user_password"} {
		if s, ok := p[k].(string); ok {
			out = append(out, s)
		}
	}
	return out
}

