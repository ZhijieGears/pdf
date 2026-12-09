package seehuhn

import (
	"math"
	"slices"

	sp "seehuhn.de/go/pdf"
	"seehuhn.de/go/pdf/page"
	"seehuhn.de/go/pdf/pagelabel"
	"seehuhn.de/go/pdf/pagetree"

	"github.com/ZhijieGears/pdf/bench/adapt/casein"
	"github.com/ZhijieGears/pdf/gen"
	"github.com/ZhijieGears/pdf/ops"
)

// The structure part: the library reads the file (cross-reference, decryption, objects), the pages, the page labels
// and the dates; the adapter walks the dictionaries the contract reports (contract/openapi.yaml readStructure) with
// the library's cursor, by the same rules as ops/structure.go.

type StructureInput struct {
	File        []byte
	Password    string
	Attachments bool
}

func PrepareStructure(c map[string]any) any {
	f := casein.Input(c)
	return StructureInput{File: f.Bytes, Password: f.Password, Attachments: casein.Param(c, "attachments", false)}
}

type walker struct {
	r     *sp.Reader
	c     sp.Cursor
	pages []sp.Reference
}

func (w *walker) dict(o sp.Object) sp.Dict {
	if s, err := w.c.Stream(o); err == nil && s != nil {
		return s.Dict
	}
	d, _ := w.c.Dict(o)
	return d
}

func (w *walker) array(o sp.Object) sp.Array { a, _ := w.c.Array(o); return a }
func (w *walker) name(o sp.Object) string    { n, _ := w.c.Name(o); return string(n) }

func (w *walker) text(o sp.Object) (string, bool) {
	s, err := w.c.String(o)
	if err != nil || s == nil {
		return "", false
	}
	return s.AsTextString().String(), true
}

func (w *walker) integer(o sp.Object) (int, bool) {
	i, err := w.c.Integer(o)
	return int(i), err == nil
}

func (w *walker) pageNumber(o sp.Object) int {
	ref, ok := o.(sp.Reference)
	if !ok {
		return 0
	}
	if i := slices.Index(w.pages, ref); i >= 0 {
		return i + 1
	}
	return 0
}

