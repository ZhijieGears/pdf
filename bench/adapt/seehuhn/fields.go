package seehuhn

import (
	"bytes"

	sp "seehuhn.de/go/pdf"
	"seehuhn.de/go/pdf/acroform"
	"seehuhn.de/go/pdf/annotation"
	"seehuhn.de/go/pdf/annotation/appearance"
	"seehuhn.de/go/pdf/annotation/decode"
	"seehuhn.de/go/pdf/annotation/fallback"
	"seehuhn.de/go/pdf/font"
	"seehuhn.de/go/pdf/graphics/form"
	"seehuhn.de/go/pdf/page"
	"seehuhn.de/go/pdf/pagetree"

	"github.com/ZhijieGears/pdf/bench/adapt/casein"
	"github.com/ZhijieGears/pdf/gen"
	"github.com/ZhijieGears/pdf/ops"
)

// The form generation part: the library builds the fields and their widgets (acroform.NewTextField and the
// others, annotation.AddWidget), sets their values through its setters, draws the widgets' appearances
// (annotation/fallback, text outside WinAnsiEncoding in noto_sans_sc) and writes the fields into the document's
// form and the widgets onto the pages in an incremental update (contract/openapi.yaml addFields). The adapter maps
// the contract's field types and boxes to the library's.

type FieldsInput struct {
	File     []byte
	Password string
	Fields   []gen.NewField
	Noto     []byte
}

func PrepareFields(c map[string]any) any {
	f := casein.Input(c)
	var req gen.AddFieldsRequest
	casein.Request(c, &req)
	return FieldsInput{File: f.Bytes, Password: f.Password, Fields: req.Fields, Noto: casein.NotoSansSC()}
}

func RunFields(in any) any {
	s, _ := in.(FieldsInput)
	out, p := addFields(s)
	if p != "" {
		return &gen.FileResult{Problems: []gen.FileProblem{p}}
	}
	return &gen.FileResult{File: out}
}

