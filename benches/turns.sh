#!/bin/sh
# SPDX-License-Identifier: MIT
#
# time builds of one benchmark in turn.
#
#   benches/turns.sh TIMES 'SIZE' PROGRAM...
#
# PROGRAM: what `cargo bench --features mimalloc --bench clos --no-run` names, or the same for ndp.
# SIZE: what it takes to run once, 'LEAVES EACH FRAMES [THREADS]' or 'BYTES [THREADS]'.
# prints each program's times, least first. in turn, because what disturbs a run on a
# shared machine only adds to its time, and so every build meets the same machine.
# a run that fails, or prints no time or two, ends it with an error and no times
set -eu

die() {
    echo "$0: $*" >&2
    exit 1
}

[ $# -ge 3 ] || { sed -n '4,6p' "$0" >&2; exit 2; }
times=$1 size=$2
shift 2
case $times in
'' | *[!0-9]* | 0*) die "TIMES is '$times': want a whole number above 0" ;;
esac

# a line for each run: number of the program, its time
samples=
turn=0
while [ "$turn" -lt "$times" ]; do
    turn=$((turn + 1))
    number=0
    for program in "$@"; do
        number=$((number + 1))
        # shellcheck disable=SC2086
        output=$("$program" $size) || die "'$program $size' failed with status $?"
        time=$(printf '%s\n' "$output" | sed -n 's/.* \([0-9][0-9.]*\) ns per .*/\1/p')
        case $time in
        '' | *[!0-9.]* | *.*.*) die "'$program $size' printed no time, or two: $output" ;;
        esac
        samples="$samples$number $time
"
    done
done

number=0
for program in "$@"; do
    number=$((number + 1))
    sorted=$(printf '%s' "$samples" | awk -v number="$number" '$1 == number { print $2 }' | sort -n)
    [ "$(printf '%s\n' "$sorted" | wc -l)" -eq "$times" ] || die "$program: not $times times"
    echo "$program: $(printf '%s' "$sorted" | tr '\n' ' ')"
done
