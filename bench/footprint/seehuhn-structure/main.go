package main

import (
	"github.com/ZhijieGears/pdf/bench/adapt/seehuhn"
	"github.com/ZhijieGears/pdf/bench/footprint/measure"
)

func main() { measure.Run("结构读取", seehuhn.PrepareStructure, seehuhn.RunStructure) }
