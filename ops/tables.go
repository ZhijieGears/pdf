package ops

import (
	"math"
	"slices"
	"sort"
	"strconv"
	"strings"

	"github.com/ZhijieGears/gearkit/go/docstruct"

	"github.com/ZhijieGears/pdf/gen"
)

// Tables are found from the page's ruling (contract/openapi.yaml extractTables): rules that cross make a grid,
// cells are the grid's squares merged where the rule between them is missing, and each word goes to the cell its
// centre is in.

const ruleTol = 2.0 // rules closer than this are one; a rule reaching within it of another touches it (contract/openapi.yaml extractTables)

// mergeRules joins rules on one line (within ruleTol) that overlap or touch (contract/openapi.yaml extractTables).
func mergeRules(rs []rule) []rule {
	sort.Slice(rs, func(i, j int) bool {
		if rs[i].horizontal != rs[j].horizontal {
			return rs[i].horizontal
		}
		if math.Abs(rs[i].at-rs[j].at) > ruleTol {
			return rs[i].at < rs[j].at
		}
		return rs[i].from < rs[j].from
	})
	var out []rule
	for _, r := range rs {
		if n := len(out); n > 0 {
			last := &out[n-1]
			if last.horizontal == r.horizontal && math.Abs(last.at-r.at) <= ruleTol && r.from <= last.to+ruleTol {
				last.to = max(last.to, r.to)
				continue
			}
		}
		out = append(out, r)
	}
	return out
}

func crosses(h, v rule) bool {
	return v.at >= h.from-ruleTol && v.at <= h.to+ruleTol && h.at >= v.from-ruleTol && h.at <= v.to+ruleTol
}

// positions are the distinct values, ruleTol apart (contract/openapi.yaml extractTables).
func positions(vs []float64) []float64 {
	slices.Sort(vs)
	var out []float64
	for _, v := range vs {
		if len(out) == 0 || v-out[len(out)-1] > ruleTol {
			out = append(out, v)
		}
	}
	return out
}

type cellOut struct {
	r0, c0, r1, c1 int // rows r0 to r1, columns c0 to c1, inclusive (contract/openapi.yaml extractTables)
	words          []Word
}

// Word is a word with its box on the displayed page and the line it is on (contract/openapi.yaml extractTables).
type Word struct {
	Text string
	Box  Rect
	Line int
}

// findTables makes tables from the rules of a page and puts the words in their cells (contract/openapi.yaml extractTables).
func findTables(rs []rule, words []Word, page int, tableIndex *int) []docstruct.Element {
	rs = mergeRules(rs)
	var hs, vs []rule
	for _, r := range rs {
		if r.horizontal {
			hs = append(hs, r)
		} else {
			vs = append(vs, r)
		}
	}
	// Connected groups of rules that cross (contract/openapi.yaml extractTables).
	parent := make([]int, len(hs)+len(vs))
	for i := range parent {
		parent[i] = i
	}
	find := func(i int) int {
		for parent[i] != i {
			parent[i] = parent[parent[i]]
			i = parent[i]
		}
		return i
	}
	for i, h := range hs {
		for j, v := range vs {
			if crosses(h, v) {
				parent[find(i)] = find(len(hs) + j)
			}
		}
	}
	groups := map[int][]int{}
	for i := range parent {
		groups[find(i)] = append(groups[find(i)], i)
	}
	var keys []int
	for k := range groups {
		keys = append(keys, k)
	}
	slices.Sort(keys)
	var tables []docstruct.Element
	var boxes []Rect
	for _, k := range keys {
		var gh, gv []rule
		for _, i := range groups[k] {
			if i < len(hs) {
				gh = append(gh, hs[i])
			} else {
				gv = append(gv, vs[i-len(hs)])
			}
		}
		if len(gh) < 2 || len(gv) < 2 {
			continue
		}
		var yv, xv []float64
		for _, h := range gh {
			yv = append(yv, h.at)
		}
		for _, v := range gv {
			xv = append(xv, v.at)
		}
		ys, xs := positions(yv), positions(xv)
		if len(ys) < 2 || len(xs) < 2 {
			continue
		}
		hasH := func(y, xa, xb float64) bool {
			for _, h := range gh {
				if math.Abs(h.at-y) <= ruleTol && h.from <= xa+ruleTol && h.to >= xb-ruleTol {
					return true
				}
			}
			return false
		}
		hasV := func(x, ya, yb float64) bool {
			for _, v := range gv {
				if math.Abs(v.at-x) <= ruleTol && v.from <= ya+ruleTol && v.to >= yb-ruleTol {
					return true
				}
			}
			return false
		}
		rows, cols := len(ys)-1, len(xs)-1
		id := make([]int, rows*cols)
		for i := range id {
			id[i] = i
		}
		root := func(i int) int {
			for id[i] != i {
				id[i] = id[id[i]]
				i = id[i]
			}
			return i
		}
		for r := range rows {
			for c := range cols {
				if c+1 < cols && !hasV(xs[c+1], ys[r], ys[r+1]) {
					id[root(r*cols+c)] = root(r*cols + c + 1)
				}
				if r+1 < rows && !hasH(ys[r+1], xs[c], xs[c+1]) {
					id[root(r*cols+c)] = root((r+1)*cols + c)
				}
			}
		}
		cells := map[int]*cellOut{}
		for r := range rows {
			for c := range cols {
				k := root(r*cols + c)
				if cl, ok := cells[k]; ok {
					cl.r0, cl.c0, cl.r1, cl.c1 = min(cl.r0, r), min(cl.c0, c), max(cl.r1, r), max(cl.c1, c)
				} else {
					cells[k] = &cellOut{r0: r, c0: c, r1: r, c1: c}
				}
			}
		}
		box := Rect{xs[0], ys[0], xs[cols], ys[rows]}
		for _, w := range words {
			cx, cy := (w.Box.X0+w.Box.X1)/2, (w.Box.Y0+w.Box.Y1)/2
			if cx < box.X0 || cx > box.X1 || cy < box.Y0 || cy > box.Y1 {
				continue
			}
			c := sort.SearchFloat64s(xs, cx) - 1
			r := sort.SearchFloat64s(ys, cy) - 1
			if r < 0 || c < 0 || r >= rows || c >= cols {
				continue
			}
			cl := cells[root(r*cols+c)]
			cl.words = append(cl.words, w)
		}
		*tableIndex++
		table := docstruct.Element{Type: docstruct.Table, ID: "tables/" + strconv.Itoa(*tableIndex), Page: page, Box: dsBox(box)}
		for r := range rows {
			row := docstruct.Element{Type: docstruct.Row}
			var here []*cellOut
			for _, cl := range cells {
				if cl.r0 == r {
					here = append(here, cl)
				}
			}
			sort.Slice(here, func(i, j int) bool { return here[i].c0 < here[j].c0 })
			for _, cl := range here {
				ce := docstruct.Element{Type: docstruct.Cell, Box: dsBox(Rect{xs[cl.c0], ys[cl.r0], xs[cl.c1+1], ys[cl.r1+1]}), Text: cellText(cl.words)}
				if cl.r1 > cl.r0 {
					ce.RowSpan = cl.r1 - cl.r0 + 1
				}
				if cl.c1 > cl.c0 {
					ce.ColSpan = cl.c1 - cl.c0 + 1
				}
				row.Children = append(row.Children, ce)
			}
			if len(row.Children) > 0 {
				table.Children = append(table.Children, row)
			}
		}
		tables = append(tables, table)
		boxes = append(boxes, box)
	}
	// Tables in reading order: top to bottom, then left to right (contract/openapi.yaml extractTables).
	idx := make([]int, len(tables))
	for i := range idx {
		idx[i] = i
	}
	sort.SliceStable(idx, func(a, b int) bool {
		if math.Abs(boxes[idx[a]].Y0-boxes[idx[b]].Y0) > ruleTol {
			return boxes[idx[a]].Y0 < boxes[idx[b]].Y0
		}
		return boxes[idx[a]].X0 < boxes[idx[b]].X0
	})
	out := make([]docstruct.Element, len(tables))
	for i, k := range idx {
		out[i] = tables[k]
	}
	return out
}

