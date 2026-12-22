#!/usr/bin/env bash
# Checks that the public addresses serve the files just published: each file of
# the release, and the feed every installed Pulse reads
# (releases/latest/download/pulse-windows.json). GitHub can take minutes to
# catch up after publishing (a 404, or still the previous feed), so it asks
# again for up to five minutes.
#
#   scripts/verify-published.sh <folder of release files>
#
# Needs VERSION and GITHUB_REPOSITORY; no token. VERIFY_LIMIT and VERIFY_WAIT
# (seconds) and RELEASES_URL are for the tests.
set -euo pipefail

dir="${1:?usage: scripts/verify-published.sh <folder>}"
version="${VERSION:?VERSION is not set}"
base="${RELEASES_URL:-https://github.com/${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}/releases}"
limit="${VERIFY_LIMIT:-300}"
wait="${VERIFY_WAIT:-15}"
fetched="$(mktemp)"

# serves <url> <local file>: the address answers with exactly that file.
serves() {
  curl -fsSL --max-time 60 -H 'Cache-Control: no-cache' -o "$fetched" "$1" && cmp -s "$fetched" "$2"
}

SECONDS=0
while true; do
  stale=()
  for file in "$dir"/*; do
    url="$base/download/v$version/$(basename "$file")"
    serves "$url" "$file" || stale+=("$url")
  done
  url="$base/latest/download/pulse-windows.json"
  serves "$url" "$dir/pulse-windows.json" || stale+=("$url")
  if [ "${#stale[@]}" -eq 0 ]; then
    echo "The public addresses serve Pulse $version (after ${SECONDS}s)."
    exit 0
  fi
  if [ "$SECONDS" -ge "$limit" ]; then
    printf '::error::Not serving the published file after %ss: %s\n' "$SECONDS" "${stale[@]/#/}"
    exit 1
  fi
  echo "Not there yet (${SECONDS}s): ${stale[*]}"
  sleep "$wait"
done
