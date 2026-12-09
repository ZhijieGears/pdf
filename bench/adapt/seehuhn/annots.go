package seehuhn

import (
	"bytes"
	"fmt"
	"math"
	"slices"
	"strconv"

	"seehuhn.de/go/geom/vec"
	sp "seehuhn.de/go/pdf"
	"seehuhn.de/go/pdf/action"
	"seehuhn.de/go/pdf/annotation"
	"seehuhn.de/go/pdf/annotation/decode"
	"seehuhn.de/go/pdf/annotation/fallback"
	"seehuhn.de/go/pdf/destination"
	"seehuhn.de/go/pdf/font"
	"seehuhn.de/go/pdf/graphics/color"
	"seehuhn.de/go/pdf/page"
	"seehuhn.de/go/pdf/pagetree"

	"github.com/ZhijieGears/pdf/bench/adapt/casein"
	"github.com/ZhijieGears/pdf/gen"
	"github.com/ZhijieGears/pdf/ops"
)

// The annotations part: reading, the library decodes each page's annotations (annotation/decode.PageAnnotations)
// with their types, rectangles, text, authors, colours, reply links and quadrilaterals; writing, the library builds
// the annotations (annotation.Text, TextMarkup, Square, FreeText, Link), draws their appearances
// (annotation/fallback, free text outside WinAnsiEncoding in noto_sans_sc) and rewrites each page's annotation
// list in an incremental update (contract/openapi.yaml readAnnotations, annotate). The adapter turns boxes between
// the displayed page and user space (ops.Page) and maps the library's values to the contract's.

type AnnotationsInput struct {
	File     []byte
	Password string
	Pages    string
	Add      []gen.NewAnnotation
	Remove   []string
	Write    bool
	Noto     []byte
}

func PrepareAnnotations(c map[string]any) any {
	f := casein.Input(c)
	in := AnnotationsInput{File: f.Bytes, Password: f.Password}
	if casein.Annotates(c) {
		var req gen.AnnotateRequest
		casein.Request(c, &req)
		in.Write, in.Add, in.Noto = true, req.Add, casein.NotoSansSC()
		for _, t := range req.Remove {
			in.Remove = append(in.Remove, string(t))
		}
		return in
	}
	var req gen.AnnotationsRequest
	casein.Request(c, &req)
	in.Pages = req.Pages.Or("")
	return in
}

func RunAnnotations(in any) any {
	s, _ := in.(AnnotationsInput)
	if s.Write {
		out, p := annotate(s)
		if p != "" {
			return &gen.FileResult{Problems: []gen.FileProblem{p}}
		}
		return &gen.FileResult{File: out}
	}
	r := readAnnotations(s)
	return &r
}

