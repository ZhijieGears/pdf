package pdf

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"image"
	"image/png"
	"io"
	"io/fs"
	"log/slog"
	"maps"
	"math"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"slices"
	"strconv"
	"strings"
	"sync"
	"testing"

	gearkit "github.com/ZhijieGears/gearkit/go"
	"github.com/ZhijieGears/gearkit/go/datapack"
	"go.yaml.in/yaml/v4"

	"github.com/ZhijieGears/pdf/gen"
	"github.com/ZhijieGears/pdf/internal/casejson"
	"github.com/ZhijieGears/pdf/ops"
)

func dataDir(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	if err := datapack.Install(dir, Manifest); err != nil {
		t.Fatal(err)
	}
	return dir
}

func serverWith(t *testing.T, dir string, c gearkit.Config) *httptest.Server {
	t.Helper()
	h, err := Open(dir, c)
	if err != nil {
		t.Fatal(err)
	}
	s := httptest.NewServer(gearkit.Mux(gearkit.Gear{Name: "pdf", Version: "test", Manifest: Manifest, Handler: h},
		false, slog.New(slog.NewJSONHandler(io.Discard, nil))))
	t.Cleanup(s.Close)
	return s
}

func paths(t *testing.T) map[string]string {
	t.Helper()
	b, err := os.ReadFile(filepath.Join("contract", "openapi.yaml"))
	if err != nil {
		t.Fatal(err)
	}
	out := map[string]string{}
	path := ""
	for _, line := range strings.Split(string(b), "\n") {
		if strings.HasPrefix(line, "  /") && strings.HasSuffix(line, ":") {
			path = strings.TrimSuffix(strings.TrimSpace(line), ":")
		} else if id, ok := strings.CutPrefix(strings.TrimSpace(line), "operationId: "); ok {
			out[id] = path
		}
	}
	return out
}

var batch = map[string]struct {
	field string
	item  []string
}{
	"readStructure":   {"files", []string{"input"}},
	"extractText":     {"files", []string{"input"}},
	"editPages":       {"", nil},
	"encrypt":         {"files", []string{"input"}},
	"decrypt":         {"files", []string{"input"}},
	"extractImages":   {"files", []string{"input"}},
	"stamp":           {"files", []string{"input"}},
	"sanitize":        {"files", []string{"input"}},
	"removeHidden":    {"files", []string{"input"}},
	"readAnnotations": {"files", []string{"input"}},
	"annotate":        {"files", []string{"input"}},
	"fillForm":        {"files", []string{"input"}},
	"addFields":       {"files", []string{"input"}},
	"addTextLayer":    {"files", []string{"input"}},
	"repair":          {"files", []string{"input"}},
	"optimize":        {"files", []string{"input"}},
	"extractTables":   {"files", []string{"input"}},
	"render":          {"files", []string{"input"}},
	"compareLayout":   {"", nil},
	"checkPdfA":       {"files", []string{"input"}},
	"convertPdfA":     {"files", []string{"input"}},
	"largePrint":      {"files", []string{"input"}},
}

// described replaces every file a result holds (file, documents) by what the Gear's readers find in it (https://github.com/ZhijieGears/pdf/blob/main/README.md): the
// pages with their size, rotation and text, and the structure sections that are not empty (https://github.com/ZhijieGears/pdf/blob/main/README.md).
func described(r map[string]any, passwords []string) error {
	if f, ok := r["file"].(string); ok {
		d, err := describe(f, passwords)
		if err != nil {
			return err
		}
		r["file"] = d
	}
	if ims, ok := r["images"].([]any); ok {
		for _, im := range ims {
			m, _ := im.(map[string]any)
			if c, ok := m["content"].(string); ok && m["format"] == "png" {
				d, err := pngPixels(c)
				if err != nil {
					return err
				}
				m["content"] = d
			}
		}
	}
	if ps, ok := r["pages"].([]any); ok {
		for _, pg := range ps {
			m, _ := pg.(map[string]any)
			if img, ok := m["image"].(string); ok {
				ink, err := inkBox(img)
				if err != nil {
					return err
				}
				delete(m, "image")
				m["ink"] = ink
			}
		}
	}
	if fs, ok := r["documents"].([]any); ok {
		for i, f := range fs {
			s, ok := f.(string)
			if !ok {
				return fmt.Errorf("documents[%d]: %v", i, f)
			}
			d, err := describe(s, passwords)
			if err != nil {
				return err
			}
			fs[i] = d
		}
	}
	return nil
}

