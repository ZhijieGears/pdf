package main

import (
	"github.com/ZhijieGears/pdf/bench/adapt/own"
	"github.com/ZhijieGears/pdf/bench/footprint/measure"
)

func main() { measure.Run("结构读取", own.PrepareStructure, own.RunStructure) }
