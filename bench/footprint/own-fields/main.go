package main

import (
	"github.com/ZhijieGears/pdf/bench/adapt/own"
	"github.com/ZhijieGears/pdf/bench/footprint/measure"
)

func main() { measure.Run("PDF 表单生成", own.PrepareFields, own.RunFields) }
