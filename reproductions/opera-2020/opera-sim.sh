#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run flows on the simulator of the Opera authors, all of them with NDP.
#
#   reproductions/opera-2020/opera-sim.sh <flows> [milliseconds]
#
# flows: a number, for the file that the authors made for figure 9 at that load in percent
# (1, 5 or 10), or a file in that format. prints a line for each flow that ended, as
# examples/opera_2020.rs does. first run fetches opera-sim into target/opera-sim, applies
# opera-sim.patch and builds it. PACER_PER_FLOW=1 runs it as published.
set -eu

commit=c09861386c21b5f53cfa80e5dacbbe02483d4918
[ $# -ge 1 ] || { sed -n '6p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=${OPERA_SIM:-$root/target/opera-sim}
flows=$1 stop=${2:-100}

if [ ! -e "$tree/src" ]; then
    git init -q "$tree"
    git -C "$tree" fetch -q --depth 1 https://github.com/TritonNetworking/opera-sim "$commit"
    git -C "$tree" checkout -q FETCH_HEAD
    git -C "$tree" apply "$root/reproductions/opera-2020/opera-sim.patch"
    # the repository has objects of another machine
    find "$tree/src/opera" \( -name '*.o' -o -name '*.a' -o -name 'htsim_*' \) -delete
fi
at=$(git -C "$tree" rev-parse HEAD)
[ "$at" = "$commit" ] || { echo "$tree is at $at, want $commit" >&2; exit 1; }

program=$tree/src/opera/datacenter/htsim_ndp_dynexpTopology
flags="-O3 -w -std=gnu++14"
if [ ! -e "$program" ]; then
    { make -C "$tree/src/opera" lib CC=g++ CFLAGS="$flags -I. -Idatacenter" &&
        make -C "$tree/src/opera/datacenter" CC=g++ CFLAGS="$flags -I.. -I."; } >"$tree/build.log" 2>&1 ||
        { echo "make failed: $tree/build.log" >&2; exit 1; }
fi
case $flows in
1 | 5 | 10) flows=$tree/Figure9_websearch/opera/traffic_gen/flows_${flows}percLLload_1sec_648hosts.htsim ;;
esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
"$program" -o "$work/log" -simtime "$(awk "BEGIN { print $stop / 1000 + 0.000001 }")" -cutoff 30000001 -rlbflow 0 \
    -cwnd 20 -q 8 -pullrate 1 -topfile "$tree/topologies/dynexp_N=108_k=12_1path.txt" -flowfile "$flows" >"$work/out"
grep '^FCT' "$work/out"
