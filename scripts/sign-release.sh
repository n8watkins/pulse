#!/usr/bin/env bash
# The manual fallback when GitHub cannot release (docs/RELEASING.md, "By hand"): signs a
# release setup with Pulse's updater key, checks the signature with the app's
# own code, and writes the update feed next to the setup. Run from the
# repository root, in WSL, through pass-env so the key comes from the password
# store and is never typed or printed:
#
#   pass-env run -- scripts/sign-release.sh /mnt/c/.../Pulse-0.7.1-setup.exe
#
# Needs TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD (the
# names .env.pass maps to the store's entries), Node (npm) and the Rust
# toolchain. Writes <setup>.sig and pulse-windows.json in the setup's folder;
# publishes nothing.
set -euo pipefail

setup="${1:?usage: scripts/sign-release.sh <path to Pulse-<version>-setup.exe>}"
setup="$(realpath "$setup")"
name="$(basename "$setup")"
if [[ ! "$name" =~ ^Pulse-([0-9]+\.[0-9]+\.[0-9]+)-setup\.exe$ ]]; then
  echo "not a release setup name (Pulse-<version>-setup.exe): $name" >&2
  exit 1
fi
version="${BASH_REMATCH[1]}"
workspace="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
if [[ "$version" != "$workspace" ]]; then
  echo "the setup is $version but Cargo.toml says $workspace: sign from the commit it was built from" >&2
  exit 1
fi
if [[ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]; then
  echo "TAURI_SIGNING_PRIVATE_KEY is not set: run through pass-env run" >&2
  exit 1
fi

# The key leaves the environment here and is handed to the signer alone:
# neither npm nor cargo sees it.
key="$TAURI_SIGNING_PRIVATE_KEY"
password="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD-}"
unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD

# The signer at the version and hashes of scripts/signer's lockfile.
npm ci --ignore-scripts --prefix scripts/signer > /dev/null
TAURI_SIGNING_PRIVATE_KEY="$key" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$password" \
  bash scripts/sign-setup.sh "$setup" "$version"
unset key password

# The key built into this commit's Pulse accepts the setup for this version.
bash scripts/verify-release-setup.sh "$setup" "$version"

python3 scripts/write-feed.py --version "$version" --sig "$setup.sig" \
  --out "$(dirname "$setup")/pulse-windows.json"
