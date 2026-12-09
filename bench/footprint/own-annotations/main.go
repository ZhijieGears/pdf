package main

import (
	"github.com/ZhijieGears/pdf/bench/adapt/own"
	"github.com/ZhijieGears/pdf/bench/footprint/measure"
)

func main() { measure.Run("注释读取与写入", own.PrepareAnnotations, own.RunAnnotations) }
