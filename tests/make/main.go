// Command make writes the case files of tests/cases (and anything they need under tests/) into the directory it
// is given: go run ./tests/make tests. Every input file is written here part by part and every expected value
// follows from what was written, so each case's source is reference (launchpad docs/platform/gears.md section 2.4).
package main

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"math"
	"os"
	"path/filepath"
)

type obj = map[string]any

type caseFile struct {
	Operation string   `json:"operation"`
	Echo      []string `json:"echo,omitempty"`
	Cases     []obj    `json:"cases"`
}

func b64(b []byte) string { return base64.StdEncoding.EncodeToString(b) }

func input(b []byte) obj { return obj{"file": b64(b)} }

func inputPW(b []byte, pw string) obj { return obj{"file": b64(b), "password": pw} }

func r3(f float64) float64 {
	r := math.Round(f*1000) / 1000
	if r == 0 {
		return 0
	}
	return r
}

// box is a box with a tolerance of 1e-5 (README.md, the case files): boxes are rounded to 0.001 pt
// (contract/openapi.yaml), and a value on a rounding boundary may round either way after a different order of
// floating-point operations.
func box(x0, y0, x1, y1 float64) obj {
	return obj{"x0": r3(x0), "y0": r3(y0), "x1": r3(x1), "y1": r3(y1), "tolerance": 1e-5}
}

func write(dir string, f caseFile) {
	for _, c := range f.Cases {
		if _, ok := c["source"]; !ok {
			c["source"] = "reference"
		}
	}
	var b bytes.Buffer
	enc := json.NewEncoder(&b)
	enc.SetEscapeHTML(false)
	enc.SetIndent("", " ")
	if err := enc.Encode(f); err != nil {
		panic(err)
	}
	path := filepath.Join(dir, "cases", f.Operation+".json")
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		panic(err)
	}
	if err := os.WriteFile(path, b.Bytes(), 0o644); err != nil {
		panic(err)
	}
}

func main() {
	if len(os.Args) != 2 {
		fmt.Fprintln(os.Stderr, "usage: go run ./tests/make <dir>")
		os.Exit(2)
	}
	dir := os.Args[1]
	write(dir, textCases())
	write(dir, structureCases())
	write(dir, pagesCases())
	e, d := cryptCases()
	write(dir, e)
	write(dir, d)
	write(dir, imagesCases())
	write(dir, stampCases())
	s, h := cleanCases()
	write(dir, s)
	write(dir, h)
	ra, an := annotsCases()
	write(dir, ra)
	write(dir, an)
	ff, af := formsCases()
	write(dir, ff)
	write(dir, af)
	write(dir, textLayerCases())
	write(dir, repairCases())
	write(dir, optimizeCases())
	write(dir, tablesCases())
	write(dir, renderCases())
	write(dir, compareCases())
	write(dir, pdfaCases())
	write(dir, convertPdfaCases())
	write(dir, largePrintCases())
}