// inkBox is where a rendered page has ink (https://github.com/ZhijieGears/pdf/blob/main/README.md): the box of
// the pixels whose mean of red, green and blue is below 128, as left, top, right and bottom with right and bottom
// past the last such pixel; anti-aliased edges fall on either side of that line the same way in every renderer.
func inkBox(file string) ([]any, error) {
	data, err := base64.StdEncoding.DecodeString(file)
	if err != nil {
		return nil, err
	}
	img, err := png.Decode(bytes.NewReader(data))
	if err != nil {
		return nil, err
	}
	b := img.Bounds()
	x0, y0, x1, y1 := b.Max.X, b.Max.Y, b.Min.X, b.Min.Y
	for y := b.Min.Y; y < b.Max.Y; y++ {
		for x := b.Min.X; x < b.Max.X; x++ {
			r, g, bl, _ := img.At(x, y).RGBA()
			if (r+g+bl)/3>>8 < 128 {
				x0, y0, x1, y1 = min(x0, x), min(y0, y), max(x1, x+1), max(y1, y+1)
			}
		}
	}
	if x1 <= x0 {
		return []any{}, nil
	}
	return []any{json.Number(strconv.Itoa(x0)), json.Number(strconv.Itoa(y0)), json.Number(strconv.Itoa(x1)), json.Number(strconv.Itoa(y1))}, nil
}

// pngPixels gives a PNG's pixels (https://github.com/ZhijieGears/pdf/blob/main/README.md), since its bytes depend on the encoder: png_gray for gray images, else png_rgba.
func pngPixels(file string) (map[string]any, error) {
	data, err := base64.StdEncoding.DecodeString(file)
	if err != nil {
		return nil, err
	}
	img, err := png.Decode(bytes.NewReader(data))
	if err != nil {
		return nil, err
	}
	var vals []any
	_, gray := img.(*image.Gray)
	b := img.Bounds()
	for y := b.Min.Y; y < b.Max.Y; y++ {
		for x := b.Min.X; x < b.Max.X; x++ {
			if g, ok := img.(*image.Gray); ok {
				vals = append(vals, json.Number(strconv.Itoa(int(g.GrayAt(x, y).Y))))
				continue
			}
			r, g, bl, a := img.At(x, y).RGBA()
			for _, v := range []uint32{r, g, bl, a} {
				vals = append(vals, json.Number(strconv.Itoa(int(v>>8))))
			}
		}
	}
	if gray {
		return map[string]any{"png_gray": vals}, nil
	}
	return map[string]any{"png_rgba": vals}, nil
}

func describe(file string, passwords []string) (map[string]any, error) {
	data, err := base64.StdEncoding.DecodeString(file)
	if err != nil {
		return nil, err
	}
	l := ops.DefaultLimits()
	var st gen.StructureResult
	pw := ""
	for _, pw = range append([]string{""}, passwords...) {
		if st = ops.ReadStructure(data, pw, l, false); len(st.Problems) == 0 {
			break
		}
	}
	if len(st.Problems) > 0 {
		return map[string]any{"problems": st.Problems}, nil
	}
	tx, err := ops.ExtractText(data, pw, l, ops.TextOptions{IgnorePermissions: true})
	if err != nil {
		return nil, err
	}
	b, err := st.MarshalJSON()
	if err != nil {
		return nil, err
	}
	var got map[string]any
	if err := casejson.Decode(b, &got); err != nil {
		return nil, err
	}
	out := map[string]any{}
	var pages []any
	list, _ := got["pages"].([]any)
	for i, p := range list {
		pm, _ := p.(map[string]any)
		var lines []string
		for _, ln := range tx.Pages[i].Lines {
			lines = append(lines, ln.Text)
		}
		pages = append(pages, map[string]any{"width": pm["width"], "height": pm["height"], "rotate": pm["rotate"], "text": strings.Join(lines, "\n")})
	}
	ims := ops.ExtractImages(data, pw, l, ops.ImagesOptions{IgnorePermissions: true})
	for _, im := range ims.Images {
		pm, _ := pages[im.Page-1].(map[string]any)
		list, _ := pm["images"].([]any)
		pm["images"] = append(list, map[string]any{"x0": im.Box.X0, "y0": im.Box.Y0, "x1": im.Box.X1, "y1": im.Box.Y1})
	}
	out["pages"] = pages
	// Annotations other than links, which links describes (contract/openapi.yaml readAnnotations).
	var annots []any
	for _, an := range ops.ReadAnnotations(data, pw, l, "").Annotations {
		if an.Type == "Link" {
			continue
		}
		b, err := an.MarshalJSON()
		if err != nil {
			return nil, err
		}
		var m map[string]any
		if err := casejson.Decode(b, &m); err != nil {
			return nil, err
		}
		annots = append(annots, m)
	}
	if len(annots) > 0 {
		out["annotations"] = annots
	}
	for _, k := range []string{"bookmarks", "links", "attachments", "fields"} {
		if v, ok := got[k].([]any); ok && len(v) > 0 {
			out[k] = v
		}
	}
	if m, ok := got["metadata"].(map[string]any); ok && (len(m) > 1 || m["xmp"] == true) {
		out["metadata"] = m
	}
	if e, ok := got["encryption"]; ok {
		out["encryption"] = e
	}
	return out, nil
}

