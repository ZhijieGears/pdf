package ops

import (
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"path/filepath"
	"strings"
	"testing"
)

// qpdf 12.4.3 (the reference, tests/sources/qpdf-linearization.json, made by tests/sources/qpdf) checks the file
// each optimize case that linearizes writes: no syntax or stream errors, no warnings, no linearization errors
// (launchpad docs/platform/gears.md section 2.4). The entries hold the files' SHA-256, so a change to what the
// Gear writes asks for qpdf to be run again.
func TestLinearizedFilesPassQpdf(t *testing.T) {
	var ref struct {
		Entries []struct{ Note, SHA256, Check, Linearization string }
	}
	read(t, filepath.Join("..", "tests", "sources", "qpdf-linearization.json"), &ref)
	var f struct{ Cases []map[string]any }
	read(t, filepath.Join("..", "tests", "cases", "optimize.json"), &f)
	checked := 0
	for _, c := range f.Cases {
		if c["linearized"] != true {
			continue
		}
		in, _ := c["input"].(map[string]any)
		file, _ := in["file"].(string)
		src, err := base64.StdEncoding.DecodeString(file)
		if err != nil {
			t.Fatal(err)
		}
		pw, _ := in["password"].(string)
		r := Optimize(src, pw, DefaultLimits(), OptimizeOptions{MaxDPI: 150, JPEGQuality: 75, Dedupe: true, Linearize: true})
		sum := sha256.Sum256(r.File)
		found := false
		for _, e := range ref.Entries {
			if e.Note != c["note"] {
				continue
			}
			found = true
			if e.SHA256 != hex.EncodeToString(sum[:]) {
				t.Errorf("%q: the file written changed; run go run ./tests/sources/qpdf", e.Note)
			}
			if strings.Contains(e.Check, "WARNING") || !strings.Contains(e.Check, "File is linearized\nNo syntax or stream encoding errors found") {
				t.Errorf("%q: qpdf --check says %q", e.Note, e.Check)
			}
			if e.Linearization != "<file>: no linearization errors" {
				t.Errorf("%q: qpdf --check-linearization says %q", e.Note, e.Linearization)
			}
		}
		if !found {
			t.Errorf("%q has no qpdf entry; run go run ./tests/sources/qpdf", c["note"])
		}
		checked++
	}
	if checked == 0 {
		t.Fatal("no linearized cases")
	}
}