func RunStructure(in any) any {
	s, _ := in.(StructureInput)
	r, p := open(s.File, s.Password)
	if p != "" {
		return &gen.StructureResult{Problems: []gen.FileProblem{p}}
	}
	refs, err := pagetree.FindPages(r)
	if err != nil || len(refs) == 0 {
		return &gen.StructureResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
	}
	meta := r.GetMeta()
	x := sp.NewExtractor(r)
	w := &walker{r: r, c: sp.CursorAt(x, nil), pages: refs}
	cat := meta.Catalog
	res := gen.StructureResult{Version: gen.NewOptString(meta.Version.String()), Pages: []gen.PageInfo{}}
	var labels *pagelabel.Labels
	if cat.PageLabels != nil {
		labels, _ = pagelabel.Extract(r, cat.PageLabels)
	}
	views := make([]*ops.Page, len(refs)+1)
	annots := make([]sp.Array, len(refs)+1)
	for i, ref := range refs {
		// pagetree.GetPage gives the page dictionary with the attributes it inherits (ISO 32000-1 7.7.3.4).
		_, pd, err := pagetree.GetPage(r, i)
		if err != nil {
			return &gen.StructureResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
		}
		pg, err := w.c.Decode(pd, page.Decode)
		if err != nil {
			return &gen.StructureResult{Problems: []gen.FileProblem{ops.ProblemMalformed}}
		}
		v := viewOf(pg)
		views[i+1] = v
		annots[i+1] = w.array(w.dict(ref)["Annots"])
		width, height := v.Size()
		pi := gen.PageInfo{
			Width: round(width), Height: round(height), Rotate: gen.PageInfoRotate(v.Rotate),
			MediaBox: []float64{round(v.Media.X0), round(v.Media.Y0), round(v.Media.X1), round(v.Media.Y1)},
			CropBox:  []float64{round(v.Crop.X0), round(v.Crop.Y0), round(v.Crop.X1), round(v.Crop.Y1)},
		}
		if labels != nil {
			pi.Label = gen.NewOptString(labels.Format(i))
		}
		res.Pages = append(res.Pages, pi)
	}
	res.Metadata = gen.NewOptMetadata(w.metadata(meta, cat))
	res.Bookmarks = []gen.Bookmark{}
	if cat.Outlines != 0 {
		res.Bookmarks = w.outline(w.dict(cat.Outlines))
	}
	res.Links, res.Attachments = []gen.Link{}, []gen.Attachment{}
	for n := 1; n <= len(refs); n++ {
		for _, o := range annots[n] {
			a := w.dict(o)
			switch w.name(a["Subtype"]) {
			case "Link":
				rect, err := w.c.Rectangle(a["Rect"])
				if err != nil || rect == nil {
					continue
				}
				lk := gen.Link{Page: n, Box: views[n].BoxOf(ops.Rect{X0: rect.LLx, Y0: rect.LLy, X1: rect.URx, Y1: rect.URy})}
				if t := w.destPage(cat, a["Dest"], 0); t > 0 {
					lk.Target = gen.NewOptInt(t)
				}
				w.action(cat, a["A"], &lk)
				res.Links = append(res.Links, lk)
			case "FileAttachment":
				if at, ok := w.attachment(a["FS"], s.Attachments); ok {
					at.Page = gen.NewOptInt(n)
					res.Attachments = append(res.Attachments, at)
				}
			}
		}
	}
	if names := w.dict(cat.Names); names != nil {
		w.nameTree(w.dict(names["EmbeddedFiles"]), 0, func(_ string, v sp.Object) {
			if at, ok := w.attachment(v, s.Attachments); ok {
				res.Attachments = append(res.Attachments, at)
			}
		})
	}
	res.Fields = w.fields(cat, views, annots)
	if meta.Encryption != nil {
		res.Encryption = gen.NewOptEncryption(w.encryption(meta, s))
	}
	return &res
}

// round rounds to 0.001 pt as the contract does (contract/openapi.yaml, Coordinates).
func round(f float64) float64 {
	r := math.Round(f*1000) / 1000
	if r == 0 {
		return 0
	}
	return r
}

func (w *walker) metadata(meta *sp.MetaInfo, cat *sp.Catalog) gen.Metadata {
	var m gen.Metadata
	info := w.dict(meta.Trailer["Info"])
	text := func(k sp.Name) gen.OptString {
		if s, ok := w.text(info[k]); ok {
			return gen.NewOptString(s)
		}
		return gen.OptString{}
	}
	if info != nil {
		m.Title, m.Author, m.Subject, m.Keywords = text("Title"), text("Author"), text("Subject"), text("Keywords")
		m.Creator, m.Producer = text("Creator"), text("Producer")
		if s, ok := w.text(info["CreationDate"]); ok {
			m.Created = gen.NewOptString(ops.ParseDate(s))
		}
		if s, ok := w.text(info["ModDate"]); ok {
			m.Modified = gen.NewOptString(ops.ParseDate(s))
		}
	}
	m.Xmp = gen.NewOptBool(cat.Metadata != nil)
	return m
}

// destPage resolves a destination (ISO 32000-1 12.3.2): an explicit array, or a name or string looked up in the
// catalog's Dests dictionary or the Dests name tree.
func (w *walker) destPage(cat *sp.Catalog, o sp.Object, depth int) int {
	if depth > 8 {
		return 0
	}
	v, _ := w.c.Resolve(o)
	switch v := v.(type) {
	case sp.Array:
		if len(v) > 0 {
			if n := w.pageNumber(v[0]); n > 0 {
				return n
			}
			if i, ok := v[0].(sp.Integer); ok && i >= 0 && int(i) < len(w.pages) {
				return int(i) + 1
			}
		}
	case sp.Dict:
		return w.destPage(cat, v["D"], depth+1)
	case sp.Name, sp.String:
		key := ""
		if n, ok := v.(sp.Name); ok {
			key = string(n)
		} else {
			s, _ := v.(sp.String)
			key = string(s)
		}
		if dests := w.dict(cat.Dests); dests != nil {
			if t, ok := dests[sp.Name(key)]; ok {
				return w.destPage(cat, t, depth+1)
			}
		}
		if names := w.dict(cat.Names); names != nil {
			found := 0
			w.nameTree(w.dict(names["Dests"]), 0, func(k string, val sp.Object) {
				if found == 0 && k == key {
					found = w.destPage(cat, val, depth+1)
				}
			})
			return found
		}
	}
	return 0
}

