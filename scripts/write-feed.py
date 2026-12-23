#!/usr/bin/env python3
"""Writes Pulse's update feed, pulse-windows.json (docs/RELEASING.md, "Release").

Every installed Pulse reads the newest release's copy of this file
(https://github.com/n8watkins/pulse/releases/latest/download/pulse-windows.json)
and offers the version it names. The format is the one tauri-plugin-updater
and n8-update read:

    {"version": "0.7.1", "notes": "...", "pub_date": "2026-12-08T00:00:00Z",
     "platforms": {"windows-x86_64": {"url": "...", "signature": "..."}}}

The signature is the content of the .sig file that
`tauri signer sign --app-version <version>` writes next to the setup.

    python3 scripts/write-feed.py --version 0.7.1 --sig Pulse-0.7.1-setup.exe.sig \
        --out pulse-windows.json [--url <setup url>] [--notes "..."]

Without --url the setup's address is the release's own:
https://github.com/n8watkins/pulse/releases/download/v<version>/Pulse-<version>-setup.exe
Standard library only; reads no secret.
"""

import argparse
import base64
import datetime
import json
import re
import sys

REPO = "n8watkins/pulse"


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--version", required=True, help="x.y.z, as published (tag v<version>)")
    p.add_argument("--sig", required=True, help="the .sig file tauri signer sign wrote")
    p.add_argument("--out", required=True, help="where to write the feed")
    p.add_argument("--url", help="the setup's address (default: the release asset)")
    p.add_argument("--notes", default="", help="release notes (optional)")
    a = p.parse_args()

    if not re.fullmatch(r"\d+\.\d+\.\d+", a.version):
        sys.exit(f"--version must be x.y.z: {a.version}")
    with open(a.sig, encoding="utf-8") as f:
        signature = f.read().strip()
    # A Tauri signature is the base64 of minisign's text; its trusted comment
    # must name this version (`--app-version`), or every Pulse refuses it.
    try:
        text = base64.b64decode(signature, validate=True).decode("utf-8")
    except ValueError as e:
        sys.exit(f"{a.sig} is not a Tauri signature (base64 of minisign's text): {e}")
    trusted = [line for line in text.splitlines() if line.startswith("trusted comment:")]
    if not trusted or not re.search(rf"\tversion:{re.escape(a.version)}(\t|$)", trusted[0]):
        sys.exit(
            f"{a.sig} was not signed for version {a.version} "
            "(sign with `tauri signer sign --app-version <version>`)"
        )

    url = a.url or (
        f"https://github.com/{REPO}/releases/download/v{a.version}/Pulse-{a.version}-setup.exe"
    )
    feed = {
        "version": a.version,
        "notes": a.notes,
        "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": {"windows-x86_64": {"url": url, "signature": signature}},
    }
    with open(a.out, "w", encoding="utf-8", newline="\n") as f:
        json.dump(feed, f, indent=2)
        f.write("\n")
    print(f"wrote {a.out}: Pulse {a.version} at {url}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
