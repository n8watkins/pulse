#!/usr/bin/env bash
# Signs a release setup with Pulse's updater key, checks the signature with the
# app's own code, and writes the update feed next to the setup (README,
# "Release"). Run from the repository root, in WSL, through pass-env so the key
# comes from the password store and is never typed or printed:
#
#   pass-env run -- scripts/sign-release.sh /mnt/c/.../Pulse-0.7.1-setup.exe
#
# Needs TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD (the
# names .env.pass maps to the store's entries), Node (npx) and the Rust
# toolchain. Writes <setup>.sig and pulse-windows.json in the setup's folder;
# publishes nothing.
set -euo pipefail

TAURI_CLI="@tauri-apps/cli@2.12.4"

setup="${1:?usage: scripts/sign-release.sh <path to Pulse-<version>-setup.exe>}"
# Absolute: cargo runs the check below in apps/native.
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

# --app-version puts the version into the signed comment; every Pulse requires it.
npx --yes "$TAURI_CLI" signer sign --app-version "$version" "$setup" > /dev/null
echo "signed $setup"

# The key stays out of everything below.
unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD

# The key built into this commit's Pulse accepts the setup for this version.
PULSE_VERIFY_SETUP="$setup" PULSE_VERIFY_SIG="$setup.sig" PULSE_VERIFY_VERSION="$version" \
  cargo test --locked -p pulse-native -- --ignored release_setup_verifies --nocapture

python3 scripts/write-feed.py --version "$version" --sig "$setup.sig" \
  --out "$(dirname "$setup")/pulse-windows.json"
