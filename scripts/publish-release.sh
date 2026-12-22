#!/usr/bin/env bash
# The publish job of .github/workflows/release.yml: makes the release v<version>
# at the built commit, as a draft with every file first and published as latest
# only then, so a release never appears without its installer and feed.
# Run from the repository root.
#
#   scripts/publish-release.sh <folder of release files>
#
# Needs VERSION, GITHUB_SHA, GITHUB_REPOSITORY and GH_TOKEN (contents: write).
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/release-lib.sh
. "$here/release-lib.sh"

dir="${1:?usage: scripts/publish-release.sh <folder>}"
version="${VERSION:?VERSION is not set}"
sha="${GITHUB_SHA:?GITHUB_SHA is not set}"
repo="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}"
is_version "$version" || refuse "'$version' is not a version."
notes="release-notes/$version.md"

files=("Pulse-$version-SHA256SUMS.txt" "Pulse-$version-setup.exe" "Pulse-$version-setup.exe.sig" "pulse-windows.json")
expected="$(printf '%s\n' "${files[@]}" | LC_ALL=C sort)"
have="$(find "$dir" -mindepth 1 -printf '%P\n' | LC_ALL=C sort)"
[ "$have" = "$expected" ] || refuse "$dir holds other files than a release: $have"
(cd "$dir" && sha256sum --check --strict "Pulse-$version-SHA256SUMS.txt") || refuse "The files do not match their checksums."

# Asked again here: the approval may have waited for days, and only this job's
# token sees drafts.
require_no_tag "$version"
require_no_release "$version"
require_newer_than_latest "$version"

gh release create "v$version" --repo "$repo" --draft --target "$sha" \
  --title "Pulse $version" --notes-file "$notes" "${files[@]/#/$dir/}"

uploaded="$(gh release view "v$version" --repo "$repo" --json assets --jq '.assets[].name' | LC_ALL=C sort)"
[ "$uploaded" = "$expected" ] || refuse "The draft v$version holds '$uploaded', not the release's files; delete the draft and run the job again."

gh release edit "v$version" --repo "$repo" --draft=false --latest

# GitHub can take a moment to show the tag it just made. The release is public
# by now, so a slow answer must not fail the job and skip the checks after it.
# TAG_WAIT (seconds between tries) is for the tests.
tagged=""
for _ in {1..10}; do
  tagged="$(gh api "repos/$repo/git/ref/tags/v$version" --jq .object.sha 2> /dev/null)" && break
  tagged=""
  sleep "${TAG_WAIT:-6}"
done
[ -n "$tagged" ] || refuse "Pulse $version is published, but GitHub does not show its tag v$version: check the release now."
[ "$tagged" = "$sha" ] ||refuse "v$version points at $tagged, not the built commit $sha: check the release now."
echo "Published Pulse $version at $sha."
