package ops

import (
	"bytes"
	"crypto/sha256"
	"fmt"
	"html"
	"slices"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/model"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"

	"github.com/ZhijieGears/pdf/gen"
)

// PDFAConvertOptions are convertPdfA's parameters (contract/openapi.yaml ConvertPdfaRequest).
type PDFAConvertOptions struct {
	Part   int
	Tagged bool
	Lang   string
}

// ConvertPDFA is convertPdfA (contract/openapi.yaml): the file changed to meet PDF/A-n level B as far as the Gear
// can (actions, additional actions, embedded files, forms, annotation flags, LZW streams, the standard fonts
// embedded as Liberation, an sRGB output intent, the XMP identification), tagged when asked; then checked as
// checkPdfA checks, the failures left given with the file.
func ConvertPDFA(b []byte, password string, l Limits, o PDFAConvertOptions, liberation func(name string) (*TTF, error)) (r gen.ConvertPdfaResult, err error) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.ConvertPdfaResult{Problems: []gen.FileProblem{p}}, nil
	}
	if d.Ctx.E != nil {
		// PDF/A forbids encryption (ISO 19005-1 6.1.3): the file is decrypted, which needs the owner password or
		// the permission to change it.
		plain, p := Decrypt(b, password, l)
		if p != "" {
			return gen.ConvertPdfaResult{Problems: []gen.FileProblem{p}}, nil
		}
		if d, p = Open(plain, "", l); p != "" {
			return gen.ConvertPdfaResult{Problems: []gen.FileProblem{p}}, nil
		}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r, err = gen.ConvertPdfaResult{Problems: []gen.FileProblem{ProblemMalformed}}, nil
		}
	}()
	c := &converter{d: d, part: o.Part}
	c.actions()
	c.forms()
	c.annotations()
	c.embeddedFiles()
	if o.Part == 1 {
		delete(d.Catalog(), "OCProperties")
	}
	c.lzw()
	if err := c.fonts(liberation); err != nil {
		return gen.ConvertPdfaResult{}, err
	}
	if err := c.outputIntent(); err != nil {
		return gen.ConvertPdfaResult{}, err
	}
	if o.Tagged {
		if err := d.tag(o.Lang); err != nil {
			return gen.ConvertPdfaResult{Problems: []gen.FileProblem{ProblemMalformed}}, nil
		}
	}
	if err := c.metadata(); err != nil {
		return gen.ConvertPdfaResult{}, err
	}
	sum := sha256.Sum256(b)
	d.Ctx.ID = types.Array{types.HexLiteral(fmt.Sprintf("%X", sum[:16])), types.HexLiteral(fmt.Sprintf("%X", sum[:16]))}
	if o.Part == 1 {
		// PDF/A-1 is PDF 1.4 (ISO 19005-1 5): no object or cross-reference streams.
		v := model.V14
		d.Ctx.HeaderVersion = &v
		d.Ctx.RootVersion = nil
		delete(d.Catalog(), "Version")
		d.Ctx.WriteObjectStream, d.Ctx.WriteXRefStream = false, false
	}
	out, p := d.Write()
	if p != "" {
		return gen.ConvertPdfaResult{Problems: []gen.FileProblem{p}}, nil
	}
	if o.Part == 1 && bytes.HasPrefix(out, []byte("%PDF-1.")) {
		// pdfcpu v0.16.4 always writes the header %PDF-1.7 (write.go): the file is PDF 1.4, a byte of the same
		// length says so.
		out[7] = '4'
	}
	check := CheckPDFA(out, "", l, PDFAOptions{Part: o.Part})
	r.File = out
	r.Part = gen.NewOptInt(o.Part)
	r.Remaining = check.Failures
	return r, nil
}

type converter struct {
	d    *Doc
	part int
}

