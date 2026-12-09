package ops

import (
	"bytes"
	"context"
	"image"
	"image/jpeg"
	_ "image/png" // pdfcpu gives decoded images as PNG (contract/openapi.yaml optimize)
	"io"
	"math"
	"slices"
	"strings"

	"github.com/pdfcpu/pdfcpu/pkg/api"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/types"
	"golang.org/x/image/draw"

	"github.com/ZhijieGears/pdf/gen"
)

// OptimizeOptions are optimize's parameters (contract/openapi.yaml OptimizeRequest).
type OptimizeOptions struct {
	MaxDPI      float64
	JPEGQuality int
	Dedupe      bool
	Linearize   bool
}

// Optimize is optimize (contract/openapi.yaml): images downsampled to max_dpi where every placement needs less,
// then pdfcpu v0.16.4's optimization (duplicate fonts and images merged, unused objects dropped), written with
// object streams, or linearized (linearize.go) when asked and the file is not encrypted.
func Optimize(b []byte, password string, l Limits, o OptimizeOptions) (r gen.OptimizeResult) {
	d, p := Open(b, password, l)
	if p != "" {
		return gen.OptimizeResult{Problems: []gen.FileProblem{p}}
	}
	if !d.mayChange(b, password) {
		return gen.OptimizeResult{Problems: []gen.FileProblem{ProblemPermissions}}
	}
	defer func() {
		if rec := recover(); rec != nil {
			r = gen.OptimizeResult{Problems: []gen.FileProblem{ProblemMalformed}}
		}
	}()
	downsampled := 0
	if o.MaxDPI > 0 {
		n, p := d.downsample(o)
		if p != "" {
			return gen.OptimizeResult{Problems: []gen.FileProblem{p}}
		}
		downsampled = n
	}
	if o.Dedupe {
		if err := api.OptimizeContext(context.Background(), d.Ctx); err != nil {
			return gen.OptimizeResult{Problems: []gen.FileProblem{problemOf(err)}}
		}
	}
	id := slices.Clone(d.Array(d.Ctx.ID)) // pdfcpu v0.16.4 writes a new one
	out, p := d.Write()
	if p != "" {
		return gen.OptimizeResult{Problems: []gen.FileProblem{p}}
	}
	linearized := false
	if o.Linearize && d.Ctx.E == nil {
		// The file as written, read again: every object decoded from its object stream, nothing pdfcpu keeps
		// only in memory (pdfcpu v0.16.4).
		w, p := Open(out, "", l)
		if p != "" {
			return gen.OptimizeResult{Problems: []gen.FileProblem{p}}
		}
		if lin, ok := w.linearize(id); ok {
			out, linearized = lin, true
		}
	}
	return gen.OptimizeResult{
		File: out, BytesBefore: gen.NewOptInt(len(b)), BytesAfter: gen.NewOptInt(len(out)), Downsampled: gen.NewOptInt(downsampled),
		Linearized: gen.NewOptBool(linearized),
	}
}

