#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run flows on the simulator of the BFC authors, an ns-3: BFC on 128 hosts at 100 Gb/s, 8 leaves
# and 8 spines, ECMP.
#
#   reproductions/bfc-2022/ns-3.sh <flows>
#
# flows: as `examples/bfc_2022.rs` writes them. prints what that example prints: source,
# destination, bytes, start and FCT in ns of each flow. first run fetches the simulator into
# target/bfc-ns3, with bfc-ns3.patch applied, and compiles it. BFC_NS3 names another place.
# MIXED_HASH=1 gives its flow table a better hash.
set -eu

commit=2d3a229303a957d9a8b16ec5b63fea6bbf9d657a

[ $# -eq 1 ] || { sed -n '7p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=${BFC_NS3:-$root/target/bfc-ns3}
flows=$1

"$root/reproductions/fetch.sh" "$tree" https://github.com/prateshg/BFC_NS3_NSDI2022 "$commit" \
    "$root/reproductions/bfc-2022/bfc-ns3.patch"
"$root/reproductions/compile-ns-3.sh" "$tree/ns3-backpressure" nsdifinal

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
ln -s "$tree/ns3-backpressure/mix" "$work/mix"
# priority group: a number for each flow of a host, and 3 random bits, which pick the path. groups
# below 184 are for its control packets
awk 'BEGIN { srand(1) } { print $0, 8 * (23 + count[$1]++) + int(8 * rand()) }' "$flows" >"$work/flows"
# its own flows end as they begin, and the run ends with the last of ours. if one of them has not
# ended after 100 ms, there is a mistake
cat >"$work/config" <<END_OF_CONFIG
WORKLOAD W4
CREATE_INCAST 0
DATA_RATE 100Gbps
LINK_DELAY 0.001ms
QCOUNT 36
ENABLE_BUFFER_STATS 0
APP_START_TIME 1
APP_STOP_TIME 1
SIMULATOR_STOP_TIME $(awk '{ last = $5 } END { printf "%.6f", 1.1 + last / 1e9 }' "$flows")
END_OF_CONFIG
(cd "$work" && "$tree/ns3-backpressure/build/nsdifinal" config flows >out 2>err) ||
    { tail -5 "$work/err" >&2; exit 1; }
# the device of host n is number 2n + 2, and the group names one of its flows
awk 'NR == FNR { flow[$1, $6] = $1 " " $2 " " $3 * $4 " " $5; next }
    /^Flow finished/ {
        fct = $0
        sub(/.*Time taken :\+/, "", fct)
        host = $5 / 2 - 1
        if (!((host, $NF) in flow)) { print "not a flow: " $0 >"/dev/stderr"; exit 1 }
        print flow[host, $NF], int(fct)
        delete flow[host, $NF]
    }
    END { if (length(flow)) { print length(flow) " flows have not ended" >"/dev/stderr"; exit 1 } }
    ' "$work/flows" "$work/out"