// eachDict calls f on every dictionary of the file, the direct ones inside objects too (contract/openapi.yaml convertPdfA).
func (c *converter) eachDict(f func(types.Dict)) {
	var walk func(o types.Object, depth int)
	walk = func(o types.Object, depth int) {
		if depth > 16 {
			return
		}
		switch v := o.(type) {
		case types.Dict:
			f(v)
			for _, x := range v {
				walk(x, depth+1)
			}
		case types.StreamDict:
			f(v.Dict)
		case types.Array:
			for _, x := range v {
				walk(x, depth+1)
			}
		}
	}
	for n, e := range c.d.Ctx.Table {
		if n > 0 && e != nil && !e.Free && e.Object != nil {
			walk(e.Object, 0)
		}
	}
}

var pdfaForbiddenActions = []string{"Launch", "Sound", "Movie", "ResetForm", "ImportData", "JavaScript", "Hide", "SetOCGState", "Rendition", "Trans", "GoTo3DView"}

// actions removes the actions PDF/A forbids where they are used (ISO 19005-1 6.6.1, ISO 19005-2 6.5.1), every
// additional-actions dictionary (6.6.2, 6.5.2), the document's JavaScript and, from part 2, the actions of widgets
// (6.4.1).
func (c *converter) actions() {
	d := c.d
	forbidden := func(o types.Object) bool {
		a := d.Dict(o)
		return a != nil && slices.Contains(pdfaForbiddenActions, d.Name(a["S"]))
	}
	c.eachDict(func(x types.Dict) {
		delete(x, "AA")
		for _, k := range []string{"A", "OpenAction", "Next"} {
			if x[k] != nil && forbidden(x[k]) {
				delete(x, k)
			}
		}
		if c.part > 1 && d.Name(x["Subtype"]) == "Widget" {
			delete(x, "A")
		}
	})
	if names := d.Dict(d.Catalog()["Names"]); names != nil {
		delete(names, "JavaScript")
	}
}

func (c *converter) forms() {
	if af := c.d.Dict(c.d.Catalog()["AcroForm"]); af != nil {
		delete(af, "XFA")
		delete(af, "NeedAppearances")
	}
}

