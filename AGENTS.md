# Agent instructions

Pulse is a public repo: everything here is readable by anyone, so never commit secrets or personal paths.
`README.md` is the front page.
`docs/FEATURES.md` says how Pulse works, `docs/DEVELOPMENT.md` how to build and test it, `docs/RELEASING.md` how to release it, and `docs/MAINTAINING.md` is the one-page overview.

## Rules

- Never use the em dash; write a plain "-". `scripts/check-dashes.sh` checks it.
- Long Markdown: one sentence per line.
- Pulse is Windows only and never asks for administrator rights.
- The web demo (`apps/pulse-web-demo`) is Pulse's own panel built for the browser, and always matches the version people can install (`docs/RELEASING.md`, "Web demo").
  A pull request that adds a feature people see also shows it in the demo, or says in its description why it cannot.
  The demo is published by a release, after the owner's approval, never by hand ahead of one; a fix to the demo alone ships in a patch release.
- Squash-merge pull requests once CI is green; the pull request title becomes the commit message, so it must be a Conventional Commit.
- A release waits for the owner's word (`docs/RELEASING.md`, "Release"); never create a tag by hand.
