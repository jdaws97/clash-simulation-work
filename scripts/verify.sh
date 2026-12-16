#!/usr/bin/env bash
# Offline Rust verification for Clash Lab v3; callable from any working directory.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ -f "$HOME/.cargo/env" ]]; then
    . "$HOME/.cargo/env"
fi
# Windows (Git Bash): rustup installs cargo here without an env script.
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${1:-${CARGO_TARGET_DIR:-/tmp/clash-target-ws}}"
mkdir -p "$CARGO_TARGET_DIR"
export CARGO_TARGET_DIR="$(cd "$CARGO_TARGET_DIR" && pwd)"
# Gate on public data only, exactly as a clean checkout or CI sees it.
export CLASH_PRIVATE=none
export CLASH_CATALOG="$ROOT/data/generated/catalog.json"
TEMP="$(mktemp -d "${TMPDIR:-/tmp}/clash-verify.XXXXXXXX")"
trap 'rm -rf "$TEMP"' EXIT
cd "$ROOT"

MANIFEST="$ROOT/Cargo.toml"
BIN="$CARGO_TARGET_DIR/release/clash"
case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) BIN="$BIN.exe" ;;
esac

cargo fmt --manifest-path "$MANIFEST" --all -- --check
cargo build --manifest-path "$MANIFEST" --workspace --all-targets --release --offline
cargo test --manifest-path "$MANIFEST" --workspace --release --offline
cargo clippy --manifest-path "$MANIFEST" --workspace --all-targets --release --offline -- -D warnings

# Verify constructive TH17 base generation + tensors + Python script tests
"$BIN" th17 generate --count 3 --seed 20261205 --out "$TEMP/th17-gen"
test -s "$TEMP/th17-gen/candidates.jsonl"
test -s "$TEMP/th17-gen/tensors.f32"
python -m unittest discover -s scripts -p "test_*.py"
printf '%s\n' 'ALL CHECKS PASSED'
