#!/usr/bin/env bash
# Builds the web demo (Pulse's real panel in the browser, on the sample
# readings) into apps/pulse-web-demo/www/pkg: the wasm after `wasm-opt -Oz`
# and its JavaScript glue. Serve apps/pulse-web-demo/www with any static
# server; the page loads pkg/pulse_web_demo.js.
#
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <the wasm-bindgen in Cargo.lock>
#        wasm-opt from binaryen
set -euo pipefail
cd "$(dirname "$0")"

# A release bumps Pulse's own crates, which Cargo.lock records: a plain
# resolve brings those path entries up to date, and every other dependency
# stays as the committed lock has it.
cargo fetch --target wasm32-unknown-unknown
# Not stripped here: wasm-bindgen reads the wasm's feature section, and
# wasm-opt strips afterwards.
CARGO_PROFILE_RELEASE_STRIP=false \
  cargo build --release --locked --target wasm32-unknown-unknown

rm -rf www/pkg
wasm-bindgen --target web --no-typescript \
  --out-dir www/pkg \
  target/wasm32-unknown-unknown/release/pulse_web_demo.wasm

wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int \
  --strip-debug --strip-producers \
  -o www/pkg/pulse_web_demo_bg.opt.wasm \
  www/pkg/pulse_web_demo_bg.wasm
mv www/pkg/pulse_web_demo_bg.opt.wasm www/pkg/pulse_web_demo_bg.wasm
# The page's poster until the demo draws, and for good if it cannot run: the
# README's picture of the panel. A release packs the CI pictures instead.
cp ../../docs/media/pulse-window-light.png www/pkg/poster.png
ls -l www/pkg
