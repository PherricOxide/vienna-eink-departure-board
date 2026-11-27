#!/usr/bin/env bash
# Mutation testing of departure-board-core with cargo-mutants. Fails if any mutant
# survives (a code change no test notices). Every survivor needs a test, or a
# rewrite if it is an equivalent mutant.
#
#   scripts/mutants.sh            # all mutants (~2 min with 6 jobs)
#   scripts/mutants.sh --staged   # only mutants on lines changed in the index
set -euo pipefail
cd "$(dirname "$0")/.."

args=(-p departure-board-core --no-shuffle --jobs "${MUTANTS_JOBS:-6}")
if [[ "${1:-}" == "--staged" ]]; then
  diff_file="$(mktemp)"
  trap 'rm -f "$diff_file"' EXIT
  git diff --cached -- core/src > "$diff_file"
  if [[ ! -s "$diff_file" ]]; then
    echo "== mutants: no staged changes in core/src"
    exit 0
  fi
  args+=(--in-diff "$diff_file")
fi

echo "== mutants (departure-board-core)"
# exit 2 = a mutant survived (fail). exit 3 = only timeouts: the mutant
# turned a loop infinite, so the tests did not pass on it, i.e. it was caught.
status=0
cargo mutants "${args[@]}" || status=$?
if [[ $status -eq 3 ]]; then
  echo "== mutants: timeouts count as caught (mutant made a loop endless)"
  status=0
fi
exit "$status"
