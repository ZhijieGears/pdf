package ops

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"io"
	"math"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/api"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/model"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// Limits every file is opened under, against hostile files (contract/openapi.yaml, info.description).
type Limits struct {
	FileBytes    int64 `json:"file_bytes"`
	DecodedBytes int64 `json:"decoded_bytes"`
	Pages        int   `json:"pages"`
	Pixels       int   `json:"pixels"`
}

func DefaultLimits() Limits {
	return Limits{FileBytes: 50 << 20, DecodedBytes: 256 << 20, Pages: 10000, Pixels: 100_000_000}
}

type Doc struct {
	Ctx   *model.Context
	Pages int
	l     Limits
	// CMaps gives the raw file adobe-cmaps when a font needs it (ops/cmaps.go); nil reads such fonts without it (contract/openapi.yaml).
	CMaps func() (*CMaps, error)
	// dataErr is why CMaps failed, which fails the operation (data_missing when the file is not installed) (contract/openapi.yaml).
	dataErr error
}

func (d *Doc) adobe() *CMaps {
	if d.CMaps == nil || d.dataErr != nil {
		return nil
	}
	c, err := d.CMaps()
	if err != nil {
		d.dataErr = err
		return nil
	}
	return c
}

// Config is pdfcpu's configuration for every read and write: no configuration directory (pdfcpu v0.16.4
// NewStatelessConfiguration touches no file), the relaxed validation that real files need, and the Gear's limits.
func Config(l Limits, password string) *model.Configuration {
	c := model.NewStatelessConfiguration()
	c.ValidationMode = model.ValidationRelaxed
	c.UserPW = password
	c.OwnerPW = password
	c.Limits.MaxDecodeBytes = l.DecodedBytes
	c.Limits.MaxStreamBytes = l.FileBytes
	c.Limits.MaxImageBytes = l.DecodedBytes
	// pdfcpu v0.16.4 optimizes before every write by default (model/configuration.go); the Gear writes what it read.
	// pdfcpu v0.16.4 rewrites CreationDate, ModDate and Producer on every write unless PreserveInfoDict
	// (info.go ensureInfoDict); the Gear keeps the document's own metadata.
	c.PreserveInfoDict = true
	c.Optimize = false
	c.OptimizeBeforeWriting = false
	c.OptimizeResourceDicts = false
	return c
}

// Open reads a file; one that cannot be used gives a problem (contract/openapi.yaml FileProblem), never an error.
func Open(b []byte, password string, l Limits) (d *Doc, p gen.FileProblem) {
	if int64(len(b)) > l.FileBytes {
		return nil, ProblemTooLarge
	}
	head := b[:min(len(b), 1024)]
	if !bytes.Contains(head, []byte("%PDF-")) {
		return nil, ProblemNotPDF
	}
	defer func() {
		if r := recover(); r != nil {
			d, p = nil, ProblemMalformed
		}
	}()
	ctx, err := api.ReadContext(context.Background(), bytes.NewReader(b), Config(l, password))
	if err != nil {
		return nil, problemOf(err)
	}
	if err := ctx.EnsurePageCount(); err != nil {
		return nil, ProblemMalformed
	}
	if ctx.PageCount < 1 {
		return nil, ProblemMalformed
	}
	if ctx.PageCount > l.Pages {
		return nil, ProblemTooManyPages
	}
	// pdfcpu v0.16.4 leaves the objects of object streams undecoded in the table (types.LazyObjectStreamObject)
	// until something dereferences them; the operations that walk every object (sanitize, removeHidden, the PDF/A
	// check and conversion, repair) must see them as the dictionaries they are.
	for n, e := range ctx.Table {
		if _, lazy := e.Object.(types.LazyObjectStreamObject); lazy && !e.Free {
			if _, err := ctx.Dereference(*types.NewIndirectRef(n, *e.Generation)); err != nil {
				return nil, ProblemMalformed
			}
		}
	}
	return &Doc{Ctx: ctx, Pages: ctx.PageCount, l: l}, ""
}

func problemOf(err error) gen.FileProblem {
	switch {
	case errors.Is(err, pdfcpu.ErrWrongPassword):
		return ProblemPassword
	case errors.Is(err, pdfcpu.ErrPermissionDenied):
		return ProblemPermissions
	case strings.Contains(err.Error(), "limit"):
		return ProblemTooLarge
	}
	return ProblemMalformed
}