func readAnnotations(s AnnotationsInput) gen.AnnotationsResult {
	r, p := open(s.File, s.Password)
	if p != "" {
		return gen.AnnotationsResult{Problems: []gen.FileProblem{p}}
	}
	refs, err := pagetree.FindPages(r)
	if err != nil || len(refs) == 0 {
		return gen.AnnotationsResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
	}
	x := sp.NewExtractor(r)
	c := sp.CursorAt(x, nil)
	w := &walker{r: r, c: c, pages: refs}
	sel := ops.SelectPages(s.Pages, len(refs))
	res := gen.AnnotationsResult{Annotations: []gen.Annotation{}}
	index := map[sp.Reference]int{}
	var replies []struct {
		at  int
		irt sp.Reference
	}
	for i := range refs {
		if !sel[i+1] {
			continue
		}
		_, pd, err := pagetree.GetPage(r, i)
		if err != nil {
			return gen.AnnotationsResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
		}
		pg, err := c.Decode(pd, page.Decode)
		if err != nil {
			return gen.AnnotationsResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
		}
		view := viewOf(pg)
		arefs, annots, err := decode.PageAnnotations(c, pd["Annots"])
		if err != nil {
			return gen.AnnotationsResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
		}
		for k, a := range annots {
			typ := string(a.AnnotationType())
			if typ == "Widget" || typ == "Popup" {
				continue
			}
			cm := a.GetCommon()
			an := gen.Annotation{Page: i + 1, Type: typ, Box: view.BoxOf(rectOf(cm.Rect))}
			if s := cm.Contents.String(); s != "" {
				an.Contents = gen.NewOptString(s)
			}
			if cm.Name != "" {
				an.Name = gen.NewOptString(cm.Name)
			}
			if cm.LastModified != "" {
				an.Modified = gen.NewOptString(ops.ParseDate(cm.LastModified))
			}
			if col, ok := hexColor(cm.Color); ok {
				an.Color = gen.NewOptString(col)
			}
			var irt sp.Reference
			if m, ok := markupOf(a); ok {
				if u := m.User.String(); u != "" {
					an.Author = gen.NewOptString(u)
				}
				if sj := m.Subject.String(); sj != "" {
					an.Subject = gen.NewOptString(sj)
				}
				irt = m.InReplyTo
			}
			switch a := a.(type) {
			case *annotation.Text:
				if st := textState(a.State); st != "" {
					an.State = gen.NewOptString(st)
				}
			case *annotation.TextMarkup:
				an.Quads = quads(view, a.QuadPoints)
			case *annotation.Link:
				var lk gen.Link
				raw := w.dict(arefs[k])
				if t := w.destPage(r.GetMeta().Catalog, raw["Dest"], 0); t > 0 {
					lk.Target = gen.NewOptInt(t)
				}
				w.action(r.GetMeta().Catalog, raw["A"], &lk)
				an.URI, an.Target = lk.URI, lk.Target
			}
			if k < len(arefs) && arefs[k] != 0 {
				index[arefs[k]] = len(res.Annotations)
			}
			if irt != 0 {
				replies = append(replies, struct {
					at  int
					irt sp.Reference
				}{len(res.Annotations), irt})
			}
			res.Annotations = append(res.Annotations, an)
		}
	}
	for _, rp := range replies {
		if i, ok := index[rp.irt]; ok {
			res.Annotations[rp.at].ReplyTo = gen.NewOptInt(i)
		}
	}
	return res
}

func rectOf(r sp.Rectangle) ops.Rect {
	return ops.Rect{X0: min(r.LLx, r.URx), Y0: min(r.LLy, r.URy), X1: max(r.LLx, r.URx), Y1: max(r.LLy, r.URy)}
}

func quads(view *ops.Page, q []vec.Vec2) []gen.Box {
	var out []gen.Box
	for i := 0; i+4 <= len(q); i += 4 {
		xs := []float64{q[i].X, q[i+1].X, q[i+2].X, q[i+3].X}
		ys := []float64{q[i].Y, q[i+1].Y, q[i+2].Y, q[i+3].Y}
		out = append(out, view.BoxOf(ops.Rect{X0: slices.Min(xs), Y0: slices.Min(ys), X1: slices.Max(xs), Y1: slices.Max(ys)}))
	}
	return out
}

// markupOf is the markup part of an annotation that has one (contract/openapi.yaml).
func markupOf(a annotation.Annotation) (*annotation.Markup, bool) {
	m, ok := a.(interface{ GetMarkup() *annotation.Markup })
	if !ok {
		return nil, false
	}
	return m.GetMarkup(), true
}

func textState(s annotation.TextState) string {
	switch s {
	case annotation.TextStateMarked:
		return "Marked"
	case annotation.TextStateUnmarked:
		return "Unmarked"
	case annotation.TextStateAccepted:
		return "Accepted"
	case annotation.TextStateRejected:
		return "Rejected"
	case annotation.TextStateCancelled:
		return "Cancelled"
	case annotation.TextStateCompleted:
		return "Completed"
	case annotation.TextStateNone:
		return "None"
	case annotation.TextStateUnknown:
	}
	return ""
}

// hexColor is an annotation colour as the contract gives it: RGB, gray, or CMYK by 1 - (c + k)
// (contract/openapi.yaml Annotation color).
func hexColor(c color.Color) (string, bool) {
	var rgb [3]float64
	switch c := c.(type) {
	case color.DeviceGray:
		rgb = [3]float64{float64(c), float64(c), float64(c)}
	case color.DeviceRGB:
		rgb = c
	case color.DeviceCMYK:
		for i := range 3 {
			rgb[i] = 1 - min(1, c[i]+c[3])
		}
	default:
		return "", false
	}
	for i := range rgb {
		rgb[i] = min(max(rgb[i], 0), 1)
	}
	return fmt.Sprintf("#%02X%02X%02X", int(math.Round(rgb[0]*255)), int(math.Round(rgb[1]*255)), int(math.Round(rgb[2]*255))), true
}