// passwords are the passwords a case's params give for the files the Gear writes (https://github.com/ZhijieGears/pdf/blob/main/README.md).
func passwords(c map[string]any) []string {
	p, _ := c["params"].(map[string]any)
	if r, ok := c["request"].(map[string]any); ok {
		p = r
	}
	var out []string
	for _, k := range []string{"owner_password", "user_password"} {
		if s, ok := p[k].(string); ok {
			out = append(out, s)
		}
	}
	return out
}

func item(c map[string]any, keys []string) any {
	if len(keys) == 1 && !strings.Contains(keys[0], ":") {
		return c[keys[0]]
	}
	m := map[string]any{}
	for _, k := range keys {
		from, to, ok := strings.Cut(k, ":")
		if !ok {
			to = from
		}
		if v, ok := c[from]; ok {
			m[to] = v
		}
	}
	return m
}

func TestItemTakesTheBatchFields(t *testing.T) {
	c := map[string]any{"a": 1.0, "a_text": "x", "b": true, "params": map[string]any{}}
	for _, k := range []struct {
		keys []string
		want any
	}{
		{[]string{"a"}, 1.0},
		{[]string{"a_text:a"}, map[string]any{"a": "x"}},
		{[]string{"a_text:a", "b"}, map[string]any{"a": "x", "b": true}},
		{[]string{"a_text:a", "missing"}, map[string]any{"a": "x"}},
	} {
		if got := item(c, k.keys); !reflect.DeepEqual(got, k.want) {
			t.Errorf("item(%v) = %v, want %v", k.keys, got, k.want)
		}
	}
}

func TestCaseFilesKeepNumberText(t *testing.T) {
	path := filepath.Join(t.TempDir(), "op.json")
	if err := os.WriteFile(path, []byte(`{"operation": "op", "cases": [{"a": 1.10, "b": "1.10"}]}`), 0o600); err != nil {
		t.Fatal(err)
	}
	f := readCases(t, path)
	if want := []map[string]any{{"a": json.Number("1.10"), "b": "1.10"}}; f.Operation != "op" || !reflect.DeepEqual(f.Cases, want) {
		t.Errorf("got %#v", f)
	}
}

type caseFile struct {
	Operation string           `json:"operation"`
	Echo      []string         `json:"echo"`
	Cases     []map[string]any `json:"cases"`
}

func readCases(t *testing.T, path string) caseFile {
	t.Helper()
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var f caseFile
	if err := casejson.Decode(raw, &f); err != nil {
		t.Fatalf("%s: %v", path, err)
	}
	for i, c := range f.Cases {
		f.Cases[i] = casejson.ForBuild(c)
	}
	return f
}

func post(url string, body any) (int, string, []byte, error) {
	b, _ := json.Marshal(body)
	resp, err := http.Post(url, "application/json", bytes.NewReader(b))
	if err != nil {
		return 0, "", nil, err
	}
	defer func() { _ = resp.Body.Close() }()
	out, err := io.ReadAll(resp.Body)
	return resp.StatusCode, resp.Header.Get("Content-Type"), out, err
}

func TestManifestListsEveryOperation(t *testing.T) {
	if !strings.Contains(string(Manifest), "name: pdf\n") {
		t.Fatalf("manifest: %s", Manifest)
	}
	for op := range paths(t) {
		if !strings.Contains(string(Manifest), "  "+op+":") {
			t.Errorf("gear.yaml does not list %s", op)
		}
	}
}

func TestServes(t *testing.T) {
	dir := dataDir(t)
	if len(paths(t)) == 0 {
		if _, err := Open(dir, gearkit.Config{}); err == nil {
			t.Fatal("the Gear starts without any operation in its contract")
		}
		return
	}
	s := serverWith(t, dir, gearkit.Config{})
	resp, err := http.Get(s.URL + "/manifest")
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = resp.Body.Close() }()
	if b, _ := io.ReadAll(resp.Body); !bytes.Equal(b, Manifest) {
		t.Errorf("manifest: %s", b)
	}
	code, _, body, err := post(s.URL+"/nope", map[string]any{})
	if err != nil || code != http.StatusNotFound || !strings.Contains(string(body), gearkit.CodeNotFound) {
		t.Errorf("unknown path: %d %s %v", code, body, err)
	}
}

