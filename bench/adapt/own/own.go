// Package own runs the Gear's own implementation of each part (ops), as the Gear does (contract/openapi.yaml).
package own

import (
	"context"

	"github.com/ZhijieGears/pdf/bench/adapt/casein"
	"github.com/ZhijieGears/pdf/gen"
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

// Forms, annotations and fields run through the Gear's handler, which checks the request as the Gear does before
// it writes (gear.go) (contract/openapi.yaml).

type fillInput struct{ req gen.FillRequest }

func PrepareFill(c map[string]any) any {
	var in fillInput
	casein.Request(c, &in.req)
	return in
}

func RunFill(in any) any {
	s, _ := in.(fillInput)
	g, err := casein.Gear()
	if err != nil {
		panic(err)
	}
	r, err := g.FillForm(context.Background(), &s.req)
	if err != nil {
		return err
	}
	return &r.Results[0]
}

type annotateInput struct {
	read *gen.AnnotationsRequest
	add  *gen.AnnotateRequest
}

// PrepareAnnotations takes a case of readAnnotations or of annotate (bench/cases: an annotate case has add or
// remove) (contract/openapi.yaml).
func PrepareAnnotations(c map[string]any) any {
	if casein.Annotates(c) {
		var req gen.AnnotateRequest
		casein.Request(c, &req)
		return annotateInput{add: &req}
	}
	var req gen.AnnotationsRequest
	casein.Request(c, &req)
	return annotateInput{read: &req}
}

func RunAnnotations(in any) any {
	s, _ := in.(annotateInput)
	g, err := casein.Gear()
	if err != nil {
		panic(err)
	}
	if s.read != nil {
		r, err := g.ReadAnnotations(context.Background(), s.read)
		if err != nil {
			return err
		}
		return &r.Results[0]
	}
	r, err := g.Annotate(context.Background(), s.add)
	if err != nil {
		return err
	}
	return &r.Results[0]
}

type fieldsInput struct{ req gen.AddFieldsRequest }

func PrepareFields(c map[string]any) any {
	var in fieldsInput
	casein.Request(c, &in.req)
	return in
}

func RunFields(in any) any {
	s, _ := in.(fieldsInput)
	g, err := casein.Gear()
	if err != nil {
		panic(err)
	}
	r, err := g.AddFields(context.Background(), &s.req)
	if err != nil {
		return err
	}
	return &r.Results[0]
}
