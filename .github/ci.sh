#!/usr/bin/env bash
set -euo pipefail

echo "=== QG-001: cargo fmt ==="
cargo fmt --all -- --check

echo "=== QG-002: cargo clippy ==="
cargo clippy --all-targets -- -D warnings

echo "=== QG-003: cargo test ==="
cargo test --all-targets
