#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run pFabric on YAPS, the simulator of the pHost paper (Gao et al., CoNEXT 2015).
#
#   reproductions/pfabric-2013/yaps.sh <flows>
#
# flows: a file that examples/pfabric_2013.rs wrote with write=. prints the number of each
# flow and its flow completion time in ns, as the example does with each=1. 144 hosts,
# 0.2 us a cable and no delay in the hosts: host=0 in the example. first run fetches YAPS
# into target/yaps and builds it.
set -eu

commit=179b64ef7a78c3e1c3b95006b96a35f8fc0cff01
[ $# -eq 1 ] || { sed -n '6p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=${YAPS:-$root/target/yaps}
flows=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")

if [ ! -e "$tree/coresim" ]; then
    git init -q "$tree"
    git -C "$tree" fetch -q --depth 1 https://github.com/NetSys/simulator "$commit"
    git -C "$tree" checkout -q FETCH_HEAD
fi
at=$(git -C "$tree" rev-parse HEAD)
[ "$at" = "$commit" ] || { echo "$tree is at $at, want $commit" >&2; exit 1; }
if [ ! -x "$tree/simulator" ]; then
    # its headers rely on an older library to include cstdint
    (cd "$tree" && for source in coresim/*.cpp ext/*.cpp run/*.cpp; do
        g++ -O2 -std=c++11 -include cstdint -c "$source" -o "$source.o" || exit 1
    done && g++ -o simulator coresim/*.o ext/*.o run/*.o) >"$tree/build.log" 2>&1 ||
        { echo "build failed: $tree/build.log" >&2; exit 1; }
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat >"$work/conf" <<CONF
init_cwnd: 12
max_cwnd: 15
retx_timeout: 45e-06
queue_size: 36000
propagation_delay: 0.0000002
bandwidth: 10000000000.0
queue_type: 2
flow_type: 2
host_type: 1
num_flow: 0
flow_trace: $flows
use_flow_trace: 1
cut_through: 0
load_balancing: 0
preemptive_queue: 0
big_switch: 0
ddc: 0
deadline: 0
CONF
"$tree/simulator" 1 "$work/conf" >"$work/out" || { tail -3 "$work/out" >&2; exit 1; }
# its lines about a flow that ended have the FCT in microseconds in their seventh field
awk 'NF >= 11 && $10 ~ "/" { printf "%d %.0f\n", $1, $7 * 1000 }' "$work/out" | sort -n
