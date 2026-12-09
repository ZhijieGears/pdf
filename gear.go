package pdf

import (
	"context"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"runtime"
	"slices"
	"strings"
	"sync"

	gearkit "github.com/ZhijieGears/gearkit/go"
	"github.com/ZhijieGears/gearkit/go/datapack"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/model"

	"github.com/ZhijieGears/pdf/gen"
	"github.com/ZhijieGears/pdf/ops"
)

//go:embed gear.yaml
var Manifest []byte

type Gear struct {
	limits ops.Limits
	cmaps  func() (*ops.CMaps, error)
	fonts  ops.Fonts
	// liberation gives a Liberation font by its file's base name (LiberationSans-Regular), from the raw file
	// liberation (contract/openapi.yaml).
	liberation func(name string) (*ops.TTF, error)
	// renderer is hayro built for WebAssembly (the raw file hayro) (contract/openapi.yaml).
	renderer func() (*ops.Renderer, error)
	// data keeps the installed data open: gearkit v0.6.0 unmaps a set's files once the set is unreachable
	// (datapack, runtime.AddCleanup), and ops.CMaps reads the mapped bytes of adobe-cmaps in place.
	data *datapack.Set
}

var _ gen.Handler = (*Gear)(nil)

func New(dataDir string, c gearkit.Config) (*Gear, *gearkit.Units, error) {
	units := gearkit.NewUnits(c)
	data, err := units.Data(dataDir, Manifest)
	if err != nil {
		return nil, nil, err
	}
	l, err := limitsOf(c)
	if err != nil {
		return nil, nil, err
	}
	// pdfcpu v0.16.4 creates a configuration directory under the user's config dir unless this is "disable"
	// (model/configuration.go ConfigPath); the Gear passes its own configuration to every call and writes no file.
	model.ConfigPath = "disable"
	type loaded struct {
		c       *ops.CMaps
		missing error
	}
	cmaps := gearkit.Unit(units, "adobe-cmaps", func() (loaded, error) {
		b, err := data.File("adobe-cmaps")
		if errors.Is(err, datapack.ErrMissing) {
			return loaded{missing: err}, nil
		}
		if err != nil {
			return loaded{}, err
		}
		c, err := ops.LoadCMaps(b)
		return loaded{c: c}, err
	})
	g := &Gear{limits: l, data: data, cmaps: func() (*ops.CMaps, error) {
		u, err := cmaps()
		if err == nil {
			err = u.missing
		}
		return u.c, err
	}}
	notoSansSC := gearkit.Unit(units, "noto-sans-sc", func() (loadedFont, error) {
		b, err := data.File("noto-sans-sc")
		if errors.Is(err, datapack.ErrMissing) {
			return loadedFont{missing: err}, nil
		}
		if err != nil {
			return loadedFont{}, err
		}
		ttf, err := ops.TarEntry(b, "NotoSansSC-Regular.ttf")
		if err != nil {
			return loadedFont{}, err
		}
		f, err := ops.LoadTTF(ttf)
		return loadedFont{f: f}, err
	})
	g.fonts = ops.Fonts{Get: func(name string) (*ops.TTF, error) {
		if name != ops.FontNotoSansSC {
			return nil, fmt.Errorf("no font %s", name)
		}
		u, err := notoSansSC()
		if err == nil {
			err = u.missing
		}
		return u.f, err
	}}
	type loadedTar struct {
		b       []byte
		missing error
	}
	libTar := gearkit.Unit(units, "liberation", func() (loadedTar, error) {
		b, err := data.File("liberation")
		if errors.Is(err, datapack.ErrMissing) {
			return loadedTar{missing: err}, nil
		}
		return loadedTar{b: b}, err
	})
	var libMu sync.Mutex
	libFonts := map[string]*ops.TTF{}
	g.liberation = func(name string) (*ops.TTF, error) {
		u, err := libTar()
		if err == nil {
			err = u.missing
		}
		if err != nil {
			return nil, err
		}
		libMu.Lock()
		defer libMu.Unlock()
		if f, ok := libFonts[name]; ok {
			return f, nil
		}
		b, err := ops.TarEntry(u.b, name+".ttf")
		if err != nil {
			return nil, err
		}
		f, err := ops.LoadTTF(b)
		if err != nil {
			return nil, err
		}
		libFonts[name] = f
		return f, nil
	}
	hayro := gearkit.Unit(units, "hayro", func() (loadedRenderer, error) {
		b, err := data.File("hayro")
		if errors.Is(err, datapack.ErrMissing) {
			return loadedRenderer{missing: err}, nil
		}
		if err != nil {
			return loadedRenderer{}, err
		}
		r, err := ops.NewRenderer(b, runtime.GOMAXPROCS(0))
		return loadedRenderer{r: r}, err
	})
	g.renderer = func() (*ops.Renderer, error) {
		u, err := hayro()
		if err == nil {
			err = u.missing
		}
		return u.r, err
	}
	if err := units.Start(); err != nil {
		return nil, nil, err
	}
	return g, units, nil
}

