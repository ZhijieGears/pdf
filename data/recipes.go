package data

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"

	"github.com/ZhijieGears/gearkit/go/datapack/build"
)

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
		"liberation": {File: &build.File{
			Name: "liberation.tar", Version: "2.1.5", License: "OFL-1.1",
			Attribution: "Liberation Sans, Serif and Mono 2.1.5 (https://github.com/liberationfonts/liberation-fonts, SIL Open Font License 1.1; Digitized data copyright (c) 2010 Google Corporation with Reserved Font Arimo, Tinos and Cousine; Copyright (c) 2012 Red Hat, Inc. with Reserved Font Name Liberation)",
			Inputs: []build.Input{{
				Name: "fonts", URL: "https://github.com/liberationfonts/liberation-fonts/files/7261482/liberation-fonts-ttf-2.1.5.tar.gz",
				SHA256: "7191c669bf38899f73a2094ed00f7b800553364f90e2637010a69c0e268f25d0",
			}},
			Build:  buildLiberation,
			SHA256: "3c6d7ca85d408008be1646eee1065657ca5c2a7296abcce613b12b9a03789f99",
		}},
		"hayro": {File: &build.File{
			Name: "hayro.wasm", Version: "0.10.0", License: "Apache-2.0 AND MIT AND BSD-3-Clause AND Zlib AND Unicode-3.0",
			Attribution: "hayro 0.10.0 (https://github.com/LaurenzV/hayro, Apache-2.0 OR MIT) behind data/hayro/src/lib.rs, with the crates of data/hayro/Cargo.lock (moxcms, pic-scale, pxfm, brotli and alloc-no-stdlib BSD-3-Clause, foldhash and zlib-rs Zlib, yoke and zerofrom Unicode-3.0, the rest MIT or Apache-2.0) and the Foxit fonts hayro-font 0.6.0 embeds (BSD-3-Clause, from PDFium), built for WebAssembly with Rust 1.99.1 by data/hayro/build.sh",
			Inputs:      append(rustToolchain(), crates()...),
			Build: func(inputs map[string]string, out string) error {
				args := []string{"data/hayro/build.sh", out, inputs["rustc"], inputs["cargo"], inputs["rust-std"], inputs["rust-std-wasm32-wasip1"]}
				for _, c := range crates() {
					args = append(args, inputs[c.Name])
				}
				cmd := exec.Command("bash", args...) //nolint:gosec // the recipe's script and the inputs gearkit fetched by sha256
				cmd.Stdout, cmd.Stderr = os.Stderr, os.Stderr
				return cmd.Run()
			},
			SHA256: "cb190ea863bb86f96aeafef5255d46516d5d578171a44d3676529f780636b78f",
		}},
	}
}

const rustDist = "https://static.rust-lang.org/dist/"

// rustToolchain is Rust 1.99.1 for each host and the standard library for wasm32-wasip1; sha256 as
// https://static.rust-lang.org/dist/ publishes them beside each archive (2026-12-05).
func rustToolchain() []build.Input {
	hosts := []struct{ platform, triple, rustc, cargo, std string }{
		{"linux/amd64", "x86_64-unknown-linux-gnu", "2ff05ff9c08a90861e7f6e4065b40a8b87463b4576186fd613871c3e37f2091f", "53f3521949404d595efb06a55c12c5658d4ed1c75566f33d3d514eaebe70bd8a", "109b074225bf5b9ea3820890876bfdf4ed161adbfaf94b2b4b5984c85ee5d958"},
		{"linux/arm64", "aarch64-unknown-linux-gnu", "acdcdfe09ae1f103aa9a2b7f88903a9588bc2e99288af10e6fbf5514e2e49f25", "5156832e0c1254e9b49a79edabdc6d4c35f32f8fc1cf3ca700f268ff96087ab0", "e25668477083d6a9ddb87b9beb9c00742225f38233ccb4bfba3afa7a07427f52"},
		{"darwin/amd64", "x86_64-apple-darwin", "203feef2c2165d7dda1f30ccf75590f72a6abc52ce259ed1c418de84a6887698", "6636dabcec164909d1c6eb9e2c596148787c84f7d3a02ff68a141569077f80b5", "484d5b88b424ddd29df196e1eb9420c8335bb5fac90a3c37140253345a8c65c4"},
		{"darwin/arm64", "aarch64-apple-darwin", "23948a0a9c162fd2952defb3fb0462c44e8fcfd1a4ab8a274a1e1bdb2cf810a3", "685e563d94db1f003ffa5f5831439eec02569b9950b69867953c8213269c1eaf", "fe79d6ab5a0321de26463999d8c112b8ad3eafbcbcf822d66a2300b45dde1031"},
	}
	in := []build.Input{{
		Name: "rust-std-wasm32-wasip1", URL: rustDist + "rust-std-1.99.1-wasm32-wasip1.tar.xz",
		SHA256: "d498fbff3fd032f2f5fabc299e5cbf7bc9d64abac6e389fc1a315b69821b48c4",
	}}
	for _, h := range hosts {
		in = append(in,
			build.Input{Name: "rustc", Platform: h.platform, URL: rustDist + "rustc-1.99.1-" + h.triple + ".tar.xz", SHA256: h.rustc},
			build.Input{Name: "cargo", Platform: h.platform, URL: rustDist + "cargo-1.99.1-" + h.triple + ".tar.xz", SHA256: h.cargo},
			build.Input{Name: "rust-std", Platform: h.platform, URL: rustDist + "rust-std-1.99.1-" + h.triple + ".tar.xz", SHA256: h.std},
		)
	}
	return in
}

// crates gives every crate data/hayro/Cargo.lock pins from crates.io, with the checksum Cargo records: the sha256 of
// the .crate file (https://doc.rust-lang.org/cargo/reference/registry-index.html).
func crates() []build.Input {
	b, err := os.ReadFile(filepath.Join("data", "hayro", "Cargo.lock"))
	if err != nil {
		return nil
	}
	var out []build.Input
	var name, version string
	for line := range strings.Lines(string(b)) {
		k, v, ok := strings.Cut(strings.TrimSpace(line), " = ")
		if !ok {
			continue
		}
		v = strings.Trim(v, `"`)
		switch k {
		case "name":
			name = v
		case "version":
			version = v
		case "checksum":
			out = append(out, build.Input{
				Name:   "crate-" + name + "-" + version,
				URL:    "https://static.crates.io/crates/" + name + "/" + name + "-" + version + ".crate",
				SHA256: v,
			})
		}
	}
	return out
}

const googleFonts = "https://raw.githubusercontent.com/google/fonts/2894aab31764f10f29c421bdfd2340d3b382d384/ofl/notosanssc/"