func caseFiles(t *testing.T) (map[string]string, []string) {
	t.Helper()
	paths := paths(t)
	files, _ := filepath.Glob(filepath.Join("tests", "cases", "*.json"))
	if len(files) != len(paths) {
		t.Fatalf("%d case files for %d operations", len(files), len(paths))
	}
	return paths, files
}

// Every case runs with every unit loaded at start-up, the default (launchpad docs/platform/performance.md section 2).
func TestCasesOverHTTP(t *testing.T) {
	paths, files := caseFiles(t)
	if len(files) == 0 {
		return
	}
	s := serverWith(t, dataDir(t), gearkit.Config{})
	for _, path := range files {
		for _, p := range caseProblems(s, paths, readCases(t, path), limits(t, paths)) {
			t.Error(p)
		}
	}
}

// unitCase names, for every load unit New registers, one case that uses it: the file in tests/cases and the case's
// note (launchpad docs/platform/performance.md section 2: one case per unit).
var unitCase = map[string]struct{ file, note string }{
	"liberation":   {"convertPdfA.json", "the bad file to PDF/A-2b: nothing left"},
	"hayro":        {"render.json", "both pages at 72 dpi"},
	"noto-sans-sc": {"stamp.json", "a Chinese watermark in two lines on pages 1 and 2"},
	"adobe-cmaps":  {"extractText.json", "the predefined CMap GBK-EUC-H, no ToUnicode"},
}

// In the lazy mode each unit loads on its first use, and several requests using it first at once are safe
// (launchpad docs/platform/performance.md section 2); gearcheck -race runs this under the race detector in CI.
func TestLazyUnitsLoadOnFirstUse(t *testing.T) {
	paths, _ := caseFiles(t)
	dir := dataDir(t)
	lazy := gearkit.LoadModes()["lazy"]
	_, units, err := New(dir, lazy)
	if len(paths) == 0 {
		return
	}
	if err != nil {
		t.Fatal(err)
	}
	for _, u := range units.Names() {
		if _, ok := unitCase[u]; !ok {
			t.Errorf("load unit %s has no case in unitCase", u)
		}
	}
	for u, c := range unitCase {
		if !slices.Contains(units.Names(), u) {
			t.Errorf("unitCase names %s, which is not a load unit", u)
			continue
		}
		f := readCases(t, filepath.Join("tests", "cases", c.file))
		f.Cases = slices.DeleteFunc(f.Cases, func(k map[string]any) bool { return k["note"] != c.note })
		if len(f.Cases) == 0 {
			t.Errorf("unit %s: no case noted %q in %s", u, c.note, c.file)
			continue
		}
		lim := limits(t, paths)
		t.Run(u, func(t *testing.T) {
			for _, p := range caseProblems(serverWith(t, dir, lazy), paths, f, lim) {
				t.Error(p)
			}
			s := serverWith(t, dir, lazy)
			var wg sync.WaitGroup
			problems := make([][]string, 8)
			for i := range problems {
				wg.Go(func() { problems[i] = caseProblems(s, paths, f, lim) })
			}
			wg.Wait()
			for _, p := range slices.Concat(problems...) {
				t.Error("concurrent first use: " + p)
			}
		})
	}
}

func limits(t *testing.T, paths map[string]string) map[string]int {
	t.Helper()
	out := map[string]int{}
	for op, path := range paths {
		if in := batch[op]; in.field != "" {
			out[op] = maxItems(t, path, in.field)
		}
	}
	return out
}

func caseProblems(s *httptest.Server, paths map[string]string, f caseFile, limits map[string]int) []string {
	in, ok := batch[f.Operation]
	if !ok {
		return []string{fmt.Sprintf("no batch field for %s", f.Operation)}
	}
	if in.field == "" {
		var out []string
		for _, c := range f.Cases {
			code, _, body, err := post(s.URL+paths[f.Operation], c["request"])
			var got map[string]any
			if err != nil || code != http.StatusOK || casejson.Decode(body, &got) != nil {
				out = append(out, fmt.Sprintf("%s: status %d %s %v", f.Operation, code, body, err))
				continue
			}
			if err := described(got, passwords(c)); err != nil {
				out = append(out, fmt.Sprintf("%s %v: %v", f.Operation, c["note"], err))
				continue
			}
			if !casejson.Matches(got, c, nil, f.Echo) {
				out = append(out, fmt.Sprintf("%s %v:\n got  %v\n want %v", f.Operation, c["note"], got, casejson.Expected(c, nil, f.Echo)))
			}
		}
		return out
	}
	batches := map[string][]map[string]any{}
	var order []string
	for _, c := range f.Cases {
		key, _ := json.Marshal(c["params"])
		if _, ok := batches[string(key)]; !ok {
			order = append(order, string(key))
		}
		batches[string(key)] = append(batches[string(key)], c)
	}
	var out []string
	for _, key := range order {
		for cases := range slices.Chunk(batches[key], limits[f.Operation]) {
			out = append(out, batchProblems(s, paths[f.Operation], f, key, in.field, in.item, cases)...)
		}
	}
	return out
}