// CMaps gives the raw file adobe-cmaps as ops reads it, loading it on first use in the lazy mode (contract/openapi.yaml).
func (g *Gear) CMaps() (*ops.CMaps, error) { return g.cmaps() }

type loadedRenderer struct {
	r       *ops.Renderer
	missing error
}

type loadedFont struct {
	f       *ops.TTF
	missing error
}

func limitsOf(c gearkit.Config) (ops.Limits, error) {
	l := ops.DefaultLimits()
	if len(c.Raw) == 0 {
		return l, nil
	}
	var raw struct {
		Limits *ops.Limits `json:"limits"`
	}
	raw.Limits = &l
	if err := json.Unmarshal(c.Raw, &raw); err != nil {
		return l, fmt.Errorf("config: %w", err)
	}
	switch {
	case l.FileBytes < 1 || l.FileBytes > 100<<20:
		return l, errors.New("config: limits.file_bytes must be 1 to 104857600")
	case l.DecodedBytes < 1 || l.DecodedBytes > 4<<30:
		return l, errors.New("config: limits.decoded_bytes must be 1 to 4294967296")
	case l.Pages < 1 || l.Pages > 100000:
		return l, errors.New("config: limits.pages must be 1 to 100000")
	case l.Pixels < 1 || l.Pixels > 1_000_000_000:
		return l, errors.New("config: limits.pixels must be 1 to 1000000000")
	}
	return l, nil
}

func Open(dataDir string, c gearkit.Config) (http.Handler, error) {
	g, _, err := New(dataDir, c)
	if err != nil {
		return nil, err
	}
	return Handler(g)
}

func Handler(g *Gear) (http.Handler, error) {
	return gen.NewServer(g,
		gen.WithErrorHandler(gearkit.ErrorHandler),
		gen.WithNotFound(gearkit.NotFound),
		gen.WithMethodNotAllowed(gearkit.MethodNotAllowed),
	)
}

func (g *Gear) ReadStructure(_ context.Context, req *gen.StructureRequest) (*gen.ReadStructureOK, error) {
	out := make([]gen.StructureResult, len(req.Files))
	for i, f := range req.Files {
		out[i] = ops.ReadStructure(f.File, f.Password.Or(""), g.limits, req.Attachments.Or(false))
	}
	return &gen.ReadStructureOK{Results: out}, nil
}

func (g *Gear) ExtractText(_ context.Context, req *gen.TextRequest) (*gen.ExtractTextOK, error) {
	o := ops.TextOptions{Pages: req.Pages.Or(""), Words: req.Words.Or(false), IgnorePermissions: req.IgnorePermissions.Or(false), CMaps: g.cmaps}
	if req.Pages.Set && !ops.ValidPages(o.Pages) {
		return nil, &ops.RequestError{Detail: "pages: not a page selection such as 1-3,7"}
	}
	out := make([]gen.TextResult, len(req.Files))
	for i, f := range req.Files {
		r, err := ops.ExtractText(f.File, f.Password.Or(""), g.limits, o)
		if err != nil {
			return nil, err
		}
		out[i] = r
	}
	return &gen.ExtractTextOK{Results: out}, nil
}

