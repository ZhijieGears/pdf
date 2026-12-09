package main

import (
	"os"

	gearkit "github.com/ZhijieGears/gearkit/go"

	"github.com/ZhijieGears/pdf"
)

var version = "dev"

func main() {
	os.Exit(gearkit.Main(gearkit.Gear{
		Name: "pdf", Version: version, Manifest: pdf.Manifest, Open: pdf.Open,
	}, os.Args[1:], os.Stdout, os.Stderr))
}
