package ops

import (
	"math"
	"sort"
	"strconv"
	"strings"
	"unicode"

	"github.com/ZhijieGears/gearkit/go/docstruct"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

type matrix [6]float64

var identity = matrix{1, 0, 0, 1, 0, 0}

// mul is m × n in the row-vector convention of ISO 32000-1 8.3.4.
func (m matrix) mul(n matrix) matrix {
	return matrix{
		m[0]*n[0] + m[1]*n[2], m[0]*n[1] + m[1]*n[3],
		m[2]*n[0] + m[3]*n[2], m[2]*n[1] + m[3]*n[3],
		m[4]*n[0] + m[5]*n[2] + n[4], m[4]*n[1] + m[5]*n[3] + n[5],
	}
}

func (m matrix) apply(x, y float64) (float64, float64) {
	return x*m[0] + y*m[2] + m[4], x*m[1] + y*m[3] + m[5]
}

type placed struct {
	text       string
	mapped     bool
	invisible  bool
	space      bool
	ox, oy     float64
	ex, ey     float64
	box        Rect
	size       float64
	dirX, dirY float64
	font       string
}

type textState struct {
	ctm                matrix
	tc, tw, th, tl, ts float64
	font               *fontInfo
	size               float64
	render             int
}

type interp struct {
	d       *Doc
	page    *Page
	fonts   map[*types.IndirectRef]*fontInfo
	direct  map[string]*fontInfo
	used    []*fontInfo
	glyphs  []placed
	depth   int
	visited map[string]bool
	budget  int
	images  []imagePlacement
}

type imagePlacement struct {
	name string
	obj  int
	sd   types.StreamDict
	ctm  matrix
}

func (d *Doc) newInterp(p *Page) *interp {
	return &interp{d: d, page: p, fonts: map[*types.IndirectRef]*fontInfo{}, direct: map[string]*fontInfo{}, visited: map[string]bool{}, budget: 20_000_000}
}

func (it *interp) font(res types.Dict, name string) *fontInfo {
	fonts := it.d.Dict(res["Font"])
	if fonts == nil {
		return nil
	}
	o := fonts[name]
	if ref, ok := o.(types.IndirectRef); ok {
		for k, f := range it.fonts {
			if k.ObjectNumber == ref.ObjectNumber && k.GenerationNumber == ref.GenerationNumber {
				return f
			}
		}
		fd := it.d.Dict(o)
		if fd == nil {
			return nil
		}
		f := it.d.loadFont(fd)
		it.fonts[&ref] = f
		it.used = append(it.used, f)
		return f
	}
	fd := it.d.Dict(o)
	if fd == nil {
		return nil
	}
	key := strconv.Itoa(len(it.direct)) + name
	f := it.d.loadFont(fd)
	it.direct[key] = f
	it.used = append(it.used, f)
	return f
}

// run interprets a content stream: the graphics state operators that move text (q, Q, cm), the text object,
// state, positioning and showing operators (ISO 32000-1 9.3, 9.4) and form XObjects (8.10).
func (it *interp) run(content []byte, res types.Dict, ctm matrix) {
	st := textState{ctm: ctm, th: 1}
	var stack []textState
	var tm, tlm matrix
	show := func(s []byte) {
		f := st.font
		if f == nil {
			return
		}
		for _, g := range f.decode(s) {
			it.place(&st, tm, g)
			var tx, ty float64
			if f.vertical {
				ty = g.vadv*st.size + st.tc
				if g.isSpace {
					ty += st.tw
				}
			} else {
				tx = (g.width*st.size + st.tc) * st.th
				if g.isSpace {
					tx += st.tw * st.th
				}
			}
			tm = matrix{1, 0, 0, 1, tx, ty}.mul(tm)
		}
	}
	num := func(a []tok, i int) float64 {
		if i < len(a) && a[i].kind == tokNumber {
			return a[i].num
		}
		return 0
	}
	eachOp(content, func(op string, a []tok) bool {
		it.budget--
		if it.budget < 0 {
			return false
		}
		switch op {
		case "q":
			if len(stack) < 1000 {
				stack = append(stack, st)
			}
		case "Q":
			if len(stack) > 0 {
				st = stack[len(stack)-1]
				stack = stack[:len(stack)-1]
			}
		case "cm":
			if len(a) == 6 {
				st.ctm = matrix{num(a, 0), num(a, 1), num(a, 2), num(a, 3), num(a, 4), num(a, 5)}.mul(st.ctm)
			}
		case "BT":
			tm, tlm = identity, identity
		case "Tc":
			st.tc = num(a, 0)
		case "Tw":
			st.tw = num(a, 0)
		case "Tz":
			st.th = num(a, 0) / 100
		case "TL":
			st.tl = num(a, 0)
		case "Ts":
			st.ts = num(a, 0)
		case "Tr":
			st.render = int(num(a, 0))
		case "Tf":
			if len(a) == 2 && a[0].kind == tokName {
				st.font = it.font(res, a[0].name())
				st.size = a[1].num
			}
		case "Td", "TD":
			if op == "TD" {
				st.tl = -num(a, 1)
			}
			tlm = matrix{1, 0, 0, 1, num(a, 0), num(a, 1)}.mul(tlm)
			tm = tlm
		case "Tm":
			if len(a) == 6 {
				tlm = matrix{num(a, 0), num(a, 1), num(a, 2), num(a, 3), num(a, 4), num(a, 5)}
				tm = tlm
			}
		case "T*":
			tlm = matrix{1, 0, 0, 1, 0, -st.tl}.mul(tlm)
			tm = tlm
		case "Tj":
			if len(a) == 1 && a[0].kind == tokString {
				show(a[0].str)
			}
		case "'", "\"":
			if op == "\"" && len(a) == 3 {
				st.tw, st.tc = a[0].num, a[1].num
				a = a[2:]
			}
			tlm = matrix{1, 0, 0, 1, 0, -st.tl}.mul(tlm)
			tm = tlm
			if len(a) == 1 && a[0].kind == tokString {
				show(a[0].str)
			}
		case "TJ":
			if len(a) == 1 && a[0].kind == tokArray {
				for _, e := range a[0].arr {
					switch e.kind { //nolint:exhaustive // TJ arrays hold strings and numbers only (ISO 32000-1 9.4.3)
					case tokString:
						show(e.str)
					case tokNumber:
						adj := -e.num / 1000 * st.size
						if st.font != nil && st.font.vertical {
							tm = matrix{1, 0, 0, 1, 0, adj}.mul(tm)
						} else {
							tm = matrix{1, 0, 0, 1, adj * st.th, 0}.mul(tm)
						}
					}
				}
			}
		case "Do":
			if len(a) == 1 && a[0].kind == tokName {
				it.form(res, a[0].name(), st.ctm)
			}
		}
		return true
	})
}

func (it *interp) form(res types.Dict, name string, ctm matrix) {
	xo := it.d.Dict(res["XObject"])
	if xo == nil || it.depth >= 12 {
		return
	}
	o := xo[name]
	key := ""
	if ref, ok := o.(types.IndirectRef); ok {
		key = ref.String()
		if it.visited[key] {
			return
		}
	}
	sd, ok := it.d.Deref(o).(types.StreamDict)
	if !ok {
		return
	}
	if it.d.Name(sd.Dict["Subtype"]) == "Image" {
		n := 0
		if ref, ok := o.(types.IndirectRef); ok {
			n = ref.ObjectNumber.Value()
		}
		it.images = append(it.images, imagePlacement{name: name, obj: n, sd: sd, ctm: ctm})
		return
	}
	if it.d.Name(sd.Dict["Subtype"]) != "Form" {
		return
	}
	content, ok := it.d.Stream(o)
	if !ok {
		return
	}
	m := identity
	if a := it.d.Array(sd.Dict["Matrix"]); len(a) == 6 {
		for i := range a {
			m[i], _ = it.d.Number(a[i])
		}
	}
	r := it.d.Dict(sd.Dict["Resources"])
	if r == nil {
		r = res
	}
	if key != "" {
		it.visited[key] = true
		defer delete(it.visited, key)
	}
	it.depth++
	it.run(content, r, m.mul(ctm))
	it.depth--
}

// place puts a glyph on the page: its box spans the displacement along the baseline and the font's descent to
// ascent across it, through the text rendering matrix (ISO 32000-1 9.4.4).
func (it *interp) place(st *textState, tm matrix, g glyph) {
	f := st.font
	trm := matrix{st.size * st.th, 0, 0, st.size, 0, st.ts}.mul(tm).mul(st.ctm)
	asc, desc := f.ascent, f.descent
	w := g.width
	if f.type3 {
		asc, desc = 0.8, -0.2
	}
	if f.vertical {
		w = 1
	}
	var xs, ys [4]float64
	corners := [4][2]float64{{0, desc}, {w, desc}, {w, asc}, {0, asc}}
	if f.vertical {
		corners = [4][2]float64{{-0.5, g.vadv}, {0.5, g.vadv}, {0.5, 0}, {-0.5, 0}}
	}
	for i, c := range corners {
		ux, uy := trm.apply(c[0], c[1])
		xs[i], ys[i] = it.page.ToView(ux, uy)
	}
	ox, oy := it.page.ToView(trm.apply(0, 0))
	adv := g.width
	var ex, ey float64
	if f.vertical {
		ex, ey = it.page.ToView(trm.apply(0, g.vadv))
	} else {
		ex, ey = it.page.ToView(trm.apply(adv, 0))
	}
	dx, dy := ex-ox, ey-oy
	if l := math.Hypot(dx, dy); l > 1e-9 {
		dx, dy = dx/l, dy/l
	} else {
		bx, by := it.page.ToView(trm.apply(1, 0))
		dx, dy = bx-ox, by-oy
		if l := math.Hypot(dx, dy); l > 1e-9 {
			dx, dy = dx/l, dy/l
		} else {
			dx, dy = 1, 0
		}
	}
	vx, vy := trm[2], trm[3]
	size := math.Hypot(vx, vy)
	if f.vertical {
		size = math.Hypot(trm[0], trm[1])
	}
	it.glyphs = append(it.glyphs, placed{
		text: g.text, mapped: g.mapped, invisible: st.render == 3 || st.render == 7, space: g.isSpace || g.text == " ",
		ox: ox, oy: oy, ex: ex, ey: ey,
		box:  Rect{minOf(xs), minOf(ys), maxOf(xs), maxOf(ys)},
		size: size, dirX: dx, dirY: dy, font: f.name,
	})
}

func minOf(v [4]float64) float64 { return min(v[0], v[1], v[2], v[3]) }
func maxOf(v [4]float64) float64 { return max(v[0], v[1], v[2], v[3]) }

type word struct {
	text string
	box  Rect
}

type line struct {
	words     []word
	box       Rect
	size      float64
	font      string
	invisible bool
	dirX      float64
	dirY      float64
}

func union(a, b Rect) Rect {
	return Rect{min(a.X0, b.X0), min(a.Y0, b.Y0), max(a.X1, b.X1), max(a.Y1, b.Y1)}
}

// lines groups glyphs into lines and words by the rule of contract/openapi.yaml extractText, in the order they were shown: a glyph starts a new line when its baseline direction
// changes, when it is off the current baseline by half the font size, or when it goes back along the baseline by
// more than the font size; within a line a space glyph, or a gap of 0.25 of the font size, ends a word.
func lines(gs []placed) []line {
	var out []line
	var cur *line
	var wtext strings.Builder
	var wbox Rect
	inWord := false
	var last placed
	endWord := func() {
		if inWord && cur != nil {
			cur.words = append(cur.words, word{wtext.String(), wbox})
		}
		wtext.Reset()
		inWord = false
	}
	for _, g := range gs {
		newLine := cur == nil
		if cur != nil {
			along := (g.ox-last.ex)*last.dirX + (g.oy-last.ey)*last.dirY
			across := -(g.ox-last.ex)*last.dirY + (g.oy-last.ey)*last.dirX
			s := max(last.size, g.size, 1e-6)
			if g.dirX*last.dirX+g.dirY*last.dirY < 0.99 || math.Abs(across) > 0.5*s || along < -s || g.invisible != cur.invisible {
				newLine = true
			} else if along > 0.25*s {
				endWord()
			}
		}
		if newLine {
			endWord()
			if cur != nil {
				out = append(out, *cur)
			}
			cur = &line{box: g.box, size: g.size, font: g.font, invisible: g.invisible, dirX: g.dirX, dirY: g.dirY}
		}
		last = g
		cur.box = union(cur.box, g.box)
		if g.space {
			endWord()
			continue
		}
		if !inWord {
			wbox = g.box
			inWord = true
		} else {
			wbox = union(wbox, g.box)
		}
		wtext.WriteString(g.text)
	}
	endWord()
	if cur != nil {
		out = append(out, *cur)
	}
	kept := out[:0]
	for _, l := range out {
		if len(l.words) > 0 {
			l.box = l.words[0].box
			for _, w := range l.words[1:] {
				l.box = union(l.box, w.box)
			}
			kept = append(kept, l)
		}
	}
	return kept
}

func (l line) text() string {
	parts := make([]string, len(l.words))
	for i, w := range l.words {
		parts[i] = w.text
	}
	return strings.Join(parts, " ")
}

// blocks joins lines into paragraph blocks (contract/openapi.yaml extractText): a line joins the block above it when both are horizontal, the
// vertical gap is at most the line's height and their horizontal extents overlap. Blocks are in reading order,
// top to bottom, then left to right.
func blocks(ls []line) [][]line {
	idx := make([]int, len(ls))
	for i := range idx {
		idx[i] = i
	}
	sort.SliceStable(idx, func(a, b int) bool {
		la, lb := ls[idx[a]], ls[idx[b]]
		if math.Abs(la.box.Y0-lb.box.Y0) > 0.5*min(la.box.H(), lb.box.H()) {
			return la.box.Y0 < lb.box.Y0
		}
		return la.box.X0 < lb.box.X0
	})
	var out [][]line
	for _, i := range idx {
		l := ls[i]
		joined := false
		if math.Abs(l.dirY) < 1e-6 && l.dirX > 0 {
			for b := len(out) - 1; b >= 0 && !joined; b-- {
				prev := out[b][len(out[b])-1]
				if math.Abs(prev.dirY) > 1e-6 || prev.dirX <= 0 || prev.invisible != l.invisible {
					continue
				}
				gap := l.box.Y0 - prev.box.Y1
				overlap := min(l.box.X1, prev.box.X1) - max(l.box.X0, prev.box.X0)
				if gap >= -0.5*l.box.H() && gap <= l.box.H() && overlap > 0 {
					out[b] = append(out[b], l)
					joined = true
				}
			}
		}
		if !joined {
			out = append(out, []line{l})
		}
	}
	return out
}

type TextOptions struct {
	Pages string
	Words bool
}

// ExtractText is extractText (contract/openapi.yaml).
func ExtractText(b []byte, password string, l Limits, o TextOptions) (r gen.TextResult) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.TextResult{Problems: []gen.FileProblem{p}}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.TextResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	pages := selectPages(o.Pages, d.Pages)
	doc := docstruct.Document{Unit: "pt"}
	r.Pages = []gen.TextPage{}
	r.Fonts = []gen.Font{}
	seen := map[*fontInfo]bool{}
	for n := 1; n <= d.Pages; n++ {
		pg, err := d.Page(n, pages[n])
		if err != nil {
			return gen.TextResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
		w, h := pg.Size()
		doc.Pages = append(doc.Pages, docstruct.Page{Width: round3(w), Height: round3(h)})
		if !pages[n] {
			continue
		}
		it := d.newInterp(pg)
		it.run(pg.Content, pg.Res, identity)
		for _, f := range it.used {
			if !seen[f] {
				seen[f] = true
				r.Fonts = append(r.Fonts, gen.Font{Name: f.name, Subtype: f.subtype, Embedded: f.embedded, Mapping: gen.FontMapping(f.mapping)})
			}
		}
		tp := gen.TextPage{Page: n, Lines: []gen.Line{}}
		for _, g := range it.glyphs {
			if g.space && g.text == " " && g.mapped {
				continue
			}
			tp.Glyphs++
			switch {
			case !g.mapped:
				tp.Unmapped++
			case privateOrControl(g.text):
				tp.PrivateUse++
			}
			if g.invisible {
				tp.Invisible++
			}
		}
		switch {
		case tp.Glyphs == 0:
			tp.Layer = gen.LayerNone
		case (tp.Unmapped+tp.PrivateUse)*10 >= tp.Glyphs:
			tp.Layer = gen.LayerGarbled
		case tp.Invisible == tp.Glyphs:
			tp.Layer = gen.LayerInvisible
		default:
			tp.Layer = gen.LayerText
		}
		ls := lines(it.glyphs)
		for _, ln := range ls {
			gl := gen.Line{Text: ln.text(), Box: viewBox(ln.box), Size: round3(ln.size), Font: ln.font}
			if ln.invisible {
				gl.Invisible = gen.NewOptBool(true)
			}
			if o.Words {
				for _, w := range ln.words {
					gl.Words = append(gl.Words, gen.Word{Text: w.text, Box: viewBox(w.box)})
				}
			}
			tp.Lines = append(tp.Lines, gl)
		}
		group := docstruct.Element{Type: "group", ID: "pages/" + strconv.Itoa(n), Page: n}
		for _, blk := range blocks(ls) {
			texts := make([]string, len(blk))
			box := blk[0].box
			for i, ln := range blk {
				texts[i] = ln.text()
				box = union(box, ln.box)
			}
			b := viewBox(box)
			group.Children = append(group.Children, docstruct.Element{
				Type: "paragraph", Text: strings.Join(texts, "\n"),
				Box: &docstruct.Box{X0: b.X0, Y0: b.Y0, X1: b.X1, Y1: b.Y1},
			})
		}
		if len(group.Children) > 0 {
			doc.Elements = append(doc.Elements, group)
		}
		r.Pages = append(r.Pages, tp)
	}
	if doc.Elements == nil {
		doc.Elements = []docstruct.Element{}
	}
	r.Document = gen.NewOptDocument(gen.Document(doc))
	return r
}

func viewBox(r Rect) gen.Box {
	return gen.Box{X0: round3(r.X0), Y0: round3(r.Y0), X1: round3(r.X1), Y1: round3(r.Y1)}
}

func privateOrControl(s string) bool {
	for _, r := range s {
		if (r >= 0xE000 && r <= 0xF8FF) || r >= 0xF0000 || (unicode.IsControl(r) && r != '\t' && r != '\n' && r != '\r') {
			return true
		}
	}
	return false
}

// ValidPages says whether a page selection is in the form contract/openapi.yaml gives for TextRequest pages:
// numbers from 1 and ranges a-b with a <= b, separated by commas.
func ValidPages(sel string) bool {
	for _, part := range strings.Split(sel, ",") {
		a, b, isRange := strings.Cut(part, "-")
		lo, err := strconv.Atoi(a)
		if err != nil || lo < 1 || strings.ContainsAny(a, "+ ") {
			return false
		}
		if isRange {
			hi, err := strconv.Atoi(b)
			if err != nil || hi < lo || strings.ContainsAny(b, "+ ") {
				return false
			}
		}
	}
	return true
}

func selectPages(sel string, count int) map[int]bool {
	out := map[int]bool{}
	if sel == "" {
		for n := 1; n <= count; n++ {
			out[n] = true
		}
		return out
	}
	for _, part := range strings.Split(sel, ",") {
		a, b, isRange := strings.Cut(part, "-")
		lo, err1 := strconv.Atoi(a)
		hi := lo
		var err2 error
		if isRange {
			hi, err2 = strconv.Atoi(b)
		}
		if err1 != nil || err2 != nil {
			continue
		}
		for n := max(lo, 1); n <= min(hi, count); n++ {
			out[n] = true
		}
	}
	return out
}
