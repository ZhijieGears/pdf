package main

import (
	"github.com/ZhijieGears/pdf/bench/adapt/seehuhn"
	"github.com/ZhijieGears/pdf/bench/footprint/measure"
)

func main() { measure.Run("注释读取与写入", seehuhn.PrepareAnnotations, seehuhn.RunAnnotations) }
