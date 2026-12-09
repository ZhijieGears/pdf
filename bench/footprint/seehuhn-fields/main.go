package main

import (
	"github.com/ZhijieGears/pdf/bench/adapt/seehuhn"
	"github.com/ZhijieGears/pdf/bench/footprint/measure"
)

func main() { measure.Run("PDF 表单生成", seehuhn.PrepareFields, seehuhn.RunFields) }