func (w *walker) nameTree(node sp.Dict, depth int, f func(key string, v sp.Object)) {
	if node == nil || depth > 32 {
		return
	}
	names := w.array(node["Names"])
	for i := 0; i+1 < len(names); i += 2 {
		k, _ := w.c.String(names[i])
		f(sp.String(k).AsTextString().String(), names[i+1])
	}
	for _, kid := range w.array(node["Kids"]) {
		w.nameTree(w.dict(kid), depth+1, f)
	}
}

func (w *walker) outline(root sp.Dict) []gen.Bookmark {
	if root == nil {
		return []gen.Bookmark{}
	}
	seen := map[sp.Reference]bool{}
	var walk func(first sp.Object, depth int) []gen.Bookmark
	walk = func(first sp.Object, depth int) []gen.Bookmark {
		var out []gen.Bookmark
		for o := first; o != nil && depth < 64; {
			if ref, ok := o.(sp.Reference); ok {
				if seen[ref] {
					break
				}
				seen[ref] = true
			}
			item := w.dict(o)
			if item == nil {
				break
			}
			t, _ := w.text(item["Title"])
			bm := gen.Bookmark{Title: t}
			cat := w.r.GetMeta().Catalog
			if n := w.destPage(cat, item["Dest"], 0); n > 0 {
				bm.Page = gen.NewOptInt(n)
			}
			var lk gen.Link
			w.action(cat, item["A"], &lk)
			if lk.Target.Set {
				bm.Page = lk.Target
			}
			bm.URI = lk.URI
			bm.Children = walk(item["First"], depth+1)
			out = append(out, bm)
			if len(seen) > 100000 {
				break
			}
			o = item["Next"]
		}
		return out
	}
	out := walk(root["First"], 0)
	if out == nil {
		return []gen.Bookmark{}
	}
	return out
}

func (w *walker) action(cat *sp.Catalog, o sp.Object, lk *gen.Link) {
	a := w.dict(o)
	if a == nil {
		return
	}
	switch w.name(a["S"]) {
	case "URI":
		if s, err := w.c.String(a["URI"]); err == nil && s != nil {
			lk.URI = gen.NewOptString(string(s))
		}
	case "GoTo":
		if n := w.destPage(cat, a["D"], 0); n > 0 {
			lk.Target = gen.NewOptInt(n)
		}
	case "GoToR", "Launch", "GoToE":
		if name := w.fileSpecName(a["F"]); name != "" {
			lk.File = gen.NewOptString(name)
		}
	}
}

func (w *walker) fileSpecName(o sp.Object) string {
	v, _ := w.c.Resolve(o)
	switch v := v.(type) {
	case sp.String:
		return v.AsTextString().String()
	case sp.Dict:
		for _, k := range []sp.Name{"UF", "F", "Unix", "DOS", "Mac"} {
			if s, ok := w.text(v[k]); ok && s != "" {
				return s
			}
		}
	}
	return ""
}

