#!/usr/bin/env bash
# Checks <setup> and <setup>.sig with Pulse's own code, the check every
# installed copy makes (update::tests::release_setup_verifies). Run from the
# repository root; reads no secret.
#
#   scripts/verify-release-setup.sh <setup> <x.y.z>
#       against the updater key built into this commit
#   scripts/verify-release-setup.sh <setup> <x.y.z> <throwaway.pub>
#       a dry run: a test build that trusts that throwaway key instead
set -euo pipefail

setup="${1:?usage: scripts/verify-release-setup.sh <setup> <version> [throwaway.pub]}"
version="${2:?usage: scripts/verify-release-setup.sh <setup> <version> [throwaway.pub]}"
# Absolute: cargo runs the test in apps/native.
setup="$(realpath "$setup")"

features=()
unset PULSE_TEST_UPDATE_PUBKEY
if [ -n "${3-}" ]; then
  PULSE_TEST_UPDATE_PUBKEY="$(cat "$3")"
  export PULSE_TEST_UPDATE_PUBKEY
  features=(--features test-updates)
fi

log="$(mktemp)"
PULSE_VERIFY_SETUP="$setup" PULSE_VERIFY_SIG="$setup.sig" PULSE_VERIFY_VERSION="$version" \
  cargo test --locked -p pulse-native "${features[@]}" -- --ignored release_setup_verifies --nocapture 2>&1 | tee "$log"
# A renamed or removed test would "pass" by running nothing.
if ! grep -q '^verified: ' "$log"; then
  echo "::error::The verification test did not run: nothing was checked."
  exit 1
fi