func batchProblems(s *httptest.Server, path string, f caseFile, key, field string, keys []string, cases []map[string]any) []string {
	req := map[string]any{}
	if p, ok := cases[0]["params"].(map[string]any); ok {
		maps.Copy(req, p)
	}
	items := []any{}
	for _, c := range cases {
		items = append(items, item(c, keys))
	}
	req[field] = items
	code, _, body, err := post(s.URL+path, req)
	if err != nil || code != http.StatusOK {
		return []string{fmt.Sprintf("%s: status %d %s %v", f.Operation, code, body, err)}
	}
	var got struct{ Results []map[string]any }
	if err := casejson.Decode(body, &got); err != nil {
		return []string{fmt.Sprintf("%s: %v", f.Operation, err)}
	}
	if len(got.Results) != len(cases) {
		return []string{fmt.Sprintf("%s %s: %d results for %d cases", f.Operation, key, len(got.Results), len(cases))}
	}
	var out []string
	for i, c := range cases {
		if err := described(got.Results[i], passwords(c)); err != nil {
			out = append(out, fmt.Sprintf("%s %v: %v", f.Operation, c["note"], err))
			continue
		}
		if !casejson.Matches(got.Results[i], c, keys, f.Echo) {
			out = append(out, fmt.Sprintf("%s %v %v:\n got  %v\n want %v", f.Operation, c["note"], c["params"], got.Results[i], casejson.Expected(c, keys, f.Echo)))
		}
	}
	return out
}

// Each case says where its expected values come from (launchpad docs/platform/gears.md section 2.4): source is an
// https URL of the outside source, or reference when the reference implementation in tests/make or the vectors
// in tests/sources gave them. Fields the implementation echoes are listed in the file's echo and not compared.
func TestCaseSources(t *testing.T) {
	_, files := caseFiles(t)
	_, errMake := os.Stat(filepath.Join("tests", "make"))
	_, errSources := os.Stat(filepath.Join("tests", "sources"))
	for _, path := range files {
		f := readCases(t, path)
		for i, c := range f.Cases {
			switch src, _ := c["source"].(string); {
			case strings.HasPrefix(src, "https://"):
			case src == "reference" && (errMake == nil || errSources == nil):
			case src == "reference":
				t.Errorf("%s case %d (%v): source reference, but there is no tests/make or tests/sources", path, i, c["note"])
			default:
				t.Errorf("%s case %d (%v): source %q is neither an https URL nor reference", path, i, c["note"], c["source"])
			}
		}
	}
}

// A generator in tests/make writes the case files it makes into the directory it is given, under the names they
// have in tests/; they must equal the committed ones. It never calls the implementation under test (launchpad
// docs/platform/gears.md section 2.4), which would write the implementation's output back as expected values.
func TestGeneratedCasesAreCurrent(t *testing.T) {
	if _, err := os.Stat(filepath.Join("tests", "make")); os.IsNotExist(err) {
		return
	}
	deps, err := exec.Command("go", "list", "-deps", "-test=false", "./tests/make").Output()
	if err != nil {
		t.Fatalf("go list ./tests/make: %v", err)
	}
	const module = "github.com/ZhijieGears/pdf"
	for _, d := range strings.Fields(string(deps)) {
		if d == module || (strings.HasPrefix(d, module+"/") && !strings.HasPrefix(d, module+"/tests/make") && d != module+"/internal/casejson") {
			t.Errorf("tests/make imports %s: generators do not call the implementation under test", d)
		}
	}
	out := t.TempDir()
	if b, err := exec.Command("go", "run", "./tests/make", out).CombinedOutput(); err != nil {
		t.Fatalf("go run ./tests/make: %v\n%s", err, b)
	}
	made := 0
	err = filepath.WalkDir(out, func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		rel, _ := filepath.Rel(out, path)
		made++
		want, err := os.ReadFile(filepath.Join("tests", rel))
		got, _ := os.ReadFile(path)
		if err != nil || !bytes.Equal(got, want) {
			t.Errorf("tests/%s differs from what tests/make writes (%v): run go run ./tests/make tests and commit", rel, err)
		}
		return nil
	})
	if err != nil || made == 0 {
		t.Errorf("tests/make wrote no files: %v", err)
	}
}