// Write writes the document: a full rewrite with object and cross-reference streams, never an incremental update,
// so nothing removed survives in an earlier revision (ISO 32000-1 7.5.6).
func (d *Doc) Write() (out []byte, p gen.FileProblem) {
	defer func() {
		if r := recover(); r != nil {
			out, p = nil, ProblemMalformed
		}
	}()
	d.Ctx.Write.Increment = false
	if d.Ctx.Info == nil && d.Ctx.DirectInfoDict == nil {
		// Without an information dictionary pdfcpu v0.16.4 writes one with the time of writing (info.go
		// ensureInfoDict); an empty one keeps the output free of it.
		ref, err := d.Ctx.IndRefForNewObject(types.NewDict())
		if err != nil {
			return nil, ProblemMalformed
		}
		d.Ctx.Info = ref
	}
	var w bytes.Buffer
	if err := api.WriteContext(context.Background(), d.Ctx, &w); err != nil {
		return nil, problemOf(err)
	}
	return w.Bytes(), ""
}

func (d *Doc) Reopen(password string) (*Doc, gen.FileProblem) {
	b, p := d.Write()
	if p != "" {
		return nil, p
	}
	return Open(b, password, d.l)
}

// cloneDict is a copy of a dictionary, its entries shared (contract/openapi.yaml).
func cloneDict(x types.Dict) types.Dict {
	out := make(types.Dict, len(x))
	for k, v := range x {
		out[k] = v
	}
	return out
}

func (d *Doc) Deref(o types.Object) types.Object {
	r, err := d.Ctx.Dereference(o)
	if err != nil {
		return nil
	}
	return r
}

func (d *Doc) Dict(o types.Object) types.Dict {
	switch v := d.Deref(o).(type) {
	case types.Dict:
		return v
	case types.StreamDict:
		return v.Dict
	}
	return nil
}

func (d *Doc) Array(o types.Object) types.Array {
	a, _ := d.Deref(o).(types.Array)
	return a
}

func (d *Doc) Name(o types.Object) string {
	n, _ := d.Deref(o).(types.Name)
	return string(n)
}

func (d *Doc) Number(o types.Object) (float64, bool) {
	switch v := d.Deref(o).(type) {
	case types.Integer:
		return float64(v), true
	case types.Float:
		return float64(v), true
	}
	return 0, false
}

func (d *Doc) Int(o types.Object) (int, bool) {
	f, ok := d.Number(o)
	if !ok || f != math.Trunc(f) || math.Abs(f) > 1<<31 {
		return 0, false
	}
	return int(f), true
}

// Text is a text string (ISO 32000-1 7.9.2.2): UTF-16BE with a byte order mark, UTF-8 with one (PDF 2.0), or
// PDFDocEncoding.
func (d *Doc) Text(o types.Object) (string, bool) {
	b, ok := d.Bytes(o)
	if !ok {
		return "", false
	}
	return decodeTextString(b), true
}

// Bytes is the bytes of a string object, literal or hexadecimal (ISO 32000-1 7.3.4).
func (d *Doc) Bytes(o types.Object) ([]byte, bool) {
	switch v := d.Deref(o).(type) {
	case types.StringLiteral:
		b, err := types.Unescape(v.Value())
		return b, err == nil
	case types.HexLiteral:
		b, err := v.Bytes()
		return b, err == nil
	}
	return nil, false
}

// Stream is the decoded content of a stream, within decoded_bytes (contract/openapi.yaml).
func (d *Doc) Stream(o types.Object) ([]byte, bool) {
	sd, ok := d.Deref(o).(types.StreamDict)
	if !ok {
		return nil, false
	}
	if err := sd.DecodeWithLimit(d.l.DecodedBytes); err != nil {
		return nil, false
	}
	return sd.Content, true
}

func (d *Doc) Catalog() types.Dict {
	c, err := d.Ctx.Catalog()
	if err != nil {
		return nil
	}
	return c
}

// Page is a page dictionary with the attributes it inherits (ISO 32000-1 7.7.3.4).
type Page struct {
	Number  int
	Dict    types.Dict
	Ref     *types.IndirectRef
	Media   Rect
	Crop    Rect
	Rotate  int
	Res     types.Dict
	Content []byte
}

// Rect is a rectangle in PDF user space: lower left and upper right corners, normalized (ISO 32000-1 7.9.5).
type Rect struct{ X0, Y0, X1, Y1 float64 }

func (r Rect) W() float64 { return r.X1 - r.X0 }
func (r Rect) H() float64 { return r.Y1 - r.Y0 }

