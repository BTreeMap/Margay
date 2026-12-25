#!/bin/sh
# counts what the traffic of a benchmark costs: instructions and simulated cache misses
# per packet-hop for clos, per event for ndp. two runs that differ only in the length
# of their traffic, so the setup cancels. the same on every run. needs valgrind.
#
#   count.sh PROGRAM 'SIZE SHORT' 'SIZE LONG'
#
# PROGRAM and the sizes as for turns.sh. the caches are those of one core of the
# machine in docs/performance.md: 48 KiB at the first level, 2 MiB at the second
set -eu
run() {
    program=$1
    shift
    valgrind --tool=cachegrind --cache-sim=yes --D1=49152,12,64 --LL=2097152,16,64 \
        --cachegrind-out-file=/dev/null "$program" "$@" 2>&1 | awk '
        / ns per / { units = $1 }
        /I +refs:/ { gsub(",", "", $4); instructions = $4 }
        /D1 +misses:/ { gsub(",", "", $4); first = $4 }
        /LL misses:/ { gsub(",", "", $4); second = $4 }
        END { print units, instructions, first, second }'
}
# shellcheck disable=SC2086
short=$(run "$1" $2)
# shellcheck disable=SC2086
long=$(run "$1" $3)
echo "$short $long" | awk '{
    units = $5 - $1
    printf "%.1f instructions, %.2f misses of 48 KiB, %.3f misses of 2 MiB\n",
        ($6 - $2) / units, ($7 - $3) / units, ($8 - $4) / units }'
