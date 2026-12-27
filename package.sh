#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

./build_shaders.sh
cargo build --release

dest="dist/rage-linux-wayland"
rm -rf "$dest"
mkdir -p "$dest/shaders" "$dest/assets"

cp target/release/rage "$dest/rage"
cp shaders/*.spv "$dest/shaders/"
cp -R assets/. "$dest/assets/"

echo "Packaged release into $dest"
