#!/bin/sh
# SPDX-License-Identifier: MIT
#
# check what Verus proves of margay.
#
#   proofs/verify.sh
#
# fetches a pinned release of Verus into target/verus, for Linux on x86-64. VERUS names
# another program to run in its place
set -eu

release=0.2026.12.20.7c69201
sha256=eadaef1792343e7bb8c220d63411d228d898085f5a66bca79e15754cf443b365
# functions and lemmas. fewer means that something is no longer checked
expected=25
# in the theorem
claim='due >= had(pass, after),'

die() {
    echo "$0: $*" >&2
    exit 1
}

root=$(cd "$(dirname "$0")/.." && pwd)
bounds=$root/src/kernel/bounds.rs
place=$root/target/verus/$release
mkdir -p "$root/target/verus"
made=$(mktemp -d "$root/target/verus/XXXXXX")
trap 'rm -rf "$made"' EXIT

if [ -z "${VERUS:-}" ] && [ ! -d "$place" ]; then
    archive=verus-$release-x86-linux.zip
    curl -sSfL -o "$made/$archive" \
        "https://github.com/verus-lang/verus/releases/download/release%2F$release/$archive"
    echo "$sha256  $made/$archive" | sha256sum -c --quiet
    unzip -q -d "$made" "$made/$archive"
    mv "$made/verus-x86-linux" "$place"
fi

# verify FILE: what Verus says of a crate
verify() {
    "${VERUS:-$place/verus}" --crate-type lib "$1" 2>&1
}

output=$(verify "$root/proofs/lib.rs") || die "$output"
verified=$(printf '%s\n' "$output" |
    sed -n 's/^verification results:: \([0-9]*\) verified, 0 errors$/\1/p')
[ -n "$verified" ] || die "verus gave no result: $output"
[ "$verified" -ge "$expected" ] || die "$verified verified, want $expected"

# the theorem must fail with `false` as its claim. it would pass if its premises, or what
# Verus takes for true, contradicted each other
[ "$(grep -cF "$claim" "$bounds")" = 1 ] || die "the theorem does not say '$claim' once"
echo 'mod bounds;' >"$made/lib.rs"
awk -v claim="$claim" 'index($0, claim) { print "false,"; next } { print }' \
    "$bounds" >"$made/bounds.rs"
output=$(verify "$made/lib.rs") && die "the theorem holds for 'false' too"
printf '%s\n' "$output" | grep -q "results:: $((verified - 1)) verified, 1 errors" ||
    die "with 'false' as the claim, want one error: $output"

echo "$verified verified, 0 errors"
