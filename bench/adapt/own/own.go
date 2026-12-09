// Package own runs the Gear's own implementation of each part (ops), as the Gear does (contract/openapi.yaml).
package own

import (
	"github.com/ZhijieGears/pdf/bench/adapt/casein"
	"github.com/ZhijieGears/pdf/ops"
)

type textInput struct {
	file casein.File
	opts ops.TextOptions
}

func PrepareText(c map[string]any) any {
	g, err := casein.Gear()
	if err != nil {
		panic(err)
	}
	o := casein.TextOptions(c)
	o.CMaps = g.CMaps
	return textInput{casein.Input(c), o}
}

func RunText(in any) any {
	t, _ := in.(textInput)
	r, err := ops.ExtractText(t.file.Bytes, t.file.Password, ops.DefaultLimits(), t.opts)
	if err != nil {
		panic(err)
	}
	return &r
}

type structureInput struct {
	file        casein.File
	attachments bool
}

func PrepareStructure(c map[string]any) any {
	return structureInput{casein.Input(c), casein.Param(c, "attachments", false)}
}

func RunStructure(in any) any {
	s, _ := in.(structureInput)
	r := ops.ReadStructure(s.file.Bytes, s.file.Password, ops.DefaultLimits(), s.attachments)
	return &r
}