// cellText joins a cell's words: words of one line with a space, lines with a line break, in the order shown (contract/openapi.yaml extractTables).
func cellText(ws []Word) string {
	var b strings.Builder
	for i, w := range ws {
		if i > 0 {
			if ws[i-1].Line == w.Line {
				b.WriteByte(' ')
			} else {
				b.WriteByte('\n')
			}
		}
		b.WriteString(w.Text)
	}
	return b.String()
}

func dsBox(r Rect) *docstruct.Box {
	return &docstruct.Box{X0: round3(r.X0), Y0: round3(r.Y0), X1: round3(r.X1), Y1: round3(r.Y1)}
}

// ExtractTables is extractTables (contract/openapi.yaml).
func ExtractTables(b []byte, password string, l Limits, o TextOptions) (r gen.TablesResult, err error) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.TablesResult{Problems: []gen.FileProblem{p}}, nil
	}
	if !d.MayExtract(b, password, o.IgnorePermissions) {
		return gen.TablesResult{Problems: []gen.FileProblem{ProblemExtraction}}, nil
	}
	d.CMaps = o.CMaps
	defer func() {
		if rec := recover(); rec != nil {
			r, err = gen.TablesResult{Problems: []gen.FileProblem{ProblemMalformed}}, nil
		}
	}()
	pages := SelectPages(o.Pages, d.Pages)
	doc := docstruct.Document{Unit: "pt", Elements: []docstruct.Element{}}
	n := 0
	for p := 1; p <= d.Pages; p++ {
		pg, err := d.Page(p, pages[p])
		if err != nil {
			return gen.TablesResult{Problems: []gen.FileProblem{ProblemMalformed}}, nil
		}
		w, h := pg.Size()
		doc.Pages = append(doc.Pages, docstruct.Page{Width: round3(w), Height: round3(h)})
		if !pages[p] {
			continue
		}
		it := d.newInterp(pg)
		var rs []rule
		it.rules = &rs
		it.run(pg.Content, pg.Res, identity)
		var words []Word
		for i, ln := range lines(it.glyphs) {
			for _, wd := range ln.words {
				words = append(words, Word{Text: wd.text, Box: wd.box, Line: i})
			}
		}
		if ts := findTables(rs, words, p, &n); len(ts) > 0 {
			doc.Elements = append(doc.Elements, docstruct.Element{Type: docstruct.Group, ID: "pages/" + strconv.Itoa(p), Page: p, Children: ts})
		}
	}
	if d.dataErr != nil {
		return gen.TablesResult{}, d.dataErr
	}
	r.Document = gen.NewOptDocument(gen.Document(doc))
	return r, nil
}
