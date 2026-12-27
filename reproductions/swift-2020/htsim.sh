#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run the flows of a connection matrix with Swift on csg-htsim, on a fat tree of 100 Gb/s.
#
#   reproductions/swift-2020/htsim.sh <connection matrix> [initial window in packets]
#
# all flows have the size of the first, in packets of 4,000 bytes. prints a line for each flow
# that ended, as examples/swift_2020.rs does. AS_PUBLISHED=1 leaves out what the patch
# corrects, and NEWEST_WINDOW=1 paces as margay does.
set -eu

[ $# -ge 1 ] || { sed -n '6p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
matrix=$1 window=${2:-15}
nodes=$(awk '$1 == "Nodes" { print $2; exit }' "$matrix")
size=$(awk '/->/ { for (i = 1; i < NF; i++) if ($i == "size") { print $(i + 1); exit } }' "$matrix")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# it sends one packet more than -flowsize. a sample of every receiver each 12 us is left out
"$root/reproductions/csg-htsim.sh" htsim_swift -tm "$matrix" -nodes "$nodes" -cwnd "$window" \
    -q 10000000 -flowsize $((size / 4000 - 1)) -end 1000000 -tsample 10000000 -o "$work/log" \
    >"$work/out"
# its clock prints dots in between
sed -n 's/^[.|]*Flow /Flow /p' "$work/out"
