package ops

import (
	"context"
	"errors"
	"fmt"
	"math"
	"slices"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/font"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// ReadAnnotations is readAnnotations (contract/openapi.yaml).
func ReadAnnotations(b []byte, password string, l Limits, sel string) (r gen.AnnotationsResult) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.AnnotationsResult{Problems: []gen.FileProblem{p}}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.AnnotationsResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	pages := SelectPages(sel, d.Pages)
	r.Annotations = []gen.Annotation{}
	index := map[int]int{}
	var replies []struct {
		at  int
		irt types.Object
	}
	for n := 1; n <= d.Pages; n++ {
		if !pages[n] {
			continue
		}
		pg, err := d.Page(n, false)
		if err != nil {
			return gen.AnnotationsResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
		for _, o := range d.Array(pg.Dict["Annots"]) {
			a := d.Dict(o)
			sub := d.Name(a["Subtype"])
			if a == nil || sub == "Widget" || sub == "Popup" {
				continue
			}
			rect, ok := d.rect(a["Rect"])
			if !ok {
				continue
			}
			an := gen.Annotation{Page: n, Type: sub, Box: pg.BoxOf(rect)}
			text := func(k string) gen.OptString {
				if s, ok := d.Text(a[k]); ok {
					return gen.NewOptString(s)
				}
				return gen.OptString{}
			}
			an.Contents, an.Author, an.Subject, an.Name, an.State = text("Contents"), text("T"), text("Subj"), text("NM"), text("State")
			if s, ok := d.Text(a["M"]); ok {
				an.Modified = gen.NewOptString(ParseDate(s))
			}
			if c, ok := d.color(a["C"]); ok {
				an.Color = gen.NewOptString(c)
			}
			if q := d.Array(a["QuadPoints"]); len(q) >= 8 {
				for i := 0; i+8 <= len(q); i += 8 {
					var xs, ys [4]float64
					for k := range 4 {
						x, _ := d.Number(q[i+2*k])
						y, _ := d.Number(q[i+2*k+1])
						xs[k], ys[k] = x, y
					}
					an.Quads = append(an.Quads, pg.BoxOf(Rect{minOf(xs), minOf(ys), maxOf(xs), maxOf(ys)}))
				}
			}
			if sub == "Link" {
				var lk gen.Link
				if t := d.destPage(a["Dest"]); t > 0 {
					lk.Target = gen.NewOptInt(t)
				}
				d.action(a["A"], &lk)
				an.URI, an.Target = lk.URI, lk.Target
			}
			if ref, ok := o.(types.IndirectRef); ok {
				index[ref.ObjectNumber.Value()] = len(r.Annotations)
			}
			if a["IRT"] != nil {
				replies = append(replies, struct {
					at  int
					irt types.Object
				}{len(r.Annotations), a["IRT"]})
			}
			r.Annotations = append(r.Annotations, an)
		}
	}
	for _, rp := range replies {
		if ref, ok := rp.irt.(types.IndirectRef); ok {
			if i, ok := index[ref.ObjectNumber.Value()]; ok {
				r.Annotations[rp.at].ReplyTo = gen.NewOptInt(i)
			}
		}
	}
	return r
}

// color is an annotation colour (ISO 32000-1 table 164, C): gray, RGB or CMYK (converted by 1 - (c + k)), as #RRGGBB.
func (d *Doc) color(o types.Object) (string, bool) {
	a := d.Array(o)
	v := make([]float64, len(a))
	for i := range a {
		v[i], _ = d.Number(a[i])
		v[i] = min(max(v[i], 0), 1)
	}
	var rgb [3]float64
	switch len(v) {
	case 1:
		rgb = [3]float64{v[0], v[0], v[0]}
	case 3:
		rgb = [3]float64{v[0], v[1], v[2]}
	case 4:
		for i := range 3 {
			rgb[i] = 1 - min(1, v[i]+v[3])
		}
	default:
		return "", false
	}
	return fmt.Sprintf("#%02X%02X%02X", int(math.Round(rgb[0]*255)), int(math.Round(rgb[1]*255)), int(math.Round(rgb[2]*255))), true
}

// NewAnnotation is one annotation to add (contract/openapi.yaml NewAnnotation).
type NewAnnotation struct {
	Page     int
	Type     string
	Box      gen.Box
	Contents string
	Author   string
	Subject  string
	Color    string
	Quads    []gen.Box
	Font     string
	Size     float64
	URI      string
	Target   int
}

// annotSubtype is the Subtype of each type of NewAnnotation (ISO 32000-1 table 169).
func annotSubtype(t string) string {
	switch t {
	case "text":
		return "Text"
	case "highlight":
		return "Highlight"
	case "underline":
		return "Underline"
	case "strike_out":
		return "StrikeOut"
	case "squiggly":
		return "Squiggly"
	case "square":
		return "Square"
	case "circle":
		return "Circle"
	case "free_text":
		return "FreeText"
	}
	return "Link"
}

// mayAnnotate says whether annotations may be added or removed: opened with the owner password, or permissions
// that allow it (ISO 32000-1 table 22, bit 6).
func (d *Doc) mayAnnotate(b []byte, password string) bool {
	e := d.Ctx.E
	if e == nil || e.P&(1<<5) != 0 {
		return true
	}
	return d.isOwner(b, password)
}

// Annotate is annotate (contract/openapi.yaml). The error is that of fonts.Get when free text needs a font that is
// not installed.
func Annotate(b []byte, password string, l Limits, remove []string, add []NewAnnotation, fonts Fonts) (r gen.FileResult, err error) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}, nil
	}
	if !d.mayAnnotate(b, password) {
		return gen.FileResult{Problems: []gen.FileProblem{ProblemPermissions}}, nil
	}
	for _, a := range add {
		if a.Page > d.Pages || (a.Type == "link" && a.Target > d.Pages) {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemPageRange}}, nil
		}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r, err = gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}, nil
		}
	}()
	if len(remove) > 0 {
		d.removeAnnots(remove)
	}
	for _, a := range add {
		if err := d.addAnnot(a, fonts); err != nil {
			if p := problemError(""); errors.As(err, &p) {
				return gen.FileResult{Problems: []gen.FileProblem{gen.FileProblem(p)}}, nil
			}
			return gen.FileResult{}, err
		}
	}
	out, p := d.Write()
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}, nil
	}
	return gen.FileResult{File: out}, nil
}

