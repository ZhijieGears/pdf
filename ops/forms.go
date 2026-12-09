package ops

import (
	"errors"
	"fmt"
	"math"
	"slices"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// Interactive forms (ISO 32000-1 12.7): filling fields with appearance streams, flattening them into the pages, and
// adding new fields.

// ProblemFormValue: a value names a field the file does not have, or does not fit it (contract/openapi.yaml
// FileProblem form_value).
const ProblemFormValue gen.FileProblem = "form_value"

type formField struct {
	name    string
	dict    types.Dict // the terminal field (contract/openapi.yaml fillForm)
	ft      string
	ff      int
	da      string
	q       int
	widgets []types.Dict
	opts    []string // export values of a choice field (contract/openapi.yaml fillForm)
}

// formFields lists the terminal fields with what they inherit (ISO 32000-1 12.7.3.1): FT, Ff, DA, Q.
func (d *Doc) formFields() []formField {
	af := d.Dict(d.Catalog()["AcroForm"])
	if af == nil {
		return nil
	}
	da, _ := d.Text(af["DA"])
	q, _ := d.Int(af["Q"])
	var out []formField
	seen := map[int]bool{}
	var walk func(o types.Object, in formField, depth int)
	walk = func(o types.Object, in formField, depth int) {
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
		if s, ok := d.Text(f["DA"]); ok {
			in.da = s
		}
		if v, ok := d.Int(f["Q"]); ok {
			in.q = v
		}
		var kids, widgets []types.Dict
		var kidObjs []types.Object
		for _, k := range d.Array(f["Kids"]) {
			kd := d.Dict(k)
			if kd == nil {
				continue
			}
			if _, named := kd["T"]; named || (kd["Subtype"] == nil && kd["Kids"] != nil) {
				kids = append(kids, kd)
				kidObjs = append(kidObjs, k)
			} else {
				widgets = append(widgets, kd)
			}
		}
		for _, k := range kidObjs {
			walk(k, in, depth+1)
		}
		if len(kids) > 0 && len(widgets) == 0 {
			return
		}
		if len(widgets) == 0 {
			widgets = []types.Dict{f}
		}
		in.dict, in.widgets = f, widgets
		in.opts = nil
		for _, o := range d.Array(f["Opt"]) {
			if pair := d.Array(o); len(pair) == 2 {
				s, _ := d.Text(pair[0])
				in.opts = append(in.opts, s)
			} else if s, ok := d.Text(o); ok {
				in.opts = append(in.opts, s)
			}
		}
		out = append(out, in)
	}
	for _, o := range d.Array(af["Fields"]) {
		walk(o, formField{da: da, q: q}, 0)
	}
	return out
}

func (f formField) bit(n int) bool { return f.ff&(1<<(n-1)) != 0 }

// onStates are a button widget's appearance states other than Off (ISO 32000-1 12.7.4.2.3).
func (d *Doc) onStates(w types.Dict) []string {
	var out []string
	for k := range d.Dict(d.Dict(w["AP"])["N"]) {
		if k != "Off" {
			out = append(out, k)
		}
	}
	slices.Sort(out)
	return out
}

// FieldValue is one value to fill (contract/openapi.yaml FieldValue).
type FieldValue struct {
	Name   string
	Value  string
	Values []string
}

// FillForm is fillForm (contract/openapi.yaml). The error is that of fonts.Get when a value needs noto_sans_sc and
// it is not installed.
func FillForm(b []byte, password string, l Limits, values []FieldValue, flatten bool, fonts Fonts) (r gen.FileResult, err error) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}, nil
	}
	e := d.Ctx.E
	if e != nil && e.P&(1<<5) == 0 && (e.R < 3 || e.P&(1<<8) == 0) && !d.isOwner(b, password) {
		// Filling needs bit 6, or bit 9 from revision 3 (ISO 32000-1 table 22).
		return gen.FileResult{Problems: []gen.FileProblem{ProblemPermissions}}, nil
	}
	if flatten && !d.mayChange(b, password) {
		return gen.FileResult{Problems: []gen.FileProblem{ProblemPermissions}}, nil
	}
	defer func() {
		if rec := recover(); rec != nil {
			r, err = gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}, nil
		}
	}()
	fields := d.formFields()
	byName := map[string]*formField{}
	for i := range fields {
		byName[fields[i].name] = &fields[i]
	}
	w := &appearanceWriter{d: d, fonts: fonts}
	for _, v := range values {
		f := byName[v.Name]
		if f == nil {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemFormValue}}, nil
		}
		if err := w.fill(f, v); err != nil {
			if p := problemError(""); errors.As(err, &p) {
				return gen.FileResult{Problems: []gen.FileProblem{gen.FileProblem(p)}}, nil
			}
			return gen.FileResult{}, err
		}
	}
	if af := d.Dict(d.Catalog()["AcroForm"]); af != nil && len(values) > 0 {
		// The appearances are written, so readers need not make them; an XFA form would show its own stale data
		// instead of the fields (ISO 32000-1 12.7.2, 12.7.8).
		delete(af, "NeedAppearances")
		delete(af, "XFA")
		if w.res != nil {
			dr := d.Dict(af["DR"])
			if dr == nil {
				dr = types.Dict{}
			}
			fontsDR := d.Dict(dr["Font"])
			if fontsDR == nil {
				fontsDR = types.Dict{}
			}
			for k, v := range w.res {
				fontsDR[k] = v
			}
			dr["Font"] = fontsDR
			af["DR"] = dr
		}
	}
	if flatten {
		if err := d.flatten(); err != nil {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}, nil
		}
	}
	out, p := d.Write()
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}, nil
	}
	return gen.FileResult{File: out}, nil
}

