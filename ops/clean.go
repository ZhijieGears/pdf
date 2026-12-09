package ops

import (
	"bytes"
	"sort"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// Kinds of what sanitize and removeHidden remove (contract/openapi.yaml RemovedKind).
const (
	KindScripts      = "scripts"
	KindActions      = "actions"
	KindEmbedded     = "embedded"
	KindMetadata     = "metadata"
	KindHiddenLayers = "hidden_layers"
	KindInvisible    = "invisible_text"
	KindComments     = "comments"
	KindThumbnails   = "thumbnails"
)

// externalAction says whether an action type is one that reaches outside the document or send data out (ISO 32000-1 12.6.4).
func externalAction(s string) bool {
	switch s {
	case "Launch", "URI", "GoToR", "GoToE", "SubmitForm", "ImportData", "RichMediaExecute", "Movie", "Sound", "Rendition":
		return true
	}
	return false
}

type cleaner struct {
	d       *Doc
	kinds   map[string]bool
	removed map[string]int
	seen    map[types.Object]bool
}

func newCleaner(d *Doc, kinds []string) *cleaner {
	c := &cleaner{d: d, kinds: map[string]bool{}, removed: map[string]int{}}
	for _, k := range kinds {
		c.kinds[k] = true
	}
	return c
}

func (c *cleaner) result() []gen.RemovedCount {
	out := []gen.RemovedCount{}
	keys := make([]string, 0, len(c.removed))
	for k := range c.removed {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		out = append(out, gen.RemovedCount{Kind: gen.RemovedKind(k), Count: c.removed[k]})
	}
	return out
}

// eachDict calls f with every dictionary of the file (ISO 32000-1 7.3.7): each object of the cross-reference table and the direct
// dictionaries inside them, so actions written directly in an annotation or a catalog are found too.
func (c *cleaner) eachDict(f func(types.Dict)) {
	nrs := make([]int, 0, len(c.d.Ctx.Table))
	for n := range c.d.Ctx.Table {
		nrs = append(nrs, n)
	}
	sort.Ints(nrs)
	var walk func(o types.Object, depth int)
	walk = func(o types.Object, depth int) {
		if depth > 64 {
			return
		}
		switch v := o.(type) {
		case types.Dict:
			f(v)
			for _, k := range sortedKeys(v) {
				walk(v[k], depth+1)
			}
		case types.StreamDict:
			f(v.Dict)
			for _, k := range sortedKeys(v.Dict) {
				walk(v.Dict[k], depth+1)
			}
		case types.Array:
			for _, e := range v {
				walk(e, depth+1)
			}
		}
	}
	for _, n := range nrs {
		if e := c.d.Ctx.Table[n]; e != nil && !e.Free && e.Object != nil {
			walk(e.Object, 0)
		}
	}
	if c.d.Ctx.RootDict != nil {
		walk(c.d.Ctx.RootDict, 0)
	}
}

// actionKind is the kind an action belongs to (ISO 32000-1 12.6.4), or "" when it stays.
func (c *cleaner) actionKind(o types.Object) string {
	a := c.d.Dict(o)
	if a == nil {
		return ""
	}
	s := c.d.Name(a["S"])
	switch {
	case s == "JavaScript" && c.kinds[KindScripts]:
		return KindScripts
	case externalAction(s) && c.kinds[KindActions]:
		return KindActions
	}
	for _, n := range nextActions(c.d, a) {
		if k := c.actionKind(n); k != "" {
			return k
		}
	}
	return ""
}

func nextActions(d *Doc, a types.Dict) []types.Object {
	switch n := d.Deref(a["Next"]).(type) {
	case types.Dict:
		return []types.Object{n}
	case types.Array:
		return n
	}
	return nil
}

// Sanitize is sanitize (contract/openapi.yaml).
func Sanitize(b []byte, password string, l Limits, kinds []string) (r gen.CleanResult) {
	return clean(b, password, l, kinds, func(c *cleaner) {
		c.eachDict(func(d types.Dict) {
			for _, key := range []string{"A", "OpenAction"} {
				if k := c.actionKind(d[key]); k != "" {
					delete(d, key)
					c.removed[k]++
				}
			}
			if aa := c.d.Dict(d["AA"]); aa != nil {
				for _, key := range sortedKeys(aa) {
					if k := c.actionKind(aa[key]); k != "" {
						delete(aa, key)
						c.removed[k]++
					}
				}
				if len(aa) == 0 {
					delete(d, "AA")
				}
			}
		})
		cat := c.d.Catalog()
		names := c.d.Dict(cat["Names"])
		if names != nil && c.kinds[KindScripts] && names["JavaScript"] != nil {
			c.d.nameTree(c.d.Dict(names["JavaScript"]), 0, func(string, types.Object) { c.removed[KindScripts]++ })
			delete(names, "JavaScript")
		}
		if af := c.d.Dict(cat["AcroForm"]); af != nil && c.kinds[KindScripts] && af["XFA"] != nil {
			// XFA forms carry their own scripts (ISO 32000-1 12.7.8); without them the AcroForm fields remain.
			delete(af, "XFA")
			c.removed[KindScripts]++
		}
		if c.kinds[KindEmbedded] {
			if names != nil && names["EmbeddedFiles"] != nil {
				c.d.nameTree(c.d.Dict(names["EmbeddedFiles"]), 0, func(string, types.Object) { c.removed[KindEmbedded]++ })
				delete(names, "EmbeddedFiles")
			}
			delete(cat, "Collection")
			c.dropAnnots(func(a types.Dict) string {
				switch c.d.Name(a["Subtype"]) {
				case "FileAttachment", "RichMedia", "Screen", "Movie", "Sound", "3D":
					return KindEmbedded
				}
				return ""
			})
		}
	})
}

// dropAnnots removes from every page's Annots (ISO 32000-1 12.5.2) the annotations that kind names a kind for.
func (c *cleaner) dropAnnots(kind func(types.Dict) string) {
	for n := 1; n <= c.d.Pages; n++ {
		pg, err := c.d.Page(n, false)
		if err != nil {
			continue
		}
		annots := c.d.Array(pg.Dict["Annots"])
		if annots == nil {
			continue
		}
		kept := types.Array{}
		for _, o := range annots {
			a := c.d.Dict(o)
			if k := kind(a); a != nil && k != "" {
				c.removed[k]++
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

func clean(b []byte, password string, l Limits, kinds []string, f func(*cleaner)) (r gen.CleanResult) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.CleanResult{Problems: []gen.FileProblem{p}}
	}
	if !d.mayChange(b, password) {
		return gen.CleanResult{Problems: []gen.FileProblem{ProblemPermissions}}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.CleanResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	c := newCleaner(d, kinds)
	f(c)
	out, p := d.Write()
	if p != "" {
		return gen.CleanResult{Problems: []gen.FileProblem{p}}
	}
	return gen.CleanResult{File: out, Removed: c.result()}
}

// RemoveHidden is removeHidden (contract/openapi.yaml).
func RemoveHidden(b []byte, password string, l Limits, kinds []string) gen.CleanResult {
	return clean(b, password, l, kinds, func(c *cleaner) {
		cat := c.d.Catalog()
		if c.kinds[KindMetadata] {
			if c.d.Ctx.Info != nil {
				if info := c.d.Dict(*c.d.Ctx.Info); len(info) > 0 {
					c.removed[KindMetadata] += len(info)
					for k := range info {
						delete(info, k)
					}
				}
			}
			for k := range c.d.Ctx.DirectInfoDict {
				delete(c.d.Ctx.DirectInfoDict, k)
				c.removed[KindMetadata]++
			}
			// XMP on the catalog and on any object, and the private data of the applications that wrote the
			// file (ISO 32000-1 14.3.2, 14.5).
			c.eachDict(func(d types.Dict) {
				for _, key := range []string{"Metadata", "PieceInfo"} {
					if d[key] != nil {
						delete(d, key)
						c.removed[KindMetadata]++
					}
				}
			})
		}
		if c.kinds[KindThumbnails] {
			for n := 1; n <= c.d.Pages; n++ {
				if pg, err := c.d.Page(n, false); err == nil && pg.Dict["Thumb"] != nil {
					delete(pg.Dict, "Thumb")
					c.removed[KindThumbnails]++
				}
			}
		}
		if c.kinds[KindComments] {
			c.dropAnnots(func(a types.Dict) string {
				switch c.d.Name(a["Subtype"]) {
				case "Link", "Widget", "PrinterMark", "TrapNet", "Watermark", "":
					return ""
				}
				return KindComments
			})
		}
		if c.kinds[KindHiddenLayers] || c.kinds[KindInvisible] {
			c.rewriteContents(c.hiddenGroups(cat))
		}
		if c.kinds[KindHiddenLayers] {
			c.dropAnnots(func(a types.Dict) string {
				if c.hiddenOC(a["OC"], c.hiddenGroups(cat)) {
					return KindHiddenLayers
				}
				return ""
			})
		}
	})
}

// hiddenGroups are the optional content groups the default configuration turns off (ISO 32000-1 8.11.4.3):
// BaseState OFF turns off every group not listed ON.
func (c *cleaner) hiddenGroups(cat types.Dict) map[int]bool {
	out := map[int]bool{}
	ocp := c.d.Dict(cat["OCProperties"])
	if ocp == nil {
		return out
	}
	def := c.d.Dict(ocp["D"])
	refNr := func(o types.Object) int {
		if r, ok := o.(types.IndirectRef); ok {
			return r.ObjectNumber.Value()
		}
		return 0
	}
	if def != nil && c.d.Name(def["BaseState"]) == "OFF" {
		on := map[int]bool{}
		for _, o := range c.d.Array(def["ON"]) {
			on[refNr(o)] = true
		}
		for _, o := range c.d.Array(ocp["OCGs"]) {
			if n := refNr(o); n > 0 && !on[n] {
				out[n] = true
			}
		}
	}
	if def != nil {
		for _, o := range c.d.Array(def["OFF"]) {
			if n := refNr(o); n > 0 {
				out[n] = true
			}
		}
	}
	return out
}

// hiddenOC says whether an OC entry (a group, or a membership dictionary whose OCGs are all hidden under the
// default policy AnyOn, ISO 32000-1 8.11.2.2) is hidden.
func (c *cleaner) hiddenOC(o types.Object, hidden map[int]bool) bool {
	ref, ok := o.(types.IndirectRef)
	if !ok || len(hidden) == 0 {
		return false
	}
	if hidden[ref.ObjectNumber.Value()] {
		return true
	}
	d := c.d.Dict(o)
	if d == nil || c.d.Name(d["Type"]) != "OCMD" {
		return false
	}
	groups := c.d.Array(d["OCGs"])
	if groups == nil {
		if g, ok := d["OCGs"].(types.IndirectRef); ok {
			groups = types.Array{g}
		}
	}
	if len(groups) == 0 {
		return false
	}
	for _, g := range groups {
		r, ok := g.(types.IndirectRef)
		if !ok || !hidden[r.ObjectNumber.Value()] {
			return false
		}
	}
	return true
}

// rewriteContents filters every page's content and every form XObject's content (ISO 32000-1 7.8.2, 8.10).
func (c *cleaner) rewriteContents(hidden map[int]bool) {
	done := map[int]bool{}
	for n := 1; n <= c.d.Pages; n++ {
		pg, err := c.d.Page(n, true)
		if err != nil {
			continue
		}
		if out, changed := c.filter(pg.Content, pg.Res, hidden); changed {
			sd, err := c.d.Ctx.NewStreamDictForBuf(out)
			if err != nil {
				continue
			}
			if err := sd.Encode(); err != nil {
				continue
			}
			ref, err := c.d.Ctx.IndRefForNewObject(*sd)
			if err != nil {
				continue
			}
			pg.Dict["Contents"] = *ref
		}
		c.rewriteForms(pg.Res, hidden, done, 0)
	}
}

func (c *cleaner) rewriteForms(res types.Dict, hidden map[int]bool, done map[int]bool, depth int) {
	xo := c.d.Dict(res["XObject"])
	if xo == nil || depth > 12 {
		return
	}
	for _, name := range sortedKeys(xo) {
		ref, ok := xo[name].(types.IndirectRef)
		if !ok || done[ref.ObjectNumber.Value()] {
			continue
		}
		done[ref.ObjectNumber.Value()] = true
		e := c.d.Ctx.Table[ref.ObjectNumber.Value()]
		if e == nil {
			continue
		}
		sd, ok := e.Object.(types.StreamDict)
		if !ok || c.d.Name(sd.Dict["Subtype"]) != "Form" {
			continue
		}
		if err := sd.DecodeWithLimit(c.d.l.DecodedBytes); err != nil {
			continue
		}
		r := c.d.Dict(sd.Dict["Resources"])
		if r == nil {
			r = res
		}
		if out, changed := c.filter(sd.Content, r, hidden); changed {
			sd.Content = out
			if err := sd.Encode(); err == nil {
				e.Object = sd
			}
		}
		c.rewriteForms(r, hidden, done, depth+1)
	}
}

// filter drops from a content stream what removeHidden removes: marked content tied to a hidden optional content
// group (BDC /OC, ISO 32000-1 8.11.3.2), XObjects whose OC is hidden (8.11.3.3), and text shown with rendering
// mode 3 or 7, keeping the positioning that text did (' and " become T*, with Tw and Tc for ").
func (c *cleaner) filter(content []byte, res types.Dict, hidden map[int]bool) ([]byte, bool) {
	var out bytes.Buffer
	changed := false
	var marks []bool
	hiddenDepth := 0
	render := 0
	var renders []int
	props := c.d.Dict(res["Properties"])
	xo := c.d.Dict(res["XObject"])
	eachOpSpan(content, contentArgs, func(op string, args []tok, span []byte) {
		keep := true
		switch op {
		case "BDC", "BMC":
			h := false
			if op == "BDC" && len(args) == 2 && args[0].kind == tokName && args[0].name() == "OC" && args[1].kind == tokName && props != nil {
				h = c.kinds[KindHiddenLayers] && c.hiddenOC(props[args[1].name()], hidden)
			}
			marks = append(marks, h)
			if h {
				hiddenDepth++
				changed = true
				c.removed[KindHiddenLayers]++
			}
		case "EMC":
			if len(marks) > 0 {
				if marks[len(marks)-1] {
					hiddenDepth--
					keep = false
				}
				marks = marks[:len(marks)-1]
			}
		case "q":
			renders = append(renders, render)
		case "Q":
			if len(renders) > 0 {
				render = renders[len(renders)-1]
				renders = renders[:len(renders)-1]
			}
		case "Tr":
			if len(args) == 1 {
				render = int(args[0].num)
			}
		case "Do":
			if c.kinds[KindHiddenLayers] && len(args) == 1 && xo != nil {
				if x := c.d.Dict(xo[args[0].name()]); x != nil && c.hiddenOC(x["OC"], hidden) {
					keep = false
					changed = true
					c.removed[KindHiddenLayers]++
				}
			}
		case "Tj", "TJ", "'", "\"":
			if c.kinds[KindInvisible] && (render == 3 || render == 7) && hiddenDepth == 0 {
				changed = true
				c.removed[KindInvisible]++
				switch op {
				case "'":
					out.WriteString("T*\n")
				case "\"":
					if len(args) == 3 {
						out.WriteString(num(args[0].num) + " Tw " + num(args[1].num) + " Tc T*\n")
					}
				}
				keep = false
			}
		}
		if hiddenDepth > 0 {
			keep = false
		}
		if keep {
			out.Write(span)
			out.WriteByte('\n')
		}
	})
	return out.Bytes(), changed
}

func sortedKeys(d types.Dict) []string {
	keys := make([]string, 0, len(d))
	for k := range d {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	return keys
}
