// Command verapdf writes tests/sources/verapdf-pdfa.json: the rules veraPDF fails on the input of each checkPdfA
// case (tests/cases/checkPdfA.json, against the part the case checks) and on the file each convertPdfA case
// writes (tests/cases/convertPdfA.json, against the part it converts to), the reference ops/pdfa_test.go compares
// the cases with (launchpad docs/platform/gears.md section 2.4). Run from the repository root with veraPDF
// installed and the Gear's data in the user cache (as bench/load installs it):
//
//	go run ./tests/sources/verapdf <path of the verapdf launcher>
package main

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	gearkit "github.com/ZhijieGears/gearkit/go"
	"github.com/ZhijieGears/gearkit/go/datapack"

	"github.com/ZhijieGears/pdf"
	"github.com/ZhijieGears/pdf/gen"
)

type entry struct {
	Operation string   `json:"operation"`
	Note      string   `json:"note"`
	Part      int      `json:"part"`
	Failed    []string `json:"failed"`
}

func main() {
	if len(os.Args) != 2 {
		fail(fmt.Errorf("usage: verapdf <verapdf launcher>"))
	}
	vera := os.Args[1]
	out, err := exec.Command(vera, "--version").Output() //nolint:gosec // the veraPDF launcher named on the command line
	if err != nil {
		fail(err)
	}
	version := regexp.MustCompile(`veraPDF (\S+)`).FindSubmatch(out)
	java, err := exec.Command("java", "-version").CombinedOutput()
	if err != nil {
		fail(err)
	}
	tmp, err := os.MkdirTemp("", "verapdf")
	if err != nil {
		fail(err)
	}
	defer func() { _ = os.RemoveAll(tmp) }()
	g := gear()
	var entries []entry
	for _, op := range []string{"checkPdfA", "convertPdfA"} {
		for _, c := range cases(op) {
			part, ok := c["part"].(float64)
			if !ok {
				continue
			}
			in, _ := c["input"].(map[string]any)
			f64, _ := in["file"].(string)
			file, _ := base64.StdEncoding.DecodeString(f64)
			if op == "convertPdfA" {
				pw, _ := in["password"].(string)
				req := &gen.ConvertPdfaRequest{Files: []gen.Input{{File: gen.File(file), Password: gen.NewOptString(pw)}}, Part: gen.NewOptInt(int(part))}
				res, err := g.ConvertPdfA(context.Background(), req)
				if err != nil {
					fail(err)
				}
				file = res.Results[0].File
			}
			path := filepath.Join(tmp, "f.pdf")
			if err := os.WriteFile(path, file, 0o600); err != nil {
				fail(err)
			}
			note, _ := c["note"].(string)
			entries = append(entries, entry{op, note, int(part), failed(vera, path, int(part))})
		}
	}
	doc := map[string]any{
		"reference": map[string]any{
			"name": "veraPDF", "version": string(version[1]), "runtime": strings.SplitN(strings.TrimSpace(string(java)), "\n", 2)[0],
			"settings": "verapdf -f <part>b --format mrr; the rules whose status is failed",
		},
		"entries": entries,
	}
	b, err := json.MarshalIndent(doc, "", " ")
	if err != nil {
		fail(err)
	}
	if err := os.WriteFile(filepath.Join("tests", "sources", "verapdf-pdfa.json"), append(b, '\n'), 0o644); err != nil { //nolint:gosec // a committed file
		fail(err)
	}
}

func cases(op string) []map[string]any {
	b, err := os.ReadFile(filepath.Join("tests", "cases", op+".json")) //nolint:gosec // checkPdfA or convertPdfA
	if err != nil {
		fail(err)
	}
	var f struct{ Cases []map[string]any }
	if err := json.Unmarshal(b, &f); err != nil {
		fail(err)
	}
	return f.Cases
}

// failed runs veraPDF's level B profile of the part on the file and gives the rules that fail ("clause-test") (veraPDF 1.30.4).
func failed(vera, path string, part int) []string {
	out, err := exec.Command(vera, "-f", fmt.Sprintf("%db", part), "--format", "mrr", path).Output() //nolint:gosec // the veraPDF launcher named on the command line
	if err != nil && len(out) == 0 {
		fail(err)
	}
	rules := []string{}
	for _, m := range regexp.MustCompile(`clause="([^"]+)" testNumber="(\d+)" status="failed"`).FindAllSubmatch(out, -1) {
		rules = append(rules, string(m[1])+"-"+string(m[2]))
	}
	slices.Sort(rules)
	return slices.Compact(rules)
}

func gear() *pdf.Gear {
	cache, err := os.UserCacheDir()
	if err != nil {
		fail(err)
	}
	dir := filepath.Join(cache, "gears", "load", "pdf")
	if err := datapack.Install(dir, pdf.Manifest); err != nil {
		fail(err)
	}
	g, _, err := pdf.New(dir, gearkit.Config{})
	if err != nil {
		fail(err)
	}
	return g
}

func fail(err error) {
	fmt.Fprintln(os.Stderr, err)
	os.Exit(1)
}