// appearanceWriter writes field appearances, embedding noto_sans_sc once per document when a value needs it (contract/openapi.yaml fillForm).
type appearanceWriter struct {
	d     *Doc
	fonts Fonts
	res   types.Dict // fonts to add to the AcroForm's DR (contract/openapi.yaml fillForm)
}

func (w *appearanceWriter) fill(f *formField, v FieldValue) error {
	d := w.d
	switch f.ft {
	case "Btn":
		if f.bit(17) { // push button (contract/openapi.yaml fillForm)
			return problemError(ProblemFormValue)
		}
		states := map[string]bool{"Off": true}
		for _, wd := range f.widgets {
			for _, s := range d.onStates(wd) {
				states[s] = true
			}
		}
		if !states[v.Value] {
			return problemError(ProblemFormValue)
		}
		f.dict["V"] = types.Name(v.Value)
		for _, wd := range f.widgets {
			if slices.Contains(d.onStates(wd), v.Value) {
				wd["AS"] = types.Name(v.Value)
			} else {
				wd["AS"] = types.Name("Off")
			}
		}
		return nil
	case "Ch":
		vals := v.Values
		if v.Value != "" || len(vals) == 0 {
			vals = append([]string{v.Value}, vals...)
		}
		editable := f.bit(18) && f.bit(19)
		for _, s := range vals {
			if !editable && !slices.Contains(f.opts, s) {
				return problemError(ProblemFormValue)
			}
		}
		if len(vals) > 1 && !f.bit(22) {
			return problemError(ProblemFormValue)
		}
		if len(vals) == 1 {
			f.dict["V"] = textString(vals[0])
		} else {
			arr := types.Array{}
			for _, s := range vals {
				arr = append(arr, textString(s))
			}
			f.dict["V"] = arr
		}
		return w.textAppearances(f, strings.Join(vals, ", "))
	case "Sig", "":
		return problemError(ProblemFormValue)
	}
	if n, ok := d.Int(f.dict["MaxLen"]); ok && len([]rune(v.Value)) > n {
		return problemError(ProblemFormValue)
	}
	f.dict["V"] = textString(v.Value)
	return w.textAppearances(f, v.Value)
}