// downsample resamples every image whose least resolution as placed on any page (pixels over the placed size in
// inches, the placed size from the current transformation matrix, ISO 32000-1 8.3.4) is above MaxDPI, to MaxDPI.
// Only 8-bit gray or RGB images without masks or Decode arrays are resampled; JPEG and JPEG 2000 images become JPEG
// at JPEGQuality, others stay lossless (Flate).
func (d *Doc) downsample(o OptimizeOptions) (int, gen.FileProblem) {
	least := map[int]float64{}
	streams := map[int]types.StreamDict{}
	names := map[int]string{}
	for n := 1; n <= d.Pages; n++ {
		pg, err := d.Page(n, true)
		if err != nil {
			return 0, ProblemMalformed
		}
		it := d.newInterp(pg)
		it.run(pg.Content, pg.Res, identity)
		for _, im := range it.images {
			if im.obj <= 0 {
				continue
			}
			w, _ := d.Int(im.sd.Dict["Width"])
			h, _ := d.Int(im.sd.Dict["Height"])
			pw, ph := math.Hypot(im.ctm[0], im.ctm[1]), math.Hypot(im.ctm[2], im.ctm[3])
			if pw <= 0 || ph <= 0 {
				continue
			}
			dpi := min(float64(w)/(pw/72), float64(h)/(ph/72))
			if old, ok := least[im.obj]; !ok || dpi < old {
				least[im.obj] = dpi
			}
			streams[im.obj], names[im.obj] = im.sd, im.name
		}
	}
	count := 0
	for obj, dpi := range least {
		sd := streams[obj]
		if dpi <= o.MaxDPI || !d.resamplable(sd) {
			continue
		}
		img, err := pdfcpu.ExtractImage(context.Background(), d.Ctx, &sd, false, names[obj], obj, false)
		if err != nil || img == nil || img.Reader == nil {
			continue
		}
		data, err := io.ReadAll(io.LimitReader(img.Reader, d.l.DecodedBytes+1))
		if err != nil || int64(len(data)) > d.l.DecodedBytes {
			return 0, ProblemTooLarge
		}
		src, _, err := image.Decode(bytes.NewReader(data))
		if err != nil {
			continue
		}
		scale := o.MaxDPI / dpi
		nw := max(1, int(math.Round(float64(src.Bounds().Dx())*scale)))
		nh := max(1, int(math.Round(float64(src.Bounds().Dy())*scale)))
		gray := strings.Contains(d.colorSpaceName(sd), "Gray") || d.iccComponents(sd) == 1
		var dst draw.Image
		if gray {
			dst = image.NewGray(image.Rect(0, 0, nw, nh))
		} else {
			dst = image.NewRGBA(image.Rect(0, 0, nw, nh))
		}
		draw.CatmullRom.Scale(dst, dst.Bounds(), src, src.Bounds(), draw.Src, nil)
		filter := d.Name(sd.Dict["Filter"])
		if a := d.Array(sd.Dict["Filter"]); len(a) > 0 {
			filter = d.Name(a[len(a)-1])
		}
		ns := types.StreamDict{Dict: cloneDict(sd.Dict)}
		delete(ns.Dict, "DecodeParms")
		ns.Dict["Width"], ns.Dict["Height"] = types.Integer(nw), types.Integer(nh)
		if filter == "DCTDecode" || filter == "JPXDecode" {
			var jb bytes.Buffer
			if err := jpeg.Encode(&jb, dst, &jpeg.Options{Quality: o.JPEGQuality}); err != nil {
				continue
			}
			ns.Raw, ns.Content = jb.Bytes(), jb.Bytes()
			ns.Dict["Filter"] = types.Name("DCTDecode")
			ns.FilterPipeline = []types.PDFFilter{{Name: "DCTDecode"}}
		} else {
			var raw []byte
			switch im := dst.(type) {
			case *image.Gray:
				raw = im.Pix
			case *image.RGBA:
				raw = make([]byte, 0, nw*nh*3)
				for i := 0; i < len(im.Pix); i += 4 {
					raw = append(raw, im.Pix[i], im.Pix[i+1], im.Pix[i+2])
				}
			}
			ns.Content = raw
			ns.Dict["Filter"] = types.Name("FlateDecode")
			ns.FilterPipeline = []types.PDFFilter{{Name: "FlateDecode"}}
			if err := ns.Encode(); err != nil {
				continue
			}
		}
		ns.Dict["Length"] = types.Integer(len(ns.Raw))
		n := int64(len(ns.Raw))
		ns.StreamLength, ns.StreamLengthObjNr = &n, nil
		entry, ok := d.Ctx.Table[obj]
		if !ok || entry == nil {
			continue
		}
		entry.Object = ns
		count++
	}
	return count, ""
}

func (d *Doc) colorSpaceName(sd types.StreamDict) string {
	if a := d.Array(sd.Dict["ColorSpace"]); len(a) > 0 {
		return d.Name(a[0])
	}
	return d.Name(sd.Dict["ColorSpace"])
}

func (d *Doc) iccComponents(sd types.StreamDict) int {
	a := d.Array(sd.Dict["ColorSpace"])
	if len(a) != 2 || d.Name(a[0]) != "ICCBased" {
		return 0
	}
	n, _ := d.Int(d.Dict(a[1])["N"])
	return n
}

// resamplable: an 8-bit DeviceGray, DeviceRGB or ICCBased gray or RGB image without masks or Decode (contract/openapi.yaml optimize).
func (d *Doc) resamplable(sd types.StreamDict) bool {
	if bpc, _ := d.Int(sd.Dict["BitsPerComponent"]); bpc != 8 {
		return false
	}
	for _, k := range []string{"SMask", "Mask", "Decode", "ImageMask", "SMaskInData"} {
		if sd.Dict[k] != nil {
			return false
		}
	}
	switch d.colorSpaceName(sd) {
	case "DeviceGray", "DeviceRGB":
		return true
	case "ICCBased":
		n := d.iccComponents(sd)
		return n == 1 || n == 3
	}
	return false
}
