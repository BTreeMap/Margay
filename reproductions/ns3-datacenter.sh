#!/bin/sh
# SPDX-License-Identifier: MIT
#
# build ns3-datacenter, the simulator of the PowerTCP authors, at one commit, and run its
# incast program on a configuration of the HPCC authors' format.
#
#   reproductions/ns3-datacenter.sh <config> [arguments of the program]
#
# first run fetches it into target/ns3-datacenter, applies ns3-datacenter.patch and builds
# the program. NS3_DATACENTER names another place. program runs here, in the directory of
# the caller.
set -eu

commit=4dd55d89a46e742e505a92dc7873f82ded6db638
modules="core;network;internet;applications;point-to-point;traffic-control;flow-monitor;stats;mobility;csma;point-to-point-layout"
program=powertcp-evaluation-burst

[ $# -ge 1 ] || { sed -n '7p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
tree=${NS3_DATACENTER:-$root/target/ns3-datacenter}
config=$1
shift

if [ ! -e "$tree/simulator" ]; then
    git init -q "$tree"
    git -C "$tree" fetch -q --depth 1 https://github.com/inet-tub/ns3-datacenter "$commit"
    git -C "$tree" checkout -q FETCH_HEAD
    git -C "$tree" apply "$root/reproductions/ns3-datacenter.patch"
fi
at=$(git -C "$tree" rev-parse HEAD)
[ "$at" = "$commit" ] || { echo "$tree is at $at, want $commit" >&2; exit 1; }

ns3=$tree/simulator/ns-3.39
if [ ! -e "$tree/build/build.ninja" ]; then
    CXXFLAGS=-w cmake -S "$ns3" -B "$tree/build" -G Ninja -DCMAKE_BUILD_TYPE=release \
        -DNS3_ASSERT=OFF -DNS3_LOG=OFF -DNS3_EXAMPLES=ON -DNS3_NATIVE_OPTIMIZATIONS=ON \
        -DNS3_WARNINGS_AS_ERRORS=OFF -DNS3_ENABLED_MODULES="$modules" >"$tree/configure.log" 2>&1 ||
        { echo "cmake failed: $tree/configure.log" >&2; exit 1; }
fi
ninja -C "$tree/build" "$program" >"$tree/build.log" 2>&1 || { echo "ninja failed: $tree/build.log" >&2; exit 1; }

LD_LIBRARY_PATH=$ns3/build/lib exec "$ns3/build/examples/PowerTCP/ns3.39-$program-optimized" --conf="$config" "$@"
