#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

if ! command -v cmake >/dev/null 2>&1; then
    echo "Error: cmake not found. Jolt Physics is built from source with CMake." >&2
    echo "Install CMake 3.31.x (or a version accepted by Jolt) and put it on PATH." >&2
    exit 1
fi

./build_shaders.sh
cargo build --release

dest="dist/rage-linux-wayland"
rm -rf "$dest"
mkdir -p "$dest/shaders" "$dest/assets"

cp target/release/rage "$dest/rage"
cp shaders/*.spv "$dest/shaders/"
cp -R assets/. "$dest/assets/"
cp THIRD_PARTY_LICENSES.txt "$dest/THIRD_PARTY_LICENSES.txt"

echo "Packaged release into $dest"
