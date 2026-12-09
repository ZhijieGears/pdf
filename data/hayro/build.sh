#!/usr/bin/env bash
# build.sh OUT RUSTC_TAR CARGO_TAR RUST_STD_HOST_TAR RUST_STD_WASM_TAR CRATE… builds hayro.wasm, the page renderer, to
# OUT: data/hayro (hayro 0.10.0 behind src/lib.rs, Cargo.lock) compiled by Rust 1.99.1 for wasm32-wasip1, offline,
# from the .crate files of Cargo.lock. data/build runs it with the archives its recipe pins by sha256 (the toolchain
# from https://static.rust-lang.org/dist/, the crates from https://static.crates.io/crates/) and checks the result.
# The same script as chart's data/resvg/build.sh at its tag tried/resvg-wasm (github.com/ZhijieGears/chart).
set -euo pipefail
[[ $# -ge 6 ]] || { echo "usage: build.sh OUT RUSTC_TAR CARGO_TAR RUST_STD_HOST_TAR RUST_STD_WASM_TAR CRATE..." >&2; exit 2; }
here="$(cd "$(dirname "$0")" && pwd)"
out="$1"
work="$(mktemp -d "${TMPDIR:-/tmp}/hayrowasm.XXXXXX")"
trap 'rm -rf "$work"' EXIT

for t in "$2" "$3" "$4" "$5"; do
	mkdir "$work/x"
	tar -xJf "$t" -C "$work/x" --strip-components=1
	"$work/x/install.sh" --prefix="$work/rust" --disable-ldconfig >/dev/null
	rm -rf "$work/x"
done
shift 5

mkdir -p "$work/vendor" "$work/src/src" "$work/src/.cargo" "$work/home"
for c in "$@"; do
	name="$(tar -tzf "$c" | sed -n 1p | cut -d/ -f1)"
	tar -xzf "$c" -C "$work/vendor"
	sum="$(sha256sum "$c" | cut -d' ' -f1)"
	printf '{"files":{},"package":"%s"}' "$sum" >"$work/vendor/$name/.cargo-checksum.json"
done
cp "$here/Cargo.toml" "$here/Cargo.lock" "$work/src/"
cp "$here/src/lib.rs" "$work/src/src/"
cat >"$work/src/.cargo/config.toml" <<CONFIG
[source.crates-io]
replace-with = "vendored"
[source.vendored]
directory = "$work/vendor"
CONFIG

cd "$work/src"
CARGO_HOME="$work/home" PATH="$work/rust/bin:$PATH" RUSTUP_TOOLCHAIN= \
	RUSTFLAGS="--remap-path-prefix=$work=/hayro" CARGO_INCREMENTAL=0 \
	"$work/rust/bin/cargo" build --release --locked --offline --target wasm32-wasip1 --target-dir "$work/target" >&2
cp "$work/target/wasm32-wasip1/release/hayro_glue.wasm" "$out"
