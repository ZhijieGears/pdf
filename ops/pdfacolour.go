package ops

import (
	"encoding/binary"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"
)

// iccProfile is what the PDF/A rules read of an ICC profile's header (ICC.1:2001-12 section 6.1): the profile
// class, the data colour space and the version (major.minor in the high bytes of bytes 8 to 11).
type iccProfile struct {
	class, space string
	version      float64
}

func readICC(b []byte) (iccProfile, bool) {
	if len(b) < 128 || string(b[36:40]) != "acsp" {
		return iccProfile{}, false
	}
	v := binary.BigEndian.Uint32(b[8:])
	return iccProfile{class: string(b[12:16]), space: string(b[16:20]), version: float64(v>>24) + float64(v>>20&0xF)/10}, true
}

// outputProfile is the profile of the file's PDF/A output intent (S GTS_PDFA1 with a DestOutputProfile, ISO
// 19005-1 6.2.2, ISO 19005-2 6.2.3), and whether there is one.
func (c *pdfaCheck) outputProfile() (types.Object, bool) {
	for _, o := range c.d.Array(c.d.Catalog()["OutputIntents"]) {
		oi := c.d.Dict(o)
		if c.d.Name(oi["S"]) == "GTS_PDFA1" && oi["DestOutputProfile"] != nil {
			return oi["DestOutputProfile"], true
		}
	}
	return nil, false
}

// validOutput reports whether an output profile is one PDF/A allows: an output (prtr) or display (mntr) profile
// in GRAY, RGB or CMYK, of a version below 3 in part 1 and below 5 from part 2 (veraPDF PDFA-1B 6.2.2-1, PDFA-2B
// 6.2.3-1).
func (c *pdfaCheck) validOutput(p iccProfile) bool {
	limit := 5.0
	if c.part == 1 {
		limit = 3
	}
	return (p.class == "prtr" || p.class == "mntr") && (p.space == "GRAY" || p.space == "RGB " || p.space == "CMYK") && p.version < limit
}

// outputSpace is the colour space of a valid PDF/A output profile ("GRAY", "RGB ", "CMYK"), or "" when the file
// has none, which the device colour rules read (veraPDF's gOutputCS) (veraPDF 1.30.4).
func (c *pdfaCheck) outputSpace() string {
	o, ok := c.outputProfile()
	if !ok {
		return ""
	}
	b, _ := c.d.Stream(o)
	p, ok := readICC(b)
	if !ok || !c.validOutput(p) {
		return ""
	}
	return p.space
}

// iccProfiles are the ICC profile streams of the file: the output intent's and those of ICCBased colour spaces (ISO
// 32000-1 8.6.5.5).
func (c *pdfaCheck) iccProfiles() []types.StreamDict {
	var out []types.StreamDict
	seen := map[string]bool{}
	add := func(o types.Object) {
		if ref, ok := o.(types.IndirectRef); ok {
			if seen[ref.String()] {
				return
			}
			seen[ref.String()] = true
		}
		if sd, ok := c.d.Deref(o).(types.StreamDict); ok {
			if err := sd.DecodeWithLimit(c.d.l.DecodedBytes); err == nil {
				out = append(out, sd)
			}
		}
	}
	if o, ok := c.outputProfile(); ok {
		add(o)
	}
	for _, o := range c.objs {
		walkArrays(c.d, o, 0, func(a types.Array) {
			if len(a) == 2 && c.d.Name(a[0]) == "ICCBased" {
				add(a[1])
			}
		})
	}
	return out
}

func walkArrays(d *Doc, o types.Object, depth int, f func(types.Array)) {
	if depth > 16 {
		return
	}
	switch v := o.(type) {
	case types.Array:
		f(v)
		for _, x := range v {
			walkArrays(d, x, depth+1, f)
		}
	case types.Dict:
		for _, x := range v {
			walkArrays(d, x, depth+1, f)
		}
	case types.StreamDict:
		for _, x := range v.Dict {
			walkArrays(d, x, depth+1, f)
		}
	}
}

// colourState is the colour spaces painting uses (ISO 32000-1 8.6.8): fill and stroke, each "Gray", "RGB", "CMYK"
// for a device colour space and "" for any other; both start as DeviceGray; and the text rendering mode.
type colourState struct {
	fill, stroke string
	render       int
}

// colourUse finds the device colour spaces the page's content streams paint in (veraPDF's PDDeviceGray, PDDeviceRGB
// and PDDeviceCMYK objects): what painting operators fill or stroke in, images drawn, shadings; through form
// XObjects with the state they are drawn in, and in the normal appearances of the page's annotations from the
// initial state. A space set as the page's Default colour space (ISO 32000-1 8.6.5.6) is not a device colour space
// from part 2 (ISO 19005-2 6.2.4.3). It gives, per space, the number of content streams and images using it.
type colourUse struct {
	c       *pdfaCheck
	used    map[string]map[string]bool // space → the content streams and images using it (veraPDF 1.30.4)
	budget  int
	visited map[string]bool
}

func (c *pdfaCheck) deviceUse() map[string]int {
	u := &colourUse{c: c, used: map[string]map[string]bool{}, budget: 20_000_000, visited: map[string]bool{}}
	for p := 1; p <= c.d.Pages; p++ {
		pg, err := c.d.Page(p, true)
		if err != nil {
			continue
		}
		key := "page " + pg.Ref.String()
		u.run(pg.Content, pg.Res, colourState{fill: "Gray", stroke: "Gray"}, key, 0)
		for _, a := range c.d.Array(pg.Dict["Annots"]) {
			ad := c.d.Dict(a)
			n := c.d.Deref(c.d.Dict(ad["AP"])["N"])
			var streams []types.Object
			if _, ok := n.(types.StreamDict); ok {
				streams = append(streams, c.d.Dict(ad["AP"])["N"])
			} else if states, ok := n.(types.Dict); ok {
				for _, s := range states {
					streams = append(streams, s)
				}
			}
			for _, s := range streams {
				u.form(s, nil, colourState{fill: "Gray", stroke: "Gray"}, 0)
			}
		}
	}
	out := map[string]int{}
	for space, keys := range u.used {
		out[space] = len(keys)
	}
	return out
}

