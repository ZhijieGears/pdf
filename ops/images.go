package ops

import (
	"context"
	"io"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu"

	"github.com/ZhijieGears/pdf/gen"
)

// imageFormat maps pdfcpu v0.16.4's file types (model/image.go FileType) to the contract's formats.
func imageFormat(fileType string) string {
	switch fileType {
	case "jpg":
		return "jpeg"
	case "tif":
		return "tiff"
	}
	return fileType
}

// formatOf is the format pdfcpu v0.16.4 gives an image (extract.go ExtractImage): stored as it is for DCTDecode
// and JPXDecode, else PNG, or TIFF for CMYK.
func formatOf(filter, cs string) string {
	switch {
	case strings.Contains(filter, "DCTDecode"):
		return "jpeg"
	case strings.Contains(filter, "JPXDecode"):
		return "jpx"
	case strings.Contains(cs, "CMYK"):
		return "tiff"
	}
	return "png"
}

// ImagesOptions are extractImages' parameters (contract/openapi.yaml ImagesRequest).
type ImagesOptions struct {
	Pages             string
	Content           bool
	IgnorePermissions bool
}

// ExtractImages is extractImages (contract/openapi.yaml).
func ExtractImages(b []byte, password string, l Limits, o ImagesOptions) (r gen.ImagesResult) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.ImagesResult{Problems: []gen.FileProblem{p}}
	}
	if !d.MayExtract(b, password, o.IgnorePermissions) {
		return gen.ImagesResult{Problems: []gen.FileProblem{ProblemExtraction}}
	}
	sel, content := o.Pages, o.Content
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.ImagesResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	pages := SelectPages(sel, d.Pages)
	r.Images = []gen.Image{}
	for n := 1; n <= d.Pages; n++ {
		if !pages[n] {
			continue
		}
		pg, err := d.Page(n, true)
		if err != nil {
			return gen.ImagesResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
		it := d.newInterp(pg)
		it.run(pg.Content, pg.Res, identity)
		for _, im := range it.images {
			sd := im.sd
			var xs, ys [4]float64
			for i, c := range [4][2]float64{{0, 0}, {1, 0}, {1, 1}, {0, 1}} {
				xs[i], ys[i] = pg.ToView(im.ctm.apply(c[0], c[1]))
			}
			out := gen.Image{Page: n, Name: im.name, Box: viewBox(Rect{minOf(xs), minOf(ys), maxOf(xs), maxOf(ys)})}
			if im.obj > 0 {
				out.Object = gen.NewOptInt(im.obj)
			}
			img, err := pdfcpu.ExtractImage(context.Background(), d.Ctx, &sd, false, im.name, im.obj, !content)
			if err != nil || img == nil {
				w, _ := d.Int(sd.Dict["Width"])
				h, _ := d.Int(sd.Dict["Height"])
				out.Width, out.Height, out.Format = w, h, "unreadable"
				r.Images = append(r.Images, out)
				continue
			}
			out.Width, _ = d.Int(sd.Dict["Width"])
			out.Height, _ = d.Int(sd.Dict["Height"])
			if bpc, ok := d.Int(sd.Dict["BitsPerComponent"]); ok {
				out.Bits = gen.NewOptInt(bpc)
			}
			cs := d.Name(sd.Dict["ColorSpace"])
			if a := d.Array(sd.Dict["ColorSpace"]); len(a) > 0 {
				cs = d.Name(a[0])
			}
			if cs != "" {
				out.ColorSpace = gen.NewOptString(cs)
			}
			out.Format = imageFormat(img.FileType)
			if !content {
				out.Format = formatOf(img.Filter, cs)
			}
			if content && img.Reader != nil {
				data, err := io.ReadAll(io.LimitReader(img.Reader, l.DecodedBytes+1))
				if err != nil || int64(len(data)) > l.DecodedBytes {
					return gen.ImagesResult{Problems: []gen.FileProblem{ProblemTooLarge}}
				}
				out.Content = data
			}
			r.Images = append(r.Images, out)
		}
	}
	return r
}
