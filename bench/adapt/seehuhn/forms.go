package seehuhn

import (
	"bytes"
	"slices"
	"sync"

	"seehuhn.de/go/membudget"
	sp "seehuhn.de/go/pdf"
	"seehuhn.de/go/pdf/acroform"
	"seehuhn.de/go/pdf/annotation"
	"seehuhn.de/go/pdf/annotation/decode"
	"seehuhn.de/go/pdf/annotation/fallback"
	"seehuhn.de/go/pdf/font"
	"seehuhn.de/go/pdf/font/cmap"
	"seehuhn.de/go/pdf/font/opentype"
	"seehuhn.de/go/pdf/printprep"
	"seehuhn.de/go/sfnt"

	"github.com/ZhijieGears/pdf/bench/adapt/casein"
	"github.com/ZhijieGears/pdf/gen"
	"github.com/ZhijieGears/pdf/ops"
)

// The form filling part: the library reads the form (annotation/decode.DocumentForm), checks and sets each value
// (acroform.LogicalField: SetText, SetState, Select), draws the widgets' appearances (annotation/fallback, text
// outside WinAnsiEncoding in noto_sans_sc), writes the changes as an incremental update, and flattens with its
// print preparation (printprep), which paints the appearances into the pages and drops the form
// (contract/openapi.yaml fillForm). The adapter maps names and values to the library's calls and its errors to
// the contract's problems.

type FillInput struct {
	File     []byte
	Password string
	Values   []gen.FieldValue
	Flatten  bool
	Noto     []byte
}

func PrepareFill(c map[string]any) any {
	f := casein.Input(c)
	var req gen.FillRequest
	casein.Request(c, &req)
	return FillInput{File: f.Bytes, Password: f.Password, Values: req.Values, Flatten: req.Flatten.Or(false), Noto: casein.NotoSansSC()}
}

func RunFill(in any) any {
	s, _ := in.(FillInput)
	out, p := fill(s)
	if p != "" {
		return &gen.FileResult{Problems: []gen.FileProblem{p}}
	}
	return &gen.FileResult{File: out}
}

func fill(s FillInput) ([]byte, gen.FileProblem) {
	r, p := open(s.File, s.Password)
	if p != "" {
		return nil, p
	}
	idx, err := decode.DocumentForm(sp.NewExtractor(r))
	if err != nil {
		return nil, ops.ProblemMalformed
	}
	if idx == nil {
		return nil, ops.ProblemFormValue
	}
	var changed []acroform.Field
	cjk := false
	for _, v := range s.Values {
		lf := idx.Form.LogicalField(v.Name)
		if lf == nil {
			return nil, ops.ProblemFormValue
		}
		if !ops.WinAnsi(v.Value.Or("")) {
			cjk = true
		}
		if err := set(lf, v); err != nil {
			return nil, ops.ProblemFormValue
		}
		changed = append(changed, lf.Fields...)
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
	rm := sp.NewResourceManager(w)
	edits := &dictEdits{r: r, dicts: map[sp.Reference]sp.Dict{}}
	for _, f := range changed {
		entries, err := acroform.ValueEntries(rm, f)
		if err != nil {
			return nil, ops.ProblemMalformed
		}
		if err := edits.patch(idx.FieldRefs[f], func(d sp.Dict) {
			delete(d, "V")
			delete(d, "I")
			delete(d, "RV")
			for k, v := range entries {
				d[k] = v
			}
		}); err != nil {
			return nil, ops.ProblemMalformed
		}
		for _, wd := range f.GetCommon().Widgets {
			a, ok := wd.(*annotation.Widget)
			if !ok {
				continue
			}
			switch f.(type) {
			case *acroform.TextField, *acroform.ChoiceField:
				if err := g.AddAppearance(a); err != nil {
					return nil, ops.ProblemMalformed
				}
				ap, err := rm.Embed(a.Appearance)
				if err != nil {
					return nil, ops.ProblemMalformed
				}
				if err := edits.patch(idx.WidgetRefs[wd], func(d sp.Dict) { d["AP"] = ap }); err != nil {
					return nil, ops.ProblemMalformed
				}
			default:
				state := a.AppearanceState
				if err := edits.patch(idx.WidgetRefs[wd], func(d sp.Dict) { d["AS"] = state }); err != nil {
					return nil, ops.ProblemMalformed
				}
			}
		}
	}
	for ref, d := range edits.dicts {
		if err := w.Put(ref, d); err != nil {
			return nil, ops.ProblemMalformed
		}
	}
	if err := rm.Close(); err != nil {
		return nil, ops.ProblemMalformed
	}
	if err := w.Close(); err != nil {
		return nil, ops.ProblemMalformed
	}
	if !s.Flatten {
		return buf.Bytes(), ""
	}
	filled, err := sp.NewReader(bytes.NewReader(buf.Bytes()), int64(buf.Len()), &sp.ReaderOptions{Password: s.Password})
	if err != nil {
		return nil, ops.ProblemMalformed
	}
	var flat bytes.Buffer
	if err := printprep.Write(&flat, filled, nil); err != nil {
		return nil, ops.ProblemMalformed
	}
	return flat.Bytes(), ""
}

// set gives a logical field its value: text, a button's state (Off or an on state), or the options of a choice
// field chosen by export value or display text (contract/openapi.yaml).
func set(lf *acroform.LogicalField, v gen.FieldValue) error {
	switch f := lf.Fields[0].(type) {
	case *acroform.TextField:
		return lf.SetText(v.Value.Or(""))
	case *acroform.ButtonField:
		return lf.SetState(sp.Name(v.Value.Or("Off")))
	case *acroform.ChoiceField:
		want := v.Values
		if v.Value.Set {
			want = append(want, v.Value.Value)
		}
		var sel []int
		for _, s := range want {
			i := slices.IndexFunc(f.Options, func(o acroform.ChoiceOption) bool { return o.Export == s || o.Display.String() == s })
			if i < 0 {
				return errNoOption
			}
			sel = append(sel, i)
		}
		return lf.Select(f, sel)
	}
	return errNoOption
}

type adapterError string

func (e adapterError) Error() string { return string(e) }

const errNoOption = adapterError("no such option")

// dictEdits are the dictionaries of the file, read from r, that the update rewrites (a field merged with its
// widget is one dictionary) (contract/openapi.yaml).
type dictEdits struct {
	r     *sp.Reader
	dicts map[sp.Reference]sp.Dict
}

func (e *dictEdits) patch(ref sp.Reference, f func(sp.Dict)) error {
	d, ok := e.dicts[ref]
	if !ok {
		obj, err := e.r.Get(ref, false)
		if err != nil {
			return err
		}
		old, _ := obj.(sp.Dict)
		d = sp.Dict{}
		for k, v := range old {
			d[k] = v
		}
		e.dicts[ref] = d
	}
	f(d)
	return nil
}

// notoFont is noto_sans_sc as a composite font of the library, Identity-H (contract/openapi.yaml).
func notoFont(b []byte) (font.Layouter, error) {
	info, err := notoInfo(b)
	if err != nil {
		return nil, err
	}
	return opentype.NewComposite(info, &opentype.OptionsComposite{CMap: cmap.IdentityH})
}

var notoInfo = func() func([]byte) (*sfnt.Font, error) {
	var once sync.Once
	var info *sfnt.Font
	var err error
	return func(b []byte) (*sfnt.Font, error) {
		once.Do(func() { info, err = sfnt.Read(bytes.NewReader(b), membudget.New(1<<30)) })
		return info, err
	}
}()
