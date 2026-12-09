// Package casein turns a case of tests/cases into the inputs every candidate gets: the file and password of the
// case's input and the batch's params (gear_test.go batch: the item is the input, the rest of the request is params) (contract/openapi.yaml).
package casein

import (
	"encoding/base64"
	"encoding/json"
	"os"
	"path/filepath"
	"sync"

	gearkit "github.com/ZhijieGears/gearkit/go"
	"github.com/ZhijieGears/gearkit/go/datapack"

	"github.com/ZhijieGears/pdf"
	"github.com/ZhijieGears/pdf/ops"
)

type File struct {
	Bytes    []byte
	Password string
}

func Input(c map[string]any) File {
	m, _ := c["input"].(map[string]any)
	s, _ := m["file"].(string)
	b, err := base64.StdEncoding.DecodeString(s)
	if err != nil {
		panic(err)
	}
	pw, _ := m["password"].(string)
	return File{Bytes: b, Password: pw}
}

func Param[T any](c map[string]any, name string, def T) T {
	p, _ := c["params"].(map[string]any)
	if v, ok := p[name].(T); ok {
		return v
	}
	return def
}

func TextOptions(c map[string]any) ops.TextOptions {
	return ops.TextOptions{Pages: Param(c, "pages", ""), Words: Param(c, "words", false), IgnorePermissions: Param(c, "ignore_permissions", false)}
}

// Gear is the Gear on its data, installed in the user's cache (gearkit datapack.Install, as bench/load does), for
// the candidates that run the Gear's own code (contract/openapi.yaml).
var Gear = sync.OnceValues(func() (*pdf.Gear, error) {
	cache, err := os.UserCacheDir()
	if err != nil {
		return nil, err
	}
	dir := filepath.Join(cache, "gears", "load", "pdf")
	if err := os.MkdirAll(dir, 0o750); err != nil {
		return nil, err
	}
	if err := datapack.Install(dir, pdf.Manifest); err != nil {
		return nil, err
	}
	g, _, err := pdf.New(dir, gearkit.LoadModes()["lazy"])
	return g, err
})

// Request decodes the request a case makes into the operation's request type: the batch's params with the case's
// input as the one file (gear_test.go batch) (contract/openapi.yaml).
func Request(c map[string]any, req interface{ UnmarshalJSON([]byte) error }) {
	m := map[string]any{}
	if p, ok := c["params"].(map[string]any); ok {
		for k, v := range p {
			m[k] = v
		}
	}
	m["files"] = []any{c["input"]}
	b, err := json.Marshal(m)
	if err != nil {
		panic(err)
	}
	if err := req.UnmarshalJSON(b); err != nil {
		panic(err)
	}
}

// NotoSansSC is the font file of the raw file noto-sans-sc the Gear installs (gear.yaml), for the candidates that
// set Chinese text with it (contract/openapi.yaml).
var NotoSansSC = sync.OnceValue(func() []byte {
	if _, err := Gear(); err != nil {
		panic(err)
	}
	cache, err := os.UserCacheDir()
	if err != nil {
		panic(err)
	}
	b, err := os.ReadFile(filepath.Join(cache, "gears", "load", "pdf", "noto-sans-sc.tar"))
	if err != nil {
		panic(err)
	}
	ttf, err := ops.TarEntry(b, "NotoSansSC-Regular.ttf")
	if err != nil {
		panic(err)
	}
	return ttf
})

// Annotates reports whether a case of the annotations part is one of annotate (it adds or removes) rather than
// of readAnnotations (contract/openapi.yaml).
func Annotates(c map[string]any) bool {
	p, _ := c["params"].(map[string]any)
	return p["add"] != nil || p["remove"] != nil
}
