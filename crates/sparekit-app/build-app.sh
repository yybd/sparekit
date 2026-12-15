#!/bin/sh
# Build sparekit.app with the MCP server and the CLI inside it.
# Needs tauri-cli: cargo install tauri-cli --version '^2' --locked
set -eu
cd "$(dirname "$0")"
root=$(cd ../.. && pwd)
triple=$(rustc -vV | sed -n 's/^host: //p')
cargo build --release --manifest-path "$root/Cargo.toml" -p sparekit -p sparekit-mcp
mkdir -p binaries
for b in sparekit sparekit-mcp; do
  cp "$root/target/release/$b" "binaries/$b-$triple"
done
cargo tauri build --bundles app --config tauri.bundle.conf.json
echo "Built: $root/target/release/bundle/macos/sparekit.app"
