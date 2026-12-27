# Toolchain file for CPUs that support SSE4.1/SSE4.2 but not AVX.
# Usage: JOLTC_PREBUILT=off CMAKE_TOOLCHAIN_FILE=$PWD/cmake/jolt-no-avx.cmake cargo build
# Jolt's default native build enables AVX/AVX2 and would crash with SIGILL on
# such CPUs. These cache entries match the x86-64-v2 instruction set.
set(USE_AVX OFF CACHE BOOL "" FORCE)
set(USE_AVX2 OFF CACHE BOOL "" FORCE)
set(USE_AVX512 OFF CACHE BOOL "" FORCE)
set(USE_FMADD OFF CACHE BOOL "" FORCE)
set(USE_F16C OFF CACHE BOOL "" FORCE)
set(USE_LZCNT OFF CACHE BOOL "" FORCE)
set(USE_TZCNT OFF CACHE BOOL "" FORCE)
set(USE_SSE4_1 ON CACHE BOOL "" FORCE)
set(USE_SSE4_2 ON CACHE BOOL "" FORCE)
