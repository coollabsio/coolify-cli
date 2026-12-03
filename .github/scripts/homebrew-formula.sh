#!/usr/bin/env bash
# Prints the Homebrew formula of a release, for the tap coollabsio/homebrew-coolify-cli. It has
# the same name as the formula of the Go CLI (v1), so `brew upgrade` goes from v1 to v2.
#
#   .github/scripts/homebrew-formula.sh VERSION CHECKSUMS > coolify-cli.rb
#
# VERSION is 2.0.0 (no v), CHECKSUMS the checksums.txt of the release. The archive URLs
# point to the releases of GITHUB_REPOSITORY.
set -euo pipefail

[[ $# -eq 2 ]] || {
	echo "usage: $0 VERSION CHECKSUMS" >&2
	exit 2
}
version=$1
sums=$2
repo=${GITHUB_REPOSITORY:-ShadowsWorkshop/coolify-cli-v2}

# The URL and the SHA-256 of one archive, as two formula lines.
archive() {
	local name="coolify_${version}_$1.tar.gz" sha
	sha=$(awk -v name="$name" '$2 == name { print $1 }' "$sums")
	[[ $sha =~ ^[0-9a-f]{64}$ ]] || {
		echo "no SHA-256 of $name in $sums" >&2
		exit 1
	}
	echo "      url \"https://github.com/$repo/releases/download/v$version/$name\""
	echo "      sha256 \"$sha\""
}

# Assignments, so that a missing archive stops the script (set -e).
mac_intel=$(archive darwin_amd64)
mac_arm=$(archive darwin_arm64)
linux_intel=$(archive linux_amd64)
linux_arm=$(archive linux_arm64)

cat <<EOF
# typed: false
# frozen_string_literal: true

# Made by the release workflow of https://github.com/$repo. Do not edit.
class CoolifyCli < Formula
  desc "Command-line interface for Coolify"
  homepage "https://coolify.io"
  version "$version"
  license "Apache-2.0"

  on_macos do
    on_intel do
$mac_intel
    end
    on_arm do
$mac_arm
    end
  end

  on_linux do
    on_intel do
$linux_intel
    end
    on_arm do
$linux_arm
    end
  end

  def install
    bin.install "coolify"
  end

  test do
    assert_equal version.to_s, shell_output("#{bin}/coolify version").strip
  end
end
EOF
