#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
if [ "$(uname -s)-$(uname -m)" != Darwin-arm64 ]; then
    echo "Build from a native arm64 shell on macOS." >&2
    exit 1
fi
# Use the project's Rust release without asking rustup for the Windows target.
export RUSTUP_TOOLCHAIN=1.96.0
export MACOSX_DEPLOYMENT_TARGET=14.4
if ! rustc -Vv | grep -q '^host: aarch64-apple-darwin$'; then
    echo "Use a native Rust 1.96 compiler." >&2
    exit 1
fi
python3 tools/benchlock.py --limit 600 -- cargo build --locked --release -p furl-cli
file target/release/furl
