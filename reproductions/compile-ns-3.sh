#!/bin/sh
# SPDX-License-Identifier: MIT
#
# compile an ns-3 whose own build tool does not run on Python 3.12.
#
#   reproductions/compile-ns-3.sh <tree> <program>
#
# makes <tree>/build/<program> from <tree>/scratch/<program>.cc and the modules it needs, unless
# it is there. what the compiler says is in <tree>/build.log.
set -eu

modules="core network internet applications point-to-point bridge mpi tools stats"

[ $# -eq 2 ] || { sed -n '6p' "$0" >&2; exit 2; }
tree=$(cd "$1" && pwd) program=$2
build=$tree/build
[ ! -e "$build/$program" ] || exit 0

# files MODULE SUFFIX: without what is for other systems and what its own build leaves out
files() {
    for part in model helper utils; do
        [ ! -d "$tree/src/$1/$part" ] || find "$tree/src/$1/$part" -name "*.$2" \
            ! -name '*win32*' ! -name '*cairo*' ! -name '*-double.h' ! -name 'nsc-*' \
            ! -name 'sqlite-*' ! -name '*-node-container.cc' ! -name '*-stream-helper.cc'
    done
}
mkdir -p "$build/ns3" "$build/objects"
for module in $modules; do
    files "$module" h | while read -r header; do
        ln -sf "$header" "$build/ns3/"
        echo "#include \"$(basename "$header")\""
    done >"$build/ns3/$module-module.h"
done
for name in INT64X64_USE_128 HAVE___UINT128_T HAVE_STDINT_H HAVE_STDLIB_H HAVE_GETENV \
    HAVE_PTHREAD_H HAVE_SYS_TYPES_H HAVE_SYS_STAT_H HAVE_DIRENT_H HAVE_SIGNAL_H; do
    echo "#define $name 1"
done >"$build/ns3/core-config.h"
{ for module in $modules; do files "$module" cc; done; echo "$tree/scratch/$program.cc"; } |
    xargs -P "$(nproc)" -I {} sh -c 'g++ -std=gnu++11 -O3 -w -DNS3_BUILD_PROFILE_OPTIMIZED -I"$1" \
        -c "$2" -o "$1/objects/$(basename "$2").o"' build "$build" {} >"$tree/build.log" 2>&1 &&
    g++ "$build"/objects/*.o -lpthread -o "$build/$program" >>"$tree/build.log" 2>&1 ||
    { echo "g++ failed: $tree/build.log" >&2; exit 1; }