type problemError gen.FileProblem

func (p problemError) Error() string { return string(p) }

// removeAnnots drops the annotations of the given subtypes, and the pop-ups and replies (IRT, ISO 32000-1 12.5.6.2)
// of those dropped, until none is left.
func (d *Doc) removeAnnots(types_ []string) {
	gone := map[int]bool{}
	drop := func(a types.Dict) bool {
		sub := d.Name(a["Subtype"])
		if sub == "Widget" {
			return false
		}
		if sub != "Popup" && slices.Contains(types_, sub) {
			return true
		}
		for _, k := range []string{"Parent", "IRT"} {
			if ref, ok := a[k].(types.IndirectRef); ok && gone[ref.ObjectNumber.Value()] {
				return true
			}
		}
		return false
	}
	for changed := true; changed; {
		changed = false
		for n := 1; n <= d.Pages; n++ {
			pg, err := d.Page(n, false)
			if err != nil {
				continue
			}
			annots := d.Array(pg.Dict["Annots"])
			kept := types.Array{}
			for _, o := range annots {
				a := d.Dict(o)
				if a != nil && drop(a) {
					if ref, ok := o.(types.IndirectRef); ok {
						gone[ref.ObjectNumber.Value()] = true
					}
					changed = true
					continue
				}
				kept = append(kept, o)
			}
			if len(kept) != len(annots) {
				if len(kept) == 0 {
					delete(pg.Dict, "Annots")
				} else {
					pg.Dict["Annots"] = kept
				}
			}
		}
	}
}

// viewMatrix turns the displayed page's axes (x right, y up) into user space, for an appearance stream drawn as
// the page is displayed (ISO 32000-1 12.5.5: the reader maps the transformed BBox onto Rect).
func viewMatrix(rotate int) types.Array {
	m := map[int][4]int{0: {1, 0, 0, 1}, 90: {0, 1, -1, 0}, 180: {-1, 0, 0, -1}, 270: {0, -1, 1, 0}}[rotate]
	return types.Array{types.Integer(m[0]), types.Integer(m[1]), types.Integer(m[2]), types.Integer(m[3]), types.Integer(0), types.Integer(0)}
}

