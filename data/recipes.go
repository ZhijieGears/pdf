package data

import "github.com/ZhijieGears/gearkit/go/datapack/build"

// Recipes are the Gear's raw files (launchpad docs/platform/gears.md section 3.3). Each input is pinned by the
// sha256 of the file its URL served on 2026-12-09.
func Recipes() map[string]build.Recipe {
	return map[string]build.Recipe{
		"adobe-cmaps": {File: &build.File{
			Name: "adobe-cmaps.bin", Version: "20231115", License: "BSD-3-Clause",
			Attribution: "The CMaps of the Adobe-GB1, Adobe-CNS1, Adobe-Japan1 and Adobe-Korea1 character collections from Adobe's cmap-resources 20231115 (https://github.com/adobe-type-tools/cmap-resources, BSD-3-Clause; Copyright 1990-2023 Adobe), resolved and inverted by data/cmaps.go",
			Inputs: []build.Input{{
				Name: "cmap-resources", URL: "https://github.com/adobe-type-tools/cmap-resources/archive/refs/tags/20231115.tar.gz",
				SHA256: "a88c3beee8d2f139b47f9d7e932ec198be24991dd46fcaef2961b4b5ea855ea2",
			}},
			Build:  func(in map[string]string, out string) error { return buildCMaps(in["cmap-resources"], out) },
			SHA256: "9c9afe7fab3224f973d6258dabb8c54bd40bef592fc415534b8dc299ccf6c665",
		}},
		"noto-sans-sc": {File: &build.File{
			Name: "noto-sans-sc.tar", Version: "2.004", License: "OFL-1.1",
			Attribution: "Noto Sans SC 2.004, Regular: the weight 400 instance of NotoSansSC[wght].ttf (https://github.com/google/fonts/tree/2894aab31764f10f29c421bdfd2340d3b382d384/ofl/notosanssc, SIL Open Font License 1.1; Copyright 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'), made by data/fonts.go",
			Inputs: []build.Input{
				{Name: "font", URL: googleFonts + "NotoSansSC%5Bwght%5D.ttf", SHA256: "a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da"},
				{Name: "license", URL: googleFonts + "OFL.txt", SHA256: "1c05c68c34f9708415aada51f17e1b0092d2cea709bf4a94cd38114f9e73d7d9"},
			},
			Build:  buildNotoSansSC,
			SHA256: "ce768d89004ba79653c546ced8b1d8a892c4592ba8aa33846e3d820a84766b28",
		}},
	}
}

const googleFonts = "https://raw.githubusercontent.com/google/fonts/2894aab31764f10f29c421bdfd2340d3b382d384/ofl/notosanssc/"