func (w *walker) attachment(o sp.Object, content bool) (gen.Attachment, bool) {
	fs := w.dict(o)
	if fs == nil {
		return gen.Attachment{}, false
	}
	ef := w.dict(fs["EF"])
	if ef == nil {
		return gen.Attachment{}, false
	}
	streamObj := ef["UF"]
	if streamObj == nil {
		streamObj = ef["F"]
	}
	data, err := w.c.ReadAll(streamObj, ops.DefaultLimits().DecodedBytes)
	if err != nil {
		return gen.Attachment{}, false
	}
	at := gen.Attachment{Name: w.fileSpecName(fs), Size: len(data)}
	if s, ok := w.text(fs["Desc"]); ok {
		at.Description = gen.NewOptString(s)
	}
	if m := w.name(w.dict(streamObj)["Subtype"]); m != "" {
		at.Mime = gen.NewOptString(m)
	}
	if content {
		at.Content = gen.File(data)
	}
	return at, true
}

func (w *walker) fields(cat *sp.Catalog, views []*ops.Page, annots []sp.Array) []gen.Field {
	out := []gen.Field{}
	af := w.dict(cat.AcroForm)
	if af == nil {
		return out
	}
	pageOf := map[sp.Reference]int{}
	for n := 1; n < len(annots); n++ {
		for _, o := range annots[n] {
			if ref, ok := o.(sp.Reference); ok {
				pageOf[ref] = n
			}
		}
	}
	seen := map[sp.Reference]bool{}
	type inherited struct {
		name, ft string
		ff       int
		v, opt   sp.Object
		maxLen   sp.Object
	}
	var walk func(o sp.Object, in inherited, depth int)
	walk = func(o sp.Object, in inherited, depth int) {
		if ref, ok := o.(sp.Reference); ok {
			if seen[ref] {
				return
			}
			seen[ref] = true
		}
		f := w.dict(o)
		if f == nil || depth > 32 {
			return
		}
		if t, ok := w.text(f["T"]); ok {
			if in.name != "" {
				in.name += "." + t
			} else {
				in.name = t
			}
		}
		if ft := w.name(f["FT"]); ft != "" {
			in.ft = ft
		}
		if ff, ok := w.integer(f["Ff"]); ok {
			in.ff = ff
		}
		for k, dst := range map[sp.Name]*sp.Object{"V": &in.v, "Opt": &in.opt, "MaxLen": &in.maxLen} {
			if f[k] != nil {
				*dst = f[k]
			}
		}
		var kidFields, widgets []sp.Object
		for _, k := range w.array(f["Kids"]) {
			kd := w.dict(k)
			if kd == nil {
				continue
			}
			if _, named := kd["T"]; named || (kd["Subtype"] == nil && kd["Kids"] != nil) {
				kidFields = append(kidFields, k)
			} else {
				widgets = append(widgets, k)
			}
		}
		for _, k := range kidFields {
			walk(k, in, depth+1)
		}
		if len(kidFields) > 0 && len(widgets) == 0 {
			return
		}
		if len(widgets) == 0 {
			widgets = []sp.Object{o}
		}
		out = append(out, w.field(in.name, in.ft, in.ff, in.v, in.opt, in.maxLen, widgets, views, pageOf))
	}
	for _, o := range w.array(af["Fields"]) {
		walk(o, inherited{}, 0)
	}
	return out
}

