#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run the flows of a connection matrix with MPTCP on csg-htsim, on a fat tree of 100 Mb/s with
# queues of 100 packets.
#
#   reproductions/mptcp-2011/htsim.sh <connection matrix> [subflows=8] [lia or reno] [seed=1]
#
# every flow is endless, whatever its size. the seed is for the random drops. prints how the
# goodput from 2 s to 6 s is spread over the flows, as examples/mptcp_2011.rs does. EACH=1
# prints that of each flow too, in Mb/s.
set -eu

[ $# -ge 1 ] || { sed -n '7p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
matrix=$1 subflows=${2:-8} seed=${4:-1}
case ${3:-lia} in
lia) algorithm=COUPLED_INC ;;
reno) algorithm=UNCOUPLED ;;
*) echo "no congestion control $3" >&2; exit 2 ;;
esac
nodes=$(awk '$1 == "Nodes" { print $2; exit }' "$matrix")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
"$root/reproductions/csg-htsim.sh" htsim_tcp -tm "$matrix" -nodes "$nodes" -sub "$subflows" \
    -linkspeed 100 -q 100 -seed "$seed" -from 2000 -end 6000 -o "$work/log" $algorithm >"$work/out"
# its clock prints dots in between. a packet is all payload there, and 1,460 of 1,500 bytes here
sed -n 's/^[.|]*Goodput //p' "$work/out" |
    awk '{ printf "%s %s %.2f\n", $1, $2, $3 * 1460 / 1500 }' >"$work/goodput"
[ -s "$work/goodput" ] || { tail -5 "$work/out" >&2; exit 1; }
[ -z "${EACH:-}" ] || cat "$work/goodput"
sort -k3,3g "$work/goodput" | awk '
    { share[NR] = $3 / 97.3333333; sum += share[NR]; most += share[NR] >= 0.9; few += share[NR] < 0.5 }
    function at(percent) { return 100 * share[1 + int((NR - 1) * percent / 100)] }
    END {
        printf "goodput, %% of a link: mean %.1f, min %.1f, 10%% %.1f, median %.1f\n", 100 * sum / NR, at(0), at(10), at(50)
        printf "of %d flows %d get 90%% or more, and %d less than 50%%\n", NR, most, few
    }'
