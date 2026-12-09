package ops

import (
	"encoding/json"
	"os"
	"path/filepath"
	"slices"
	"testing"
)

// veraEntry is an entry of tests/sources/verapdf-pdfa.json.
type veraEntry struct {
	Operation, Note string
	Part            int
	Failed          []string
}

// veraPDF 1.30.4 (the reference, tests/sources/verapdf-pdfa.json, made by tests/sources/verapdf) fails, on the
// input of each checkPdfA case, exactly the rules the case expects among those the Gear checks, and no rule the
// case expects passes it; on the file each convertPdfA case writes, it fails exactly the rules the case leaves
// (launchpad docs/platform/gears.md section 2.4).
func TestCasesAgreeWithVeraPDF(t *testing.T) {
	var ref struct{ Entries []veraEntry }
	read(t, filepath.Join("..", "tests", "sources", "verapdf-pdfa.json"), &ref)
	expected := map[string]map[string][]string{}
	for _, op := range []struct{ name, field string }{{"checkPdfA", "failures"}, {"convertPdfA", "remaining"}} {
		var f struct{ Cases []map[string]any }
		read(t, filepath.Join("..", "tests", "cases", op.name+".json"), &f)
		expected[op.name] = map[string][]string{}
		for _, c := range f.Cases {
			list, ok := c[op.field].([]any)
			if !ok {
				continue
			}
			rules := []string{}
			for _, x := range list {
				f, _ := x.(map[string]any)
				rule, _ := f["rule"].(string)
				rules = append(rules, rule)
			}
			slices.Sort(rules)
			note, _ := c["note"].(string)
			expected[op.name][note] = rules
		}
	}
	seen := 0
	for _, e := range ref.Entries {
		want, ok := expected[e.Operation][e.Note]
		if !ok {
			t.Errorf("veraPDF's %s entry %q has no case; run go run ./tests/sources/verapdf", e.Operation, e.Note)
			continue
		}
		seen++
		vera := e.Failed
		if e.Operation == "checkPdfA" {
			vera = slices.DeleteFunc(slices.Clone(vera), func(r string) bool { return !checked(r, e.Part) })
		}
		if !slices.Equal(vera, want) {
			t.Errorf("%s %q (part %d): veraPDF fails %v of the rules compared, the case %v", e.Operation, e.Note, e.Part, vera, want)
		}
	}
	for _, op := range []string{"checkPdfA", "convertPdfA"} {
		for note := range expected[op] {
			if !slices.ContainsFunc(ref.Entries, func(e veraEntry) bool { return e.Operation == op && e.Note == note }) && len(expected[op][note]) > 0 {
				t.Errorf("%s %q has no veraPDF entry; run go run ./tests/sources/verapdf", op, note)
			}
		}
	}
	if seen == 0 {
		t.Fatal("no veraPDF entries")
	}
}

// checked reports whether the Gear checks the rule in the part (contract/openapi.yaml checkPdfA).
func checked(rule string, part int) bool {
	return slices.ContainsFunc(pdfaRules, func(r pdfaRule) bool {
		if part == 1 {
			return r.clause1 == rule
		}
		return r.clause23 == rule
	})
}

func read(t *testing.T, path string, v any) {
	t.Helper()
	b, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(b, v); err != nil {
		t.Fatal(err)
	}
}