func (u *colourUse) note(space, key string, res types.Dict) {
	if space == "" {
		return
	}
	if u.c.part > 1 && u.c.d.Dict(res["ColorSpace"])["Default"+space] != nil {
		return
	}
	if u.used[space] == nil {
		u.used[space] = map[string]bool{}
	}
	u.used[space][key] = true
}

// space names the device colour space a colour space object is, or "" (veraPDF 1.30.4).
func (u *colourUse) space(o types.Object, res types.Dict) string {
	d := u.c.d
	name := d.Name(o)
	if name == "" {
		if a := d.Array(o); len(a) > 0 && d.Name(a[0]) == "Indexed" && len(a) > 1 {
			return u.space(a[1], res)
		}
		return ""
	}
	switch name {
	case "DeviceGray", "G":
		return "Gray"
	case "DeviceRGB", "RGB":
		return "RGB"
	case "DeviceCMYK", "CMYK":
		return "CMYK"
	}
	if cs := d.Dict(res["ColorSpace"]); cs != nil && cs[name] != nil {
		return u.space(cs[name], nil)
	}
	return ""
}

func (u *colourUse) run(content []byte, res types.Dict, st colourState, key string, depth int) {
	var stack []colourState
	fill := func() { u.note(st.fill, key, res) }
	stroke := func() { u.note(st.stroke, key, res) }
	eachOp(content, func(op string, a []tok) bool {
		u.budget--
		if u.budget < 0 {
			return false
		}
		switch op {
		case "q":
			if len(stack) < 1000 {
				stack = append(stack, st)
			}
		case "Q":
			if len(stack) > 0 {
				st, stack = stack[len(stack)-1], stack[:len(stack)-1]
			}
		case "g":
			st.fill = "Gray"
		case "G":
			st.stroke = "Gray"
		case "rg":
			st.fill = "RGB"
		case "RG":
			st.stroke = "RGB"
		case "k":
			st.fill = "CMYK"
		case "K":
			st.stroke = "CMYK"
		case "cs", "CS":
			s := ""
			if len(a) == 1 && a[0].kind == tokName {
				s = u.space(types.Name(a[0].name()), res)
			}
			if op == "cs" {
				st.fill = s
			} else {
				st.stroke = s
			}
		case "Tr":
			if len(a) == 1 {
				st.render = int(a[0].num)
			}
		case "f", "F", "f*":
			fill()
		case "S", "s":
			stroke()
		case "B", "B*", "b", "b*":
			fill()
			stroke()
		case "Tj", "TJ", "'", "\"":
			// Text rendering modes 0 to 7 (ISO 32000-1 9.3.6 table 106): 0, 2, 4, 6 fill and 1, 2, 5, 6 stroke.
			if st.render%4 == 0 || st.render%4 == 2 {
				fill()
			}
			if st.render%4 == 1 || st.render%4 == 2 {
				stroke()
			}
		case "sh":
			if len(a) == 1 && a[0].kind == tokName {
				if sh := u.c.d.Dict(u.c.d.Dict(res["Shading"])[a[0].name()]); sh != nil {
					u.note(u.space(sh["ColorSpace"], res), key, res)
				}
			}
		case "Do":
			if len(a) == 1 && a[0].kind == tokName {
				if o := u.c.d.Dict(res["XObject"])[a[0].name()]; o != nil {
					u.xobject(o, res, st, key, depth)
				}
			}
		}
		return true
	})
}

func (u *colourUse) xobject(o types.Object, res types.Dict, st colourState, key string, depth int) {
	sd, ok := u.c.d.Deref(o).(types.StreamDict)
	if !ok {
		return
	}
	switch u.c.d.Name(sd.Dict["Subtype"]) {
	case "Image":
		if b, ok := u.c.d.Deref(sd.Dict["ImageMask"]).(types.Boolean); ok && bool(b) {
			u.note(st.fill, key, res)
			return
		}
		ikey := key
		if ref, ok := o.(types.IndirectRef); ok {
			ikey = "image " + ref.String()
		}
		u.note(u.space(sd.Dict["ColorSpace"], res), ikey, res)
	case "Form":
		u.form(o, res, st, depth)
	}
}

// form runs a form XObject in the state it is drawn in; it is its own content stream, counted once (veraPDF 1.30.4).
func (u *colourUse) form(o types.Object, res types.Dict, st colourState, depth int) {
	if depth >= 12 {
		return
	}
	key := ""
	if ref, ok := o.(types.IndirectRef); ok {
		key = "form " + ref.String()
		if u.visited[key] {
			return
		}
	}
	sd, ok := u.c.d.Deref(o).(types.StreamDict)
	if !ok || u.c.d.Name(sd.Dict["Subtype"]) == "Image" {
		return
	}
	content, ok := u.c.d.Stream(o)
	if !ok {
		return
	}
	if r := u.c.d.Dict(sd.Dict["Resources"]); r != nil {
		res = r
	}
	if key == "" {
		key = "form (direct)" // a stream is always an indirect object (ISO 32000-1 7.3.8); pdfcpu may hand one resolved
	} else {
		u.visited[key] = true
		defer delete(u.visited, key)
	}
	u.run(content, res, st, key, depth+1)
}
