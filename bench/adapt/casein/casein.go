// Package casein turns a case of tests/cases into the inputs every candidate gets: the file and password of the
// case's input and the batch's params (gear_test.go batch: the item is the input, the rest of the request is params) (contract/openapi.yaml).
package casein

import (
	"encoding/base64"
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
