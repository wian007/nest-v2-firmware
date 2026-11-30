#!/usr/bin/env bash
# Build the theme preview for the theme maker page: WebAssembly plus its JavaScript glue, into
# tools/web-installer/preview/ (committed, so the site build needs no Rust).
#   nix develop -c tools/j49-theme-preview/build.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=$here/../web-installer/preview
cd "$here"
cargo build --release --target wasm32-unknown-unknown
# the glue program must have the version of the wasm-bindgen crate in Cargo.lock
want=$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/[^0-9.]/,""); print}' Cargo.lock)
bindgen="nix shell github:NixOS/nixpkgs/nixos-unstable#wasm-bindgen-cli -c wasm-bindgen"
have=$($bindgen --version | awk '{print $2}')
[ "$have" = "$want" ] || { echo "wasm-bindgen-cli $have, the crate is $want: they must be the same" >&2; exit 1; }
rm -rf "$out"
$bindgen --target web --no-typescript --out-dir "$out" target/wasm32-unknown-unknown/release/j49_theme_preview.wasm
ls -la "$out"
