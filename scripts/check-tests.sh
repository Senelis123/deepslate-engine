#!/usr/bin/env bash
# The guard that keeps a green build honest.
#
# Two failures this catches, both of which have shipped broken code in real projects:
#   1. a crate whose tests are all filtered out, so `cargo test` reports success having run nothing;
#   2. a run that reports fewer passing tests than exist, which means something was skipped.
#
# It is deliberately not clever: list the tests, run them, compare the counts, fail loudly.
set -euo pipefail

crates=(ds-nbt ds-json ds-proto ds-core ds-harness ds-trace ds-world ds-worldgen ds-worldgen-vanilla ds-light ds-vanilla ds-chunk ds-parity)
total_listed=0

for crate in "${crates[@]}"; do
    listed=$(cargo test -p "$crate" -- --list 2>/dev/null | grep -c ': test$' || true)
    if [ "$listed" -eq 0 ]; then
        echo "::error::crate $crate lists no tests; a suite that runs nothing is not a pass"
        exit 1
    fi
    echo "$crate: $listed tests listed"
    total_listed=$((total_listed + listed))
done

echo "--- running the workspace test suite"
set +e
output=$(cargo test --workspace --all-targets 2>&1)
status=$?
set -e
if [ "$status" -ne 0 ]; then
    echo "$output"
    echo "::error::the test suite failed"
    exit "$status"
fi

passed=$(printf '%s\n' "$output" | grep -oE '[0-9]+ passed' | awk '{sum += $1} END {print sum + 0}')
echo "$output" | grep -E 'test result:' || true
echo "listed=$total_listed passed=$passed"

if [ "$passed" -lt "$total_listed" ]; then
    echo "::error::only $passed of $total_listed tests ran; something was filtered out"
    exit 1
fi
echo "guard ok: every listed test ran"