func (g *Gear) EditPages(_ context.Context, req *gen.PagesRequest) (*gen.PagesResult, error) {
	docs := make([][]ops.PagesSource, len(req.Documents))
	for i, doc := range req.Documents {
		for k, p := range doc.Pages {
			at := fmt.Sprintf("documents[%d].pages[%d]", i, k)
			s := ops.PagesSource{File: p.File.Or(0), Pages: p.Pages.Or(""), Rotate: int(p.Rotate.Or(0))}
			if p.Crop.Set {
				s.Crop = &p.Crop.Value
				if p.Crop.Value.X1 <= p.Crop.Value.X0 || p.Crop.Value.Y1 <= p.Crop.Value.Y0 {
					return nil, &ops.RequestError{Detail: at + ".crop: x1 must be past x0 and y1 past y0"}
				}
			}
			switch {
			case p.Blank.Set && (p.File.Set || p.Pages.Set || p.Crop.Set):
				return nil, &ops.RequestError{Detail: at + ": blank does not go with file, pages or crop"}
			case p.Blank.Set:
				s.Blank = &p.Blank.Value
			case !p.File.Set:
				return nil, &ops.RequestError{Detail: at + ": file or blank is required"}
			case s.File >= len(req.Files):
				return nil, &ops.RequestError{Detail: at + ".file: no such input file"}
			case p.Pages.Set && !ops.ValidPages(s.Pages):
				return nil, &ops.RequestError{Detail: at + ".pages: not a page selection such as 1-3,7"}
			}
			docs[i] = append(docs[i], s)
		}
	}
	r := ops.EditPages(req.Files, docs, g.limits)
	return &r, nil
}

func (g *Gear) Encrypt(_ context.Context, req *gen.EncryptRequest) (*gen.EncryptOK, error) {
	o := ops.EncryptOptions{User: req.UserPassword.Or(""), Owner: req.OwnerPassword, AES128: req.Method.Or(gen.EncryptRequestMethodAes256) == gen.EncryptRequestMethodAes128, Deny: map[string]bool{}}
	if o.User == o.Owner {
		return nil, &ops.RequestError{Detail: "owner_password: must differ from user_password"}
	}
	if p, ok := req.Permissions.Get(); ok {
		for name, v := range map[string]gen.OptBool{
			"print": p.Print, "modify": p.Modify, "copy": p.Copy, "annotate": p.Annotate, "fill_forms": p.FillForms,
			"accessibility": p.Accessibility, "assemble": p.Assemble, "print_high": p.PrintHigh,
		} {
			o.Deny[name] = v.Set && !v.Value
		}
	}
	out := make([]gen.FileResult, len(req.Files))
	for i, f := range req.Files {
		out[i] = ops.Encrypt(f.File, f.Password.Or(""), g.limits, o)
	}
	return &gen.EncryptOK{Results: out}, nil
}

func (g *Gear) Decrypt(_ context.Context, req *gen.FilesRequest) (*gen.DecryptOK, error) {
	out := make([]gen.FileResult, len(req.Files))
	for i, f := range req.Files {
		b, p := ops.Decrypt(f.File, f.Password.Or(""), g.limits)
		if p != "" {
			out[i] = gen.FileResult{Problems: []gen.FileProblem{p}}
		} else {
			out[i] = gen.FileResult{File: b}
		}
	}
	return &gen.DecryptOK{Results: out}, nil
}

func (g *Gear) ExtractImages(_ context.Context, req *gen.ImagesRequest) (*gen.ExtractImagesOK, error) {
	if req.Pages.Set && !ops.ValidPages(req.Pages.Value) {
		return nil, &ops.RequestError{Detail: "pages: not a page selection such as 1-3,7"}
	}
	out := make([]gen.ImagesResult, len(req.Files))
	for i, f := range req.Files {
		out[i] = ops.ExtractImages(f.File, f.Password.Or(""), g.limits, ops.ImagesOptions{Pages: req.Pages.Or(""), Content: req.Content.Or(true), IgnorePermissions: req.IgnorePermissions.Or(false)})
	}
	return &gen.ExtractImagesOK{Results: out}, nil
}

