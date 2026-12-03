#!/usr/bin/env bash
# All checks CI runs (SPEC §15) except e2e and audit: frontend build + tests, rustfmt, cargo lint, cargo test.
set -euo pipefail
cd "$(dirname "$0")/.."
npm run build
npm test
cargo fmt --all --check
cargo lint
cargo test --workspace
