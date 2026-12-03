#!/usr/bin/env bash
# Runs a test command (cargo test) with its output in the log as before, and writes a summary for
# the run page, as the Terraform provider does: the passed, failed, and ignored tests, the test
# files with a failure, and each failed test with the first lines of its output (the panic, and
# FUZZ_SEED of a fuzz test). It exits with the status of the command. Without
# GITHUB_STEP_SUMMARY it only runs the command.
#
#   .github/scripts/run-tests.sh "Live tests: apps" cargo test --locked --test live_apps
set -uo pipefail

title="${1:?a title for the summary}"
shift
summary="${GITHUB_STEP_SUMMARY:-/dev/null}"
log="$(mktemp)"
trap 'rm -f "$log"' EXIT

"$@" 2>&1 | tee "$log"
status="${PIPESTATUS[0]}"

awk -v title="$title" -v status="$status" '
	function close_block() {
		if (open_block) { sub(/\n+$/, "\n", details); details = details "```\n" }
		open_block = 0; capture = 0
	}
	{ last[NR % 25] = $0 }
	# The test binary: "Running tests/apps.rs (target/…)", "Running unittests src/main.rs (…)".
	/^ *Running / { file = ($2 == "unittests") ? $3 : $2; next }
	/^ *Doc-tests / { file = "doc tests of " $2; next }
	/^test result: / {
		close_block()
		pass += $4; fail += $6; skip += $8; files++
		if ($6 > 0) failed_files = failed_files "| " file " | " $4 " | " $6 " | " $8 " |\n"
		next
	}
	# The output of a failed test, up to the next one or the list of names.
	/^---- .* stdout ----$/ {
		close_block()
		details = details "\n#### " file ": " $2 "\n\n```\n"
		open_block = 1; capture = 1; lines = 0
		next
	}
	capture && /^failures:$/ { close_block(); next }
	capture && lines < 25 && !(lines == 0 && $0 == "") { details = details $0 "\n"; lines++ }
	END {
		close_block()
		mark = (status == 0) ? "✅" : "❌"
		print "### " mark " " title
		print ""
		print pass + 0 " passed, " fail + 0 " failed, " skip + 0 " ignored, in " files + 0 " test runs."
		if (failed_files != "") {
			print ""
			print "| File | Passed | Failed | Ignored |"
			print "|---|---|---|---|"
			printf "%s", failed_files
		}
		if (details != "") {
			printf "%s", details
		} else if (status != 0) {
			# A build error, or a crash outside a test: the end of the output.
			print ""
			print "The command failed outside a test. The end of its output:"
			print ""
			print "```"
			for (i = NR - 24; i <= NR; i++) if (i > 0) print last[i % 25]
			print "```"
		}
		print ""
	}
' "$log" >>"$summary"

exit "$status"
