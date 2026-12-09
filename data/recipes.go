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
	}
}