func maxItems(t *testing.T, path, field string) int {
	t.Helper()
	b, err := os.ReadFile(filepath.Join("contract", "openapi.yaml"))
	if err != nil {
		t.Fatal(err)
	}
	var doc map[string]any
	if err := yaml.Unmarshal(b, &doc); err != nil {
		t.Fatal(err)
	}
	at := func(v any, keys ...string) any {
		for _, k := range keys {
			m, _ := v.(map[string]any)
			v = m[k]
			if r, _ := v.(map[string]any); r != nil {
				if ref, ok := r["$ref"].(string); ok {
					v = doc
					for _, part := range strings.Split(strings.TrimPrefix(ref, "#/"), "/") {
						m, _ := v.(map[string]any)
						v = m[part]
					}
				}
			}
		}
		return v
	}
	n, ok := at(doc, "paths", path, "post", "requestBody", "content", "application/json", "schema", "properties", field, "maxItems").(int)
	if !ok {
		return math.MaxInt
	}
	return n
}

var rejected = []struct {
	name, path string
	body       any
}{
	{"no files", "/structure", map[string]any{}},
	{"empty batch", "/text", map[string]any{"files": []any{}}},
	{"too many files", "/text", map[string]any{"files": make([]map[string]any, 11)}},
	{"file not base64", "/structure", map[string]any{"files": []any{map[string]any{"file": "%%%"}}}},
	{"bad page selection", "/text", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "pages": "1-"}},
	{"reversed page range", "/images", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "pages": "3-1"}},
	{"blank with file", "/pages", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "documents": []any{map[string]any{"pages": []any{map[string]any{"file": 0, "blank": map[string]any{"width": 10, "height": 10}}}}}}},
	{"file index past the files", "/pages", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "documents": []any{map[string]any{"pages": []any{map[string]any{"file": 1}}}}}},
	{"empty crop", "/pages", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "documents": []any{map[string]any{"pages": []any{map[string]any{"file": 0, "crop": map[string]any{"x0": 5, "y0": 5, "x1": 5, "y1": 9}}}}}}},
	{"same passwords", "/encrypt", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "owner_password": "a", "user_password": "a"}},
	{"no owner password", "/encrypt", map[string]any{"files": []any{map[string]any{"file": "UEs="}}}},
	{"stamp text outside WinAnsiEncoding", "/stamp", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "stamps": []any{map[string]any{"text": "机密"}}}},
	{"stamp text the font lacks", "/stamp", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "stamps": []any{map[string]any{"text": "\U0001F600", "font": "noto_sans_sc"}}}},
	{"stamp with text and image", "/stamp", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "stamps": []any{map[string]any{"text": "a", "image": "UEs="}}}},
	{"stamp colour not #RRGGBB", "/stamp", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "stamps": []any{map[string]any{"text": "a", "color": "red"}}}},
	{"sanitize unknown kind", "/sanitize", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "remove": []string{"macros"}}},
	{"remove-hidden nothing to remove", "/remove-hidden", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "remove": []string{}}},
	{"nothing to stamp", "/stamp", map[string]any{"files": []any{map[string]any{"file": "UEs="}}}},
	{"nothing to annotate", "/annotate", map[string]any{"files": []any{map[string]any{"file": "UEs="}}}},
	{"a link with neither uri nor target", "/annotate", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "add": []any{map[string]any{"page": 1, "type": "link", "box": map[string]any{"x0": 1, "y0": 1, "x1": 2, "y1": 2}}}}},
	{"quads on a square", "/annotate", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "add": []any{map[string]any{"page": 1, "type": "square", "box": map[string]any{"x0": 1, "y0": 1, "x1": 2, "y1": 2}, "quads": []any{map[string]any{"x0": 1, "y0": 1, "x1": 2, "y1": 2}}}}}},
	{"an empty annotation box", "/annotate", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "add": []any{map[string]any{"page": 1, "type": "square", "box": map[string]any{"x0": 2, "y0": 1, "x1": 2, "y1": 2}}}}},
	{"free text outside WinAnsiEncoding in Helvetica", "/annotate", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "add": []any{map[string]any{"page": 1, "type": "free_text", "contents": "同意", "box": map[string]any{"x0": 1, "y0": 1, "x1": 2, "y1": 2}}}}},
	{"a radio button with a box", "/form/fields", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "fields": []any{map[string]any{"name": "r", "type": "radio", "page": 1, "box": map[string]any{"x0": 1, "y0": 1, "x1": 2, "y1": 2}, "options": []string{"a"}, "boxes": []any{map[string]any{"x0": 1, "y0": 1, "x1": 2, "y1": 2}}}}}},
	{"a field name with a dot", "/form/fields", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "fields": []any{map[string]any{"name": "a.b", "type": "text", "page": 1, "box": map[string]any{"x0": 1, "y0": 1, "x1": 2, "y1": 2}}}}},
	{"a push button", "/form/fields", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "fields": []any{map[string]any{"name": "b", "type": "button", "page": 1, "box": map[string]any{"x0": 1, "y0": 1, "x1": 2, "y1": 2}}}}},
	{"a combo box value not among its options", "/form/fields", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "fields": []any{map[string]any{"name": "c", "type": "combo", "page": 1, "options": []string{"x"}, "value": "y", "box": map[string]any{"x0": 1, "y0": 1, "x1": 2, "y1": 2}}}}},
	{"a fill value no font has", "/form/fill", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "values": []any{map[string]any{"name": "a", "value": "\U0001F600"}}}},
	{"compare without b", "/compare", map[string]any{"a": map[string]any{"file": "UEs="}}},
	{"render a bad page selection", "/render", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "pages": "0"}},
	{"remove widgets", "/annotate", map[string]any{"files": []any{map[string]any{"file": "UEs="}}, "remove": []string{"Widget"}}},
}