// daFont reads the font name and size of a default appearance string (ISO 32000-1 12.7.3.3): "/Helv 12 Tf 0 g".
func daFont(da string) (string, float64) {
	fields := strings.Fields(da)
	for i := range fields {
		if fields[i] == "Tf" && i >= 2 {
			var size float64
			_, _ = fmt.Sscanf(fields[i-1], "%g", &size)
			return strings.TrimPrefix(fields[i-2], "/"), size
		}
	}
	return "Helv", 0
}

// textAppearances writes the normal appearance of each widget of a text or choice field showing text: in
// Helvetica when the text is in WinAnsiEncoding, else in noto_sans_sc; at the DA's size, or 12 pt when the DA
// says 0 (auto) or nothing, shrunk to fit a single line's height; multiline text wraps (ISO 32000-1 12.7.3.3).
func (w *appearanceWriter) textAppearances(f *formField, text string) error {
	d := w.d
	_, size := daFont(f.da)
	var font string
	var show func(string) string
	var width func(string) float64
	ascent, descent := 0.718, -0.207
	res := types.Dict{}
	if WinAnsi(text) {
		font = "Helv"
		res[font] = types.Dict{"Type": types.Name("Font"), "Subtype": types.Name("Type1"), "BaseFont": types.Name("Helvetica"), "Encoding": types.Name("WinAnsiEncoding")}
		show = func(s string) string { return "(" + escapeLiteral(winAnsiBytes(s)) + ")" }
		width = func(s string) float64 {
			t := 0.0
			for _, r := range s {
				t += helveticaWidth(r)
			}
			return t
		}
	} else {
		ttf, err := w.fonts.Get(FontNotoSansSC)
		if err != nil {
			return err
		}
		if m := MissingRunes(ttf, text); len(m) > 0 {
			return problemError(ProblemFormValue)
		}
		e, err := embedFont(d.Ctx, ttf, text)
		if err != nil {
			return err
		}
		font = "NotoSansSC" + e.ref.ObjectNumber.String()
		res[font] = e.ref
		show = func(s string) string { h, _ := e.show(s); return h }
		width = func(s string) float64 { _, w := e.show(s); return w }
		ascent, descent = ttf.Ascent/1000, ttf.Descent/1000
		if w.res == nil {
			w.res = types.Dict{}
		}
		w.res[font] = e.ref
	}
	for _, wd := range f.widgets {
		rect, ok := d.rect(wd["Rect"])
		if !ok {
			continue
		}
		rot := 0
		if mk := d.Dict(wd["MK"]); mk != nil {
			rot, _ = d.Int(mk["R"])
		}
		bw, bh := rect.W(), rect.H()
		if rot == 90 || rot == 270 {
			bw, bh = bh, bw
		}
		sz := size
		if sz <= 0 {
			sz = 12
		}
		if !f.bit(13) {
			sz = min(sz, (bh-2)/(ascent-descent))
		}
		lines := []string{text}
		if f.bit(13) {
			lines = wrap(text, bw-4, func(s string) float64 { return width(s) / 1000 * sz })
		}
		var c strings.Builder
		fmt.Fprintf(&c, "/Tx BMC q 1 1 %s %s re W n BT /%s %s Tf 0 g\n", num(round3(bw-2)), num(round3(bh-2)), font, num(round3(sz)))
		lineH := (ascent - descent) * sz
		y := (bh-lineH)/2 - descent*sz
		if f.bit(13) {
			y = bh - 2 - ascent*sz
		}
		for _, line := range lines {
			x := 2.0
			switch f.q {
			case 1:
				x = (bw - width(line)/1000*sz) / 2
			case 2:
				x = bw - 2 - width(line)/1000*sz
			}
			fmt.Fprintf(&c, "1 0 0 1 %s %s Tm %s Tj\n", num(round3(x)), num(round3(y)), show(line))
			y -= lineH
		}
		c.WriteString("ET Q EMC\n")
		m := map[int][4]int{0: {1, 0, 0, 1}, 90: {0, 1, -1, 0}, 180: {-1, 0, 0, -1}, 270: {0, -1, 1, 0}}[((rot%360)+360)%360]
		ap, err := stream(d.Ctx, []byte(c.String()), types.Dict{
			"Type": types.Name("XObject"), "Subtype": types.Name("Form"),
			"BBox":      types.Array{types.Integer(0), types.Integer(0), types.Float(round3(bw)), types.Float(round3(bh))},
			"Matrix":    types.Array{types.Integer(m[0]), types.Integer(m[1]), types.Integer(m[2]), types.Integer(m[3]), types.Integer(0), types.Integer(0)},
			"Resources": types.Dict{"Font": res},
		})
		if err != nil {
			return err
		}
		wd["AP"] = types.Dict{"N": *ap}
	}
	return nil
}

