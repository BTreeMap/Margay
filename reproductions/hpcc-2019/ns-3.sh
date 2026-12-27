#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run flows on the ns-3 of the HPCC authors, as the PowerTCP authors carry it on, with the
# settings that `simulation/run.py` of the HPCC repository gives at 100 Gb/s.
#
#   reproductions/hpcc-2019/ns-3.sh <topology> <flows> <algorithm> [milliseconds]
#
# algorithm: hpcc, dcqcn, timely or dctcp. prints what examples/hpcc_2019.rs prints.
# ACKS_FIRST=1 puts ACKs ahead of data at switches too.
set -eu

[ $# -ge 3 ] || { sed -n '7p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
topology=$1 flows=$2 algorithm=$3 stop=${4:-12}

window=1 acks=0 mode=0 additive=10 hyper=10 step=1000 gain=0.00390625 int=1
kmin="2 100000000000 400 400000000000 1600" kmax="2 100000000000 1600 400000000000 6400" pmax=0.2
case $algorithm in
hpcc) mode=3 additive=40 hyper=40 int=4 ;;
dcqcn) mode=1 additive=20 hyper=200 window=0 acks=1 ;;
timely) mode=7 additive=100 hyper=500 window=0 acks=1 ;;
dctcp) mode=8 step=615 gain=0.0625 kmin="2 100000000000 300 400000000000 1200" kmax=$kmin pmax=1.0 ;;
*) echo "no algorithm $algorithm" >&2; exit 2 ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# this version wants the number of ToR switches before the number of cables, and reads it only
awk 'NR == 1 && NF == 3 { print $1, $2, $2, $3; next } { print }' "$topology" >"$work/topology"
cp "$flows" "$work/flows"
cat >"$work/config" <<END
ENABLE_QCN 1
USE_DYNAMIC_PFC_THRESHOLD 1
PACKET_PAYLOAD_SIZE 1000
TOPOLOGY_FILE topology
FLOW_FILE flows
TRACE_FILE trace
TRACE_OUTPUT_FILE trace.tr
FCT_OUTPUT_FILE fct
PFC_OUTPUT_FILE pfc
SIMULATOR_STOP_TIME $(awk "BEGIN { print $stop / 1000 }")
CC_MODE $mode
ALPHA_RESUME_INTERVAL 1
RATE_DECREASE_INTERVAL 4
CLAMP_TARGET_RATE 0
RP_TIMER 300
EWMA_GAIN $gain
FAST_RECOVERY_TIMES 1
RATE_AI ${additive}Mb/s
RATE_HAI ${hyper}Mb/s
MIN_RATE 100Mb/s
DCTCP_RATE_AI ${step}Mb/s
ERROR_RATE_PER_LINK 0.0000
L2_CHUNK_SIZE 4000
L2_ACK_INTERVAL 1
L2_BACK_TO_ZERO 0
HAS_WIN $window
GLOBAL_T 1
VAR_WIN $window
FAST_REACT 1
U_TARGET 0.95
MI_THRESH 0
INT_MULTI $int
MULTI_RATE 0
SAMPLE_FEEDBACK 0
RATE_BOUND 1
ACK_HIGH_PRIO $acks
LINK_DOWN 0 0 0
ENABLE_TRACE 0
KMAX_MAP $kmax
KMIN_MAP $kmin
PMAX_MAP 2 100000000000 $pmax 400000000000 $pmax
BUFFER_SIZE 32
QLEN_MON_FILE queue
QLEN_MON_START 2000000000
QLEN_MON_END 2010000000
END
(cd "$work" && "$root/reproductions/ns3-datacenter.sh" PowerTCP/powertcp-evaluation-burst \
    --conf=config --algorithm=$mode --windowCheck=$window \
    --wien=false --delayWien=false >log 2>&1) || { tail -5 "$work/log" >&2; exit 1; }
# an address has the number of its node in the two bytes before the last
awk 'function node(ip,  i, n) { n = 0; for (i = 3; i <= 6; i++) n = n * 16 + index("0123456789abcdef", substr(ip, i, 1)) - 1; return n }
    { print node($1), node($2), $5, $6, $7, $8 }' "$work/fct"
