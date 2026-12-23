#!/usr/bin/env bash
# Signs one setup with the key in TAURI_SIGNING_PRIVATE_KEY (and
# TAURI_SIGNING_PRIVATE_KEY_PASSWORD), writing <setup>.sig next to it. The
# setup is only read, never run.
#
#   npm ci --ignore-scripts --prefix scripts/signer   # first, without the key
#   scripts/sign-setup.sh <setup> <x.y.z>
#
# The signer is the Tauri CLI of scripts/signer's lockfile, so what runs with
# the key is pinned by hash. Nothing is downloaded here.
set -euo pipefail

setup="${1:?usage: scripts/sign-setup.sh <setup> <version>}"
version="${2:?usage: scripts/sign-setup.sh <setup> <version>}"
cli="$(cd "$(dirname "$0")" && pwd)/signer/node_modules/.bin/tauri"
if [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  echo "::error::TAURI_SIGNING_PRIVATE_KEY is not set: the environment 'release' needs the secret (docs/RELEASING.md, \"One-time setup\"), or run through pass-env."
  exit 1
fi
# An unset password would make the CLI ask for one and wait.
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD-}"
[ -x "$cli" ] || { echo "::error::$cli is missing: run npm ci --ignore-scripts --prefix scripts/signer first."; exit 1; }
[ -f "$setup" ] || { echo "::error::No setup at $setup."; exit 1; }

# The key and its password reach the CLI through the environment only (never
# the command line). --app-version puts the version into the signed comment;
# every Pulse requires it.
"$cli" signer sign --app-version "$version" "$setup" > /dev/null
echo "signed $(basename "$setup")"
