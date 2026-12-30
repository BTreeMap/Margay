#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run the simulator of the InfiniFlow authors, an ns-3, without congestion control.
#
#   reproductions/infiniflow-2026/ns-3.sh victim cbfc|pfc <lanes>
#   reproductions/infiniflow-2026/ns-3.sh fabric cbfc|pfc|infiniflow <flows> <lanes> <kb>
#   reproductions/infiniflow-2026/ns-3.sh prototype <us>
#
# prints what this scenario of `examples/infiniflow_2026.rs` prints. flows: a file of theirs.
# first run fetches the simulator into target/infiniflow, with infiniflow.patch applied. it is a
# download of 120 MB and takes 1.5 GB. each number of lanes has a build of its own there.
# INFINIFLOW names another place.
set -eu

commit=25b9b32d03b8e1813cab21ef173ec776da60f001
modules="point-to-point;traffic-control;internet;applications"

root=$(cd "$(dirname "$0")/../.." && pwd)
usage() { sed -n '6,8p' "$0" >&2; exit 2; }
case "$# ${1:-} ${2:-}" in
"3 victim cbfc" | "5 fabric cbfc") variant=infiniband program=3-motivation config=template ;;
"3 victim pfc" | "5 fabric pfc") variant=roce program=3-motivation config=template_common ;;
"5 fabric infiniflow") variant=infiniflow-mmf program=15-evaluation config=template ;;
"2 prototype "*) variant=infiniflow-mmf program=21-validating-prototype config= ;;
*) usage ;;
esac
tree=${INFINIFLOW:-$root/target/infiniflow}
ns3=$tree/ns-3/simulator/ns-3-$variant
examples=$ns3/examples/SharedCredit-FC
files=$examples/$program/$program
config=${files}_config${config:+_temp/config_$config}.txt
# of each port, whenever its state changes
output=0
ports=64
case $1 in
victim)
    lanes=8 given="BUFFER_SIZE 40000000"
    # the authors divide the buffer by other numbers of ports
    [ "$2" = cbfc ] || ports=41
    files=$examples/2-motivation/2-motivation
    case $3 in
    1) flows=${files}_flow.txt ;;
    2) flows=${files}_flow_ns.txt ;;
    *) usage ;;
    esac
    ;;
fabric) flows=$(realpath "$3") lanes=$4 given="BUFFER_SIZE $(($5 * 1000))" ;;
prototype) flows=${files}_flow.txt lanes=8 given="SIMULATOR_STOP_TIME $2e-6" output=1 ;;
esac

"$root/reproductions/fetch.sh" "$tree" https://github.com/zerui-tian/infiniflow "$commit" \
    "$root/reproductions/infiniflow-2026/infiniflow.patch"

build=$tree/build/$program-$variant-$lanes-$ports
if [ ! -e "$build/build.ninja" ]; then
    mkdir -p "$build"
    cmake -S "$ns3" -B "$build" -G Ninja -DCMAKE_BUILD_TYPE=release -DNS3_ASSERT=OFF -DNS3_LOG=OFF \
        -DNS3_EXAMPLES=ON -DNS3_WARNINGS=OFF -DNS3_WARNINGS_AS_ERRORS=OFF -DNS3_NATIVE_OPTIMIZATIONS=ON \
        -DNS3_PRECOMPILE_HEADERS=OFF -DNS3_OUTPUT_DIRECTORY="$build/out" -DNS3_ENABLED_MODULES="$modules" \
        -DCMAKE_CXX_FLAGS="-w -DQ_CNT=$lanes -DP_CNT=$ports -DF_CNT=$((lanes + 1025)) -DOUTPUT_1=$output" \
        >"$build/configure.log" 2>&1 || { echo "cmake failed: $build/configure.log" >&2; exit 1; }
    # a build writes it, and the repository has one
    git -C "$ns3" checkout -q HEAD -- .lock-ns3_linux_build
fi
ninja -C "$build" "$program" >"$build/build.log" 2>&1 || { echo "ninja failed: $build/build.log" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
{
    grep -v '_FILE ' "$config"
    printf '\nTOPOLOGY_FILE %s\nFLOW_FILE %s\n%s\n' "${files}_topology.txt" "$flows" "$given"
    for file in TRACE TRACE_OUTPUT FCT_OUTPUT PFC_OUTPUT; do echo "${file}_FILE $work/$file"; done
} >"$work/config"
: >"$work/TRACE"
"$build/out/examples/SharedCredit-FC/ns3.39-$program-optimized" --conf="$work/config" >"$work/out" 2>&1 ||
    { tail -5 "$work/out" >&2; exit 1; }
if [ "$1" = prototype ]; then
    # nodes 2 and 3 are the ends of the link between the switches, and queue 2 has the first flow
    awk -v us="$2" 'function show() {
            credit = is[2, "fccl"] - is[2, "fctbs"]
            printf "%d,%d,%d,%d,%d\n", step, credit / 1024, is[2, "threshold"] / 1024,
                is[2, "inflight"] / 1024, is[3, "remainBS"] / 1024
        }
        BEGIN {
            print "Time_ns,Credit,Threshold,Inflight,RemainingBS"
            is[2, "fccl"] = is[2, "threshold"] = is[3, "remainBS"] = 64 * 1024
            step = 100
        }
        $1 == "Time" {
            for (at = 1; at < NF; at += 2) says[$at] = $(at + 1)
            if (says["port"] != 2 || says["qIndex"] != 2) next
            for (; step < $2; step += 100) show()
            for (at = 3; at < NF; at += 2) is[says["node"], $at] = $(at + 1)
        }
        END { for (; step <= us * 1000; step += 100) show() }' "$work/out"
    exit
fi
# an address has the number of its host in the middle, in hexadecimal digits
awk 'function host(address, digit, number) {
        for (digit = 3; digit <= 6; digit++)
            number = 16 * number + index("123456789abcdef", substr(address, digit, 1))
        return number
    }
    NR == FNR { flows += $1; nextfile }
    { print host($1), host($2), $4, $5, $7 }
    END { if (FNR != flows) { print flows - FNR " flows have not ended" >"/dev/stderr"; exit 1 } }
    ' "$flows" "$work/FCT_OUTPUT"