func TestRejectedRequests(t *testing.T) {
	server := sync.OnceValue(func() *httptest.Server { return serverWith(t, dataDir(t), gearkit.Config{}) })
	for _, c := range rejected {
		code, ct, body, err := post(server().URL+c.path, c.body)
		var p map[string]any
		_ = json.Unmarshal(body, &p)
		if err != nil || code != http.StatusBadRequest || ct != "application/problem+json" || p["code"] != gearkit.CodeInvalidRequest || p["retryable"] != false {
			t.Errorf("%s: %d %s %s", c.name, code, ct, body)
		}
	}
}

// A font that needs the raw file adobe-cmaps fails the request with data_missing when it is not installed
// (contract/openapi.yaml extractText); files that do not need it are read as usual.
func TestTextWithoutAdobeCMaps(t *testing.T) {
	s := serverWith(t, t.TempDir(), gearkit.Config{})
	f := readCases(t, filepath.Join("tests", "cases", "extractText.json"))
	for _, c := range f.Cases {
		note, _ := c["note"].(string)
		code, _, body, err := post(s.URL+"/text", map[string]any{"files": []any{c["input"]}})
		var p map[string]any
		_ = json.Unmarshal(body, &p)
		needs := unitCase["adobe-cmaps"].note == note || strings.Contains(note, "the collection maps")
		switch {
		case err != nil:
			t.Fatal(err)
		case needs && (code == http.StatusOK || p["code"] != gearkit.CodeDataMissing):
			t.Errorf("%s: %d %s, want data_missing", note, code, body)
		case !needs && code != http.StatusOK:
			t.Errorf("%s: %d %s", note, code, body)
		}
	}
}

// The values of each x-extensible-enum are constants in ops, since ogen generates none for them (launchpad
// docs/platform/gears.md section 2.2); they must be the contract's.
func TestExtensibleEnums(t *testing.T) {
	b, err := os.ReadFile(filepath.Join("contract", "openapi.yaml"))
	if err != nil {
		t.Fatal(err)
	}
	var doc struct {
		Components struct {
			Schemas map[string]struct {
				Enum []string `yaml:"x-extensible-enum"`
			}
		}
	}
	if err := yaml.Unmarshal(b, &doc); err != nil {
		t.Fatal(err)
	}
	strs := func(v any) []string {
		var out []string
		rv := reflect.ValueOf(v)
		for i := range rv.Len() {
			out = append(out, rv.Index(i).String())
		}
		return out
	}
	for schema, values := range map[string][]string{
		"FileProblem": strs(ops.Problems), "FontMapping": strs(ops.FontMappings), "Repaired": strs(ops.Repairs),
	} {
		if want := doc.Components.Schemas[schema].Enum; !reflect.DeepEqual(values, want) {
			t.Errorf("%s: ops has %v, the contract %v", schema, values, want)
		}
	}
}

// Downsampling keeps every placement at or above max_dpi and shrinks the file (contract/openapi.yaml optimize):
// the case's 400 by 200 JPEG placed 100 by 50 pt is 288 dpi, so at 150 dpi it becomes 208 by 104 pixels.
func TestOptimizeDownsamplesToMaxDPI(t *testing.T) {
	f := readCases(t, filepath.Join("tests", "cases", "optimize.json"))
	in, _ := f.Cases[0]["input"].(map[string]any)
	file, _ := in["file"].(string)
	src, err := base64.StdEncoding.DecodeString(file)
	if err != nil {
		t.Fatal(err)
	}
	r := ops.Optimize(src, "", ops.DefaultLimits(), ops.OptimizeOptions{MaxDPI: 150, JPEGQuality: 75, Dedupe: true})
	if len(r.Problems) > 0 || len(r.File) >= len(src) {
		t.Fatalf("problems %v, %d bytes from %d", r.Problems, len(r.File), len(src))
	}
	ims := ops.ExtractImages(r.File, "", ops.DefaultLimits(), ops.ImagesOptions{})
	if len(ims.Images) != 2 || ims.Images[0].Width != 208 || ims.Images[0].Height != 104 || ims.Images[1].Width != 300 {
		t.Errorf("images %+v", ims.Images)
	}
}

