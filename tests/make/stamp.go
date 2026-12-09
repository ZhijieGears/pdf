package main

import (
	"bytes"
	"image"
	"image/color"
	"image/png"
)

func pngOf(w, h int) []byte {
	img := image.NewNRGBA(image.Rect(0, 0, w, h))
	for x := range w {
		for y := range h {
			img.Set(x, y, color.NRGBA{200, 0, 0, 255})
		}
	}
	var b bytes.Buffer
	if err := png.Encode(&b, img); err != nil {
		panic(err)
	}
	return b.Bytes()
}

func withImages(page obj, boxes ...obj) obj {
	page["images"] = boxes
	return page
}

func stampCases() caseFile {
	a := sourceA()
	var cases []obj
	add := func(note string, in obj, params obj, result obj) {
		c := obj{"note": note, "input": in, "params": params}
		for k, v := range result {
			c[k] = v
		}
		cases = append(cases, c)
	}
	footer := obj{"stamps": []obj{{"text": "Page {page} of {pages}", "position": "bc", "offset": obj{"y": -20}}}}
	add("a footer with page numbers", input(a), footer, obj{"file": described(
		shown(612, 792, 0, "Page A1\nPage 1 of 3"), shown(612, 792, 0, "Page A2\nPage 2 of 3"), shown(612, 792, 0, "Page A3\nPage 3 of 3"))})
	add("not a PDF", input([]byte("x")), footer, obj{"problems": []string{"not_pdf"}})
	// Chinese in the font noto_sans_sc (contract/openapi.yaml Stamp font): the text reads back through the
	// embedded font's ToUnicode CMap.
	cjk := obj{"stamps": []obj{{"text": "机密\n第{page}页", "font": "noto_sans_sc", "size": 30, "color": "#C00000", "rotate": 45, "opacity": 0.5, "pages": "1-2"}}}
	add("a Chinese watermark in two lines on pages 1 and 2", input(a), cjk, obj{"file": described(
		shown(612, 792, 0, "Page A1\n机密\n第1页"), shown(612, 792, 0, "Page A2\n机密\n第2页"), shown(612, 792, 0, "Page A3"))})
	// An image stamp 100 pt wide from a 4 x 2 pixel image is 50 pt high; at tl it covers 0, 0 to 100, 50
	// (contract/openapi.yaml stamp).
	img := obj{"stamps": []obj{{"image": b64(pngOf(4, 2)), "width": 100, "position": "tl", "pages": "2"}}}
	add("an image stamp on page 2", input(a), img, obj{"file": described(
		shown(612, 792, 0, "Page A1"), withImages(shown(612, 792, 0, "Page A2"), box(0, 0, 100, 50)), shown(612, 792, 0, "Page A3"))})
	// A 30 x 10 pixel seal 60 pt wide on three pages: strips of 10 pixels, 20 pt wide and 20 pt high, flush right
	// (x 592 to 612), centred (y 386 to 406); on two pages strips of 15 pixels, 30 pt wide and 20 pt high
	// (contract/openapi.yaml stamp).
	seal := obj{"seal": obj{"image": b64(pngOf(30, 10)), "width": 60}}
	strip := box(592, 386, 612, 406)
	add("a perforation seal across three pages", input(a), seal, obj{"file": described(
		withImages(shown(612, 792, 0, "Page A1"), strip), withImages(shown(612, 792, 0, "Page A2"), strip), withImages(shown(612, 792, 0, "Page A3"), strip))})
	top := obj{"seal": obj{"image": b64(pngOf(30, 10)), "width": 60, "side": "left", "top": 100, "pages": "1,3"}}
	half := box(0, 100, 30, 120)
	add("a seal on the left edge of pages 1 and 3, its top at 100 pt", input(a), top, obj{"file": described(
		withImages(shown(612, 792, 0, "Page A1"), half), shown(612, 792, 0, "Page A2"), withImages(shown(612, 792, 0, "Page A3"), half))})
	bad := obj{"stamps": []obj{{"image": b64([]byte("not an image"))}}}
	add("an image that is not PNG or JPEG", input(a), bad, obj{"problems": []string{"image"}})
	return caseFile{Operation: "stamp", Cases: cases}
}
