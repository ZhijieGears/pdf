package main

import (
	"github.com/ZhijieGears/pdf/bench/adapt/seehuhn"
	"github.com/ZhijieGears/pdf/bench/footprint/measure"
)

func main() { measure.Run("文本与坐标提取", seehuhn.PrepareText, seehuhn.RunText) }