// flatten paints each visible widget's normal appearance (for buttons, the one AS selects) into its page's
// content, as ISO 32000-1 12.5.5 places an appearance: the BBox through Matrix, fitted onto Rect. Widgets leave the
// pages and the form goes (12.7.2).
func (d *Doc) flatten() error {
	for n := 1; n <= d.Pages; n++ {
		pg, err := d.Page(n, false)
		if err != nil {
			return err
		}
		annots := d.Array(pg.Dict["Annots"])
		if annots == nil {
			continue
		}
		var kept types.Array
		var paint strings.Builder
		xobjs := types.Dict{}
		for _, o := range annots {
			a := d.Dict(o)
			if a == nil || d.Name(a["Subtype"]) != "Widget" {
				kept = append(kept, o)
				continue
			}
			flags, _ := d.Int(a["F"])
			if flags&2 != 0 { // hidden (ISO 32000-1 table 165)
				continue
			}
			ap := d.Dict(a["AP"])
			nObj := ap["N"]
			if states := d.Dict(nObj); states != nil {
				if _, isStream := d.Deref(nObj).(types.StreamDict); !isStream {
					nObj = states[d.Name(a["AS"])]
				}
			}
			sd, ok := d.Deref(nObj).(types.StreamDict)
			rect, okR := d.rect(a["Rect"])
			if !ok || !okR {
				continue
			}
			bbox, okB := d.rect(sd.Dict["BBox"])
			if !okB || bbox.W() <= 0 || bbox.H() <= 0 {
				continue
			}
			m := identity
			if arr := d.Array(sd.Dict["Matrix"]); len(arr) == 6 {
				for i := range arr {
					m[i], _ = d.Number(arr[i])
				}
			}
			var xs, ys [4]float64
			for i, c := range [4][2]float64{{bbox.X0, bbox.Y0}, {bbox.X1, bbox.Y0}, {bbox.X1, bbox.Y1}, {bbox.X0, bbox.Y1}} {
				xs[i], ys[i] = m.apply(c[0], c[1])
			}
			tb := Rect{minOf(xs), minOf(ys), maxOf(xs), maxOf(ys)}
			if tb.W() <= 0 || tb.H() <= 0 {
				continue
			}
			sx, sy := rect.W()/tb.W(), rect.H()/tb.H()
			name := fmt.Sprintf("Flat%d", len(xobjs))
			xobjs[name] = nObj
			fmt.Fprintf(&paint, "q %s 0 0 %s %s %s cm /%s Do Q\n", num(sx), num(sy), num(rect.X0-tb.X0*sx), num(rect.Y0-tb.Y0*sy), name)
		}
		if len(kept) == len(annots) {
			continue
		}
		if len(kept) == 0 {
			delete(pg.Dict, "Annots")
		} else {
			pg.Dict["Annots"] = kept
		}
		if paint.Len() == 0 {
			continue
		}
		if err := d.appendContent(pg, "q\n", "Q\n"+paint.String(), xobjs); err != nil {
			return err
		}
	}
	delete(d.Catalog(), "AcroForm")
	return nil
}

