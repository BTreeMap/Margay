#!/bin/sh
# SPDX-License-Identifier: MIT
#
# build ASTRA-sim on margay and check what an all-reduce of 1 MB takes.
#
#   bindings/astra-sim/test.sh
set -eu

here=$(cd "$(dirname "$0")" && pwd)
"$here/build.sh"
while read -r transport took; do
    out=$("$here/run.sh" all_reduce 8 "$here/8-hosts-400g.txt" --transport="$transport")
    # shellcheck disable=SC2086
    set -- $out
    [ "$*" = "8 $took" ] || { echo "$transport: got $*, want 8 ranks at $took ns" >&2; exit 1; }
    echo "$transport: $took ns"
done <<END
ue-1.1 100273
rocev2 97928
END
