#!/bin/sh
# SPDX-License-Identifier: MIT
#
# build csg-htsim at one commit, and run one of its programs.
#
#   reproductions/csg-htsim.sh <program> [arguments of the program]
#
# program: htsim_ndp, htsim_eqds, htsim_swift or htsim_tcp. first run fetches the simulator into
# target/csg-htsim, with csg-htsim.patch applied. CSG_HTSIM names another place. the program
# runs here, in the directory of the caller.
set -eu

commit=841d9e7be46bb968eece766aa4b6c044c7799f67
[ $# -ge 1 ] || { sed -n '6p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
tree=${CSG_HTSIM:-$root/target/csg-htsim}
program=$1
shift

"$root/reproductions/fetch.sh" "$tree" https://github.com/Broadcom/csg-htsim "$commit" \
    "$root/reproductions/csg-htsim.patch"
{ make -C "$tree/sim" libhtsim.a && make -C "$tree/sim/datacenter" "$program"; } >"$tree/build.log" 2>&1 ||
    { echo "make failed: $tree/build.log" >&2; exit 1; }

exec "$tree/sim/datacenter/$program" "$@"
