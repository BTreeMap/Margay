#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run the flows of a connection matrix with Swift on csg-htsim, on a fat tree of 100 Gb/s.
#
#   reproductions/swift-2020/htsim.sh <connection matrix> [initial window in packets]
#
# all flows have the size of the first, in packets of 4,000 bytes. prints a line for each flow
# that ended, as examples/swift_2020.rs does. first run fetches csg-htsim into
# target/csg-htsim, applies htsim.patch and builds it. CSG_HTSIM names another place.
# AS_PUBLISHED=1 leaves out what the patch corrects, and NEWEST_WINDOW=1 paces as margay does.
set -eu

commit=841d9e7be46bb968eece766aa4b6c044c7799f67
[ $# -ge 1 ] || { sed -n '6p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=${CSG_HTSIM:-$root/target/csg-htsim}
matrix=$1 window=${2:-15}

if [ ! -e "$tree/sim" ]; then
    git init -q "$tree"
    git -C "$tree" fetch -q --depth 1 https://github.com/Broadcom/csg-htsim "$commit"
    git -C "$tree" checkout -q FETCH_HEAD
    # some of the files end their lines with CR LF
    git -C "$tree" apply --ignore-whitespace "$root/reproductions/swift-2020/htsim.patch"
fi
at=$(git -C "$tree" rev-parse HEAD)
[ "$at" = "$commit" ] || { echo "$tree is at $at, want $commit" >&2; exit 1; }

program=$tree/sim/datacenter/htsim_swift
if [ ! -e "$program" ]; then
    { make -C "$tree/sim" libhtsim.a && make -C "$tree/sim/datacenter" htsim_swift; } >"$tree/build.log" 2>&1 ||
        { echo "make failed: $tree/build.log" >&2; exit 1; }
fi
nodes=$(awk '$1 == "Nodes" { print $2; exit }' "$matrix")
size=$(awk '/->/ { for (i = 1; i < NF; i++) if ($i == "size") { print $(i + 1); exit } }' "$matrix")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# it sends one packet more than -flowsize. a sample of every receiver each 12 us is left out
"$program" -tm "$matrix" -nodes "$nodes" -cwnd "$window" -q 10000000 -flowsize $((size / 4000 - 1)) \
    -end 1000000 -tsample 10000000 -o "$work/log" >"$work/out"
# its clock prints dots in between
sed -n 's/^[.|]*Flow /Flow /p' "$work/out"