// appendContent wraps a page's content between before and after (ISO 32000-1 7.8.2: the streams of Contents are
// one stream), with XObjects added to the page's own resources.
func (d *Doc) appendContent(pg *Page, before, after string, xobjs types.Dict) error {
	pre, err := stream(d.Ctx, []byte(before), nil)
	if err != nil {
		return err
	}
	post, err := stream(d.Ctx, []byte(after), nil)
	if err != nil {
		return err
	}
	var contents types.Array
	switch c := pg.Dict["Contents"].(type) {
	case types.Array:
		contents = c
	case types.IndirectRef:
		if arr, ok := d.Deref(c).(types.Array); ok {
			contents = arr
		} else {
			contents = types.Array{c}
		}
	}
	pg.Dict["Contents"] = append(append(types.Array{*pre}, contents...), *post)
	res := pg.Res
	if own := d.Dict(pg.Dict["Resources"]); own != nil {
		res = own
	}
	if res == nil {
		res = types.Dict{}
	} else {
		res = cloneDict(res)
	}
	xo := d.Dict(res["XObject"])
	if xo == nil {
		xo = types.Dict{}
	} else {
		xo = cloneDict(xo)
	}
	for k, v := range xobjs {
		xo[k] = v
	}
	res["XObject"] = xo
	pg.Dict["Resources"] = res
	return nil
}

// NewField is one field to add (contract/openapi.yaml NewField).
type NewField struct {
	Name      string
	Type      string
	Page      int
	Box       gen.Box
	Value     string
	Options   []string
	Boxes     []gen.Box
	Multiline bool
	ReadOnly  bool
	Required  bool
	MaxLength int
	Size      float64
}

// AddFields is addFields (contract/openapi.yaml): each new field with its widgets and their appearances.
func AddFields(b []byte, password string, l Limits, fields []NewField, fonts Fonts) (r gen.FileResult, err error) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}, nil
	}
	if !d.mayChange(b, password) {
		return gen.FileResult{Problems: []gen.FileProblem{ProblemPermissions}}, nil
	}
	for _, f := range fields {
		if f.Page > d.Pages {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemPageRange}}, nil
		}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r, err = gen.FileResult{Problems: []gen.FileProblem{ProblemMalformed}}, nil
		}
	}()
	existing := map[string]bool{}
	for _, f := range d.formFields() {
		existing[f.name] = true
	}
	cat := d.Catalog()
	af := d.Dict(cat["AcroForm"])
	if af == nil {
		af = types.Dict{}
		ref, err := d.Ctx.IndRefForNewObject(af)
		if err != nil {
			return gen.FileResult{}, err
		}
		cat["AcroForm"] = *ref
	}
	if _, ok := af["DA"]; !ok {
		af["DA"] = types.StringLiteral("/Helv 0 Tf 0 g")
	}
	w := &appearanceWriter{d: d, fonts: fonts}
	for _, nf := range fields {
		if existing[nf.Name] {
			return gen.FileResult{Problems: []gen.FileProblem{ProblemFormValue}}, nil
		}
		existing[nf.Name] = true
		fieldRef, err := d.addField(af, nf, w)
		if err != nil {
			if p := problemError(""); errors.As(err, &p) {
				return gen.FileResult{Problems: []gen.FileProblem{gen.FileProblem(p)}}, nil
			}
			return gen.FileResult{}, err
		}
		af["Fields"] = append(slices.Clone(d.Array(af["Fields"])), fieldRef)
	}
	dr := d.Dict(af["DR"])
	if dr == nil {
		dr = types.Dict{}
	}
	fontsDR := d.Dict(dr["Font"])
	if fontsDR == nil {
		fontsDR = types.Dict{}
	}
	fontsDR["Helv"] = types.Dict{"Type": types.Name("Font"), "Subtype": types.Name("Type1"), "BaseFont": types.Name("Helvetica"), "Encoding": types.Name("WinAnsiEncoding")}
	for k, v := range w.res {
		fontsDR[k] = v
	}
	dr["Font"] = fontsDR
	af["DR"] = dr
	out, p := d.Write()
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}, nil
	}
	return gen.FileResult{File: out}, nil
}