func (g *Gear) Stamp(_ context.Context, req *gen.StampRequest) (*gen.StampOK, error) {
	if len(req.Stamps) == 0 && !req.Seal.Set {
		return nil, &ops.RequestError{Detail: "stamps or seal is required"}
	}
	specs := make([]ops.StampSpec, len(req.Stamps))
	for i, st := range req.Stamps {
		at := fmt.Sprintf("stamps[%d]", i)
		s := ops.StampSpec{
			Text: st.Text.Or(""), Font: string(st.Font.Or(gen.StampFontHelvetica)), Size: st.Size.Or(12), Color: st.Color.Or("#000000"),
			Image: st.Image, Width: st.Width.Or(0), Pages: st.Pages.Or(""), Position: string(st.Position.Or(gen.StampPositionC)),
			Rotate: st.Rotate.Or(0), Opacity: st.Opacity.Or(1), Behind: st.Behind.Or(false),
		}
		if o, ok := st.Offset.Get(); ok {
			s.X, s.Y = o.X.Or(0), o.Y.Or(0)
		}
		switch {
		case (s.Text == "") == (st.Image == nil):
			return nil, &ops.RequestError{Detail: at + ": exactly one of text and image is required"}
		case s.Text != "" && s.Font != ops.FontNotoSansSC && !ops.WinAnsi(s.Text):
			return nil, &ops.RequestError{Detail: at + ".text: a character outside WinAnsiEncoding, which the standard 14 fonts cannot show; font noto_sans_sc shows Chinese"}
		case s.Text != "" && s.Font != ops.FontNotoSansSC && strings.Contains(strings.NewReplacer("{page}", "", "{pages}", "").Replace(s.Text), "%"):
			return nil, &ops.RequestError{Detail: at + ".text: % is not allowed"}
		case !validColor(s.Color):
			return nil, &ops.RequestError{Detail: at + ".color: not #RRGGBB"}
		case st.Pages.Set && !ops.ValidPages(s.Pages):
			return nil, &ops.RequestError{Detail: at + ".pages: not a page selection such as 1-3,7"}
		}
		if s.Text != "" && s.Font == ops.FontNotoSansSC {
			f, err := g.fonts.Get(s.Font)
			if err != nil {
				return nil, err
			}
			if missing := ops.MissingRunes(f, s.Text); len(missing) > 0 {
				return nil, &ops.RequestError{Detail: fmt.Sprintf("%s.text: the font %s has no glyph for %q", at, s.Font, string(missing))}
			}
		}
		specs[i] = s
	}
	var seal *ops.SealSpec
	if sl, ok := req.Seal.Get(); ok {
		seal = &ops.SealSpec{Image: sl.Image, Width: sl.Width, Pages: sl.Pages.Or(""), Left: sl.Side.Or(gen.SealSideRight) == gen.SealSideLeft}
		if t, ok := sl.Top.Get(); ok {
			seal.Top = &t
		}
		if sl.Pages.Set && !ops.ValidPages(seal.Pages) {
			return nil, &ops.RequestError{Detail: "seal.pages: not a page selection such as 1-3,7"}
		}
	}
	out := make([]gen.FileResult, len(req.Files))
	for i, f := range req.Files {
		r, err := ops.Stamp(f.File, f.Password.Or(""), g.limits, specs, seal, g.fonts)
		if err != nil {
			return nil, err
		}
		out[i] = r
	}
	return &gen.StampOK{Results: out}, nil
}

func validColor(s string) bool {
	if len(s) != 7 || s[0] != '#' {
		return false
	}
	for _, c := range s[1:] {
		if !strings.ContainsRune("0123456789abcdefABCDEF", c) {
			return false
		}
	}
	return true
}

func (g *Gear) Sanitize(_ context.Context, req *gen.SanitizeRequest) (*gen.SanitizeOK, error) {
	kinds := []string{ops.KindScripts, ops.KindActions, ops.KindEmbedded}
	if req.Remove != nil {
		kinds = kinds[:0]
		for _, k := range req.Remove {
			kinds = append(kinds, string(k))
		}
	}
	out := make([]gen.CleanResult, len(req.Files))
	for i, f := range req.Files {
		out[i] = ops.Sanitize(f.File, f.Password.Or(""), g.limits, kinds)
	}
	return &gen.SanitizeOK{Results: out}, nil
}

