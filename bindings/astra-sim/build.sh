#!/bin/sh
# SPDX-License-Identifier: MIT
#
# build ASTRA-sim with margay as its network, at target/astra-sim-margay/astra-sim-margay.
#
#   bindings/astra-sim/build.sh
#
# needs a C++ compiler, CMake, protoc and the headers of protobuf. first run fetches ASTRA-sim
# into target/astra-sim. ASTRA_SIM names another place.
set -eu

commit=4ce9ecfe746a3ee5fe47559a11d91644d641fa7f
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=${ASTRA_SIM:-$root/target/astra-sim}
build=$root/target/astra-sim-margay

if [ ! -e "$tree/CMakeLists.txt" ]; then
    git init -q "$tree"
    git -C "$tree" fetch -q --depth 1 https://github.com/astra-sim/astra-sim "$commit"
    git -C "$tree" checkout -q FETCH_HEAD
fi
at=$(git -C "$tree" rev-parse HEAD)
[ "$at" = "$commit" ] || { echo "$tree is at $at, want $commit" >&2; exit 1; }
git -C "$tree" submodule --quiet update --init --depth 1 extern/graph_frontend/chakra \
    extern/helper/fmt extern/helper/spdlog extern/remote_memory_backend/analytical

schema=$tree/extern/graph_frontend/chakra/schema/protobuf
[ -e "$schema/et_def.pb.cc" ] || protoc --proto_path="$schema" --cpp_out="$schema" et_def.proto

cargo build --release --locked --manifest-path "$root/bindings/c/Cargo.toml"
mkdir -p "$build"
cmake -S "$root/bindings/astra-sim" -B "$build" -DCMAKE_BUILD_TYPE=Release -DASTRA_SIM="$tree" \
    -DMARGAY_C="$root/bindings/c/target/release/libmargay_c.a" >"$build/configure.log" 2>&1 ||
    { echo "cmake failed: $build/configure.log" >&2; exit 1; }
cmake --build "$build" -j "$(nproc)" >"$build/build.log" 2>&1 ||
    { echo "build failed: $build/build.log" >&2; exit 1; }
