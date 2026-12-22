#!/usr/bin/env bash
# The first job of .github/workflows/release.yml: refuses, before anything is
# built, a release that must not happen. Run from the repository root.
#
#   VERSION=0.11.0 DRY_RUN=true scripts/release-check.sh
#
# VERSION  x.y.z, the workspace version in Cargo.toml, with notes in
#          release-notes/<version>.md.
# DRY_RUN  "true" or "false". A real run ("false") also needs GH_TOKEN,
#          GITHUB_REPOSITORY, GITHUB_REF and OWNER: it runs only from main of
#          n8watkins/pulse, for a version that is new, with the environment
#          `release` set up (scripts/release-environment.sh).
#
# With GITHUB_OUTPUT set, writes version= and dry_run= for the later jobs.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/release-lib.sh
. "$here/release-lib.sh"

version="${VERSION-}"
dry_run="${DRY_RUN-}"
[ "$dry_run" = "true" ] || [ "$dry_run" = "false" ] || refuse "DRY_RUN must be true or false, not '$dry_run'."
is_version "$version" || refuse "'$version' is not a version like 0.11.0 (no leading v)."

workspace="$(awk '/^\[/ { p = ($0 == "[workspace.package]") } p && /^version = / { gsub(/"/, "", $3); print $3; exit }' Cargo.toml)"
[ "$workspace" = "$version" ] || refuse "Cargo.toml says $workspace, not $version: the version is raised in a pull request first."

notes="release-notes/$version.md"
grep -q '[^[:space:]]' "$notes" 2> /dev/null \
  || refuse "$notes is missing or empty: the version's pull request adds it (release-notes/README.md)."

if [ "$dry_run" = "false" ]; then
  [ "${GITHUB_REPOSITORY-}" = "n8watkins/pulse" ] || refuse "Only n8watkins/pulse publishes Pulse, not '${GITHUB_REPOSITORY-}'."
  [ "${GITHUB_REF-}" = "refs/heads/main" ] || refuse "Only a dry run may run from ${GITHUB_REF-}: publishing signs with the updater key, so it runs from main."
  require_no_tag "$version"
  require_no_release "$version"
  require_newer_than_latest "$version"
  bash "$here/release-environment.sh"
fi

if [ -n "${GITHUB_OUTPUT-}" ]; then
  { echo "version=$version"; echo "dry_run=$dry_run"; } >> "$GITHUB_OUTPUT"
fi
echo "Pulse $version from commit ${GITHUB_SHA:-(local)}, dry run: $dry_run."