// pdfplumber 0.11.11 finds the same tables, cells and texts in the inputs of the extractTables cases (its output in
// tests/sources/pdfplumber-tables.json, made by tests/sources/pdfplumber-tables.py; launchpad docs/platform/gears.md
// section 2.4).
func TestTablesAgreeWithPdfplumber(t *testing.T) {
	b, err := os.ReadFile(filepath.Join("tests", "sources", "pdfplumber-tables.json"))
	if err != nil {
		t.Fatal(err)
	}
	var ref struct {
		Entries []struct {
			Note   string
			Tables []struct {
				Page  int
				Box   []float64
				Cells []struct {
					Text string
					Box  []float64
				}
			}
		}
	}
	if err := json.Unmarshal(b, &ref); err != nil {
		t.Fatal(err)
	}
	f := readCases(t, filepath.Join("tests", "cases", "extractTables.json"))
	for _, e := range ref.Entries {
		i := slices.IndexFunc(f.Cases, func(c map[string]any) bool { return c["note"] == e.Note })
		if i < 0 {
			t.Fatalf("no case %q", e.Note)
		}
		in, _ := f.Cases[i]["input"].(map[string]any)
		file, _ := in["file"].(string)
		src, _ := base64.StdEncoding.DecodeString(file)
		params, _ := f.Cases[i]["params"].(map[string]any)
		sel, _ := params["pages"].(string)
		r, err := ops.ExtractTables(src, "", ops.DefaultLimits(), ops.TextOptions{Pages: sel})
		if err != nil {
			t.Fatal(err)
		}
		var got []string
		for _, g := range r.Document.Value.Elements {
			for _, tb := range g.Children {
				got = append(got, fmt.Sprintf("table p%d %v", tb.Page, []float64{tb.Box.X0, tb.Box.Y0, tb.Box.X1, tb.Box.Y1}))
				for _, row := range tb.Children {
					for _, c := range row.Children {
						got = append(got, fmt.Sprintf("cell %q %v", c.Text, []float64{c.Box.X0, c.Box.Y0, c.Box.X1, c.Box.Y1}))
					}
				}
			}
		}
		var want []string
		for _, tb := range e.Tables {
			want = append(want, fmt.Sprintf("table p%d %v", tb.Page, tb.Box))
			for _, c := range tb.Cells {
				want = append(want, fmt.Sprintf("cell %q %v", c.Text, c.Box))
			}
		}
		if !slices.Equal(got, want) {
			t.Errorf("%s:\n got  %v\n want %v", e.Note, got, want)
		}
	}
}

// convertPdfA tags each text object (ISO 32000-1 14.7): a structure tree with a P element per text object, the
// file marked; part 1 is written as PDF 1.4 (ISO 19005-1 5).
func TestConvertPdfATagsAndVersions(t *testing.T) {
	f := readCases(t, filepath.Join("tests", "cases", "convertPdfA.json"))
	in, _ := f.Cases[0]["input"].(map[string]any)
	file, _ := in["file"].(string)
	src, _ := base64.StdEncoding.DecodeString(file)
	g, _, err := New(dataDir(t), gearkit.Config{})
	if err != nil {
		t.Fatal(err)
	}
	for _, part := range []int{1, 2} {
		r, err := ops.ConvertPDFA(src, "", ops.DefaultLimits(), ops.PDFAConvertOptions{Part: part, Tagged: true, Lang: "en"}, g.liberation)
		if err != nil || len(r.Problems) > 0 {
			t.Fatalf("part %d: %v %v", part, err, r.Problems)
		}
		d, p := ops.Open(r.File, "", ops.DefaultLimits())
		if p != "" {
			t.Fatal(p)
		}
		if lang, _ := d.Text(d.Catalog()["Lang"]); lang != "en" {
			t.Errorf("part %d: Lang %q", part, lang)
		}
		if root := d.Dict(d.Catalog()["StructTreeRoot"]); root == nil || d.Dict(d.Catalog()["MarkInfo"]) == nil {
			t.Errorf("part %d: not tagged", part)
		}
		if part == 1 && !bytes.HasPrefix(r.File, []byte("%PDF-1.4")) {
			t.Errorf("part 1 written as %q", r.File[:8])
		}
	}
}