func (d *Doc) addField(af types.Dict, nf NewField, w *appearanceWriter) (types.Object, error) {
	field := types.Dict{"T": textString(nf.Name)}
	ff := 0
	if nf.ReadOnly {
		ff |= 1
	}
	if nf.Required {
		ff |= 2
	}
	da := fmt.Sprintf("/Helv %s Tf 0 g", num(nf.Size))
	widgetAt := func(page int, box gen.Box) (types.Dict, *Page, error) {
		pg, err := d.Page(page, false)
		if err != nil {
			return nil, nil, problemError(ProblemMalformed)
		}
		x0, y0 := pg.FromView(box.X0, box.Y0)
		x1, y1 := pg.FromView(box.X1, box.Y1)
		wd := types.Dict{
			"Type": types.Name("Annot"), "Subtype": types.Name("Widget"), "F": types.Integer(4), "P": *pg.Ref,
			"Rect": types.Array{types.Float(round3(min(x0, x1))), types.Float(round3(min(y0, y1))), types.Float(round3(max(x0, x1))), types.Float(round3(max(y0, y1)))},
			"MK":   types.Dict{"BC": types.Array{types.Integer(0)}, "R": types.Integer(pg.Rotate)},
		}
		return wd, pg, nil
	}
	attach := func(wd types.Dict, pg *Page) (types.IndirectRef, error) {
		ref, err := d.Ctx.IndRefForNewObject(wd)
		if err != nil {
			return types.IndirectRef{}, err
		}
		pg.Dict["Annots"] = append(slices.Clone(d.Array(pg.Dict["Annots"])), *ref)
		return *ref, nil
	}
	switch nf.Type {
	case "radio":
		ff |= 1<<15 | 1<<14 // Radio, NoToggleToOff (ISO 32000-1 table 226)
		field["FT"] = types.Name("Btn")
		field["V"] = types.Name("Off")
		var kids types.Array
		ref, err := d.Ctx.IndRefForNewObject(field)
		if err != nil {
			return nil, err
		}
		for i, opt := range nf.Options {
			wd, pg, err := widgetAt(nf.Page, nf.Boxes[i])
			if err != nil {
				return nil, err
			}
			wd["Parent"] = *ref
			if err := d.buttonAppearance(wd, opt, true); err != nil {
				return nil, err
			}
			wd["AS"] = types.Name("Off")
			if opt == nf.Value {
				wd["AS"] = types.Name(opt)
				field["V"] = types.Name(opt)
			}
			k, err := attach(wd, pg)
			if err != nil {
				return nil, err
			}
			kids = append(kids, k)
		}
		field["Kids"] = kids
		field["Ff"] = types.Integer(ff)
		return *ref, nil
	}
	// One widget merged with its field (ISO 32000-1 12.5.6.19).
	wd, pg, err := widgetAt(nf.Page, nf.Box)
	if err != nil {
		return nil, err
	}
	for k, v := range field {
		wd[k] = v
	}
	switch nf.Type {
	case "checkbox":
		wd["FT"] = types.Name("Btn")
		on := "Yes"
		if len(nf.Options) > 0 {
			on = nf.Options[0]
		}
		if err := d.buttonAppearance(wd, on, false); err != nil {
			return nil, err
		}
		wd["V"], wd["AS"] = types.Name("Off"), types.Name("Off")
		if nf.Value == on {
			wd["V"], wd["AS"] = types.Name(on), types.Name(on)
		}
	case "signature":
		wd["FT"] = types.Name("Sig")
	default:
		wd["FT"] = types.Name("Tx")
		if nf.Type == "combo" || nf.Type == "list" {
			wd["FT"] = types.Name("Ch")
			if nf.Type == "combo" {
				ff |= 1 << 17
			}
			opts := types.Array{}
			for _, o := range nf.Options {
				opts = append(opts, textString(o))
			}
			wd["Opt"] = opts
		}
		if nf.Multiline {
			ff |= 1 << 12
		}
		if nf.MaxLength > 0 {
			wd["MaxLen"] = types.Integer(nf.MaxLength)
		}
		wd["DA"] = types.StringLiteral(da)
		if nf.Value != "" {
			wd["V"] = textString(nf.Value)
		}
	}
	wd["Ff"] = types.Integer(ff)
	ref, err := attach(wd, pg)
	if err != nil {
		return nil, err
	}
	if wd["FT"] == types.Name("Tx") || wd["FT"] == types.Name("Ch") {
		f := &formField{name: nf.Name, dict: wd, ft: d.Name(wd["FT"]), ff: ff, da: da, widgets: []types.Dict{wd}, opts: nf.Options}
		if err := w.textAppearances(f, nf.Value); err != nil {
			return nil, err
		}
	}
	return ref, nil
}