func (g *Gear) RemoveHidden(_ context.Context, req *gen.RemoveHiddenRequest) (*gen.RemoveHiddenOK, error) {
	kinds := []string{ops.KindMetadata, ops.KindHiddenLayers, ops.KindComments, ops.KindThumbnails}
	if req.Remove != nil {
		kinds = kinds[:0]
		for _, k := range req.Remove {
			kinds = append(kinds, string(k))
		}
	}
	out := make([]gen.CleanResult, len(req.Files))
	for i, f := range req.Files {
		out[i] = ops.RemoveHidden(f.File, f.Password.Or(""), g.limits, kinds)
	}
	return &gen.RemoveHiddenOK{Results: out}, nil
}

func (g *Gear) NewError(ctx context.Context, err error) *gen.ProblemStatusCode {
	var p gearkit.Problem
	if re := (*ops.RequestError)(nil); errors.As(err, &re) {
		p = gearkit.Problem{Status: http.StatusBadRequest, Code: gearkit.CodeInvalidRequest, Detail: re.Detail}
	} else {
		p = gearkit.ProblemFor(ctx, err)
	}
	return &gen.ProblemStatusCode{StatusCode: p.Status, Response: gen.Problem{
		Type: "about:blank", Status: p.Status, Code: p.Code, Retryable: p.Retryable,
		Detail: gen.NewOptString(p.Detail),
	}}
}

func (g *Gear) ReadAnnotations(_ context.Context, req *gen.AnnotationsRequest) (*gen.ReadAnnotationsOK, error) {
	if req.Pages.Set && !ops.ValidPages(req.Pages.Value) {
		return nil, &ops.RequestError{Detail: "pages: not a page selection such as 1-3,7"}
	}
	out := make([]gen.AnnotationsResult, len(req.Files))
	for i, f := range req.Files {
		out[i] = ops.ReadAnnotations(f.File, f.Password.Or(""), g.limits, req.Pages.Or(""))
	}
	return &gen.ReadAnnotationsOK{Results: out}, nil
}

func validBox(b gen.Box) bool { return b.X1 > b.X0 && b.Y1 > b.Y0 }

func (g *Gear) Annotate(_ context.Context, req *gen.AnnotateRequest) (*gen.AnnotateOK, error) {
	if len(req.Add) == 0 && len(req.Remove) == 0 {
		return nil, &ops.RequestError{Detail: "add or remove is required"}
	}
	add := make([]ops.NewAnnotation, len(req.Add))
	for i, a := range req.Add {
		at := fmt.Sprintf("add[%d]", i)
		n := ops.NewAnnotation{
			Page: a.Page, Type: string(a.Type), Box: a.Box, Contents: a.Contents.Or(""), Author: a.Author.Or(""),
			Subject: a.Subject.Or(""), Color: a.Color.Or("#FFFF00"), Quads: a.Quads, Font: string(a.Font.Or(gen.NewAnnotationFontHelvetica)),
			Size: a.Size.Or(12), URI: a.URI.Or(""), Target: a.Target.Or(0),
		}
		markup := a.Type == gen.NewAnnotationTypeHighlight || a.Type == gen.NewAnnotationTypeUnderline || a.Type == gen.NewAnnotationTypeStrikeOut || a.Type == gen.NewAnnotationTypeSquiggly
		switch {
		case !validBox(a.Box):
			return nil, &ops.RequestError{Detail: at + ".box: x1 must be past x0 and y1 past y0"}
		case !validColor(n.Color):
			return nil, &ops.RequestError{Detail: at + ".color: not #RRGGBB"}
		case len(a.Quads) > 0 && !markup:
			return nil, &ops.RequestError{Detail: at + ".quads: only for highlight, underline, strike_out and squiggly"}
		case a.Type == gen.NewAnnotationTypeLink && (a.URI.Set == a.Target.Set):
			return nil, &ops.RequestError{Detail: at + ": a link takes exactly one of uri and target"}
		case a.Type != gen.NewAnnotationTypeLink && (a.URI.Set || a.Target.Set):
			return nil, &ops.RequestError{Detail: at + ": uri and target are for links"}
		case a.Type == gen.NewAnnotationTypeFreeText && n.Contents == "":
			return nil, &ops.RequestError{Detail: at + ".contents: free text needs its text"}
		case a.Type == gen.NewAnnotationTypeFreeText && n.Font != ops.FontNotoSansSC && !ops.WinAnsi(n.Contents):
			return nil, &ops.RequestError{Detail: at + ".contents: a character outside WinAnsiEncoding, which Helvetica cannot show; font noto_sans_sc shows Chinese"}
		}
		for k, q := range a.Quads {
			if !validBox(q) {
				return nil, &ops.RequestError{Detail: fmt.Sprintf("%s.quads[%d]: x1 must be past x0 and y1 past y0", at, k)}
			}
		}
		if a.Type == gen.NewAnnotationTypeFreeText && n.Font == ops.FontNotoSansSC {
			f, err := g.fonts.Get(n.Font)
			if err != nil {
				return nil, err
			}
			if missing := ops.MissingRunes(f, n.Contents); len(missing) > 0 {
				return nil, &ops.RequestError{Detail: fmt.Sprintf("%s.contents: the font %s has no glyph for %q", at, n.Font, string(missing))}
			}
		}
		add[i] = n
	}
	for i, t := range req.Remove {
		if t == "Widget" || t == "Popup" {
			return nil, &ops.RequestError{Detail: fmt.Sprintf("remove[%d]: %s is not removed this way", i, t)}
		}
	}
	out := make([]gen.FileResult, len(req.Files))
	for i, f := range req.Files {
		r, err := ops.Annotate(f.File, f.Password.Or(""), g.limits, req.Remove, add, g.fonts)
		if err != nil {
			return nil, err
		}
		out[i] = r
	}
	return &gen.AnnotateOK{Results: out}, nil
}

