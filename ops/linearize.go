package ops

import (
	"bytes"
	"compress/zlib"
	"crypto/md5" //nolint:gosec // the file identifier ISO 32000-1 14.4 computes with MD5, not a security use
	"fmt"
	"math/bits"
	"slices"
	"sort"
	"strconv"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"
)

// Linearization (ISO 32000-1 annex F, "fast web view"), with qpdf 12.4.3 (Apache-2.0; QPDFWriter::writeLinearized
// and libqpdf/QPDF_linearization.cc) as the blueprint: the same categories, parts, object numbering and hint
// tables, so qpdf --check-linearization accepts the result. Only files that are not encrypted are linearized
// (contract/openapi.yaml optimize); objects are written uncompressed, without object streams.

// linCategory is where an object goes, by the objects that use it (qpdf's obj_category_e, in its order of
// precedence: a smaller value wins) (qpdf 12.4.3).
type linCategory int

const (
	linRoot linCategory = iota
	linOpenDocument
	linFirstPageShared
	linFirstPagePrivate
	linOtherPageShared
	linOtherPagePrivate
	linThumbnailShared
	linThumbnailPrivate
	linPagesObj
	linOutlinesObj
	linOutlines
	linOther
)

// linUser is what uses an object: a page (by index), a page's thumbnail, a trailer or catalog key, the catalog (qpdf 12.4.3).
type linUser struct {
	category linCategory // the category of an object used by this user alone (qpdf 12.4.3)
	page     int
}

func (u linUser) isPage() bool {
	return u.category == linFirstPagePrivate || u.category == linOtherPagePrivate
}

func pageUser(i int) linUser {
	if i == 0 {
		return linUser{linFirstPagePrivate, 0}
	}
	return linUser{linOtherPagePrivate, i}
}

// rootKeyUser is the user a catalog key is (qpdf ObjUser::category_from_key) (qpdf 12.4.3).
func rootKeyUser(key string) linUser {
	switch key {
	case "ViewerPreferences", "PageMode", "Threads", "OpenAction", "AcroForm":
		return linUser{linOpenDocument, -1}
	case "Outlines":
		return linUser{linOutlines, -1}
	case "Pages":
		return linUser{linPagesObj, -1}
	}
	return linUser{linOther, -1}
}

type linPlace struct {
	category linCategory
	page     int
}

// update combines an object's place with another user (qpdf Lin::ObjCategory::update) (qpdf 12.4.3).
func (p *linPlace) update(u linUser, top bool) {
	other := linPlace{u.category, -1}
	if u.isPage() || u.category == linThumbnailPrivate {
		other.page = u.page
	} else if top && u.category == linOutlines {
		other.category = linOutlinesObj
	}
	lo, hi := min(p.category, other.category), max(p.category, other.category)
	thisPage := p.page
	if thisPage <= 0 || other.page <= 0 {
		p.page = max(thisPage, other.page)
	} else {
		p.page = min(thisPage, other.page)
	}
	switch {
	case lo <= linFirstPageShared:
		p.category = lo
	case lo == linFirstPagePrivate:
		if hi == linOtherPagePrivate || hi == linOtherPageShared {
			p.category = linFirstPageShared
		} else {
			p.category = linFirstPagePrivate
		}
	case lo == linOtherPageShared:
		p.category = linOtherPageShared
	case lo == linOtherPagePrivate:
		if hi == linOtherPagePrivate && thisPage != other.page {
			p.category = linOtherPageShared
		} else {
			p.category = linOtherPagePrivate
		}
	case lo == linThumbnailShared:
		p.category = linThumbnailShared
	case lo == linThumbnailPrivate:
		if hi == linThumbnailPrivate && thisPage != other.page {
			p.category = linThumbnailShared
		} else {
			p.category = linThumbnailPrivate
		}
	default:
		p.category = lo
	}
}

type linearizer struct {
	d        *Doc
	pages    []int // object numbers of the pages, in order (qpdf 12.4.3)
	places   map[int]*linPlace
	pageObjs [][]int // the objects each page uses (qpdf 12.4.3)
	thumbs   []int   // the thumbnail object of each page, or 0 (qpdf 12.4.3)
}

