package pdf

import (
	"go/parser"
	"go/token"
	"io/fs"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
)

// TestRuntimeComesFromGearkit keeps the Gear's WebAssembly on gearkit's pool, which holds the process's compilation
// cache and answers a call at its deadline (README of gearkit/go v0.9.0, section WebAssembly).
func TestRuntimeComesFromGearkit(t *testing.T) {
	err := filepath.WalkDir(".", func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() && path != "." {
			if _, err := os.Stat(filepath.Join(path, "go.mod")); err == nil {
				return filepath.SkipDir
			}
		}
		if d.IsDir() || !strings.HasSuffix(path, ".go") {
			return nil
		}
		f, err := parser.ParseFile(token.NewFileSet(), path, nil, parser.ImportsOnly)
		if err != nil {
			return err
		}
		for _, imp := range f.Imports {
			p, _ := strconv.Unquote(imp.Path.Value)
			if p == "github.com/tetratelabs/wazero" || strings.HasPrefix(p, "github.com/tetratelabs/wazero/imports") {
				t.Errorf("%s imports %s: run WebAssembly through github.com/ZhijieGears/gearkit/go/wasmpool", path, p)
			}
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}