func rgbOf(hex string) color.Color {
	v, _ := strconv.ParseUint(hex[1:], 16, 32)
	return color.DeviceRGB{float64(v>>16&255) / 255, float64(v>>8&255) / 255, float64(v&255) / 255}
}

func annotate(s AnnotationsInput) ([]byte, gen.FileProblem) {
	r, p := open(s.File, s.Password)
	if p != "" {
		return nil, p
	}
	// The library opens a file with the most permissive access the password grants (seehuhn.de/go/pdf v0.8.0
	// ReaderOptions); changing annotations needs the permission to annotate (ISO 32000-1 table 22, bit 6).
	if r.GetMeta().Permissions&sp.PermAnnotate == 0 {
		return nil, ops.ProblemPermissions
	}
	refs, err := pagetree.FindPages(r)
	if err != nil || len(refs) == 0 {
		return nil, ops.ProblemMalformed
	}
	for _, a := range s.Add {
		if a.Page < 1 || a.Page > len(refs) {
			return nil, ops.ProblemPageRange
		}
	}
	var buf bytes.Buffer
	w, err := sp.NewUpdaterTo(bytes.NewReader(s.File), int64(len(s.File)), &buf, &sp.UpdateOptions{Password: s.Password})
	if err != nil {
		return nil, ops.ProblemMalformed
	}
	style := &fallback.Style{}
	for _, a := range s.Add {
		if a.Font.Or(gen.NewAnnotationFontHelvetica) == gen.NewAnnotationFontNotoSansSc {
			style.NewContentFont = func() (font.Layouter, error) { return notoFont(s.Noto) }
		}
	}
	g, err := style.New(w.GetMeta().Version)
	if err != nil {
		return nil, ops.ProblemMalformed
	}
	rm := sp.NewResourceManager(w)
	c := sp.NewCursor(w)
	for i, ref := range refs {
		var add []gen.NewAnnotation
		for _, a := range s.Add {
			if a.Page == i+1 {
				add = append(add, a)
			}
		}
		_, pd, err := pagetree.GetPage(r, i)
		if err != nil {
			return nil, ops.ProblemMalformed
		}
		old, err := c.Decode(ref, page.Decode)
		if err != nil {
			return nil, ops.ProblemMalformed
		}
		view := viewOf(old)
		if rot, err := c.Decode(pd, page.Decode); err == nil {
			view = viewOf(rot) // with the attributes the page inherits (ISO 32000-1 7.7.3.4)
		}
		if len(add) == 0 && (old.Annots == nil || len(s.Remove) == 0) {
			continue
		}
		annots := &page.Annots{}
		var kept []annotation.Annotation
		removed := map[sp.Reference]bool{}
		if old.Annots != nil {
			annots.SingleUse = old.Annots.SingleUse
			for _, a := range old.Annots.List {
				if slices.Contains(s.Remove, string(a.AnnotationType())) {
					removed[w.Origin(a)] = true
					continue
				}
				kept = append(kept, a)
			}
			// Pop-ups and replies of what is removed go with it (contract/openapi.yaml annotate).
			for _, a := range kept {
				if pu, ok := a.(*annotation.Popup); ok && removed[pu.Parent] {
					continue
				}
				if m, ok := markupOf(a); ok && removed[m.InReplyTo] {
					continue
				}
				annots.Add(a)
			}
		}
		for _, a := range add {
			na, err := newAnnotation(a, view, refs)
			if err != nil {
				return nil, ops.ProblemMalformed
			}
			rect := na.GetCommon().Rect
			if err := g.AddAppearance(na); err != nil {
				return nil, ops.ProblemMalformed
			}
			// The library widens a note to its 24 pt icon and a markup by its stroke; the box asked for stays the
			// annotation's, the appearance scaled into it (ISO 32000-1 12.5.5) (contract/openapi.yaml annotate).
			na.GetCommon().Rect = rect
			annots.Add(na)
		}
		if old.Annots != nil && w.Origin(old.Annots) != 0 {
			if _, err := rm.Replace(old.Annots, annots); err != nil {
				return nil, ops.ProblemMalformed
			}
			continue
		}
		np := *old
		np.Annots = annots
		if _, err := rm.Replace(old, &np); err != nil {
			return nil, ops.ProblemMalformed
		}
	}
	if err := rm.Close(); err != nil {
		return nil, ops.ProblemMalformed
	}
	if err := w.Close(); err != nil {
		return nil, ops.ProblemMalformed
	}
	return buf.Bytes(), ""
}

