#!/usr/bin/env bash
# Spike: builds the web demo (Pulse's real panel in the browser) into
# apps/pulse-web-demo/www/pkg. Serve apps/pulse-web-demo/www with any static
# server; the page loads pkg/pulse_web_demo.js.
#
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <the wasm-bindgen in Cargo.lock>
#        cargo install wasm-opt   (optional, about a third smaller)
set -euo pipefail
cd "$(dirname "$0")/.."

# Not stripped here: wasm-bindgen reads the wasm's feature section, and
# wasm-opt strips afterwards.
CARGO_PROFILE_RELEASE_STRIP=false \
  cargo build --release --locked --target wasm32-unknown-unknown -p pulse-web-demo

wasm-bindgen --target web --no-typescript \
  --out-dir apps/pulse-web-demo/www/pkg \
  target/wasm32-unknown-unknown/release/pulse_web_demo.wasm

if command -v wasm-opt >/dev/null; then
  wasm-opt -Oz --strip-debug --strip-producers \
    -o apps/pulse-web-demo/www/pkg/pulse_web_demo_bg.opt.wasm \
    apps/pulse-web-demo/www/pkg/pulse_web_demo_bg.wasm
  mv apps/pulse-web-demo/www/pkg/pulse_web_demo_bg.opt.wasm \
    apps/pulse-web-demo/www/pkg/pulse_web_demo_bg.wasm
fi
ls -l apps/pulse-web-demo/www/pkg
