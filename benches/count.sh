#!/bin/sh
# SPDX-License-Identifier: MIT
#
# count what the traffic of a benchmark costs, the same on every run.
#
#   benches/count.sh PROGRAM 'SIZE SHORT' 'SIZE LONG'
#
# PROGRAM and the sizes as for turns.sh. prints instructions and simulated cache misses
# per packet-hop for clos, per event for ndp: the difference between two runs that
# differ only in the length of their traffic, so the setup cancels. needs valgrind.
# the caches are those of one core of the machine in docs/performance.md: 48 KiB at the
# first level, 2 MiB at the second.
# a run that fails, or prints no count or two of one, ends it with an error and no counts
set -eu

die() {
    echo "$0: $*" >&2
    exit 1
}

[ $# -eq 3 ] || { sed -n '4,6p' "$0" >&2; exit 2; }
command -v valgrind >/dev/null || die "valgrind is not installed"

# units of traffic, instructions, misses of the first cache, misses of the second
run() {
    program=$1
    shift
    output=$(valgrind --tool=cachegrind --cache-sim=yes --D1=49152,12,64 --LL=2097152,16,64 \
        --cachegrind-out-file=/dev/null "$program" "$@" 2>&1) ||
        die "'$program $*' under valgrind failed with status $?: $output"
    printf '%s\n' "$output" | awk '
        / ns per / { units = $1; seen["units"]++ }
        /I +refs:/ { gsub(",", "", $4); instructions = $4; seen["instructions"]++ }
        /D1 +misses:/ { gsub(",", "", $4); first = $4; seen["first"]++ }
        /LL misses:/ { gsub(",", "", $4); second = $4; seen["second"]++ }
        END {
            for (count in seen) once += seen[count] == 1
            whole = units instructions first second
            if (once != 4 || length(seen) != 4 || whole !~ /^[0-9]+$/) exit 1
            print units, instructions, first, second
        }' || die "'$program $*' under valgrind printed no counts, or two of one: $output"
}

# shellcheck disable=SC2086
short=$(run "$1" $2) || exit 1
# shellcheck disable=SC2086
long=$(run "$1" $3) || exit 1
echo "$short $long" | awk '{
    units = $5 - $1
    if (units <= 0 || $6 <= $2) exit 1
    printf "%.1f instructions, %.2f misses of 48 KiB, %.3f misses of 2 MiB\n",
        ($6 - $2) / units, ($7 - $3) / units, ($8 - $4) / units
}' || die "the long run has no more traffic than the short one: $short against $long"