func addFields(s FieldsInput) ([]byte, gen.FileProblem) {
	r, p := open(s.File, s.Password)
	if p != "" {
		return nil, p
	}
	if r.GetMeta().Permissions&sp.PermForms == 0 {
		return nil, ops.ProblemPermissions
	}
	refs, err := pagetree.FindPages(r)
	if err != nil || len(refs) == 0 {
		return nil, ops.ProblemMalformed
	}
	existing, err := decode.DocumentForm(sp.NewExtractor(r))
	if err != nil {
		return nil, ops.ProblemMalformed
	}
	cjk := false
	for _, f := range s.Fields {
		if f.Page < 1 || f.Page > len(refs) {
			return nil, ops.ProblemPageRange
		}
		if existing != nil && existing.Form.LogicalField(f.Name) != nil {
			return nil, ops.ProblemFormValue
		}
		for _, t := range append([]string{f.Value.Or("")}, f.Options...) {
			cjk = cjk || !ops.WinAnsi(t)
		}
	}
	var buf bytes.Buffer
	w, err := sp.NewUpdaterTo(bytes.NewReader(s.File), int64(len(s.File)), &buf, &sp.UpdateOptions{Password: s.Password})
	if err != nil {
		return nil, ops.ProblemMalformed
	}
	style := &fallback.Style{}
	if cjk {
		style.NewContentFont = func() (font.Layouter, error) { return notoFont(s.Noto) }
	}
	g, err := style.New(w.GetMeta().Version)
	if err != nil {
		return nil, ops.ProblemMalformed
	}
	c := sp.NewCursor(w)
	widgets := make([][]annotation.Annotation, len(refs))
	var fields []acroform.Field
	for _, nf := range s.Fields {
		_, pd, err := pagetree.GetPage(r, nf.Page-1)
		if err != nil {
			return nil, ops.ProblemMalformed
		}
		pg, err := c.Decode(pd, page.Decode)
		if err != nil {
			return nil, ops.ProblemMalformed
		}
		f, ws, err := newField(nf, viewOf(pg), refs[nf.Page-1])
		if err != nil {
			return nil, ops.ProblemFormValue
		}
		for _, wd := range ws {
			if err := g.AddAppearance(wd); err != nil {
				return nil, ops.ProblemMalformed
			}
			widgets[nf.Page-1] = append(widgets[nf.Page-1], wd)
		}
		fields = append(fields, f)
	}
	rm := sp.NewResourceManager(w)
	for i, ws := range widgets {
		if len(ws) == 0 {
			continue
		}
		old, err := c.Decode(refs[i], page.Decode)
		if err != nil {
			return nil, ops.ProblemMalformed
		}
		annots := &page.Annots{}
		if old.Annots != nil {
			annots.SingleUse = old.Annots.SingleUse
			annots.Add(old.Annots.List...)
		}
		annots.Add(ws...)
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
	// The library writes fields through a form, after the pages that reserved the widgets' references
	// (acroform.InteractiveForm.Encode); its Fields are the new fields' references (contract/openapi.yaml).
	nodes := make([]acroform.Node, len(fields))
	for i, f := range fields {
		nodes[i] = f
	}
	encoded, err := (&acroform.InteractiveForm{Fields: nodes}).Encode(rm)
	if err != nil {
		return nil, ops.ProblemMalformed
	}
	newForm, _ := encoded.(sp.Dict)
	fieldRefs, _ := newForm["Fields"].(sp.Array)
	// The document's form lists the new fields after its own (ISO 32000-1 12.7.2).
	meta := w.GetMeta()
	cat := *meta.Catalog
	if old, err := r.Get(acroRef(r), false); err == nil && old != nil {
		d, _ := old.(sp.Dict)
		nd := sp.Dict{}
		for k, v := range d {
			nd[k] = v
		}
		fs, _ := sp.NewCursor(r).Array(nd["Fields"])
		nd["Fields"] = append(append(sp.Array{}, fs...), fieldRefs...)
		cat.AcroForm = nd
	} else if d, ok := cat.AcroForm.(sp.Dict); ok {
		nd := sp.Dict{}
		for k, v := range d {
			nd[k] = v
		}
		fs, _ := sp.NewCursor(r).Array(nd["Fields"])
		nd["Fields"] = append(append(sp.Array{}, fs...), fieldRefs...)
		cat.AcroForm = nd
	} else {
		cat.AcroForm = newForm
	}
	meta.Catalog = &cat
	if err := rm.Close(); err != nil {
		return nil, ops.ProblemMalformed
	}
	if err := w.Close(); err != nil {
		return nil, ops.ProblemMalformed
	}
	return buf.Bytes(), ""
}

// acroRef is the reference of the catalog's AcroForm when it is an indirect object, else 0 (contract/openapi.yaml).
func acroRef(r *sp.Reader) sp.Reference {
	ref, _ := r.GetMeta().Catalog.AcroForm.(sp.Reference)
	return ref
}

// newField builds a field of the contract with its widgets on the page and its value (contract/openapi.yaml).
func newField(nf gen.NewField, view *ops.Page, pageRef sp.Reference) (acroform.Field, []annotation.Annotation, error) {
	var f acroform.Field
	boxes := nf.Boxes
	if nf.Box.Set {
		boxes = []gen.Box{nf.Box.Value}
	}
	var flags acroform.FieldFlags
	if nf.Required.Or(false) {
		flags |= acroform.FieldRequired
	}
	if nf.ReadOnly.Or(false) {
		flags |= acroform.FieldReadOnly
	}
	da := "/Helv 0 Tf 0 g"
	switch nf.Type {
	case gen.FieldTypeText:
		t := acroform.NewTextField(nf.Name)
		t.MaxLen = nf.MaxLength.Or(0)
		if nf.Multiline.Or(false) {
			flags |= acroform.FieldMultiline
		}
		t.DefaultAppearance = da
		f = t
	case gen.FieldTypeCheckbox:
		f = acroform.NewButtonField(nf.Name, acroform.ButtonCheckbox)
	case gen.FieldTypeRadio:
		f = acroform.NewButtonField(nf.Name, acroform.ButtonRadio)
	case gen.FieldTypeCombo, gen.FieldTypeList:
		ch := acroform.NewChoiceField(nf.Name)
		if nf.Type == gen.FieldTypeCombo {
			flags |= acroform.FieldCombo
		}
		for _, o := range nf.Options {
			ch.Options = append(ch.Options, acroform.ChoiceOption{Export: o, Display: sp.Text(o)})
		}
		ch.DefaultAppearance = da
		f = ch
	case gen.FieldTypeSignature:
		f = acroform.NewSignatureField(nf.Name)
	case gen.FieldTypeButton:
		return nil, nil, errNoOption // push buttons are not added (contract/openapi.yaml addFields)
	}
	f.GetCommon().Flags |= flags
	var ws []annotation.Annotation
	for i, b := range boxes {
		wd := annotation.AddWidget(f, userRect(view, b))
		wd.Flags, wd.Page = annotation.FlagPrint, pageRef
		on := "Yes"
		if len(nf.Options) > 0 {
			on = nf.Options[min(i, len(nf.Options)-1)]
		}
		if nf.Type == gen.FieldTypeCheckbox || nf.Type == gen.FieldTypeRadio {
			// The on state names the option; the fallback appearance draws each named state (contract/openapi.yaml).
			blank := &form.Form{BBox: sp.Rectangle{URx: 1, URy: 1}}
			wd.Appearance = &appearance.Dict{NormalMap: map[sp.Name]*form.Form{sp.Name(on): blank, "Off": blank}}
			wd.AppearanceState = "Off"
		}
		ws = append(ws, wd)
	}
	if v := nf.Value.Or(""); v != "" {
		if err := set(acroform.NewLogicalField(nf.Name, f), gen.FieldValue{Name: nf.Name, Value: gen.NewOptString(v)}); err != nil {
			return nil, nil, err
		}
	}
	return f, ws, nil
}
