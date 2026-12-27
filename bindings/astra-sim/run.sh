#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run one of ASTRA-sim's microbenchmarks on margay, 1 MB on 4, 8 or 16 ranks.
#
#   bindings/astra-sim/run.sh <collective> <ranks> <topology file> [options of astra-sim-margay]
#
# collective: all_gather, all_reduce, all_to_all or reduce_scatter. prints how many ranks took
# how many nanoseconds. build.sh comes first.
set -eu

[ $# -ge 3 ] || { sed -n '6p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
examples=${ASTRA_SIM:-$root/target/astra-sim}/examples
collective=$1 ranks=$2 topology=$(realpath "$3")
shift 3

# it writes a folder of logs where it runs
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
"$root/target/astra-sim-margay/astra-sim-margay" \
    --workload-configuration="$examples/workload/microbenchmarks/$collective/${ranks}npus_1MB/$collective" \
    --system-configuration="$examples/system/native_collectives/Ring_4chunks.json" \
    --remote-memory-configuration="$examples/remote_memory/analytical/no_memory_expansion.json" \
    --logical-topology-configuration="$examples/network/ns3/sample_${ranks}nodes_1D.json" \
    --network-configuration="$topology" "$@" >out
awk '/Wall time/ { print $NF }' out | sort -n | uniq -c