func rgbOf(hex string) [3]float64 {
	var v [3]float64
	for k := range v {
		var x int
		_, _ = fmt.Sscanf(hex[1+2*k:3+2*k], "%02x", &x)
		v[k] = float64(x) / 255
	}
	return v
}

func textString(s string) types.Object {
	for _, r := range s {
		if r > 0x7E || r < 0x20 {
			return types.HexLiteral(strings.ToUpper("FEFF" + utf16HexString(s)))
		}
	}
	return types.StringLiteral(escapeLiteral(s))
}

func utf16HexString(s string) string {
	var b strings.Builder
	for _, r := range s {
		b.WriteString(utf16Hex(r))
	}
	return b.String()
}

// escapeLiteral escapes a literal string (ISO 32000-1 7.3.4.2).
func escapeLiteral(s string) string {
	return strings.NewReplacer(`\`, `\\`, `(`, `\(`, `)`, `\)`, "\r", `\r`, "\n", `\n`).Replace(s)
}

func (d *Doc) addAnnot(a NewAnnotation, fonts Fonts) error {
	pg, err := d.Page(a.Page, false)
	if err != nil {
		return problemError(ProblemMalformed)
	}
	user := func(b gen.Box) Rect {
		x0, y0 := pg.FromView(b.X0, b.Y0)
		x1, y1 := pg.FromView(b.X1, b.Y1)
		return Rect{min(x0, x1), min(y0, y1), max(x0, x1), max(y0, y1)}
	}
	sub := annotSubtype(a.Type)
	box := a.Box
	quads := a.Quads
	markup := sub == "Highlight" || sub == "Underline" || sub == "StrikeOut" || sub == "Squiggly"
	if markup {
		if len(quads) == 0 {
			quads = []gen.Box{box}
		}
		box = quads[0]
		for _, q := range quads[1:] {
			box = gen.Box{X0: min(box.X0, q.X0), Y0: min(box.Y0, q.Y0), X1: max(box.X1, q.X1), Y1: max(box.Y1, q.Y1)}
		}
	}
	rect := user(box)
	dict := types.Dict{
		"Type": types.Name("Annot"), "Subtype": types.Name(sub), "F": types.Integer(4), "P": *pg.Ref,
		"Rect": types.Array{types.Float(round3(rect.X0)), types.Float(round3(rect.Y0)), types.Float(round3(rect.X1)), types.Float(round3(rect.Y1))},
	}
	if a.Contents != "" {
		dict["Contents"] = textString(a.Contents)
	}
	if a.Author != "" {
		dict["T"] = textString(a.Author)
	}
	if a.Subject != "" {
		dict["Subj"] = textString(a.Subject)
	}
	col := rgbOf(a.Color)
	if sub != "Link" && sub != "FreeText" {
		dict["C"] = types.Array{types.Float(round3(col[0])), types.Float(round3(col[1])), types.Float(round3(col[2]))}
	}
	w, h := box.X1-box.X0, box.Y1-box.Y0
	rg := fmt.Sprintf("%s %s %s", num(round3(col[0])), num(round3(col[1])), num(round3(col[2])))
	var ap strings.Builder
	res := types.Dict{}
	switch sub {
	case "Link":
		dict["Border"] = types.Array{types.Integer(0), types.Integer(0), types.Integer(0)}
		if a.Target > 0 {
			tp, err := d.Page(a.Target, false)
			if err != nil {
				return problemError(ProblemMalformed)
			}
			dict["Dest"] = types.Array{*tp.Ref, types.Name("XYZ"), nil, nil, nil}
		} else {
			dict["A"] = types.Dict{"S": types.Name("URI"), "URI": types.StringLiteral(escapeLiteral(a.URI))}
		}
	case "Text":
		dict["Name"] = types.Name("Note")
		// A note icon filling the box: a sheet with three lines (the appearance of ISO 32000-1 12.5.6.4 Note).
		fmt.Fprintf(&ap, "%s rg 0 0 0 RG 0.5 w 0.5 0.5 %s %s re B\n", rg, num(round3(w-1)), num(round3(h-1)))
		for k := 1; k <= 3; k++ {
			y := round3(h * float64(k) / 4)
			fmt.Fprintf(&ap, "%s %s m %s %s l S\n", num(round3(w*0.2)), num(y), num(round3(w*0.8)), num(y))
		}
	case "Square":
		fmt.Fprintf(&ap, "%s RG 1 w 0.5 0.5 %s %s re S\n", rg, num(round3(w-1)), num(round3(h-1)))
		dict["BS"] = types.Dict{"W": types.Integer(1)}
	case "Circle":
		// Four Bézier arcs, control points at 0.5523 of the radii (the usual approximation of a quarter ellipse) (contract/openapi.yaml annotate).
		rx, ry, cx, cy := (w-1)/2, (h-1)/2, w/2, h/2
		k := 0.5523
		fmt.Fprintf(&ap, "%s RG 1 w %s %s m\n", rg, num(round3(cx+rx)), num(round3(cy)))
		pts := [][6]float64{
			{cx + rx, cy + k*ry, cx + k*rx, cy + ry, cx, cy + ry},
			{cx - k*rx, cy + ry, cx - rx, cy + k*ry, cx - rx, cy},
			{cx - rx, cy - k*ry, cx - k*rx, cy - ry, cx, cy - ry},
			{cx + k*rx, cy - ry, cx + rx, cy - k*ry, cx + rx, cy},
		}
		for _, p := range pts {
			fmt.Fprintf(&ap, "%s %s %s %s %s %s c\n", num(round3(p[0])), num(round3(p[1])), num(round3(p[2])), num(round3(p[3])), num(round3(p[4])), num(round3(p[5])))
		}
		ap.WriteString("S\n")
		dict["BS"] = types.Dict{"W": types.Integer(1)}
	case "FreeText":
		if err := d.freeText(&ap, res, dict, a, w, h, fonts); err != nil {
			return err
		}
	default: // text markup (contract/openapi.yaml annotate)
		var qp types.Array
		for _, q := range quads {
			// Each quadrilateral as Acrobat writes it (ISO 32000-1 table 179): top left, top right, bottom left,
			// bottom right of the box as displayed.
			for _, pt := range [][2]float64{{q.X0, q.Y0}, {q.X1, q.Y0}, {q.X0, q.Y1}, {q.X1, q.Y1}} {
				x, y := pg.FromView(pt[0], pt[1])
				qp = append(qp, types.Float(round3(x)), types.Float(round3(y)))
			}
			// In the appearance's space (the box as displayed, y up from its bottom) (contract/openapi.yaml annotate).
			x0, x1 := q.X0-box.X0, q.X1-box.X0
			yb, yt := box.Y1-q.Y1, box.Y1-q.Y0
			switch sub {
			case "Highlight":
				fmt.Fprintf(&ap, "%s rg %s %s %s %s re f\n", rg, num(round3(x0)), num(round3(yb)), num(round3(x1-x0)), num(round3(yt-yb)))
			case "Underline":
				y := round3(yb + (yt-yb)*0.08)
				fmt.Fprintf(&ap, "%s RG 1 w %s %s m %s %s l S\n", rg, num(round3(x0)), num(y), num(round3(x1)), num(y))
			case "StrikeOut":
				y := round3((yb + yt) / 2)
				fmt.Fprintf(&ap, "%s RG 1 w %s %s m %s %s l S\n", rg, num(round3(x0)), num(y), num(round3(x1)), num(y))
			case "Squiggly":
				fmt.Fprintf(&ap, "%s RG 0.8 w %s %s m", rg, num(round3(x0)), num(round3(yb+1)))
				step := 2.0
				for x, up := x0+step, true; x <= x1; x, up = x+step, !up {
					y := yb + 1
					if up {
						y = yb + 3
					}
					fmt.Fprintf(&ap, " %s %s l", num(round3(x)), num(round3(y)))
				}
				ap.WriteString(" S\n")
			}
		}
		dict["QuadPoints"] = qp
		if sub == "Highlight" {
			// Multiply, so the text under the highlight stays readable (ISO 32000-1 11.3.5).
			res["ExtGState"] = types.Dict{"M": types.Dict{"Type": types.Name("ExtGState"), "BM": types.Name("Multiply")}}
			s := ap.String()
			ap.Reset()
			ap.WriteString("/M gs\n" + s)
		}
	}
	if ap.Len() > 0 {
		form, err := stream(d.Ctx, []byte(ap.String()), types.Dict{
			"Type": types.Name("XObject"), "Subtype": types.Name("Form"),
			"BBox":   types.Array{types.Integer(0), types.Integer(0), types.Float(round3(w)), types.Float(round3(h))},
			"Matrix": viewMatrix(pg.Rotate), "Resources": res,
		})
		if err != nil {
			return err
		}
		dict["AP"] = types.Dict{"N": *form}
	}
	ref, err := d.Ctx.IndRefForNewObject(dict)
	if err != nil {
		return err
	}
	annots := d.Array(pg.Dict["Annots"])
	pg.Dict["Annots"] = append(slices.Clone(annots), *ref)
	return nil
}

// freeText writes a free text annotation's appearance: its text in the font at the size, wrapped to the box's
// width at spaces (or between any characters of a word too wide), from the box's top (ISO 32000-1 12.5.6.6).
func (d *Doc) freeText(ap *strings.Builder, res, dict types.Dict, a NewAnnotation, w, h float64, fonts Fonts) error {
	size := a.Size
	var width func(string) float64
	var show func(string) string
	fontName := "Helv"
	ascent, descent := 0.718, -0.207
	if a.Font == FontNotoSansSC {
		f, err := fonts.Get(a.Font)
		if err != nil {
			return err
		}
		e, err := embedFont(d.Ctx, f, a.Contents)
		if err != nil {
			return err
		}
		fontName = "NotoSansSC"
		res["Font"] = types.Dict{fontName: e.ref}
		width = func(s string) float64 { _, w := e.show(s); return w / 1000 * size }
		show = func(s string) string { h, _ := e.show(s); return h }
		ascent, descent = f.Ascent/1000, f.Descent/1000
	} else {
		helv := types.Dict{"Type": types.Name("Font"), "Subtype": types.Name("Type1"), "BaseFont": types.Name("Helvetica"), "Encoding": types.Name("WinAnsiEncoding")}
		res["Font"] = types.Dict{fontName: helv}
		width = func(s string) float64 {
			t := 0.0
			for _, r := range s {
				t += helveticaWidth(r)
			}
			return t / 1000 * size
		}
		show = func(s string) string { return "(" + escapeLiteral(winAnsiBytes(s)) + ")" }
	}
	dict["DA"] = types.StringLiteral(fmt.Sprintf("/%s %s Tf 0 g", fontName, num(size)))
	dict["Border"] = types.Array{types.Integer(0), types.Integer(0), types.Integer(0)}
	lineH := (ascent - descent) * size
	fmt.Fprintf(ap, "BT /%s %s Tf 0 g\n", fontName, num(size))
	y := h - ascent*size - 2
	for _, line := range wrap(a.Contents, w-4, width) {
		fmt.Fprintf(ap, "1 0 0 1 2 %s Tm %s Tj\n", num(round3(y)), show(line))
		y -= lineH
	}
	ap.WriteString("ET\n")
	return nil
}

// helveticaWidth is a character's advance in Helvetica, from pdfcpu v0.16.4's copy of the Core 14 AFM metrics.
func helveticaWidth(r rune) float64 {
	w, err := font.CharWidth(context.Background(), "Helvetica", r)
	if err != nil {
		return 0
	}
	return float64(w)
}

// winAnsiBytes encodes text in WinAnsiEncoding (ISO 32000-1 annex D); the caller has checked it fits (WinAnsi).
func winAnsiBytes(s string) string {
	var b []byte
	for _, r := range s {
		for c := 32; c < 256; c++ {
			if winAnsiEncoding[c] == r {
				b = append(b, byte(c))
				break
			}
		}
	}
	return string(b)
}

// wrap breaks text into lines no wider than w: at line breaks, then at spaces, and between characters of a word
// wider than a line (contract/openapi.yaml annotate).
func wrap(text string, w float64, width func(string) float64) []string {
	var out []string
	for _, para := range strings.Split(text, "\n") {
		line := ""
		for _, word := range strings.SplitAfter(para, " ") {
			if width(line+strings.TrimRight(word, " ")) <= w || line == "" && width(word) <= w {
				line += word
				continue
			}
			if line != "" {
				out = append(out, strings.TrimRight(line, " "))
				line = ""
			}
			for _, r := range word {
				if line != "" && width(line+string(r)) > w {
					out = append(out, line)
					line = ""
				}
				line += string(r)
			}
		}
		out = append(out, strings.TrimRight(line, " "))
	}
	return out
}