// annotations sets every annotation's F to Print and not hidden (ISO 19005-1 6.5.3, ISO 19005-2 6.3.2) and drops
// the types the part forbids (6.5.2, 6.3.1).
func (c *converter) annotations() {
	d := c.d
	forbidden := []string{"3D", "Sound", "Screen", "Movie", "RichMedia"}
	if c.part == 1 {
		forbidden = []string{"FileAttachment", "Sound", "Movie"}
	}
	for n := 1; n <= d.Pages; n++ {
		pg, err := d.Page(n, false)
		if err != nil {
			continue
		}
		annots := d.Array(pg.Dict["Annots"])
		var kept types.Array
		for _, o := range annots {
			a := d.Dict(o)
			if a == nil || slices.Contains(forbidden, d.Name(a["Subtype"])) {
				continue
			}
			if d.Name(a["Subtype"]) != "Popup" {
				f, _ := d.Int(a["F"])
				a["F"] = types.Integer(f&^(1|2|32|256) | 4)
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

// embeddedFiles: none in part 1 (ISO 19005-1 6.1.11); in part 2 only PDF/A files, which the Gear cannot vouch
// for, so none; in part 3 each with AFRelationship (Unspecified when not given) and listed in the catalog's AF
// (ISO 19005-3 6.8).
func (c *converter) embeddedFiles() {
	d := c.d
	names := d.Dict(d.Catalog()["Names"])
	if c.part < 3 {
		if names != nil {
			delete(names, "EmbeddedFiles")
		}
		return
	}
	var af types.Array
	c.eachDict(func(x types.Dict) {
		if x["EF"] == nil {
			return
		}
		if x["AFRelationship"] == nil {
			x["AFRelationship"] = types.Name("Unspecified")
		}
	})
	if names != nil {
		d.nameTree(d.Dict(names["EmbeddedFiles"]), 0, func(_ string, v types.Object) {
			if ref, ok := v.(types.IndirectRef); ok {
				af = append(af, ref)
			} else if fs := d.Dict(v); fs != nil {
				if ref, err := d.Ctx.IndRefForNewObject(fs); err == nil {
					af = append(af, *ref)
				}
			}
		})
	}
	if len(af) > 0 {
		d.Catalog()["AF"] = af
	}
}

// lzw re-encodes LZW streams with Flate (ISO 19005-1 6.1.10, ISO 19005-2 6.1.7.2).
func (c *converter) lzw() {
	for _, e := range c.d.Ctx.Table {
		if e == nil || e.Object == nil {
			continue
		}
		sd, ok := e.Object.(types.StreamDict)
		if !ok || !strings.Contains(fmt.Sprint(sd.Dict["Filter"]), "LZW") {
			continue
		}
		if err := sd.DecodeWithLimit(c.d.l.DecodedBytes); err != nil {
			continue
		}
		delete(sd.Dict, "DecodeParms")
		sd.Dict["Filter"] = types.Name("FlateDecode")
		sd.FilterPipeline = []types.PDFFilter{{Name: "FlateDecode"}}
		if err := sd.Encode(); err != nil {
			continue
		}
		n := int64(len(sd.Raw))
		sd.StreamLength, sd.StreamLengthObjNr = &n, nil
		sd.Dict["Length"] = types.Integer(n)
		e.Object = sd
	}
}

// liberationFor is the Liberation font metric-compatible with a standard 14 font (Liberation 2.1.5 README:
// Sans with Helvetica and Arial, Serif with Times, Mono with Courier).
func liberationFor(core string) string {
	family := map[string]string{"Helvetica": "LiberationSans", "Times": "LiberationSerif", "Courier": "LiberationMono"}
	for prefix, lib := range family {
		if !strings.HasPrefix(core, prefix) {
			continue
		}
		bold := strings.Contains(core, "Bold")
		italic := strings.Contains(core, "Italic") || strings.Contains(core, "Oblique")
		switch {
		case bold && italic:
			return lib + "-BoldItalic"
		case bold:
			return lib + "-Bold"
		case italic:
			return lib + "-Italic"
		}
		return lib + "-Regular"
	}
	return ""
}

// fonts embeds, in place of each simple font of the standard 14 (or a name for one) that is not embedded, the
// metric-compatible Liberation font as a TrueType subset of the characters codes 32 to 255 of the font's encoding
// give, with the subset's widths (ISO 19005-1 6.3.4, ISO 19005-2 6.2.11.4.1). When WinAnsiEncoding gives every
// code its character, the font is non-symbolic with that encoding and a (3, 1) cmap; otherwise, since part 1
// allows a non-symbolic TrueType font no Differences (ISO 19005-1 6.3.7), it is symbolic with no Encoding, a (3, 0)
// cmap from the codes and a ToUnicode CMap for the characters (ISO 19005-2 6.2.11.6).
func (c *converter) fonts(liberation func(string) (*TTF, error)) error {
	d := c.d
	var fonts []types.Dict
	c.eachDict(func(x types.Dict) {
		if d.Name(x["Type"]) != "Font" {
			return
		}
		st := d.Name(x["Subtype"])
		if st != "Type1" && st != "TrueType" && st != "MMType1" {
			return
		}
		if fd := d.Dict(x["FontDescriptor"]); fd != nil && (fd["FontFile"] != nil || fd["FontFile2"] != nil || fd["FontFile3"] != nil) {
			return
		}
		fonts = append(fonts, x)
	})
	for _, fd := range fonts {
		name := baseFontName(d.Name(fd["BaseFont"]))
		core := name
		if !strings.HasPrefix(core, "Helvetica") && !strings.HasPrefix(core, "Times") && !strings.HasPrefix(core, "Courier") {
			core = coreAlias(name)
		}
		lib := liberationFor(core)
		if lib == "" {
			continue // Symbol, ZapfDingbats and other fonts stay as they are: the check reports them (contract/openapi.yaml convertPdfA)
		}
		ttf, err := liberation(lib)
		if err != nil {
			return err
		}
		info := d.loadFont(fd)
		var runes []rune
		codeRune := map[int]rune{}
		for code := 32; code < 256; code++ {
			if !info.simpleOK[code] {
				continue
			}
			rs := []rune(info.simple[code])
			if len(rs) != 1 || ttf.GlyphOf(rs[0]) == 0 {
				continue
			}
			codeRune[code] = rs[0]
			runes = append(runes, rs[0])
		}
		symbolic := false
		var codes []byte
		for code := 32; code < 256; code++ {
			if r, ok := codeRune[code]; ok {
				codes = append(codes, byte(code))
				symbolic = symbolic || winAnsiEncoding[code] != r
			}
		}
		codeWidth := map[int]float64{}
		var program []byte
		if symbolic {
			rs := make([]rune, len(codes))
			for i, c := range codes {
				rs[i] = codeRune[int(c)]
			}
			p, ws := ttf.SubsetSymbolic(codes, rs)
			program = p
			for i, c := range codes {
				codeWidth[int(c)] = ws[i]
			}
		} else {
			p, ws := ttf.SubsetSimple(runes)
			program = p
			for _, c := range codes {
				codeWidth[int(c)] = ws[codeRune[int(c)]]
			}
		}
		file, err := stream(d.Ctx, program, types.Dict{"Length1": types.Integer(len(program))})
		if err != nil {
			return err
		}
		sum := sha256.Sum256(program)
		tag := make([]byte, 6)
		for i := range tag {
			tag[i] = 'A' + sum[i]%26
		}
		base := types.Name(string(tag) + "+" + ttf.PostScriptName)
		flags := 32 // Nonsymbolic, or Symbolic (ISO 32000-1 table 123)
		if symbolic {
			flags = 4
		}
		if strings.Contains(lib, "Serif") {
			flags |= 2
		}
		if strings.Contains(lib, "Mono") {
			flags |= 1
		}
		italic := 0
		if strings.Contains(lib, "Italic") {
			flags |= 64
			italic = -12
		}
		desc, err := d.Ctx.IndRefForNewObject(types.Dict{
			"Type": types.Name("FontDescriptor"), "FontName": base, "Flags": types.Integer(flags),
			"FontBBox":    types.Array{types.Float(round3(ttf.BBox[0])), types.Float(round3(ttf.BBox[1])), types.Float(round3(ttf.BBox[2])), types.Float(round3(ttf.BBox[3]))},
			"ItalicAngle": types.Integer(italic), "Ascent": types.Float(round3(ttf.Ascent)), "Descent": types.Float(round3(ttf.Descent)),
			"CapHeight": types.Float(round3(ttf.CapHeight)), "StemV": types.Integer(80), "FontFile2": *file,
		})
		if err != nil {
			return err
		}
		var w types.Array
		var tu strings.Builder
		for code := 32; code < 256; code++ {
			r, ok := codeRune[code]
			if !ok {
				w = append(w, types.Integer(0))
				continue
			}
			w = append(w, types.Float(round3(codeWidth[code])))
			fmt.Fprintf(&tu, "<%02X> <%s>\n", code, utf16Hex(r))
		}
		var toUnicode *types.IndirectRef
		if symbolic {
			if toUnicode, err = toUnicodeCMap(d.Ctx, "<00> <FF>", len(codes), tu.String()); err != nil {
				return err
			}
		}
		for k := range fd {
			if k != "Type" {
				delete(fd, k)
			}
		}
		fd["Subtype"], fd["BaseFont"], fd["FirstChar"], fd["LastChar"] = types.Name("TrueType"), base, types.Integer(32), types.Integer(255)
		fd["Widths"], fd["FontDescriptor"] = w, *desc
		if symbolic {
			fd["ToUnicode"] = *toUnicode
		} else {
			fd["Encoding"] = types.Name("WinAnsiEncoding")
		}
	}
	return nil
}

// outputIntent adds the PDF/A output intent with the Gear's sRGB profile when the file has none (ISO 19005-1
// 6.2.2, ISO 19005-2 6.2.3).
func (c *converter) outputIntent() error {
	d := c.d
	for _, o := range d.Array(d.Catalog()["OutputIntents"]) {
		if oi := d.Dict(o); d.Name(oi["S"]) == "GTS_PDFA1" && oi["DestOutputProfile"] != nil {
			return nil
		}
	}
	profile, err := stream(d.Ctx, srgbProfile(), types.Dict{"N": types.Integer(3)})
	if err != nil {
		return err
	}
	oi := types.Dict{
		"Type": types.Name("OutputIntent"), "S": types.Name("GTS_PDFA1"), "OutputConditionIdentifier": types.StringLiteral("sRGB IEC61966-2.1"),
		"Info": types.StringLiteral("sRGB IEC61966-2.1"), "DestOutputProfile": *profile,
	}
	d.Catalog()["OutputIntents"] = append(slices.Clone(d.Array(d.Catalog()["OutputIntents"])), oi)
	return nil
}

// metadata writes the XMP metadata (ISO 19005-1 6.7, ISO 19005-2 6.6): the PDF/A identification and the document
// information dictionary's entries as their XMP equivalents (ISO 19005-1 table 1), uncompressed (6.7.2).
func (c *converter) metadata() error {
	d := c.d
	info := d.Ctx.DirectInfoDict
	if d.Ctx.Info != nil {
		info = d.Dict(*d.Ctx.Info)
	}
	esc := html.EscapeString
	var props strings.Builder
	text := func(k string) string {
		s, _ := d.Text(info[k])
		return s
	}
	if v := text("Title"); v != "" {
		fmt.Fprintf(&props, `<dc:title><rdf:Alt><rdf:li xml:lang="x-default">%s</rdf:li></rdf:Alt></dc:title>`, esc(v))
	}
	if v := text("Author"); v != "" {
		fmt.Fprintf(&props, `<dc:creator><rdf:Seq><rdf:li>%s</rdf:li></rdf:Seq></dc:creator>`, esc(v))
	}
	if v := text("Subject"); v != "" {
		fmt.Fprintf(&props, `<dc:description><rdf:Alt><rdf:li xml:lang="x-default">%s</rdf:li></rdf:Alt></dc:description>`, esc(v))
	}
	if v := text("Keywords"); v != "" {
		fmt.Fprintf(&props, `<pdf:Keywords>%s</pdf:Keywords>`, esc(v))
	}
	if v := text("Producer"); v != "" {
		fmt.Fprintf(&props, `<pdf:Producer>%s</pdf:Producer>`, esc(v))
	}
	if v := text("Creator"); v != "" {
		fmt.Fprintf(&props, `<xmp:CreatorTool>%s</xmp:CreatorTool>`, esc(v))
	}
	for k, x := range map[string]string{"CreationDate": "CreateDate", "ModDate": "ModifyDate"} {
		if v := text(k); v != "" {
			fmt.Fprintf(&props, `<xmp:%s>%s</xmp:%s>`, x, esc(ParseDate(v)), x)
		}
	}
	xmp := `<?xpacket begin="` + "\uFEFF" + `" id="W5M0MpCehiHzreSzNTczkc9d"?>` +
		`<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">` +
		`<rdf:Description rdf:about="" xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/" xmlns:dc="http://purl.org/dc/elements/1.1/" ` +
		`xmlns:pdf="http://ns.adobe.com/pdf/1.3/" xmlns:xmp="http://ns.adobe.com/xap/1.0/">` +
		fmt.Sprintf(`<pdfaid:part>%d</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance>`, c.part) + props.String() +
		`</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>`
	sd := types.StreamDict{Dict: types.Dict{"Type": types.Name("Metadata"), "Subtype": types.Name("XML")}, Content: []byte(xmp), Raw: []byte(xmp)}
	n := int64(len(xmp))
	sd.StreamLength = &n
	sd.Dict["Length"] = types.Integer(n)
	ref, err := d.Ctx.IndRefForNewObject(sd)
	if err != nil {
		return err
	}
	d.Catalog()["Metadata"] = *ref
	return nil
}
