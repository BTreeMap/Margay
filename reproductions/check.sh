#!/bin/sh
# SPDX-License-Identifier: MIT
#
# runs a short case of what the pages report, and compares the output with expected.txt.
#
#   reproductions/check.sh [update]
#
# the output is the same on every machine, so a difference is the work of a changed model. run
# the pages again whose cases differ, correct their numbers, and take the new output over with
# `update`. a line of expected.txt that starts with `$ ` is a command. all run one after another
# in one empty directory, with the examples on the path.
set -eu

[ $# -eq 0 ] || [ "$*" = update ] || { sed -n '6p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
export root
expected=$root/reproductions/expected.txt
cd "$root"
cargo build --release --locked --features mimalloc --examples
PATH=$(cd "${CARGO_TARGET_DIR:-target}/release/examples" && pwd):$PATH

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/cases"
cd "$work/cases"
sed -n 's/^\$ //p' "$expected" | while read -r command; do
    printf '$ %s\n' "$command"
    eval "$command" || { echo "failed: $command" >&2; exit 1; }
done >"$work/output"

if [ $# -eq 1 ]; then
    cp "$work/output" "$expected"
else
    diff -u "$expected" "$work/output"
fi