func (d *Doc) rect(o types.Object) (Rect, bool) {
	a := d.Array(o)
	if len(a) != 4 {
		return Rect{}, false
	}
	var v [4]float64
	for i := range a {
		f, ok := d.Number(a[i])
		if !ok || math.IsNaN(f) || math.IsInf(f, 0) {
			return Rect{}, false
		}
		v[i] = f
	}
	return Rect{min(v[0], v[2]), min(v[1], v[3]), max(v[0], v[2]), max(v[1], v[3])}, true
}

// Page reads page n (from 1) with its inherited attributes; the crop box is clipped to the media box and the
// rotation normalized to 0, 90, 180 or 270 (ISO 32000-1 7.7.3.3, 14.11.2).
func (d *Doc) Page(n int, content bool) (*Page, error) {
	pd, ref, inh, err := d.Ctx.PageDict(context.Background(), n, false)
	if err != nil {
		return nil, err
	}
	if pd == nil {
		return nil, fmt.Errorf("page %d: no page dictionary", n)
	}
	p := &Page{Number: n, Dict: pd, Ref: ref, Media: Rect{0, 0, 612, 792}}
	if inh != nil {
		if inh.MediaBox != nil {
			p.Media = normRect(inh.MediaBox)
		}
		p.Rotate = ((inh.Rotate%360)+360)%360/90*90 + 0
		p.Res = inh.Resources
	}
	if r, ok := d.rect(pd["MediaBox"]); ok {
		p.Media = r
	}
	p.Crop = p.Media
	if inh != nil && inh.CropBox != nil {
		p.Crop = normRect(inh.CropBox)
	}
	if r, ok := d.rect(pd["CropBox"]); ok {
		p.Crop = r
	}
	p.Crop = Rect{max(p.Crop.X0, p.Media.X0), max(p.Crop.Y0, p.Media.Y0), min(p.Crop.X1, p.Media.X1), min(p.Crop.Y1, p.Media.Y1)}
	if p.Crop.W() <= 0 || p.Crop.H() <= 0 {
		p.Crop = p.Media
	}
	if r, ok := d.Int(pd["Rotate"]); ok {
		p.Rotate = ((r%360)+360)%360/90*90 + 0
	}
	if res := d.Dict(pd["Resources"]); res != nil {
		p.Res = res
	}
	if content {
		c, err := d.Ctx.PageContent(pd, n)
		if err != nil && !errors.Is(err, model.ErrNoContent) {
			return nil, err
		}
		p.Content = c
	}
	return p, nil
}

func normRect(r *types.Rectangle) Rect {
	return Rect{min(r.LL.X, r.UR.X), min(r.LL.Y, r.UR.Y), max(r.LL.X, r.UR.X), max(r.LL.Y, r.UR.Y)}
}

// Size is the page as displayed: the crop box turned by the rotation (ISO 32000-1 14.11.2, 7.7.3.3).
func (p *Page) Size() (w, h float64) {
	if p.Rotate == 90 || p.Rotate == 270 {
		return p.Crop.H(), p.Crop.W()
	}
	return p.Crop.W(), p.Crop.H()
}

// ToView turns a point of user space into the displayed page: origin at the top left corner, y downwards,
// after the page's rotation (clockwise when displayed, ISO 32000-1 7.7.3.3), relative to the crop box.
func (p *Page) ToView(x, y float64) (float64, float64) {
	x -= p.Crop.X0
	y -= p.Crop.Y0
	w, h := p.Crop.W(), p.Crop.H()
	switch p.Rotate {
	case 90:
		return y, x
	case 180:
		return w - x, y
	case 270:
		return h - y, w - x
	}
	return x, h - y
}

func (p *Page) FromView(x, y float64) (float64, float64) {
	w, h := p.Crop.W(), p.Crop.H()
	var ux, uy float64
	switch p.Rotate {
	case 90:
		ux, uy = y, x
	case 180:
		ux, uy = w-x, y
	case 270:
		ux, uy = w-y, h-x
	default:
		ux, uy = x, h-y
	}
	return ux + p.Crop.X0, uy + p.Crop.Y0
}

// BoxOf turns a rectangle of user space into a box of the displayed page (contract/openapi.yaml, Coordinates).
func (p *Page) BoxOf(r Rect) gen.Box {
	ax, ay := p.ToView(r.X0, r.Y0)
	bx, by := p.ToView(r.X1, r.Y1)
	return gen.Box{X0: round3(min(ax, bx)), Y0: round3(min(ay, by)), X1: round3(max(ax, bx)), Y1: round3(max(ay, by))}
}

func round3(f float64) float64 {
	r := math.Round(f*1000) / 1000
	if r == 0 {
		return 0
	}
	return r
}

var _ io.Reader = (*bytes.Reader)(nil)
