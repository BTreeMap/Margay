#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run flows on conweave-ns3, the simulator of the ConWeave authors, which has IRN: 128 hosts at
# 100 Gb/s on 8 leaves and 8 spines, ECMP, and no congestion control.
#
#   reproductions/irn-2018/ns-3.sh <flows> <irn or roce> [buffer in MiB]
#
# flows: as `examples/irn_2018.rs` writes them. roce is go-back-N with PFC. prints what that
# example prints. first run fetches the simulator into target/conweave-ns3, with
# conweave-ns3.patch applied, and compiles it here, since its own build tool does not run on
# Python 3.12. CONWEAVE_NS3 names another place. AS_PUBLISHED=1 leaves out the patch's sender.
set -eu

commit=236a801a00e35de9078635e04acae2f701c21ded
modules="core network internet applications point-to-point bridge mpi tools stats"

[ $# -ge 2 ] || { sed -n '7p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=${CONWEAVE_NS3:-$root/target/conweave-ns3}
flows=$1 loss=$2
case $loss in
irn) irn=1 pfc=0 buffer=${3:-1} ;;
roce) irn=0 pfc=1 buffer=${3:-9} ;;
*) echo "no transport $loss" >&2; exit 2 ;;
esac

"$root/reproductions/fetch.sh" "$tree" https://github.com/conweave-project/conweave-ns3 "$commit" \
    "$root/reproductions/irn-2018/conweave-ns3.patch"

# files MODULE SUFFIX: without what is for other systems and what its own build leaves out
files() {
    for part in model helper utils; do
        [ ! -d "$tree/src/$1/$part" ] || find "$tree/src/$1/$part" -name "*.$2" \
            ! -name '*win32*' ! -name '*cairo*' ! -name '*-double.h' ! -name 'nsc-*' \
            ! -name 'sqlite-*' ! -name '*-node-container.cc' ! -name '*-stream-helper.cc'
    done
}
build=$tree/build
if [ ! -e "$build/network-load-balance" ]; then
    mkdir -p "$build/ns3" "$build/objects"
    for module in $modules; do
        files "$module" h | while read -r header; do
            ln -sf "$header" "$build/ns3/"
            echo "#include \"$(basename "$header")\""
        done >"$build/ns3/$module-module.h"
    done
    for name in INT64X64_USE_128 HAVE___UINT128_T HAVE_STDINT_H HAVE_STDLIB_H HAVE_GETENV \
        HAVE_PTHREAD_H HAVE_SYS_TYPES_H HAVE_SYS_STAT_H HAVE_DIRENT_H HAVE_SIGNAL_H; do
        echo "#define $name 1"
    done >"$build/ns3/core-config.h"
    { for module in $modules; do files "$module" cc; done; echo "$tree/scratch/network-load-balance.cc"; } |
        xargs -P "$(nproc)" -I {} sh -c 'g++ -std=gnu++11 -O3 -w -DNS3_BUILD_PROFILE_OPTIMIZED -I"$1" \
            -c "$2" -o "$1/objects/$(basename "$2").o"' build "$build" {} >"$tree/build.log" 2>&1 &&
        g++ "$build"/objects/*.o -lpthread -o "$build/network-load-balance" >>"$tree/build.log" 2>&1 ||
        { echo "g++ failed: $tree/build.log" >&2; exit 1; }
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# it takes the BDP that caps IRN from the name of the file
topology=leaf_spine_128_100G_OS2.txt
cp "$tree/config/$topology" "$work"
# without the port, which the others of this family have
awk 'NR == 1 { print; next } { print $1, $2, $3, $5, $6 }' "$flows" >"$work/flows"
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
SW_MONITORING_INTERVAL 1000000
FLOWGEN_START_TIME 0
FLOWGEN_STOP_TIME 0.01
BUFFER_SIZE $buffer
CC_MODE 0
LB_MODE 0
ENABLE_PFC $pfc
ENABLE_IRN $irn
ENABLE_QCN 1
USE_DYNAMIC_PFC_THRESHOLD 1
PACKET_PAYLOAD_SIZE 1000
L2_CHUNK_SIZE 4000
L2_ACK_INTERVAL 1
L2_BACK_TO_ZERO 0
RATE_BOUND 1
HAS_WIN 0
VAR_WIN 0
GLOBAL_T 1
ERROR_RATE_PER_LINK 0
LINK_DOWN 0 0 0
KMAX_MAP 1 100000000000 400
KMIN_MAP 1 100000000000 100
PMAX_MAP 1 100000000000 0.2
END_OF_CONFIG
(cd "$work" && "$build/network-load-balance" config >out 2>&1) || { tail -5 "$work/out" >&2; exit 1; }
awk '{ print $1, $2, $5, $6, $7, $8 }' "$work/fct"
sed -n 's/^margay: //p' "$work/out" >&2