// pushInherited copies the inheritable page attributes (ISO 32000-1 7.7.3.4) into every page and removes them from
// the page tree nodes, as linearization requires (qpdf pushInheritedAttributesToPage), gives a page without
// Resources empty ones, and gives the pages' object numbers in order.
func (l *linearizer) pushInherited(node types.Object, inherited types.Dict, depth int) {
	d := l.d
	ref, ok := node.(types.IndirectRef)
	dict := d.Dict(node)
	if !ok || dict == nil || depth > 64 {
		return
	}
	if d.Name(dict["Type"]) == "Pages" || dict["Kids"] != nil {
		next := types.Dict{}
		for k, v := range inherited {
			next[k] = v
		}
		for _, k := range []string{"Resources", "MediaBox", "CropBox", "Rotate"} {
			if v, ok := dict[k]; ok {
				next[k] = v
				delete(dict, k)
			}
		}
		for _, kid := range d.Array(dict["Kids"]) {
			l.pushInherited(kid, next, depth+1)
		}
		return
	}
	for k, v := range inherited {
		if _, ok := dict[k]; !ok {
			dict[k] = v
		}
	}
	if dict["Resources"] == nil {
		dict["Resources"] = types.Dict{} // required of a page (ISO 32000-1 table 30)
	}
	l.pages = append(l.pages, ref.ObjectNumber.Value())
}

// use records that the user uses obj and what it reaches, not crossing into other pages (qpdf
// Lin::updateObjectMaps) (qpdf 12.4.3).
func (l *linearizer) use(u linUser, obj types.Object) {
	d := l.d
	type frame struct {
		u   linUser
		o   types.Object
		top bool
	}
	visited := map[int]bool{}
	pending := []frame{{u, obj, true}}
	for len(pending) > 0 {
		cur := pending[len(pending)-1]
		pending = pending[:len(pending)-1]
		o := cur.o
		isPage, isStream := false, false
		if ref, ok := o.(types.IndirectRef); ok {
			n := ref.ObjectNumber.Value()
			if visited[n] {
				continue
			}
			visited[n] = true
			o = d.Deref(ref)
			if o == nil {
				continue
			}
			_, isStream = o.(types.StreamDict)
			if dict, ok := o.(types.Dict); ok && !isStream {
				switch d.Name(dict["Type"]) {
				case "Page":
					isPage = true
					if !cur.top {
						continue
					}
				case "Pages":
					if u.isPage() {
						continue
					}
				}
			}
			l.place(n).update(cur.u, cur.top)
			if cur.u.isPage() {
				l.pageObjs[cur.u.page] = append(l.pageObjs[cur.u.page], n)
			}
		}
		var dict types.Dict
		switch v := o.(type) {
		case types.Array:
			for _, x := range v {
				pending = append(pending, frame{cur.u, x, false})
			}
			continue
		case types.Dict:
			dict = v
		case types.StreamDict:
			dict = v.Dict
		}
		for _, k := range sortedKeys(dict) {
			v := dict[k]
			switch {
			case isPage && k == "Thumb":
				pending = append(pending, frame{linUser{linThumbnailPrivate, cur.u.page}, v, false})
			case isPage && k == "Parent":
			case isStream && k == "Length":
				// written directly with the stream (qpdf skip_stream_parameters) (qpdf 12.4.3)
			default:
				pending = append(pending, frame{cur.u, v, false})
			}
		}
	}
}

// place is an object's place, linOther and no page until a user reaches it (qpdf ObjCategory's defaults) (qpdf 12.4.3).
func (l *linearizer) place(n int) *linPlace {
	p, ok := l.places[n]
	if !ok {
		p = &linPlace{linOther, -1}
		l.places[n] = p
	}
	return p
}

// linParts are the objects of parts 4, 6, 7, 8 and 9 in the order they are written (qpdf
// Lin::calculateLinearizationData), with what the hint tables need (qpdf 12.4.3).
type linParts struct {
	p4, p6, p7, p8, p9 []int
	pageObjects        []int // objects in each page's group: page and private objects (and on page 1, part 6) (qpdf 12.4.3)
	shared             []int // the shared object table: part 6, then part 8 (qpdf 12.4.3)
	pageShared         [][]int
	outlines           []int // the outline dictionary and the outline objects, when there are outlines (qpdf 12.4.3)
}

