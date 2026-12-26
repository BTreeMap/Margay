#!/bin/sh
# SPDX-License-Identifier: MIT
#
# check the C interface: its Rust, and a program in C that uses it.
#
#   bindings/c/test.sh
set -eu

cd "$(dirname "$0")"
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cc -std=c99 -Wall -Wextra -pedantic -Werror example.c target/release/libmargay_c.a -lpthread -ldl -lm -o "$work/example"
"$work/example" >"$work/out"
echo "answer after 22.404 us" | diff - "$work/out"
