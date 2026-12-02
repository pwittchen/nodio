#!/usr/bin/env bash
# All checks CI runs (SPEC §15): frontend build + tests, rustfmt, clippy, cargo test.
set -euo pipefail
cd "$(dirname "$0")/.."
npm run build
npm test
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