func (l *linearizer) parts() (linParts, bool) {
	d := l.d
	var p linParts
	n := len(l.pages)
	pageIndex := map[int]int{}
	for i, pg := range l.pages {
		pageIndex[pg] = i
	}
	thumbIndex := map[int]int{}
	for i, t := range l.thumbs {
		if t != 0 {
			thumbIndex[t] = i
		}
	}
	var open, firstPrivate, firstShared, other, outlinesObj, outlines, thumbShared []int
	pagePrivate := make([][]int, n)
	thumbPrivate := make([][]int, n)
	thumbObjs := make([][]int, n)
	pageObj := make([][]int, n)
	nums := make([]int, 0, len(l.places))
	for k := range l.places {
		nums = append(nums, k)
	}
	sort.Ints(nums)
	isShared := map[int]bool{}
	for _, obj := range nums {
		pl := l.places[obj]
		switch pl.category {
		case linRoot:
			p.p4 = append(p.p4, obj)
		case linOpenDocument:
			open = append(open, obj)
		case linFirstPageShared:
			isShared[obj] = true
			firstShared = append(firstShared, obj)
		case linFirstPagePrivate:
			if obj == l.pages[0] {
				p.p6 = append(p.p6, obj)
			} else {
				firstPrivate = append(firstPrivate, obj)
			}
		case linOtherPageShared:
			isShared[obj] = true
			p.p8 = append(p.p8, obj)
		case linOtherPagePrivate:
			if pageIndex[obj] == pl.page && obj == l.pages[pl.page] {
				pageObj[pl.page] = append(pageObj[pl.page], obj)
			} else {
				pagePrivate[pl.page] = append(pagePrivate[pl.page], obj)
			}
		case linThumbnailPrivate:
			if i, ok := thumbIndex[obj]; ok && i == pl.page {
				thumbObjs[pl.page] = append(thumbObjs[pl.page], obj)
			} else {
				thumbPrivate[pl.page] = append(thumbPrivate[pl.page], obj)
			}
		case linThumbnailShared:
			thumbShared = append(thumbShared, obj)
		case linOutlinesObj:
			outlinesObj = append(outlinesObj, obj)
		case linOutlines:
			outlines = append(outlines, obj)
		case linPagesObj:
			p.p9 = append(p.p9, obj)
		case linOther:
			other = append(other, obj)
		}
	}
	if len(p.p4) != 1 || len(p.p6) != 1 {
		return p, false
	}
	p.p4 = append(p.p4, open...)
	p.p6 = append(p.p6, firstPrivate...)
	p.p6 = append(p.p6, firstShared...)
	inFirst := d.Name(d.Catalog()["PageMode"]) == "UseOutlines" && d.Catalog()["Outlines"] != nil
	if inFirst {
		p.p6 = append(p.p6, outlinesObj...)
		p.p6 = append(p.p6, outlines...)
	}
	p.pageObjects = make([]int, n)
	p.pageObjects[0] = len(p.p6)
	for i := 1; i < n; i++ {
		if len(pageObj[i]) != 1 {
			return p, false
		}
		p.p7 = append(p.p7, pageObj[i]...)
		p.p7 = append(p.p7, pagePrivate[i]...)
		p.pageObjects[i] = 1 + len(pagePrivate[i])
	}
	for i := range n {
		p.p9 = append(p.p9, thumbObjs[i]...)
		p.p9 = append(p.p9, thumbPrivate[i]...)
	}
	p.p9 = append(p.p9, thumbShared...)
	if !inFirst {
		p.p9 = append(p.p9, outlinesObj...)
		p.p9 = append(p.p9, outlines...)
	}
	p.p9 = append(p.p9, other...)
	if len(outlinesObj) > 0 {
		p.outlines = append(slices.Clone(outlinesObj), outlines...)
	}
	p.shared = append(slices.Clone(p.p6), p.p8...)
	index := map[int]int{}
	for i, o := range p.shared {
		index[o] = i
	}
	p.pageShared = make([][]int, n)
	for i := 1; i < n; i++ {
		objs := slices.Clone(l.pageObjs[i])
		slices.Sort(objs)
		for _, o := range slices.Compact(objs) {
			if isShared[o] {
				p.pageShared[i] = append(p.pageShared[i], index[o])
			}
		}
	}
	return p, len(p.p4)+len(p.p6)+len(p.p7)+len(p.p8)+len(p.p9) == len(l.places)
}

