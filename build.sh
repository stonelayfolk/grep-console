#!/usr/bin/env sh
# Builds the Grep Console plugin for wasm32-wasip2 and copies the component
# next to plugin.toml, where OpenIDEA expects it (dist/plugin.wasm).
set -eu

cd "$(dirname "$0")"

# This repository keeps its crates.io mirror configuration in .cargo-home;
# an already exported CARGO_HOME wins so CI can point elsewhere.
: "${CARGO_HOME:=$(cd ../.. && pwd)/.cargo-home}"
export CARGO_HOME

cargo build --release --target wasm32-wasip2

mkdir -p dist
cp target/wasm32-wasip2/release/openidea_plugin_grep_console.wasm dist/plugin.wasm

echo "built: $(ls -l dist/plugin.wasm | awk '{ print $5 }') bytes"
