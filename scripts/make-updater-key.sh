#!/usr/bin/env bash
# Makes Pulse's updater key pair, once (docs/RELEASING.md, "Updates"). The private half
# goes straight into the password store and is never printed; only the public
# half is printed, for PULSE_KEY in apps/native/src/update.rs.
#
#   pass-env generate pulse/TAURI_SIGNING_PRIVATE_KEY_PASSWORD
#   pass-env run -e TAURI_SIGNING_PRIVATE_KEY_PASSWORD=pulse/TAURI_SIGNING_PRIVATE_KEY_PASSWORD \
#     -- scripts/make-updater-key.sh
#
# The key is permanent: every installed Pulse trusts only the public key it
# was built with. Running this again would make a different key, so it refuses
# when the entry already exists.
set -euo pipefail

TAURI_CLI="@tauri-apps/cli@2.12.4"
ENTRY="pulse/TAURI_SIGNING_PRIVATE_KEY"

if [[ -z "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]]; then
  echo "TAURI_SIGNING_PRIVATE_KEY_PASSWORD is not set: run through pass-env run (see the top of this file)" >&2
  exit 1
fi
store="${PASSWORD_STORE_DIR:-$HOME/.password-store}"
if [[ -e "$store/$ENTRY.gpg" ]]; then
  echo "$ENTRY already exists: Pulse's key is permanent and is not made twice" >&2
  exit 1
fi

umask 077
work="$(mktemp -d /dev/shm/pulse-key.XXXXXXXX)"
trap 'rm -rf "$work"' EXIT

# Without -p and with --ci the tool would use an empty password, so it is passed.
npx --yes "$TAURI_CLI" signer generate --ci -w "$work/key" \
  -p "$TAURI_SIGNING_PRIVATE_KEY_PASSWORD" > /dev/null 2>&1
[[ -s "$work/key" && -s "$work/key.pub" ]] || { echo "the key files were not written" >&2; exit 1; }

# Prove the pair before it is stored: the key signs with this password, and
# not with an empty one.
printf 'MZ pulse key check\n' > "$work/probe.exe"
TAURI_SIGNING_PRIVATE_KEY="$(cat "$work/key")" \
  npx --yes "$TAURI_CLI" signer sign --app-version 0.0.0 "$work/probe.exe" > /dev/null 2>&1
[[ -s "$work/probe.exe.sig" ]] || { echo "the new key did not sign with its password" >&2; exit 1; }
rm -f "$work/probe.exe.sig"
if TAURI_SIGNING_PRIVATE_KEY="$(cat "$work/key")" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="" \
  npx --yes "$TAURI_CLI" signer sign --app-version 0.0.0 "$work/probe.exe" > /dev/null 2>&1 \
  && [[ -s "$work/probe.exe.sig" ]]; then
  echo "the new key signs without a password: not stored" >&2
  exit 1
fi

pass-env set "$ENTRY" < "$work/key" > /dev/null
echo "stored $ENTRY"
echo "PUBLIC KEY (for PULSE_KEY):"
cat "$work/key.pub"
echo
