#!/usr/bin/env bash
set -euo pipefail

if ! command -v glslc >/dev/null 2>&1; then
    echo "Error: glslc not found. Install the Vulkan SDK or shaderc tools first." >&2
    exit 1
fi

cd "$(dirname "$0")"

shopt -s nullglob
shaders=(shaders/*.vert shaders/*.frag)
if [ ${#shaders[@]} -eq 0 ]; then
    echo "Error: no .vert or .frag shaders found in shaders/." >&2
    exit 1
fi

for shader in "${shaders[@]}"; do
    out="${shader}.spv"
    echo "Compiling $shader -> $out"
    glslc "$shader" -o "$out"
done
