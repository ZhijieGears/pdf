package compare

import (
	"encoding/json"
	"fmt"
	"slices"

	"github.com/ZhijieGears/devkit/go/bench"

	"github.com/ZhijieGears/pdf/bench/adapt/own"
	"github.com/ZhijieGears/pdf/bench/adapt/seehuhn"
	"github.com/ZhijieGears/pdf/bench/cases"
	"github.com/ZhijieGears/pdf/internal/casejson"
	"github.com/ZhijieGears/pdf/internal/describe"
)

const Own = "自己写"

type Candidate struct {
	Name      string
	Footprint string
	Prepare   func(c map[string]any) any
	Run       func(in any) any
}

func (c Candidate) Input(k map[string]any) any {
	if c.Prepare == nil {
		return k
	}
	return c.Prepare(k)
}

type Part struct {
	Name       string
	Input      []string
	Candidates []Candidate
	Check      func(got any, k map[string]any) bool
}

var Parts = []Part{
	{
		Name:  "文本与坐标提取",
		Input: []string{"input"},
		Candidates: []Candidate{
			{Name: Own, Footprint: "own-text", Prepare: own.PrepareText, Run: own.RunText},
			{Name: "seehuhn go-pdf", Footprint: "seehuhn-text", Prepare: seehuhn.PrepareText, Run: seehuhn.RunText},
		},
	},
	{
		Name:  "表单填写与扁平化",
		Input: []string{"input"},
		Candidates: []Candidate{
			{Name: Own, Prepare: own.PrepareFill, Run: own.RunFill},
			{Name: "seehuhn go-pdf", Prepare: seehuhn.PrepareFill, Run: seehuhn.RunFill},
		},
		Check: described,
	},
	{
		Name:  "注释读取与写入",
		Input: []string{"input"},
		Candidates: []Candidate{
			{Name: Own, Footprint: "own-annotations", Prepare: own.PrepareAnnotations, Run: own.RunAnnotations},
			{Name: "seehuhn go-pdf", Footprint: "seehuhn-annotations", Prepare: seehuhn.PrepareAnnotations, Run: seehuhn.RunAnnotations},
		},
		Check: described,
	},
	{
		Name:  "PDF 表单生成",
		Input: []string{"input"},
		Candidates: []Candidate{
			{Name: Own, Footprint: "own-fields", Prepare: own.PrepareFields, Run: own.RunFields},
			{Name: "seehuhn go-pdf", Footprint: "seehuhn-fields", Prepare: seehuhn.PrepareFields, Run: seehuhn.RunFields},
		},
		Check: described,
	},
	{
		Name:  "结构读取",
		Input: []string{"input"},
		Candidates: []Candidate{
			{Name: Own, Footprint: "own-structure", Prepare: own.PrepareStructure, Run: own.RunStructure},
			{Name: "seehuhn go-pdf", Footprint: "seehuhn-structure", Prepare: seehuhn.PrepareStructure, Run: seehuhn.RunStructure},
		},
	},
}

func Find(names []string) ([]Part, error) {
	if len(names) == 0 {
		return Parts, nil
	}
	var out []Part
	for _, n := range names {
		i := slices.IndexFunc(Parts, func(p Part) bool { return p.Name == n })
		if i < 0 {
			return nil, fmt.Errorf("no part named %q", n)
		}
		out = append(out, Parts[i])
	}
	return out, nil
}

func (p Part) Cases(root string) ([]map[string]any, []string, error) {
	src, err := cases.Of(p.Name)
	if err != nil {
		return nil, nil, err
	}
	return src.Read(p.Name, root)
}

func (p Part) BenchCandidates(cs []map[string]any) []bench.Candidate {
	var out []bench.Candidate
	for i, c := range p.Candidates {
		if c.Footprint == "" {
			continue
		}
		b := bench.Candidate{Index: i, Calls: make([]func(), len(cs))}
		for j, k := range cs {
			in := c.Input(k)
			b.Calls[j] = func() { c.Run(in) }
		}
		out = append(out, b)
	}
	return out
}

func (p Part) Passes(c Candidate, in any, k map[string]any, echo []string) (pass bool) {
	defer func() {
		if recover() != nil {
			pass = false
		}
	}()
	if p.Check != nil {
		return p.Check(c.Run(in), k)
	}
	return casejson.Matches(c.Run(in), k, p.Input, echo)
}

// described compares a result that holds a written file by what the Gear's readers find in the file
// (internal/describe), as gear_test.go does (contract/openapi.yaml).
func described(got any, k map[string]any) bool {
	b, err := json.Marshal(got)
	if err != nil {
		return false
	}
	var m map[string]any
	if err := casejson.Decode(b, &m); err != nil {
		return false
	}
	if err := describe.Results(m, describe.Passwords(k)); err != nil {
		return false
	}
	return casejson.Matches(m, k, []string{"input"}, nil)
}
