#!/usr/bin/env bash
# The guard that keeps a green build honest.
#
# Two failures this catches, both of which have shipped broken code in real projects:
#   1. a crate whose tests are all filtered out, so `cargo test` reports success having run nothing;
#   2. a run that reports fewer passing tests than exist, which means something was skipped.
#
# It is deliberately not clever: list the tests, run them, compare the counts, fail loudly.
set -euo pipefail

# ds-bench is a binary that runs the whole benchmark suite; it has no test that finishes in seconds yet,
# so it is not in the guard. Put it back the moment it has one - the guard is what keeps a green build honest.
crates=(ds-block ds-chunk ds-command ds-core ds-entity ds-harness ds-item ds-json ds-light ds-nbt ds-noise ds-parity ds-proto ds-redstone ds-redstone-oracle ds-tag ds-trace ds-vanilla ds-world ds-worldgen ds-worldgen-vanilla)
total_listed=0

for crate in "${crates[@]}"; do
    # --all-targets, because that is what the run below uses: without it the listing also counts the
    # crate's doctests, which `--all-targets` never runs, and the totals disagree by however many
    # examples a doc comment happens to carry.
    listed=$(cargo test -p "$crate" --all-targets -- --list 2>/dev/null | grep -c ': test$' || true)
    if [ "$listed" -eq 0 ]; then
        echo "::error::crate $crate lists no tests; a suite that runs nothing is not a pass"
        exit 1
    fi
    echo "$crate: $listed tests listed"
    total_listed=$((total_listed + listed))
done

echo "--- running the workspace test suite"
# The vanilla fixtures are the game's own output and are not in this repository: they are generated locally
# from the official server jar (scripts/fetch-vanilla-fixtures.sh). When they are absent the tests that need
# them are reported as ignored rather than quietly dropped, and the count check below still has to add up.
if [ -f fixtures/vanilla-26.4.1/registries.json ] && [ -f fixtures/vanilla-26.4.1/chunk_0000.nbt.gz ]; then
    echo "vanilla fixtures present: the data-gated tests run too"
    include=(-- --include-ignored)
else
    echo "vanilla fixtures absent: the data-gated tests are reported, not run"
    echo "  generate them with: MC_SERVER_JAR=/path/to/server.jar bash scripts/fetch-vanilla-fixtures.sh"
    include=()
fi
set +e
output=$(cargo test --workspace --all-targets "${include[@]}" 2>&1)
status=$?
set -e
if [ "$status" -ne 0 ]; then
    echo "$output"
    echo "::error::the test suite failed"
    exit "$status"
fi

passed=$(printf '%s\n' "$output" | grep -oE '[0-9]+ passed' | awk '{sum += $1} END {print sum + 0}')
ignored=$(printf '%s\n' "$output" | grep -oE '[0-9]+ ignored' | awk '{sum += $1} END {print sum + 0}')
echo "$output" | grep -E 'test result:' || true
echo "listed=$total_listed passed=$passed ignored=$ignored"

if [ "$passed" -eq "$total_listed" ]; then
    echo "guard ok: every listed test ran"
    exit 0
fi
if [ "${#include[@]}" -eq 0 ] && [ $((passed + ignored)) -eq "$total_listed" ] && [ "$ignored" -gt 0 ]; then
    echo "guard ok: $passed ran, $ignored are data-gated because the vanilla fixtures are absent"
    exit 0
fi
echo "::error::only $passed of $total_listed tests ran and $ignored were ignored; something was filtered out"
exit 1
