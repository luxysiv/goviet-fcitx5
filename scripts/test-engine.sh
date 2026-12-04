#!/usr/bin/env bash
#
# Run the Rust test suite.  On Termux the Rust linker needs the prefix's
# crt/libunwind paths, so pass them through RUSTFLAGS.
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT/engine"

if [ -n "${PREFIX:-}" ] && [ -d "$PREFIX/lib" ]; then
    export RUSTFLAGS="${RUSTFLAGS:-} -L native=$PREFIX/lib -C link-arg=-B$PREFIX/lib"
fi

exec cargo test "$@"
