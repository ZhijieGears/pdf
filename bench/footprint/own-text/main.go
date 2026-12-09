package main

import (
	"github.com/ZhijieGears/pdf/bench/adapt/own"
	"github.com/ZhijieGears/pdf/bench/footprint/measure"
)

func main() { measure.Run("文本与坐标提取", own.PrepareText, own.RunText) }