// linearize writes the document linearized (ISO 32000-1 annex F), with id the identifier of the file it came from
// (none when nil); false when the document cannot be (it is encrypted, or its page tree is not one qpdf's layout
// can hold).
func (d *Doc) linearize(id types.Array) ([]byte, bool) {
	if d.Ctx.E != nil || d.Ctx.Root == nil {
		return nil, false
	}
	l := &linearizer{d: d, places: map[int]*linPlace{}}
	cat := d.Catalog()
	if o := cat["Outlines"]; o != nil {
		if _, direct := o.(types.Dict); direct {
			ref, err := d.Ctx.IndRefForNewObject(o)
			if err != nil {
				return nil, false
			}
			cat["Outlines"] = *ref
		}
	}
	l.pushInherited(cat["Pages"], types.Dict{}, 0)
	if len(l.pages) == 0 {
		return nil, false
	}
	l.pageObjs = make([][]int, len(l.pages))
	l.thumbs = make([]int, len(l.pages))
	for i, pg := range l.pages {
		if t, ok := d.Dict(*types.NewIndirectRef(pg, 0))["Thumb"].(types.IndirectRef); ok {
			l.thumbs[i] = t.ObjectNumber.Value()
		}
		l.use(pageUser(i), *types.NewIndirectRef(pg, 0))
	}
	if d.Ctx.Info != nil {
		l.use(linUser{linOther, -1}, *d.Ctx.Info)
	}
	for _, k := range sortedKeys(cat) {
		l.use(rootKeyUser(k), cat[k])
	}
	l.place(d.Ctx.Root.ObjectNumber.Value()).update(linUser{linRoot, -1}, true)
	parts, ok := l.parts()
	if !ok {
		return nil, false
	}
	w := &linWriter{d: d, l: l, parts: parts, own: id}
	return w.write(), true
}

// linWriter writes the linearized file (qpdf QPDFWriter::writeLinearized): the second half (parts 7, 8, 9) gets
// the numbers from 1, the first half after it: the linearization dictionary, part 4, the hint stream, part 6 (qpdf 12.4.3).
type linWriter struct {
	d     *Doc
	l     *linearizer
	parts linParts

	renumber                 map[int]int
	secondEnd, linDict, hint int
	firstStart, firstEnd     int
	part4Last, part6Last     int
	offset, length           map[int]int // by new object number (qpdf 12.4.3)
	part6End                 int
	mainXref, mainZero       int
	firstXref                int
	own, id                  types.Array
}

func (w *linWriter) number() {
	w.renumber = map[int]int{}
	next := 1
	for _, part := range [][]int{w.parts.p7, w.parts.p8, w.parts.p9} {
		for _, o := range part {
			w.renumber[o] = next
			next++
		}
	}
	w.secondEnd = next - 1
	w.firstStart = next
	w.linDict = next
	next++
	for _, o := range w.parts.p4 {
		w.renumber[o] = next
		next++
	}
	w.hint = next
	next++
	for _, o := range w.parts.p6 {
		w.renumber[o] = next
		next++
	}
	w.firstEnd = next - 1
	w.part4Last = w.renumber[w.parts.p4[len(w.parts.p4)-1]]
	w.part6Last = w.renumber[w.parts.p6[len(w.parts.p6)-1]]
}

// serialize writes an object with its references renumbered; a reference to an object not written is null (qpdf 12.4.3).
func (w *linWriter) serialize(b *bytes.Buffer, o types.Object) {
	switch v := o.(type) {
	case nil:
		b.WriteString("null")
	case types.IndirectRef:
		if n, ok := w.renumber[v.ObjectNumber.Value()]; ok {
			fmt.Fprintf(b, "%d 0 R", n)
		} else {
			b.WriteString("null")
		}
	case types.Dict:
		b.WriteString("<<")
		for _, k := range sortedKeys(v) {
			b.WriteString(types.Name(k).PDFString())
			b.WriteByte(' ')
			w.serialize(b, v[k])
		}
		b.WriteString(">>")
	case types.Array:
		b.WriteByte('[')
		for i, x := range v {
			if i > 0 {
				b.WriteByte(' ')
			}
			w.serialize(b, x)
		}
		b.WriteByte(']')
	default:
		b.WriteString(o.PDFString())
	}
}