// newAnnotation is the library's annotation for one the contract adds, its boxes turned into user space (contract/openapi.yaml NewAnnotation).
func newAnnotation(a gen.NewAnnotation, view *ops.Page, pages []sp.Reference) (annotation.Annotation, error) {
	rect := userRect(view, a.Box)
	cm := annotation.Common{Rect: rect, Contents: sp.Text(a.Contents.Or("")), Flags: annotation.FlagPrint}
	mk := annotation.Markup{User: sp.Text(a.Author.Or("")), Subject: sp.Text(a.Subject.Or(""))}
	col := rgbOf(a.Color.Or("#FFFF00"))
	switch a.Type {
	case gen.NewAnnotationTypeText:
		cm.Color = col
		return &annotation.Text{Common: cm, Markup: mk, Icon: annotation.TextIconNote}, nil
	case gen.NewAnnotationTypeHighlight, gen.NewAnnotationTypeUnderline, gen.NewAnnotationTypeStrikeOut, gen.NewAnnotationTypeSquiggly:
		cm.Color = col
		types := map[gen.NewAnnotationType]annotation.TextMarkupType{
			gen.NewAnnotationTypeHighlight: annotation.TextMarkupTypeHighlight, gen.NewAnnotationTypeUnderline: annotation.TextMarkupTypeUnderline,
			gen.NewAnnotationTypeStrikeOut: annotation.TextMarkupTypeStrikeOut, gen.NewAnnotationTypeSquiggly: annotation.TextMarkupTypeSquiggly,
		}
		boxes := a.Quads
		if len(boxes) == 0 {
			boxes = []gen.Box{a.Box}
		}
		var q []vec.Vec2
		// The annotation covers its quadrilaterals (contract/openapi.yaml NewAnnotation quads).
		cm.Rect = userRect(view, boxes[0])
		for _, b := range boxes {
			u := userRect(view, b)
			cm.Rect = sp.Rectangle{LLx: min(cm.Rect.LLx, u.LLx), LLy: min(cm.Rect.LLy, u.LLy), URx: max(cm.Rect.URx, u.URx), URy: max(cm.Rect.URy, u.URy)}
			// Upper left, upper right, lower left, lower right, as viewers read them (ISO 32000-1 table 179).
			q = append(q, vec.Vec2{X: u.LLx, Y: u.URy}, vec.Vec2{X: u.URx, Y: u.URy}, vec.Vec2{X: u.LLx, Y: u.LLy}, vec.Vec2{X: u.URx, Y: u.LLy})
		}
		return &annotation.TextMarkup{Common: cm, Markup: mk, Type: types[a.Type], QuadPoints: q}, nil
	case gen.NewAnnotationTypeSquare:
		cm.Color = col
		return &annotation.Square{Common: cm, Markup: mk}, nil
	case gen.NewAnnotationTypeCircle:
		cm.Color = col
		return &annotation.Circle{Common: cm, Markup: mk}, nil
	case gen.NewAnnotationTypeFreeText:
		return &annotation.FreeText{Common: cm, Markup: mk, DefaultAppearance: fmt.Sprintf("/Helv %g Tf 0 g", a.Size.Or(12))}, nil
	case gen.NewAnnotationTypeLink:
		lk := &annotation.Link{Common: cm}
		if u, ok := a.URI.Get(); ok {
			lk.Action = &action.URI{URI: u}
		} else {
			lk.Destination = &destination.Fit{Page: pages[a.Target.Or(1)-1]}
		}
		return lk, nil
	}
	return nil, fmt.Errorf("annotation type %s", a.Type)
}

// userRect is a box of the displayed page in user space (contract/openapi.yaml, Coordinates).
func userRect(view *ops.Page, b gen.Box) sp.Rectangle {
	ax, ay := view.FromView(b.X0, b.Y0)
	bx, by := view.FromView(b.X1, b.Y1)
	return sp.Rectangle{LLx: min(ax, bx), LLy: min(ay, by), URx: max(ax, bx), URy: max(ay, by)}
}
