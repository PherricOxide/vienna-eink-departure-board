#!/usr/bin/env bash
# Quality gate: rustfmt, clippy (pedantic, see [lints] in Cargo.toml), host
# tests incl. screenshots, and >=95% coverage of the hardware-independent
# core. Run by .githooks/pre-commit. Mutation testing: scripts/mutants.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

MIN_COVERAGE=95

echo "== fmt"
cargo fmt --all --check
(cd firmware && cargo fmt --check)

echo "== clippy pedantic (host)"
cargo clippy --workspace --all-targets -- -D warnings

echo "== tests + coverage (departure-board-core, min ${MIN_COVERAGE}% lines & regions)"
cargo llvm-cov -p departure-board-core \
  --fail-under-lines "$MIN_COVERAGE" \
  --fail-under-regions "$MIN_COVERAGE" \
  --summary-only

if [[ "${SKIP_FIRMWARE:-0}" != "1" ]]; then
  echo "== firmware clippy pedantic (riscv32imac, release)"
  # build.rs needs config.toml (gitignored); a fresh clone gets the sample
  [[ -f config.toml ]] || cp config.example.toml config.toml
  (cd firmware && cargo clippy --release -- -D warnings)
fi
echo "== all checks passed"
