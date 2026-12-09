package ops

import "math"

// A rule is a straight horizontal or vertical line painted on the page, on the displayed page (contract
// coordinates): the ruling of a table (contract/openapi.yaml extractTables).
type rule struct {
	horizontal bool
	at         float64 // y of a horizontal rule, x of a vertical one (contract/openapi.yaml extractTables)
	from, to   float64
}

// pathState is the current path of the content stream (ISO 32000-1 8.5.2): subpaths of points in user space, a
// subpath with a curve marked as not straight.
type pathState struct {
	subpaths [][][2]float64
	curved   []bool
}

// path follows the path construction and painting operators (ISO 32000-1 8.5.2, 8.5.3) and, when the path is
// painted, keeps its straight horizontal and vertical segments as rules: stroked segments as they are, filled
// rectangles thinner than 2 pt as the line along them, other filled rectangles as their four edges.
func (it *interp) path(op string, a []tok, ctm matrix, num func([]tok, int) float64) {
	ps := &it.pathSt
	pt := func(x, y float64) [2]float64 {
		ux, uy := ctm.apply(x, y)
		vx, vy := it.page.ToView(ux, uy)
		return [2]float64{vx, vy}
	}
	cur := func() *[][2]float64 {
		if len(ps.subpaths) == 0 {
			ps.subpaths, ps.curved = append(ps.subpaths, nil), append(ps.curved, false)
		}
		return &ps.subpaths[len(ps.subpaths)-1]
	}
	switch op {
	case "m":
		ps.subpaths = append(ps.subpaths, [][2]float64{pt(num(a, 0), num(a, 1))})
		ps.curved = append(ps.curved, false)
	case "l":
		s := cur()
		*s = append(*s, pt(num(a, 0), num(a, 1)))
	case "re":
		x, y, w, h := num(a, 0), num(a, 1), num(a, 2), num(a, 3)
		ps.subpaths = append(ps.subpaths, [][2]float64{pt(x, y), pt(x+w, y), pt(x+w, y+h), pt(x, y+h), pt(x, y)})
		ps.curved = append(ps.curved, false)
	case "h":
		if s := cur(); len(*s) > 0 {
			*s = append(*s, (*s)[0])
		}
	case "c", "v", "y":
		cur()
		ps.curved[len(ps.curved)-1] = true
		n := len(a)
		s := cur()
		*s = append(*s, pt(num(a, n-2), num(a, n-1)))
	default:
		stroke := op == "S" || op == "s" || op == "B" || op == "B*" || op == "b" || op == "b*"
		fill := op != "S" && op != "s" && op != "n"
		for i, sp := range ps.subpaths {
			if ps.curved[i] {
				continue
			}
			if op == "s" || op == "b" || op == "b*" {
				if len(sp) > 0 {
					sp = append(sp, sp[0])
				}
			}
			if stroke {
				for k := 1; k < len(sp); k++ {
					it.addRule(sp[k-1], sp[k])
				}
			}
			if fill && !stroke {
				it.fillRect(sp)
			}
		}
		ps.subpaths, ps.curved = nil, nil
	}
}

func (it *interp) addRule(p, q [2]float64) {
	const tol = 0.5
	switch {
	case math.Abs(p[1]-q[1]) <= tol && math.Abs(p[0]-q[0]) > tol:
		*it.rules = append(*it.rules, rule{true, (p[1] + q[1]) / 2, min(p[0], q[0]), max(p[0], q[0])})
	case math.Abs(p[0]-q[0]) <= tol && math.Abs(p[1]-q[1]) > tol:
		*it.rules = append(*it.rules, rule{false, (p[0] + q[0]) / 2, min(p[1], q[1]), max(p[1], q[1])})
	}
}

// fillRect takes a filled subpath that is an axis-aligned rectangle (contract/openapi.yaml extractTables).
func (it *interp) fillRect(sp [][2]float64) {
	if len(sp) < 4 || len(sp) > 5 {
		return
	}
	x0, y0, x1, y1 := sp[0][0], sp[0][1], sp[0][0], sp[0][1]
	for _, p := range sp {
		x0, y0, x1, y1 = min(x0, p[0]), min(y0, p[1]), max(x1, p[0]), max(y1, p[1])
	}
	for _, p := range sp {
		if (math.Abs(p[0]-x0) > 0.5 && math.Abs(p[0]-x1) > 0.5) || (math.Abs(p[1]-y0) > 0.5 && math.Abs(p[1]-y1) > 0.5) {
			return // not a rectangle with its sides along the page's axes (contract/openapi.yaml extractTables)
		}
	}
	switch {
	case y1-y0 < 2 && x1-x0 >= 2:
		*it.rules = append(*it.rules, rule{true, (y0 + y1) / 2, x0, x1})
	case x1-x0 < 2 && y1-y0 >= 2:
		*it.rules = append(*it.rules, rule{false, (x0 + x1) / 2, y0, y1})
	case x1-x0 >= 2 && y1-y0 >= 2:
		*it.rules = append(*it.rules, rule{true, y0, x0, x1}, rule{true, y1, x0, x1}, rule{false, x0, y0, y1}, rule{false, x1, y0, y1})
	}
}