func (g *Gear) FillForm(_ context.Context, req *gen.FillRequest) (*gen.FillFormOK, error) {
	values := make([]ops.FieldValue, len(req.Values))
	for i, v := range req.Values {
		values[i] = ops.FieldValue{Name: v.Name, Value: v.Value.Or(""), Values: v.Values}
		if err := g.checkText(fmt.Sprintf("values[%d]", i), v.Value.Or("")+strings.Join(v.Values, "")); err != nil {
			return nil, err
		}
	}
	out := make([]gen.FileResult, len(req.Files))
	for i, f := range req.Files {
		r, err := ops.FillForm(f.File, f.Password.Or(""), g.limits, values, req.Flatten.Or(false), g.fonts)
		if err != nil {
			return nil, err
		}
		out[i] = r
	}
	return &gen.FillFormOK{Results: out}, nil
}

// checkText checks that text outside WinAnsiEncoding, which form appearances set in noto_sans_sc, has glyphs there
// (contract/openapi.yaml fillForm).
func (g *Gear) checkText(at, text string) error {
	if ops.WinAnsi(text) {
		return nil
	}
	f, err := g.fonts.Get(ops.FontNotoSansSC)
	if err != nil {
		return err
	}
	if missing := ops.MissingRunes(f, text); len(missing) > 0 {
		return &ops.RequestError{Detail: fmt.Sprintf("%s: neither Helvetica nor noto_sans_sc has a glyph for %q", at, string(missing))}
	}
	return nil
}