// object writes object n (new number) with its content and records its offset and length (qpdf openObject and
// closeObject) (qpdf 12.4.3).
func (w *linWriter) object(b *bytes.Buffer, n int, o types.Object) {
	w.offset[n] = b.Len()
	fmt.Fprintf(b, "%d 0 obj\n", n)
	if sd, ok := o.(types.StreamDict); ok {
		dict := types.Dict{}
		for k, v := range sd.Dict {
			dict[k] = v
		}
		dict["Length"] = types.Integer(len(sd.Raw))
		w.serialize(b, dict)
		b.WriteString("\nstream\n")
		b.Write(sd.Raw)
		b.WriteString("\nendstream")
	} else {
		w.serialize(b, o)
	}
	b.WriteString("\nendobj\n")
	w.length[n] = b.Len() - w.offset[n]
}

func (w *linWriter) trailer(b *bytes.Buffer, size int, first bool, prev int) {
	b.WriteString("trailer <<")
	fmt.Fprintf(b, " /Size %d", size)
	if first {
		prevText := strconv.Itoa(prev)
		fmt.Fprintf(b, " /Prev %s%s", prevText, bytes.Repeat([]byte(" "), max(0, 21-len(prevText))))
		b.WriteString(" /Root ")
		w.serialize(b, *w.d.Ctx.Root)
		if w.d.Ctx.Info != nil {
			b.WriteString(" /Info ")
			w.serialize(b, *w.d.Ctx.Info)
		}
	}
	b.WriteString(" /ID ")
	w.serialize(b, w.id)
	b.WriteString(" >>\n")
}

func (w *linWriter) xref(b *bytes.Buffer, first, last int) int {
	fmt.Fprintf(b, "xref\n%d %d", first, last-first+1)
	zero := b.Len()
	b.WriteString("\n")
	if first == 0 {
		b.WriteString("0000000000 65535 f \n")
		first = 1
	}
	for i := first; i <= last; i++ {
		fmt.Fprintf(b, "%010d 00000 n \n", w.offset[i])
	}
	return zero
}

// pass writes the file once: with the hint stream hint (nil in the first pass, as qpdf's) and the values of the
// linearization dictionary and the first-page trailer given (zero until known) (qpdf 12.4.3).
func (w *linWriter) pass(hint []byte, vals linValues) []byte {
	w.offset, w.length = map[int]int{}, map[int]int{}
	var b bytes.Buffer
	version := "1.4"
	if v := w.d.Ctx.HeaderVersion; v != nil && v.String() > version {
		version = v.String()
	}
	fmt.Fprintf(&b, "%%PDF-%s\n%%\xbf\xf7\xa2\xfe\n", version)
	start := b.Len()
	fmt.Fprintf(&b, "%d 0 obj\n<<", w.linDict)
	if vals.fileLen > 0 {
		fmt.Fprintf(&b, " /Linearized 1 /L %d /H [ %d %d ] /O %d /E %d /N %d /T %d", vals.fileLen, vals.hintAt, vals.hintLen,
			w.renumber[w.l.pages[0]], vals.part6End, len(w.l.pages), vals.mainZero)
	}
	b.WriteString(" >>\nendobj\n")
	w.offset[w.linDict] = start
	w.length[w.linDict] = b.Len() - start
	b.Write(bytes.Repeat([]byte(" "), max(0, start+200-b.Len())))
	b.WriteString("\n")
	w.firstXref = b.Len()
	// The first-page cross-reference section is written once its offsets are known: reserve its exact size (qpdf 12.4.3).
	section := w.firstSection(0)
	b.Write(section)
	objs := w.d.Ctx.Table
	write := func(part []int) {
		for _, o := range part {
			n := w.renumber[o]
			w.object(&b, n, objs[o].Object)
			if n == w.part4Last {
				if hint != nil {
					w.offset[w.hint] = b.Len()
					fmt.Fprintf(&b, "%d 0 obj\n", w.hint)
					b.Write(hint)
					b.WriteString("\nendobj\n")
					w.length[w.hint] = b.Len() - w.offset[w.hint]
				}
			}
			if n == w.part6Last {
				w.part6End = b.Len()
			}
		}
	}
	write(w.parts.p4)
	write(w.parts.p6)
	write(w.parts.p7)
	write(w.parts.p8)
	write(w.parts.p9)
	w.mainXref = b.Len()
	w.mainZero = w.xref(&b, 0, w.secondEnd)
	w.trailer(&b, w.secondEnd+1, false, 0)
	fmt.Fprintf(&b, "startxref\n%d\n%%%%EOF\n", w.firstXref)
	out := b.Bytes()
	// The first section again, now that every offset is known (same size: fixed-width numbers, padded /Prev) (qpdf 12.4.3).
	copy(out[w.firstXref:], w.firstSection(w.mainXref))
	return out
}

