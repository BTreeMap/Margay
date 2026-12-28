#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run dcPIM on the simulator of its authors (Cai et al., SIGCOMM 2022).
#
#   reproductions/dcpim-2022/dcpim.sh <flows>
#
# flows: a file that examples/pfabric_2013.rs wrote with write=. prints the number of each
# flow and its flow completion time in ns, as the example does with each=1. 144 hosts at
# 100 Gb/s: paper=dcpim-2022 in the example. first run fetches the simulator into target/dcpim
# and builds it.
set -eu

commit=687c7d69c4b0f8c00bc5c3577842d24df4a6e26b
[ $# -eq 1 ] || { sed -n '6p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=${DCPIM:-$root/target/dcpim}

"$root/reproductions/fetch.sh" "$tree" https://github.com/Neetanol/dcPIM "$commit"
if [ ! -x "$tree/simulator/simulator" ]; then
    # its headers rely on an older library to include cstdint
    (cd "$tree/simulator" && for source in coresim/*.cpp ext/*.cpp run/*.cpp; do
        g++ -O2 -std=c++14 -include cstdint -c "$source" -o "$source.o" || exit 1
    done && g++ -o simulator coresim/*.o ext/*.o run/*.o) >"$tree/build.log" 2>&1 ||
        { echo "build failed: $tree/build.log" >&2; exit 1; }
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# its first epoch begins after a second, and so do the flows
awk '{ $2 = sprintf("%.12f", $2 + 1); print }' "$1" >"$work/flows"
# the parameters of its py/load_100Gbps/load.py. a function that records queues lacks a return,
# and compilers of today make an endless loop of that
cat >"$work/conf" <<CONF
init_cwnd: 2
max_cwnd: 6
retx_timeout: 9.50003e-06
queue_size: 500000
propagation_delay: 0.00000065
bandwidth: 100000000000.0
queue_type: 2
flow_type: 116
host_type: 17
num_flow: $(wc -l <"$work/flows")
flow_trace: $work/flows
use_flow_trace: 1
cut_through: 0
load_balancing: 0
preemptive_queue: 0
big_switch: 0
pim_iter_limit: 4
pim_beta: 1.3
pim_alpha: 1
pim_k: 4
token_initial: 1
token_timeout: 8
token_resend_timeout: 1
token_window: 1
token_window_timeout: 1.1
pim_select_min_iters: 1
ddc: 0
deadline: 0
debug_queue: 0
CONF
"$tree/simulator/simulator" 1 "$work/conf" >"$work/out" || { tail -3 "$work/out" >&2; exit 1; }
# its lines about a flow that ended have the FCT in microseconds in their seventh field
awk 'NF >= 11 && $10 ~ "/" { printf "%d %.0f\n", $1, $7 * 1000 }' "$work/out" | sort -n