func (g *Gear) AddFields(_ context.Context, req *gen.AddFieldsRequest) (*gen.AddFieldsOK, error) {
	fields := make([]ops.NewField, len(req.Fields))
	for i, f := range req.Fields {
		at := fmt.Sprintf("fields[%d]", i)
		nf := ops.NewField{
			Name: f.Name, Type: string(f.Type), Page: f.Page, Box: f.Box.Value, Value: f.Value.Or(""), Options: f.Options, Boxes: f.Boxes,
			Multiline: f.Multiline.Or(false), ReadOnly: f.ReadOnly.Or(false), Required: f.Required.Or(false), MaxLength: f.MaxLength.Or(0), Size: f.Size.Or(0),
		}
		radio := f.Type == gen.FieldTypeRadio
		choice := f.Type == gen.FieldTypeCombo || f.Type == gen.FieldTypeList
		switch {
		case strings.Contains(f.Name, "."):
			return nil, &ops.RequestError{Detail: at + `.name: "." separates the parts of a qualified name`}
		case f.Type == gen.FieldTypeButton:
			return nil, &ops.RequestError{Detail: at + ".type: push buttons are not added (they only run actions)"}
		case radio && (f.Box.Set || len(f.Boxes) == 0 || len(f.Boxes) != len(f.Options)):
			return nil, &ops.RequestError{Detail: at + ": a radio button takes boxes, one for each of its options, and no box"}
		case !radio && (!f.Box.Set || len(f.Boxes) > 0):
			return nil, &ops.RequestError{Detail: at + ": box is required, boxes only for radio buttons"}
		case choice && len(f.Options) == 0:
			return nil, &ops.RequestError{Detail: at + ".options: a combo box or list needs its options"}
		case (choice || radio) && nf.Value != "" && !slices.Contains(f.Options, nf.Value):
			return nil, &ops.RequestError{Detail: at + ".value: not one of the options"}
		case f.Type == gen.FieldTypeCheckbox && len(f.Options) > 1:
			return nil, &ops.RequestError{Detail: at + ".options: a check box has one on state"}
		case f.Type == gen.FieldTypeCheckbox && nf.Value != "" && nf.Value != "Off" && nf.Value != append(slices.Clone(f.Options), "Yes")[0]:
			return nil, &ops.RequestError{Detail: at + ".value: a check box takes its on state or Off"}
		}
		if f.Box.Set && !validBox(f.Box.Value) {
			return nil, &ops.RequestError{Detail: at + ".box: x1 must be past x0 and y1 past y0"}
		}
		for k, b := range f.Boxes {
			if !validBox(b) {
				return nil, &ops.RequestError{Detail: fmt.Sprintf("%s.boxes[%d]: x1 must be past x0 and y1 past y0", at, k)}
			}
		}
		if err := g.checkText(at+".value", nf.Value); err != nil {
			return nil, err
		}
		fields[i] = nf
	}
	out := make([]gen.FileResult, len(req.Files))
	for i, f := range req.Files {
		r, err := ops.AddFields(f.File, f.Password.Or(""), g.limits, fields, g.fonts)
		if err != nil {
			return nil, err
		}
		out[i] = r
	}
	return &gen.AddFieldsOK{Results: out}, nil
}

func (g *Gear) AddTextLayer(_ context.Context, req *gen.TextLayerRequest) (*gen.AddTextLayerOK, error) {
	out := make([]gen.FileResult, len(req.Files))
	for i, f := range req.Files {
		pages := make([]ops.LayerPage, len(f.Pages))
		for k, p := range f.Pages {
			for j, w := range p.Words {
				if !validBox(w.Box) {
					return nil, &ops.RequestError{Detail: fmt.Sprintf("files[%d].pages[%d].words[%d].box: x1 must be past x0 and y1 past y0", i, k, j)}
				}
			}
			pages[k] = ops.LayerPage{Page: p.Page, Width: p.Width, Height: p.Height, Words: p.Words}
		}
		out[i] = ops.AddTextLayer(f.File, f.Password.Or(""), g.limits, pages)
	}
	return &gen.AddTextLayerOK{Results: out}, nil
}

func (g *Gear) Repair(_ context.Context, req *gen.FilesRequest) (*gen.RepairOK, error) {
	out := make([]gen.RepairResult, len(req.Files))
	for i, f := range req.Files {
		out[i] = ops.Repair(f.File, f.Password.Or(""), g.limits)
	}
	return &gen.RepairOK{Results: out}, nil
}

func (g *Gear) Optimize(_ context.Context, req *gen.OptimizeRequest) (*gen.OptimizeOK, error) {
	o := ops.OptimizeOptions{MaxDPI: req.MaxDpi.Or(150), JPEGQuality: req.JpegQuality.Or(75), Dedupe: req.Dedupe.Or(true), Linearize: req.Linearize.Or(false)}
	out := make([]gen.OptimizeResult, len(req.Files))
	for i, f := range req.Files {
		out[i] = ops.Optimize(f.File, f.Password.Or(""), g.limits, o)
	}
	return &gen.OptimizeOK{Results: out}, nil
}