// firstSection is the first-page cross-reference section and trailer (qpdf t_lin_first) (qpdf 12.4.3).
func (w *linWriter) firstSection(mainXref int) []byte {
	var b bytes.Buffer
	w.xref(&b, w.firstStart, w.firstEnd)
	w.trailer(&b, w.firstEnd+1, true, mainXref)
	b.WriteString("startxref\n0\n%%EOF\n")
	return b.Bytes()
}

type linValues struct {
	fileLen, hintAt, hintLen, part6End, mainZero int
}

func (w *linWriter) write() []byte {
	w.number()
	// The first identifier is the file's own when it has one; the second changes with each version of the file
	// (ISO 32000-1 14.4): here the MD5 of the first pass, written with zeros in its place, so the same input gives
	// the same file (pdfcpu v0.16.4 writes a random one).
	zero := types.HexLiteral("00000000000000000000000000000000")
	w.id = types.Array{zero, zero}
	if len(w.own) == 2 {
		w.id[0] = w.own[0]
	}
	first := w.pass(nil, linValues{})
	sum := md5.Sum(first) //nolint:gosec // ISO 32000-1 14.4
	if len(w.own) != 2 {
		w.id[0] = types.HexLiteral(fmt.Sprintf("%X", sum))
	}
	w.id[1] = types.HexLiteral(fmt.Sprintf("%X", sum))
	w.pass(nil, linValues{})
	hint := w.hintStream()
	out := w.pass(hint, linValues{})
	return w.pass(hint, linValues{fileLen: len(out), hintAt: w.offset[w.hint], hintLen: w.length[w.hint], part6End: w.part6End, mainZero: w.mainZero})
}

