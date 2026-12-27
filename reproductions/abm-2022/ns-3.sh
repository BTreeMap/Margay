#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run flows on the simulator of the ABM authors, with the CUBIC and the settings of their
# run-main.sh.
#
#   reproductions/abm-2022/ns-3.sh <flows> <buffer>
#
# flows: a file that examples/abm_2022.rs wrote, for 2 racks. buffer: dt, fab, cs or abm.
# prints the FCT slowdowns that the example prints.
# AS_PUBLISHED=1 keeps FQ-CoDel at the hosts, and 100 packets below each port's shared buffer.
set -eu

[ $# -eq 2 ] || { sed -n '7p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
flows=$(realpath "$1")
case $2 in
dt) algorithm=101 ;;
fab) algorithm=102 ;;
cs) algorithm=103 ;;
abm) algorithm=110 ;;
*) echo "no buffer management $2" >&2; exit 2 ;;
esac
below=1p fifo=true
[ -z "${AS_PUBLISHED:-}" ] || below=100p fifo=false

# asks for nothing, and so only fetches and builds
program=ABM/abm-evaluation
tree=${NS3_DATACENTER:-$root/target/ns3-datacenter}
"$root/reproductions/ns3-datacenter.sh" $program --PrintHelp >/dev/null 2>&1 || true
theirs=$tree/simulator/ns-3.39/examples/ABM
[ -e "$theirs/alphas" ] || { echo "no simulator at $tree" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# time starts at 10 s, and flows have 2 s after the last start
end=$(awk 'BEGIN { last = 0 } $4 > last { last = $4 } END { print 12 + last / 1e9 }' "$flows")
"$root/reproductions/ns3-datacenter.sh" $program --flowFile="$flows" --deviceQueue=$below \
    --fifoHosts=$fifo --algorithm=$algorithm --TcpProt=1 --StartTime=10 --EndTime="$end" \
    --serverCount=32 --spineCount=2 --leafCount=2 --linkCount=4 --spineLeafCapacity=10 \
    --leafServerCapacity=10 --linkLatency=10 --BufferSize=3932160 --statBuf=0 --nPrior=2 \
    --alphasFile="$theirs/alphas" --cdfFileName="$theirs/websearch.txt" \
    --alphaUpdateInterval=1 --fctOutFile="$work/fct" --torOutFile=/dev/null \
    >"$work/log" 2>&1 || { tail -5 "$work/log" >&2; exit 1; }

done=$(($(grep -c '' "$work/fct") - 1)) all=$(grep -c '' "$flows")
[ "$done" -eq "$all" ] || { echo "$done of $all flows have completed" >&2; exit 1; }

# column 2 is bytes, 3 the FCT in ns, 8 whether it is an answer
awk 'NR > 1 {
        slowdown = $3 / (80000 + $2 * 0.8)
        if ($8 == 1) print 1, slowdown
        else if ($2 <= 100000) print 2, slowdown
        else if ($2 >= 1000000) print 3, slowdown
    }' "$work/fct" | sort -k1,1n -k2,2g | awk '
    BEGIN {
        split("answers,up to 100 kB,from 1 MB", name, ",")
        print "FCT slowdown       flows  median    mean     99%"
    }
    function row(  p99) {
        p99 = int(n * 99 / 100) + 1
        if (p99 > n) p99 = n
        if (n) printf "%-16s %7d %7.2f %7.2f %7.2f\n", name[kind], n, s[int((n + 1) / 2)], sum / n, s[p99]
        n = sum = 0
    }
    $1 != kind { row(); kind = $1 }
    { s[++n] = $2; sum += $2 }
    END { row() }'
