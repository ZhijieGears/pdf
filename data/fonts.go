package data

import (
	"archive/tar"
	"bytes"
	"os"
	"time"

	"seehuhn.de/go/membudget"
	"seehuhn.de/go/sfnt"
)

// buildNotoSansSC writes noto-sans-sc.tar: Noto Sans SC Regular as a static TrueType font, the instance at weight
// 400 of the variable font Google Fonts publishes (its default instance is weight 100, Thin), made with
// seehuhn.de/go/sfnt v0.8.0 (Font.Instantiate, Font.Write), and the font's licence. The Gear embeds subsets of the
// TrueType outlines (ISO 32000-1 9.9, FontFile2).
func buildNotoSansSC(in map[string]string, out string) error {
	b, err := os.ReadFile(in["font"]) //nolint:gosec // the input gearkit fetched by sha256
	if err != nil {
		return err
	}
	f, err := sfnt.Read(bytes.NewReader(b), membudget.New(1<<32))
	if err != nil {
		return err
	}
	regular, err := f.Instantiate(map[string]float64{"wght": 400})
	if err != nil {
		return err
	}
	// The instance names itself after the axis value (NotoSansSC_400wght); the name of the named instance at 400
	// in the font's fvar and STAT tables is Regular.
	regular.FontName, regular.Subfamily, regular.FullName = "NotoSansSC-Regular", "Regular", "Noto Sans SC Regular"
	var ttf bytes.Buffer
	if _, err := regular.Write(&ttf); err != nil {
		return err
	}
	license, err := os.ReadFile(in["license"]) //nolint:gosec // the input gearkit fetched by sha256
	if err != nil {
		return err
	}
	var t bytes.Buffer
	w := tar.NewWriter(&t)
	for _, e := range []struct {
		name string
		data []byte
	}{{"NotoSansSC-Regular.ttf", ttf.Bytes()}, {"LICENSE", license}} {
		if err := w.WriteHeader(&tar.Header{Name: e.name, Mode: 0o644, Size: int64(len(e.data)), ModTime: time.Unix(0, 0), Format: tar.FormatUSTAR}); err != nil {
			return err
		}
		if _, err := w.Write(e.data); err != nil {
			return err
		}
	}
	if err := w.Close(); err != nil {
		return err
	}
	return os.WriteFile(out, t.Bytes(), 0o600)
}
