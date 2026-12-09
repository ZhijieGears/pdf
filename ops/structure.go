package ops

import (
	"context"
	"strconv"
	"strings"
	"time"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// ReadStructure reads pages, metadata, outline, links, embedded files, form fields and encryption.
func ReadStructure(b []byte, password string, l Limits, attachments bool) (r gen.StructureResult) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.StructureResult{Problems: []gen.FileProblem{p}}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.StructureResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	r.Version = gen.NewOptString(d.Ctx.VersionString())
	r.Pages = []gen.PageInfo{}
	pages := make([]*Page, d.Pages+1)
	labels := d.pageLabels()
	for n := 1; n <= d.Pages; n++ {
		pg, err := d.Page(n, false)
		if err != nil {
			return gen.StructureResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
		pages[n] = pg
		w, h := pg.Size()
		pi := gen.PageInfo{
			Width: round3(w), Height: round3(h), Rotate: gen.PageInfoRotate(pg.Rotate),
			MediaBox: rectArray(pg.Media), CropBox: rectArray(pg.Crop),
		}
		if labels != nil {
			pi.Label = gen.NewOptString(labels(n - 1))
		}
		r.Pages = append(r.Pages, pi)
	}
	r.Metadata = gen.NewOptMetadata(d.metadata())
	r.Bookmarks = d.outline(d.Dict(d.Catalog()["Outlines"]))
	if r.Bookmarks == nil {
		r.Bookmarks = []gen.Bookmark{}
	}
	r.Links, r.Attachments = []gen.Link{}, []gen.Attachment{}
	for n := 1; n <= d.Pages; n++ {
		for _, o := range d.Array(pages[n].Dict["Annots"]) {
			a := d.Dict(o)
			switch d.Name(a["Subtype"]) {
			case "Link":
				rect, ok := d.rect(a["Rect"])
				if !ok {
					continue
				}
				lk := gen.Link{Page: n, Box: pages[n].BoxOf(rect)}
				if t := d.destPage(a["Dest"]); t > 0 {
					lk.Target = gen.NewOptInt(t)
				}
				d.action(a["A"], &lk)
				r.Links = append(r.Links, lk)
			case "FileAttachment":
				if at, ok := d.attachment(a["FS"], attachments); ok {
					at.Page = gen.NewOptInt(n)
					r.Attachments = append(r.Attachments, at)
				}
			}
		}
	}
	if names := d.Dict(d.Catalog()["Names"]); names != nil {
		d.nameTree(d.Dict(names["EmbeddedFiles"]), 0, func(_ string, v types.Object) {
			if at, ok := d.attachment(v, attachments); ok {
				r.Attachments = append(r.Attachments, at)
			}
		})
	}
	r.Fields = d.fields(pages)
	if d.Ctx.E != nil {
		r.Encryption = gen.NewOptEncryption(d.encryption(b, password))
	}
	return r
}

func rectArray(r Rect) []float64 {
	return []float64{round3(r.X0), round3(r.Y0), round3(r.X1), round3(r.Y1)}
}

// parseDate reads a PDF date (ISO 32000-1 7.9.4), D:YYYYMMDDHHmmSSOHH'mm' with every part after the year
// optional, into RFC 3339 (without an offset when the date has none); a date that does not parse is given as written.
func parseDate(s string) string {
	t := strings.TrimPrefix(strings.TrimSpace(s), "D:")
	digits := func(n int) (int, bool) {
		if len(t) < n {
			return 0, false
		}
		v, err := strconv.Atoi(t[:n])
		if err != nil || strings.ContainsAny(t[:n], "+- ") {
			return 0, false
		}
		t = t[n:]
		return v, true
	}
	year, ok := digits(4)
	if !ok {
		return s
	}
	parts := []int{1, 1, 0, 0, 0}
	for i := range parts {
		if v, ok := digits(2); ok {
			parts[i] = v
		} else {
			break
		}
	}
	zone := ""
	loc := time.UTC
	if t != "" {
		zone = t[:1]
		t = t[1:]
		switch zone {
		case "Z", "z":
		case "+", "-":
			t = strings.ReplaceAll(t, "'", "")
			hh, _ := digits(2)
			mm, _ := digits(2)
			off := hh*3600 + mm*60
			if zone == "-" {
				off = -off
			}
			loc = time.FixedZone("", off)
		default:
			return s
		}
		if strings.Trim(t, "'") != "" {
			return s
		}
	}
	tm := time.Date(year, time.Month(parts[0]), parts[1], parts[2], parts[3], parts[4], 0, loc)
	if int(tm.Month()) != parts[0] || tm.Day() != parts[1] || tm.Hour() != parts[2] || tm.Minute() != parts[3] || tm.Second() != parts[4] {
		return s
	}
	if zone == "" {
		return tm.Format("2006-01-02T15:04:05")
	}
	return tm.Format(time.RFC3339)
}

func (d *Doc) metadata() gen.Metadata {
	var m gen.Metadata
	info := d.Ctx.DirectInfoDict
	if d.Ctx.Info != nil {
		info = d.Dict(*d.Ctx.Info)
	}
	text := func(k string) gen.OptString {
		if s, ok := d.Text(info[k]); ok {
			return gen.NewOptString(s)
		}
		return gen.OptString{}
	}
	if info != nil {
		m.Title, m.Author, m.Subject, m.Keywords = text("Title"), text("Author"), text("Subject"), text("Keywords")
		m.Creator, m.Producer = text("Creator"), text("Producer")
		if s, ok := d.Text(info["CreationDate"]); ok {
			m.Created = gen.NewOptString(parseDate(s))
		}
		if s, ok := d.Text(info["ModDate"]); ok {
			m.Modified = gen.NewOptString(parseDate(s))
		}
	}
	_, isStream := d.Deref(d.Catalog()["Metadata"]).(types.StreamDict)
	m.Xmp = gen.NewOptBool(isStream)
	return m
}

// pageNumber is the page a page reference points at, or 0.
func (d *Doc) pageNumber(o types.Object) int {
	ref, ok := o.(types.IndirectRef)
	if !ok {
		return 0
	}
	n, err := d.Ctx.PageNumber(context.Background(), ref.ObjectNumber.Value())
	if err != nil {
		return 0
	}
	return n
}

// destPage resolves a destination (ISO 32000-1 12.3.2): an explicit array, or a name or string looked up in the
// catalog's Dests dictionary or the Dests name tree.
func (d *Doc) destPage(o types.Object) int {
	switch v := d.Deref(o).(type) {
	case types.Array:
		if len(v) > 0 {
			if n := d.pageNumber(v[0]); n > 0 {
				return n
			}
			if i, ok := d.Int(v[0]); ok && i >= 0 && i < d.Pages {
				return i + 1 // a remote-style page index, which some writers use for local go-tos
			}
		}
	case types.Dict:
		return d.destPage(v["D"])
	case types.Name, types.StringLiteral, types.HexLiteral:
		key := ""
		if n, ok := v.(types.Name); ok {
			key = string(n)
		} else if bs, ok := d.Bytes(v); ok {
			key = string(bs)
		}
		if dests := d.Dict(d.Catalog()["Dests"]); dests != nil {
			if t, ok := dests[key]; ok {
				return d.destPage(t)
			}
		}
		if names := d.Dict(d.Catalog()["Names"]); names != nil {
			found := 0
			d.nameTree(d.Dict(names["Dests"]), 0, func(k string, val types.Object) {
				if found == 0 && k == key {
					found = d.destPage(val)
				}
			})
			return found
		}
	}
	return 0
}

// nameTree walks a name tree (ISO 32000-1 7.9.6) in key order.
func (d *Doc) nameTree(node types.Dict, depth int, f func(key string, v types.Object)) {
	if node == nil || depth > 32 {
		return
	}
	if names := d.Array(node["Names"]); names != nil {
		for i := 0; i+1 < len(names); i += 2 {
			k, _ := d.Bytes(names[i])
			f(decodeTextString(k), names[i+1])
		}
	}
	for _, kid := range d.Array(node["Kids"]) {
		d.nameTree(d.Dict(kid), depth+1, f)
	}
}

func (d *Doc) outline(root types.Dict) []gen.Bookmark {
	if root == nil {
		return nil
	}
	seen := map[int]bool{}
	var walk func(first types.Object, depth int) []gen.Bookmark
	walk = func(first types.Object, depth int) []gen.Bookmark {
		var out []gen.Bookmark
		for o := first; o != nil && depth < 64; {
			ref, ok := o.(types.IndirectRef)
			if ok {
				if seen[ref.ObjectNumber.Value()] {
					break
				}
				seen[ref.ObjectNumber.Value()] = true
			}
			item := d.Dict(o)
			if item == nil {
				break
			}
			t, _ := d.Text(item["Title"])
			bm := gen.Bookmark{Title: t}
			if n := d.destPage(item["Dest"]); n > 0 {
				bm.Page = gen.NewOptInt(n)
			}
			var lk gen.Link
			d.action(item["A"], &lk)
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
	return walk(root["First"], 0)
}

// action reads where an action goes (ISO 32000-1 12.6.4): URI, GoTo, GoToR and Launch.
func (d *Doc) action(o types.Object, lk *gen.Link) {
	a := d.Dict(o)
	if a == nil {
		return
	}
	switch d.Name(a["S"]) {
	case "URI":
		if bs, ok := d.Bytes(a["URI"]); ok {
			lk.URI = gen.NewOptString(string(bs))
		}
	case "GoTo":
		if n := d.destPage(a["D"]); n > 0 {
			lk.Target = gen.NewOptInt(n)
		}
	case "GoToR", "Launch", "GoToE":
		if name := d.fileSpecName(a["F"]); name != "" {
			lk.File = gen.NewOptString(name)
		}
	}
}

func (d *Doc) fileSpecName(o types.Object) string {
	switch v := d.Deref(o).(type) {
	case types.StringLiteral, types.HexLiteral:
		s, _ := d.Text(v)
		return s
	case types.Dict:
		for _, k := range []string{"UF", "F", "Unix", "DOS", "Mac"} {
			if s, ok := d.Text(v[k]); ok && s != "" {
				return s
			}
		}
	}
	return ""
}

func (d *Doc) attachment(o types.Object, content bool) (gen.Attachment, bool) {
	fs := d.Dict(o)
	if fs == nil {
		return gen.Attachment{}, false
	}
	ef := d.Dict(fs["EF"])
	if ef == nil {
		return gen.Attachment{}, false
	}
	streamObj := ef["UF"]
	if streamObj == nil {
		streamObj = ef["F"]
	}
	data, ok := d.Stream(streamObj)
	if !ok {
		return gen.Attachment{}, false
	}
	at := gen.Attachment{Name: d.fileSpecName(fs), Size: len(data)}
	if s, ok := d.Text(fs["Desc"]); ok {
		at.Description = gen.NewOptString(s)
	}
	if sd, ok := d.Deref(streamObj).(types.StreamDict); ok {
		if m := d.Name(sd.Dict["Subtype"]); m != "" {
			at.Mime = gen.NewOptString(m)
		}
	}
	if content {
		at.Content = gen.File(data)
	}
	return at, true
}

// pageLabels gives the label of a page index from the PageLabels number tree (ISO 32000-1 12.4.2), or nil.
func (d *Doc) pageLabels() func(int) string {
	root := d.Dict(d.Catalog()["PageLabels"])
	if root == nil {
		return nil
	}
	type rng struct {
		start  int
		style  string
		prefix string
		first  int
	}
	var rs []rng
	var walk func(n types.Dict, depth int)
	walk = func(n types.Dict, depth int) {
		if n == nil || depth > 32 {
			return
		}
		nums := d.Array(n["Nums"])
		for i := 0; i+1 < len(nums); i += 2 {
			k, ok := d.Int(nums[i])
			ld := d.Dict(nums[i+1])
			if !ok || ld == nil {
				continue
			}
			r := rng{start: k, style: d.Name(ld["S"]), first: 1}
			r.prefix, _ = d.Text(ld["P"])
			if st, ok := d.Int(ld["St"]); ok && st >= 1 {
				r.first = st
			}
			rs = append(rs, r)
		}
		for _, kid := range d.Array(n["Kids"]) {
			walk(d.Dict(kid), depth+1)
		}
	}
	walk(root, 0)
	if len(rs) == 0 {
		return nil
	}
	return func(idx int) string {
		var cur *rng
		for i := range rs {
			if rs[i].start <= idx && (cur == nil || rs[i].start >= cur.start) {
				cur = &rs[i]
			}
		}
		if cur == nil {
			return strconv.Itoa(idx + 1)
		}
		v := cur.first + idx - cur.start
		s := ""
		switch cur.style {
		case "D":
			s = strconv.Itoa(v)
		case "R":
			s = roman(v)
		case "r":
			s = strings.ToLower(roman(v))
		case "A":
			s = letters(v)
		case "a":
			s = strings.ToLower(letters(v))
		}
		return cur.prefix + s
	}
}

func roman(n int) string {
	if n <= 0 || n >= 4000 {
		return strconv.Itoa(n)
	}
	vals := []int{1000, 900, 500, 400, 100, 90, 50, 40, 10, 9, 5, 4, 1}
	syms := []string{"M", "CM", "D", "CD", "C", "XC", "L", "XL", "X", "IX", "V", "IV", "I"}
	var b strings.Builder
	for i, v := range vals {
		for n >= v {
			b.WriteString(syms[i])
			n -= v
		}
	}
	return b.String()
}

// letters is the A to Z, AA to ZZ style of ISO 32000-1 table 159.
func letters(n int) string {
	if n <= 0 {
		return ""
	}
	return strings.Repeat(string(rune('A'+(n-1)%26)), (n-1)/26+1)
}

func (d *Doc) fields(pages []*Page) []gen.Field {
	out := []gen.Field{}
	af := d.Dict(d.Catalog()["AcroForm"])
	if af == nil {
		return out
	}
	pageOf := map[int]int{}
	for n := 1; n < len(pages); n++ {
		for _, o := range d.Array(pages[n].Dict["Annots"]) {
			if ref, ok := o.(types.IndirectRef); ok {
				pageOf[ref.ObjectNumber.Value()] = n
			}
		}
	}
	seen := map[int]bool{}
	type inherited struct {
		name, ft string
		ff       int
		v, opt   types.Object
		maxLen   types.Object
	}
	var walk func(o types.Object, in inherited, depth int)
	walk = func(o types.Object, in inherited, depth int) {
		if ref, ok := o.(types.IndirectRef); ok {
			if seen[ref.ObjectNumber.Value()] {
				return
			}
			seen[ref.ObjectNumber.Value()] = true
		}
		f := d.Dict(o)
		if f == nil || depth > 32 {
			return
		}
		if t, ok := d.Text(f["T"]); ok {
			if in.name != "" {
				in.name += "." + t
			} else {
				in.name = t
			}
		}
		if ft := d.Name(f["FT"]); ft != "" {
			in.ft = ft
		}
		if ff, ok := d.Int(f["Ff"]); ok {
			in.ff = ff
		}
		for k, dst := range map[string]*types.Object{"V": &in.v, "Opt": &in.opt, "MaxLen": &in.maxLen} {
			if f[k] != nil {
				*dst = f[k]
			}
		}
		var kidFields, widgets []types.Object
		for _, k := range d.Array(f["Kids"]) {
			kd := d.Dict(k)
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
			widgets = []types.Object{o}
		}
		out = append(out, d.field(in.name, in.ft, in.ff, in.v, in.opt, in.maxLen, widgets, pages, pageOf))
	}
	for _, o := range d.Array(af["Fields"]) {
		walk(o, inherited{}, 0)
	}
	return out
}

// field reads a terminal field (ISO 32000-1 12.7.3, 12.7.4).
func (d *Doc) field(name, ft string, ff int, v, opt, maxLen types.Object, widgets []types.Object, pages []*Page, pageOf map[int]int) gen.Field {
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
	if n, ok := d.Int(maxLen); ok && ft == "Tx" {
		f.MaxLength = gen.NewOptInt(n)
	}
	switch val := d.Deref(v).(type) {
	case types.Name:
		f.Value = gen.NewOptString(string(val))
	case types.StringLiteral, types.HexLiteral:
		s, _ := d.Text(val)
		f.Value = gen.NewOptString(s)
	case types.Array:
		for _, e := range val {
			if s, ok := d.Text(e); ok {
				f.Values = append(f.Values, s)
			}
		}
	}
	if ft == "Btn" && f.Type != gen.FieldTypeButton {
		if !f.Value.Set {
			f.Value = gen.NewOptString("Off")
		}
		seen := map[string]bool{}
		for _, w := range widgets {
			ap := d.Dict(d.Dict(w)["AP"])
			for k := range d.Dict(ap["N"]) {
				if k != "Off" && !seen[k] {
					seen[k] = true
					f.Options = append(f.Options, k)
				}
			}
		}
		sortStrings(f.Options)
	}
	for _, o := range d.Array(opt) {
		if pair := d.Array(o); len(pair) == 2 {
			s, _ := d.Text(pair[0])
			f.Options = append(f.Options, s)
		} else if s, ok := d.Text(o); ok {
			f.Options = append(f.Options, s)
		}
	}
	w := widgets[0]
	wd := d.Dict(w)
	n := d.pageNumber(wd["P"])
	if ref, ok := w.(types.IndirectRef); ok && n == 0 {
		n = pageOf[ref.ObjectNumber.Value()]
	}
	if n > 0 && n < len(pages) {
		f.Page = gen.NewOptInt(n)
		if r, ok := d.rect(wd["Rect"]); ok {
			f.Box = gen.NewOptBox(pages[n].BoxOf(r))
		}
	}
	return f
}

func sortStrings(s []string) {
	for i := 1; i < len(s); i++ {
		for j := i; j > 0 && s[j] < s[j-1]; j-- {
			s[j], s[j-1] = s[j-1], s[j]
		}
	}
}

// encryption reads the standard security handler's dictionary (ISO 32000-1 7.6.3, table 22 for the
// permissions; revision 2 has only the first four bits, which then also govern the later ones).
func (d *Doc) encryption(b []byte, password string) gen.Encryption {
	e := d.Ctx.E
	enc := gen.Encryption{Method: gen.EncryptionMethodRc4, KeyBits: gen.EncryptionKeyBits40}
	switch {
	case e.V >= 5:
		enc.Method, enc.KeyBits = gen.EncryptionMethodAes, gen.EncryptionKeyBits256
	case e.V == 4 && (d.Ctx.AES4Streams || d.Ctx.AES4Strings):
		enc.Method, enc.KeyBits = gen.EncryptionMethodAes, gen.EncryptionKeyBits128
	case e.V >= 2 && e.L >= 128:
		enc.KeyBits = gen.EncryptionKeyBits128
	}
	bit := func(n int) bool { return e.P&(1<<(n-1)) != 0 }
	pm := gen.Permissions{Print: bit(3), Modify: bit(4), Copy: bit(5), Annotate: bit(6)}
	if e.R >= 3 {
		pm.FillForms, pm.Accessibility, pm.Assemble, pm.PrintHigh = bit(9), bit(10), bit(11), bit(12)
	} else {
		pm.FillForms, pm.Accessibility, pm.Assemble, pm.PrintHigh = pm.Annotate, pm.Copy, pm.Modify, pm.Print
	}
	enc.Permissions = pm
	enc.UserPassword = password != ""
	if password != "" {
		if _, p := Open(b, "", d.l); p == "" {
			enc.UserPassword = false
		}
	}
	return enc
}
