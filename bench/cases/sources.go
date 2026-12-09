package cases

// Every part with candidates to compare reads the cases of its operation (tests/cases) (contract/openapi.yaml).
func init() {
	Sources["文本与坐标提取"] = Source{File: "extractText.json"}
	Sources["结构读取"] = Source{File: "readStructure.json"}
}
