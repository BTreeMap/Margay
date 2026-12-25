#!/bin/sh
# runs builds of one benchmark in turn and prints each one's times, least first. what
# disturbs a run on a shared machine only adds to its time, and in turn every build
# meets the machine in the same state.
#
#   turns.sh TIMES 'SIZE' PROGRAM...
#
# PROGRAM is what `cargo bench --bench clos --no-run` names, or the same for ndp, and
# SIZE what it takes to run once: 'LEAVES EACH FRAMES [THREADS]' or 'BYTES [THREADS]'
set -eu
times=$1 size=$2
shift 2
for _ in $(seq "$times"); do
    for program in "$@"; do
        # shellcheck disable=SC2086
        echo "$program $("$program" $size | sed -n 's/.* \([0-9.]*\) ns per .*/\1/p')"
    done
done | sort -k1,1 -k2,2n | awk '
    $1 != last { if (NR > 1) print ""; printf "%s:", $1; last = $1 }
    { printf " %s", $2 }
    END { print "" }'