// buttonAppearance gives a check box or radio button widget its On (named on) and Off appearances: a check mark or a
// dot drawn as paths, so no font is needed, inside a square or circle border (ISO 32000-1 12.7.4.2.3).
func (d *Doc) buttonAppearance(wd types.Dict, on string, radio bool) error {
	rect, _ := d.rect(wd["Rect"])
	w, h := rect.W(), rect.H()
	var border, mark string
	if radio {
		r := math.Min(w, h)/2 - 0.5
		border = circlePath(w/2, h/2, r) + " S\n"
		mark = circlePath(w/2, h/2, r/2) + " f\n"
	} else {
		border = fmt.Sprintf("0.5 0.5 %s %s re S\n", num(round3(w-1)), num(round3(h-1)))
		mark = fmt.Sprintf("%s %s m %s %s l %s %s l %s %s l %s %s l %s %s l f\n",
			num(round3(w*0.2)), num(round3(h*0.5)), num(round3(w*0.4)), num(round3(h*0.25)), num(round3(w*0.8)), num(round3(h*0.8)),
			num(round3(w*0.72)), num(round3(h*0.86)), num(round3(w*0.4)), num(round3(h*0.4)), num(round3(w*0.27)), num(round3(h*0.56)))
	}
	form := func(c string) (*types.IndirectRef, error) {
		return stream(d.Ctx, []byte("0 G 0 g 1 w\n"+c), types.Dict{
			"Type": types.Name("XObject"), "Subtype": types.Name("Form"),
			"BBox": types.Array{types.Integer(0), types.Integer(0), types.Float(round3(w)), types.Float(round3(h))},
		})
	}
	onRef, err := form(border + mark)
	if err != nil {
		return err
	}
	offRef, err := form(border)
	if err != nil {
		return err
	}
	wd["AP"] = types.Dict{"N": types.Dict{on: *onRef, "Off": *offRef}}
	return nil
}

// circlePath is a circle as four Bézier arcs, the control points at 0.5523 of the radius (contract/openapi.yaml fillForm).
func circlePath(cx, cy, r float64) string {
	k := 0.5523 * r
	p := func(v float64) string { return num(round3(v)) }
	return fmt.Sprintf("%s %s m %s %s %s %s %s %s c %s %s %s %s %s %s c %s %s %s %s %s %s c %s %s %s %s %s %s c",
		p(cx+r), p(cy),
		p(cx+r), p(cy+k), p(cx+k), p(cy+r), p(cx), p(cy+r),
		p(cx-k), p(cy+r), p(cx-r), p(cy+k), p(cx-r), p(cy),
		p(cx-r), p(cy-k), p(cx-k), p(cy-r), p(cx), p(cy-r),
		p(cx+k), p(cy-r), p(cx+r), p(cy-k), p(cx+r), p(cy))
}
