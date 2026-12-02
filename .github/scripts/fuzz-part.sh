#!/usr/bin/env bash
# Runs one part of the fuzz tests (tests/fuzz.rs), so that several jobs run them at the same time.
# Part P of N runs tests P, P+N, P+2N, … of the sorted list, so a new test needs no change in the
# workflows. FUZZ_RUNS sets the cases per test. A failed test shows its FUZZ_SEED in the summary.
#
#   .github/scripts/fuzz-part.sh <part> <parts>
set -euo pipefail

part="${1:?part, from 1}"
parts="${2:?number of parts}"

tests=()
while read -r name; do
	tests+=("$name")
done < <(cargo test --locked --test fuzz -- --list --format terse | sed -n 's/: test$//p' | sort)
if [ "${#tests[@]}" -eq 0 ]; then
	echo "tests/fuzz.rs has no tests." >&2
	exit 1
fi
mine=()
for i in "${!tests[@]}"; do
	if [ $((i % parts)) -eq $((part - 1)) ]; then
		mine+=("${tests[$i]}")
	fi
done
if [ "${#mine[@]}" -eq 0 ]; then
	echo "Part $part of $parts has no test."
	exit 0
fi
echo "Part $part of $parts: ${mine[*]}"
"$(dirname "$0")/run-tests.sh" "Fuzz tests, part $part of $parts" \
	cargo test --locked --test fuzz -- --exact "${mine[@]}"
