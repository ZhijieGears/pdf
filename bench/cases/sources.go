package cases

import (
	"os"
	"path/filepath"
	"runtime"

	"github.com/ZhijieGears/pdf/internal/casejson"
)

// Every part with candidates to compare reads the cases of its operation (tests/cases) (contract/openapi.yaml);
// the annotations part reads those of readAnnotations and of annotate.
func init() {
	Sources["文本与坐标提取"] = Source{File: "extractText.json"}
	Sources["结构读取"] = Source{File: "readStructure.json"}
	Sources["表单填写与扁平化"] = Source{File: "fillForm.json"}
	Sources["注释读取与写入"] = Source{File: "readAnnotations.json", Generate: func() []map[string]any { return fileCases("annotate.json") }}
	Sources["PDF 表单生成"] = Source{File: "addFields.json"}
}

// fileCases reads the cases of another file of tests/cases, found from this source file's place in the module (contract/openapi.yaml).
func fileCases(name string) []map[string]any {
	_, here, _, _ := runtime.Caller(0)
	b, err := os.ReadFile(filepath.Join(filepath.Dir(here), "..", "..", "tests", "cases", name))
	if err != nil {
		panic(err)
	}
	var f struct {
		Cases []map[string]any `json:"cases"`
	}
	if err := casejson.Decode(b, &f); err != nil {
		panic(err)
	}
	out := make([]map[string]any, len(f.Cases))
	for i, c := range f.Cases {
		out[i] = casejson.ForBuild(c)
	}
	return out
}
