#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run flows on the simulator of the Reverie authors, with DCQCN, CUBIC and the settings of
# their reverie-evaluation-workload-lakewood.sh.
#
#   reproductions/reverie-2024/ns-3.sh <flows> <sharing>
#
# flows: a file that examples/reverie_2024.rs wrote. sharing: sonic, reverie, or reverie-ns3
# for their program as released, where the first 100 packets of a TCP flow have a threshold
# 1,024 times as high under Reverie. prints each flow with its FCT in ns, as the example does
# with each=1, and before that how often switches paused, and the 99th percentile of what the
# buffer of a leaf holds.
set -eu

[ $# -eq 2 ] || { sed -n '7p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
flows=$(realpath "$1")
model=reverie algorithm=111 unscheduled=0
case $2 in
sonic) model=sonic algorithm=101 ;;
reverie) ;;
reverie-ns3) unscheduled=100 ;;
*) echo "no buffer sharing $2" >&2; exit 2 ;;
esac

# asks for nothing, and so only fetches and builds
program=Reverie/reverie-evaluation-sigcomm2023
tree=${NS3_DATACENTER:-$root/target/ns3-datacenter}
"$root/reproductions/ns3-datacenter.sh" $program --PrintHelp >/dev/null 2>&1 || true
theirs=$tree/simulator/ns-3.39
[ -e "$theirs/examples/Reverie/alphas" ] || { echo "no simulator at $tree" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# time starts at 1 s, and flows have a second after the last start
last=$(awk 'BEGIN { last = 0 } $4 > last { last = $4 } END { printf "%.9f", 1 + last / 1e9 }' "$flows")
end=$(awk -v last="$last" 'BEGIN { print last + 1 }')
# the paths of its files are from there
(
    cd "$theirs"
    PATH_BY_PORT=1 "$root/reproductions/ns3-datacenter.sh" $program \
        --conf=examples/Reverie/config-workload.txt --flowFile="$flows" \
        --flowFcts="$work/fcts" --bufferModel=$model --bufferalgIngress=$algorithm \
        --bufferalgEgress=$algorithm --gamma=0.999 --buffersize=2560000 --egressLossyShare=0.8 \
        --alphasFile=examples/Reverie/alphas --enableEcn=true --rdmacc=1 --rdmaload=0 \
        --rdmaqueryRequestRate=0 --tcpcc=2 --tcpload=0 --tcpqueryRequestRate=0 \
        --unscheduled=$unscheduled \
        --cdfFileName=examples/Reverie/websearch.txt --START_TIME=1 --END_TIME="$end" \
        --FLOW_LAUNCH_END_TIME="$last" --fctOutFile="$work/fct" --torOutFile="$work/tor" \
        --pfcOutFile="$work/pfc"
) >"$work/log" 2>&1 || { tail -5 "$work/log" >&2; exit 1; }

done=$(grep -c '' "$work/fcts") all=$(grep -c '' "$flows")
[ "$done" -eq "$all" ] || { echo "$done of $all flows have completed" >&2; exit 1; }
echo "$(awk '$3 > 0 && $5 == 2' "$work/pfc" | grep -c '') pauses, $(grep -c 'dropping lossless' "$work/log" || true) packets of RDMA dropped"
for column in 3 4; do
    awk -v column=$column 'NR > 1 { print $column }' "$work/tor" | sort -n |
        awk '{ held[NR] = $1 } END { printf "%d kB ", held[int(NR * 99 / 100) + 1] / 1000 }'
done
echo "of RDMA and of TCP"
sort -n "$work/fcts" | awk '{ print $2 }' | paste -d' ' "$flows" -