// hintStream is the hint stream object's dictionary and data (ISO 32000-1 F.4, qpdf Lin::generateHintStream),
// from the offsets and lengths of the pass without it: hint tables give positions as if the hint stream were
// absent (ISO 32000-1 F.4.1).
func (w *linWriter) hintStream() []byte {
	p := w.parts
	bw := &bitWriter{}
	n := len(w.l.pages)
	// Page offset hint table (table F.3, F.4).
	lengths := make([]int, n)
	minObjs, maxObjs, minLen, maxLen, maxShared := p.pageObjects[0], 0, -1, 0, 0
	for i := range n {
		first := w.renumber[w.l.pages[i]]
		for k := range p.pageObjects[i] {
			lengths[i] += w.length[first+k]
		}
		minObjs, maxObjs = min(minObjs, p.pageObjects[i]), max(maxObjs, p.pageObjects[i])
		if minLen < 0 || lengths[i] < minLen {
			minLen = lengths[i]
		}
		maxLen = max(maxLen, lengths[i])
		maxShared = max(maxShared, len(p.pageShared[i]))
	}
	nbObjs, nbLen, nbShared, nbID := nbits(maxObjs-minObjs), nbits(maxLen-minLen), nbits(maxShared), nbits(len(p.shared))
	bw.bits(minObjs, 32)
	bw.bits(w.offset[w.renumber[w.l.pages[0]]], 32)
	bw.bits(nbObjs, 16)
	bw.bits(minLen, 32)
	bw.bits(nbLen, 16)
	bw.bits(0, 32)      // least content offset (implementation note 127: 0) (ISO 32000-1 table F.3)
	bw.bits(0, 16)      // bits for the content offset (ISO 32000-1 table F.3)
	bw.bits(minLen, 32) // least content length: the page length, as qpdf writes it (ISO 32000-1 table F.3)
	bw.bits(nbLen, 16)
	bw.bits(nbShared, 16)
	bw.bits(nbID, 16)
	bw.bits(0, 16) // bits for the numerators (ISO 32000-1 table F.3)
	bw.bits(4, 16) // denominator (ISO 32000-1 table F.3)
	for i := range n {
		bw.bits(p.pageObjects[i]-minObjs, nbObjs)
	}
	bw.flush()
	for i := range n {
		bw.bits(lengths[i]-minLen, nbLen)
	}
	bw.flush()
	for i := range n {
		bw.bits(len(p.pageShared[i]), nbShared)
	}
	bw.flush()
	for i := range n {
		for _, id := range p.pageShared[i] {
			bw.bits(id, nbID)
		}
	}
	bw.flush()
	bw.flush() // the numerators, 0 bits each (ISO 32000-1 table F.4)
	bw.flush() // the content offsets, 0 bits each (ISO 32000-1 table F.4)
	for i := range n {
		bw.bits(lengths[i]-minLen, nbLen)
	}
	bw.flush()
	sharedAt := len(bw.out)
	// Shared object hint table (table F.5, F.6): one object per group.
	glen := make([]int, len(p.shared))
	minG, maxG := -1, 0
	for i, o := range p.shared {
		glen[i] = w.length[w.renumber[o]]
		if minG < 0 || glen[i] < minG {
			minG = glen[i]
		}
		maxG = max(maxG, glen[i])
	}
	firstShared, firstSharedAt := 0, 0
	if len(p.p8) > 0 {
		firstShared = w.renumber[p.p8[0]]
		firstSharedAt = w.offset[firstShared]
	}
	nbG := nbits(maxG - minG)
	bw.bits(firstShared, 32)
	bw.bits(firstSharedAt, 32)
	bw.bits(len(p.p6), 32)
	bw.bits(len(p.shared), 32)
	bw.bits(0, 16) // bits for the number of objects in a group (ISO 32000-1 table F.5)
	bw.bits(minG, 32)
	bw.bits(nbG, 16)
	for i := range p.shared {
		bw.bits(glen[i]-minG, nbG)
	}
	bw.flush()
	for range p.shared {
		bw.bits(0, 1) // no MD5 signature (ISO 32000-1 table F.6)
	}
	bw.flush()
	bw.flush() // the numbers of objects less one, 0 bits each (ISO 32000-1 table F.6)
	outlineAt := 0
	if len(p.outlines) > 0 {
		// Outline hint table (generic hint table, table F.7).
		outlineAt = len(bw.out)
		first := w.renumber[p.outlines[0]]
		total := 0
		for k := range p.outlines {
			total += w.length[first+k]
		}
		bw.bits(first, 32)
		bw.bits(w.offset[first], 32)
		bw.bits(len(p.outlines), 32)
		bw.bits(total, 32)
	}
	var z bytes.Buffer
	zw := zlib.NewWriter(&z)
	_, _ = zw.Write(bw.out)
	_ = zw.Close()
	var b bytes.Buffer
	fmt.Fprintf(&b, "<< /Filter /FlateDecode /S %d", sharedAt)
	if outlineAt > 0 {
		fmt.Fprintf(&b, " /O %d", outlineAt)
	}
	fmt.Fprintf(&b, " /Length %d >>\nstream\n", z.Len())
	b.Write(z.Bytes())
	b.WriteString("\nendstream")
	return b.Bytes()
}

func nbits(v int) int { return bits.Len(uint(max(v, 0))) }

// bitWriter writes numbers of a given width, most significant bit first (ISO 32000-1 F.4: hint table items are
// bit-packed, each table row starting on a byte boundary).
type bitWriter struct {
	out  []byte
	cur  byte
	used int
}

func (b *bitWriter) bits(v, n int) {
	for i := n - 1; i >= 0; i-- {
		b.cur = b.cur<<1 | byte(v>>i&1) //nolint:gosec // one bit
		b.used++
		if b.used == 8 {
			b.out = append(b.out, b.cur)
			b.cur, b.used = 0, 0
		}
	}
}

func (b *bitWriter) flush() {
	if b.used > 0 {
		b.out = append(b.out, b.cur<<(8-b.used))
		b.cur, b.used = 0, 0
	}
}
