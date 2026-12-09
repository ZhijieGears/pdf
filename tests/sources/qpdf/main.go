// Command qpdf writes tests/sources/qpdf-linearization.json: what qpdf --check and qpdf --check-linearization say
// of the file each optimize case that linearizes writes (with the default parameters and linearize) (tests/cases/optimize.json), with the file's
// SHA-256, the reference ops/linearize_test.go holds the linearized files to (launchpad docs/platform/gears.md
// section 2.4). Run from the repository root with qpdf installed:
//
//	go run ./tests/sources/qpdf <path of the qpdf program>
package main

import (
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"

	"github.com/ZhijieGears/pdf/ops"
)

type entry struct {
	Note          string `json:"note"`
	SHA256        string `json:"sha256"`
	Check         string `json:"check"`
	Linearization string `json:"linearization"`
}

func main() {
	if len(os.Args) != 2 {
		fail(fmt.Errorf("usage: qpdf <qpdf program>"))
	}
	qpdf := os.Args[1]
	version, err := exec.Command(qpdf, "--version").Output() //nolint:gosec // the qpdf program named on the command line
	if err != nil {
		fail(err)
	}
	b, err := os.ReadFile(filepath.Join("tests", "cases", "optimize.json"))
	if err != nil {
		fail(err)
	}
	var f struct{ Cases []map[string]any }
	if err := json.Unmarshal(b, &f); err != nil {
		fail(err)
	}
	tmp, err := os.MkdirTemp("", "qpdf")
	if err != nil {
		fail(err)
	}
	defer func() { _ = os.RemoveAll(tmp) }()
	var entries []entry
	for _, c := range f.Cases {
		if c["linearized"] != true {
			continue
		}
		in, _ := c["input"].(map[string]any)
		f64, _ := in["file"].(string)
		src, err := base64.StdEncoding.DecodeString(f64)
		if err != nil {
			fail(err)
		}
		pw, _ := in["password"].(string)
		r := ops.Optimize(src, pw, ops.DefaultLimits(), ops.OptimizeOptions{MaxDPI: 150, JPEGQuality: 75, Dedupe: true, Linearize: true})
		file := r.File
		path := filepath.Join(tmp, "f.pdf")
		if err := os.WriteFile(path, file, 0o600); err != nil {
			fail(err)
		}
		sum := sha256.Sum256(file)
		note, _ := c["note"].(string)
		entries = append(entries, entry{note, hex.EncodeToString(sum[:]), run(qpdf, "--check", path), run(qpdf, "--check-linearization", path)})
	}
	doc := map[string]any{
		"reference": map[string]any{
			"name": "qpdf", "version": strings.TrimPrefix(strings.SplitN(string(version), "\n", 2)[0], "qpdf version "), "runtime": "C++ (qpdf-12.4.3-bin-linux-x86_64)",
			"settings": "qpdf --check and qpdf --check-linearization, the file's path as <file>",
		},
		"entries": entries,
	}
	out, err := json.MarshalIndent(doc, "", " ")
	if err != nil {
		fail(err)
	}
	if err := os.WriteFile(filepath.Join("tests", "sources", "qpdf-linearization.json"), append(out, '\n'), 0o644); err != nil { //nolint:gosec // a committed file
		fail(err)
	}
}

// run gives what qpdf prints, with the file's path as <file> (qpdf 12.4.3).
func run(qpdf, flag, path string) string {
	out, _ := exec.Command(qpdf, flag, path).CombinedOutput() //nolint:gosec // the qpdf program named on the command line
	return strings.TrimSpace(strings.ReplaceAll(string(out), path, "<file>"))
}

func fail(err error) {
	fmt.Fprintln(os.Stderr, err)
	os.Exit(1)
}
