#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run flows on conweave-ns3, the simulator of the ConWeave authors: 128 hosts at 100 Gb/s on 8
# leaves and 8 spines.
#
#   reproductions/conweave-2023/ns-3.sh <flows> <irn or roce> [balancer] [cc] [buffer in MiB]
#
# flows: as `examples/conweave_2023.rs` writes them. roce is go-back-N with PFC. balancer: ecmp,
# letflow, conga, drill or conweave. cc: dcqcn, or none for flows at line rate. prints what that
# example prints. first run fetches the simulator into target/conweave-ns3, with
# ../irn-2018/conweave-ns3.patch applied, and compiles it. CONWEAVE_NS3 names another place.
# AS_PUBLISHED=1 leaves out the patch's sender.
set -eu

commit=236a801a00e35de9078635e04acae2f701c21ded

[ $# -ge 2 ] || { sed -n '7p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=${CONWEAVE_NS3:-$root/target/conweave-ns3}
flows=$1 loss=$2 balancer=${3:-ecmp} control=${4:-dcqcn} buffer=${5:-9}
case $loss in
irn) irn=1 pfc=0 ;;
roce) irn=0 pfc=1 ;;
*) echo "no transport $loss" >&2; exit 2 ;;
esac
# how often it writes down what leaves hold, in ns
monitor=1000000
case $balancer in
ecmp) lb=0 ;;
drill) lb=2 ;;
conga) lb=3 ;;
letflow) lb=6 ;;
conweave) lb=9 monitor=10000 ;;
*) echo "no balancer $balancer" >&2; exit 2 ;;
esac
case $control in
none) cc=0 ;;
dcqcn) cc=1 ;;
*) echo "no congestion control $control" >&2; exit 2 ;;
esac

"$root/reproductions/fetch.sh" "$tree" https://github.com/conweave-project/conweave-ns3 "$commit" \
    "$root/reproductions/irn-2018/conweave-ns3.patch"

"$root/reproductions/compile-ns-3.sh" "$tree" network-load-balance

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# it takes the BDP that caps IRN from the name of the file
topology=leaf_spine_128_100G_OS2.txt
cp "$tree/config/$topology" "$work"
# without the port, which the others of this family have
awk 'NR == 1 { print; next } { print $1, $2, $3, $5, $6 }' "$flows" >"$work/flows"
# the parameters of its run.py
cat >"$work/config" <<END_OF_CONFIG
TOPOLOGY_FILE $topology
FLOW_FILE flows
FLOW_INPUT_FILE in
CNP_OUTPUT_FILE cnp
FCT_OUTPUT_FILE fct
PFC_OUTPUT_FILE pfc
QLEN_MON_FILE qlen
VOQ_MON_FILE voq
VOQ_MON_DETAIL_FILE voq_detail
UPLINK_MON_FILE uplink
CONN_MON_FILE conn
EST_ERROR_MON_FILE est_error
SW_MONITORING_INTERVAL $monitor
FLOWGEN_START_TIME 0
FLOWGEN_STOP_TIME 0.01
BUFFER_SIZE $buffer
CC_MODE $cc
LB_MODE $lb
ENABLE_PFC $pfc
ENABLE_IRN $irn
CONWEAVE_TX_EXPIRY_TIME 300
CONWEAVE_REPLY_TIMEOUT_EXTRA 4
CONWEAVE_PATH_PAUSE_TIME 16
CONWEAVE_EXTRA_VOQ_FLUSH_TIME 16
CONWEAVE_DEFAULT_VOQ_WAITING_TIME 200
ALPHA_RESUME_INTERVAL 1
RATE_DECREASE_INTERVAL 4
CLAMP_TARGET_RATE 0
RP_TIMER 300
FAST_RECOVERY_TIMES 1
EWMA_GAIN 0.00390625
RATE_AI 40Mb/s
RATE_HAI 100Mb/s
MIN_RATE 100Mb/s
ERROR_RATE_PER_LINK 0
L2_CHUNK_SIZE 4000
L2_ACK_INTERVAL 1
L2_BACK_TO_ZERO 0
RATE_BOUND 1
HAS_WIN 0
VAR_WIN 0
GLOBAL_T 1
ENABLE_QCN 1
USE_DYNAMIC_PFC_THRESHOLD 1
PACKET_PAYLOAD_SIZE 1000
LINK_DOWN 0 0 0
KMAX_MAP 1 100000000000 400
KMIN_MAP 1 100000000000 100
PMAX_MAP 1 100000000000 0.2
END_OF_CONFIG
(cd "$work" && "$tree/build/network-load-balance" config >out 2>&1) || { tail -5 "$work/out" >&2; exit 1; }
awk '{ print $1, $2, $5, $6, $7, $8 }' "$work/fct"
sed -n 's/^margay: //p' "$work/out" >&2