func (w *walker) field(name, ft string, ff int, v, opt, maxLen sp.Object, widgets []sp.Object, views []*ops.Page, pageOf map[sp.Reference]int) gen.Field {
	f := gen.Field{Name: name}
	bit := func(n int) bool { return ff&(1<<(n-1)) != 0 }
	switch ft {
	case "Btn":
		switch {
		case bit(17):
			f.Type = gen.FieldTypeButton
		case bit(16):
			f.Type = gen.FieldTypeRadio
		default:
			f.Type = gen.FieldTypeCheckbox
		}
	case "Ch":
		f.Type = gen.FieldTypeList
		if bit(18) {
			f.Type = gen.FieldTypeCombo
		}
	case "Sig":
		f.Type = gen.FieldTypeSignature
	default:
		f.Type = gen.FieldTypeText
	}
	if bit(1) {
		f.ReadOnly = gen.NewOptBool(true)
	}
	if bit(2) {
		f.Required = gen.NewOptBool(true)
	}
	if ft == "Tx" && bit(13) {
		f.Multiline = gen.NewOptBool(true)
	}
	if n, ok := w.integer(maxLen); ok && ft == "Tx" {
		f.MaxLength = gen.NewOptInt(n)
	}
	val, _ := w.c.Resolve(v)
	switch val := val.(type) {
	case sp.Name:
		f.Value = gen.NewOptString(string(val))
	case sp.String:
		f.Value = gen.NewOptString(val.AsTextString().String())
	case sp.Array:
		for _, e := range val {
			if s, ok := w.text(e); ok {
				f.Values = append(f.Values, s)
			}
		}
	}
	if ft == "Btn" && f.Type != gen.FieldTypeButton {
		if !f.Value.Set {
			f.Value = gen.NewOptString("Off")
		}
		seen := map[string]bool{}
		for _, wg := range widgets {
			ap := w.dict(w.dict(wg)["AP"])
			for k := range w.dict(ap["N"]) {
				if k != "Off" && !seen[string(k)] {
					seen[string(k)] = true
					f.Options = append(f.Options, string(k))
				}
			}
		}
		slices.Sort(f.Options)
	}
	for _, o := range w.array(opt) {
		if pair := w.array(o); len(pair) == 2 {
			s, _ := w.text(pair[0])
			f.Options = append(f.Options, s)
		} else if s, ok := w.text(o); ok {
			f.Options = append(f.Options, s)
		}
	}
	wd := w.dict(widgets[0])
	n := w.pageNumber(wd["P"])
	if ref, ok := widgets[0].(sp.Reference); ok && n == 0 {
		n = pageOf[ref]
	}
	if n > 0 && n < len(views) {
		f.Page = gen.NewOptInt(n)
		if r, err := w.c.Rectangle(wd["Rect"]); err == nil && r != nil {
			f.Box = gen.NewOptBox(views[n].BoxOf(ops.Rect{X0: min(r.LLx, r.URx), Y0: min(r.LLy, r.URy), X1: max(r.LLx, r.URx), Y1: max(r.LLy, r.URy)}))
		}
	}
	return f
}

// encryption reads the standard security handler's dictionary (ISO 32000-1 7.6.3, table 22); the library opened
// the file with the most permissive access the password grants, so the permissions come from P as written.
func (w *walker) encryption(meta *sp.MetaInfo, s StructureInput) gen.Encryption {
	e := w.dict(meta.Trailer["Encrypt"])
	v, _ := w.integer(e["V"])
	rev, _ := w.integer(e["R"])
	length, ok := w.integer(e["Length"])
	if !ok {
		length = 40
	}
	enc := gen.Encryption{Method: gen.EncryptionMethodRc4, KeyBits: gen.EncryptionKeyBits40}
	switch {
	case v >= 5:
		enc.Method, enc.KeyBits = gen.EncryptionMethodAes, gen.EncryptionKeyBits256
	case v == 4 && meta.Encryption.Streams == sp.CryptAES:
		enc.Method, enc.KeyBits = gen.EncryptionMethodAes, gen.EncryptionKeyBits128
	case v >= 2 && length >= 128:
		enc.KeyBits = gen.EncryptionKeyBits128
	}
	p, _ := w.integer(e["P"])
	bit := func(n int) bool { return p&(1<<(n-1)) != 0 }
	pm := gen.Permissions{Print: bit(3), Modify: bit(4), Copy: bit(5), Annotate: bit(6)}
	if rev >= 3 {
		pm.FillForms, pm.Accessibility, pm.Assemble, pm.PrintHigh = bit(9), bit(10), bit(11), bit(12)
	} else {
		pm.FillForms, pm.Accessibility, pm.Assemble, pm.PrintHigh = pm.Annotate, pm.Copy, pm.Modify, pm.Print
	}
	enc.Permissions = pm
	enc.UserPassword = s.Password != ""
	if s.Password != "" {
		if _, p := open(s.File, ""); p == "" {
			enc.UserPassword = false
		}
	}
	return enc
}