func (g *Gear) ExtractTables(_ context.Context, req *gen.TablesRequest) (*gen.ExtractTablesOK, error) {
	if req.Pages.Set && !ops.ValidPages(req.Pages.Value) {
		return nil, &ops.RequestError{Detail: "pages: not a page selection such as 1-3,7"}
	}
	o := ops.TextOptions{Pages: req.Pages.Or(""), IgnorePermissions: req.IgnorePermissions.Or(false), CMaps: g.cmaps}
	out := make([]gen.TablesResult, len(req.Files))
	for i, f := range req.Files {
		r, err := ops.ExtractTables(f.File, f.Password.Or(""), g.limits, o)
		if err != nil {
			return nil, err
		}
		out[i] = r
	}
	return &gen.ExtractTablesOK{Results: out}, nil
}

func (g *Gear) Render(ctx context.Context, req *gen.RenderRequest) (*gen.RenderOK, error) {
	if req.Pages.Set && !ops.ValidPages(req.Pages.Value) {
		return nil, &ops.RequestError{Detail: "pages: not a page selection such as 1-3,7"}
	}
	o := ops.RenderOptions{Pages: req.Pages.Or(""), DPI: req.Dpi.Or(150)}
	out := make([]gen.RenderResult, len(req.Files))
	for i, f := range req.Files {
		r, err := ops.Render(ctx, f.File, f.Password.Or(""), g.limits, o, g.renderer)
		if err != nil {
			return nil, err
		}
		out[i] = r
	}
	return &gen.RenderOK{Results: out}, nil
}

func (g *Gear) CompareLayout(ctx context.Context, req *gen.CompareRequest) (*gen.CompareResult, error) {
	o := ops.CompareOptions{DPI: req.Dpi.Or(72), Threshold: req.Threshold.Or(32), Merge: req.Merge.Or(6)}
	r, err := ops.CompareLayout(ctx, req.A, req.B, g.limits, o, g.renderer)
	if err != nil {
		return nil, err
	}
	return &r, nil
}

func (g *Gear) CheckPdfA(_ context.Context, req *gen.PdfaRequest) (*gen.CheckPdfAOK, error) {
	o := ops.PDFAOptions{Part: req.Part.Or(0)}
	out := make([]gen.PdfaResult, len(req.Files))
	for i, f := range req.Files {
		out[i] = ops.CheckPDFA(f.File, f.Password.Or(""), g.limits, o)
	}
	return &gen.CheckPdfAOK{Results: out}, nil
}

func (g *Gear) ConvertPdfA(_ context.Context, req *gen.ConvertPdfaRequest) (*gen.ConvertPdfAOK, error) {
	o := ops.PDFAConvertOptions{Part: req.Part.Or(2), Tagged: req.Tagged.Or(true), Lang: req.Lang.Or("")}
	out := make([]gen.ConvertPdfaResult, len(req.Files))
	for i, f := range req.Files {
		r, err := ops.ConvertPDFA(f.File, f.Password.Or(""), g.limits, o, g.liberation)
		if err != nil {
			return nil, err
		}
		out[i] = r
	}
	return &gen.ConvertPdfAOK{Results: out}, nil
}

func (g *Gear) LargePrint(_ context.Context, req *gen.LargePrintRequest) (*gen.LargePrintOK, error) {
	o := ops.LargePrintOptions{
		Size: req.Size.Or(18), Width: req.Width.Or(595.276), Height: req.Height.Or(841.89), Margin: req.Margin.Or(56.693),
		Lang: req.Lang.Or(""), IgnorePermissions: req.IgnorePermissions.Or(false),
	}
	if 2*o.Margin >= o.Width-o.Size || 2*o.Margin >= o.Height-2*o.Size {
		return nil, &ops.RequestError{Detail: "margin: no room left for a line"}
	}
	font, err := g.fonts.Get(ops.FontNotoSansSC)
	if err != nil {
		return nil, err
	}
	out := make([]gen.FileResult, len(req.Files))
	for i, f := range req.Files {
		r, err := ops.LargePrint(f.File, f.Password.Or(""), g.limits, o, g.cmaps, font)
		if err != nil {
			return nil, err
		}
		out[i] = r
	}
	return &gen.LargePrintOK{Results: out}, nil
}
