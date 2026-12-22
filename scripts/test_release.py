"""Tests of the release scripts that .github/workflows/release.yml runs.

    python3 -B -m unittest discover -s scripts -p 'test_release.py'

A fake `gh` on PATH stands in for GitHub; nothing here reaches it, and no key
is read. Standard library only (Linux: bash, jq, curl, sha256sum).
"""

import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import unittest

SCRIPTS = pathlib.Path(__file__).resolve().parent
ROOT = SCRIPTS.parent
VERSION = "1.2.3"
SHA = "a" * 40
NOT_FOUND = "gh: Not Found (HTTP 404)"

# Answers `gh api <path>` from $FAKE_GH/api.json ({path: [status, text]}), and
# records `gh release ...` calls, standing in for the release it makes.
FAKE_GH = r"""#!/usr/bin/env python3
import json, os, pathlib, sys
here = pathlib.Path(os.environ["FAKE_GH"])
args = sys.argv[1:]
with open(here / "calls", "a") as f:
    f.write(json.dumps(args) + "\n")
if args[0] == "api":
    status, text = json.loads((here / "api.json").read_text()).get(args[1], [1, "gh: Not Found (HTTP 404)"])
    print(text, file=sys.stderr if status else sys.stdout)
    sys.exit(status)
if args[:2] == ["release", "create"]:
    names = [pathlib.Path(a).name for a in args if "release-files/" in a]
    (here / "assets").write_text("".join(n + "\n" for n in names))
elif args[:2] == ["release", "view"]:
    print((here / "assets").read_text(), end="")
"""


def environment(**changes):
    env = {
        "can_admins_bypass": False,
        "protection_rules": [
            {
                "type": "required_reviewers",
                "prevent_self_review": False,
                "reviewers": [{"type": "User", "reviewer": {"login": "n8watkins"}}],
            }
        ],
        "deployment_branch_policy": {"custom_branch_policies": True},
    }
    env.update(changes)
    return env


class Base(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dir = pathlib.Path(temp.name)
        (self.dir / "bin").mkdir()
        gh = self.dir / "bin" / "gh"
        gh.write_text(FAKE_GH)
        gh.chmod(0o755)
        (self.dir / "Cargo.toml").write_text(f'[workspace.package]\nversion = "{VERSION}"\n')
        (self.dir / "release-notes").mkdir()
        (self.dir / "release-notes" / f"{VERSION}.md").write_text("## Pulse\n")
        repo = "repos/n8watkins/pulse"
        self.api = {
            f"{repo}/releases": [0, "v1.2.2\tPulse 1.2.2"],
            f"{repo}/releases/latest": [0, "v1.2.2"],
            f"{repo}/environments/release": [0, json.dumps(environment())],
            f"{repo}/environments/release/deployment-branch-policies": [
                0,
                json.dumps({"branch_policies": [{"name": "main", "type": "branch"}]}),
            ],
        }

    def run_script(self, script, *args, **env):
        (self.dir / "api.json").write_text(json.dumps(self.api))
        base = {
            "PATH": f"{self.dir / 'bin'}:{os.environ['PATH']}",
            "FAKE_GH": str(self.dir),
            "GITHUB_REPOSITORY": "n8watkins/pulse",
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_SHA": SHA,
            "OWNER": "n8watkins",
            "VERSION": VERSION,
        }
        base.update(env)
        return subprocess.run(
            ["bash", str(SCRIPTS / script), *args], cwd=self.dir, env=base, capture_output=True, text=True
        )

    def assertRefused(self, result, words):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(words, result.stdout + result.stderr)

    def assertPassed(self, result):
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


class Check(Base):
    def check(self, dry_run="false", **env):
        return self.run_script("release-check.sh", DRY_RUN=dry_run, **env)

    def test_a_ready_release_passes_and_names_its_outputs(self):
        out = self.dir / "output"
        self.assertPassed(self.check(GITHUB_OUTPUT=str(out)))
        self.assertEqual(out.read_text(), f"version={VERSION}\ndry_run=false\n")

    def test_a_dry_run_needs_neither_main_nor_the_environment(self):
        self.api = {}
        self.assertPassed(self.check("true", GITHUB_REF="refs/heads/feat/x"))

    def test_versions(self):
        for bad in ["v1.2.3", "1.2", "1.02.3", "1.2.3-rc.1", "1.2.3\n1.2.3", "1.2.3; true", ""]:
            self.assertRefused(self.check("true", VERSION=bad), "is not a version")
        self.assertRefused(self.check("true", VERSION="1.2.4"), f"Cargo.toml says {VERSION}, not 1.2.4")
        self.assertRefused(self.check("yes"), "DRY_RUN must be true or false")

    def test_notes_missing_or_empty(self):
        notes = self.dir / "release-notes" / f"{VERSION}.md"
        notes.write_text(" \n\n")
        self.assertRefused(self.check("true"), "is missing or empty")
        notes.unlink()
        self.assertRefused(self.check("true"), "is missing or empty")

    def test_only_main_of_this_repository_publishes(self):
        self.assertRefused(self.check(GITHUB_REF="refs/heads/feat/x"), "runs from main")
        self.assertRefused(self.check(GITHUB_REF=f"refs/tags/v{VERSION}"), "runs from main")
        self.assertRefused(self.check(GITHUB_REPOSITORY="someone/pulse"), "Only n8watkins/pulse")

    def test_an_existing_tag_or_release(self):
        tag = f"repos/n8watkins/pulse/git/ref/tags/v{VERSION}"
        self.api[tag] = [0, "{}"]
        self.assertRefused(self.check(), "already exists")
        self.api[tag] = [1, "gh: Server Error (HTTP 500)"]
        self.assertRefused(self.check(), "Could not tell")
        del self.api[tag]
        for row in [f"v{VERSION}\tsomething", f"untagged-1\tPulse {VERSION}"]:
            self.api["repos/n8watkins/pulse/releases"] = [0, row]
            self.assertRefused(self.check(), "A release for")
        self.api["repos/n8watkins/pulse/releases"] = [1, "gh: Server Error (HTTP 500)"]
        self.assertRefused(self.check(), "Could not list")

    def test_not_older_than_the_latest_release(self):
        self.api["repos/n8watkins/pulse/releases/latest"] = [0, "v1.10.0"]
        self.assertRefused(self.check(), "is not newer than the latest release, 1.10.0")
        self.api["repos/n8watkins/pulse/releases/latest"] = [1, "gh: Server Error (HTTP 500)"]
        self.assertRefused(self.check(), "Could not read the latest release")
        self.api["repos/n8watkins/pulse/releases/latest"] = [1, NOT_FOUND]
        self.assertPassed(self.check())

    def test_the_environment(self):
        path = "repos/n8watkins/pulse/environments/release"
        del self.api[path]
        self.assertRefused(self.check(), "no readable environment 'release'")
        other = {"type": "User", "reviewer": {"login": "someone"}}
        rule = environment()["protection_rules"][0]
        for changes, words in [
            ({"protection_rules": []}, "required reviewers are not exactly"),
            ({"protection_rules": [{**rule, "reviewers": rule["reviewers"] + [other]}]}, "not exactly"),
            ({"protection_rules": [{**rule, "prevent_self_review": True}]}, "Prevent self-review"),
            ({"can_admins_bypass": True}, "admins can bypass"),
            ({"deployment_branch_policy": None}, "does not limit which branches"),
        ]:
            self.api[path] = [0, json.dumps(environment(**changes))]
            self.assertRefused(self.check(), words)
        self.api[path] = [0, json.dumps(environment())]
        policies = {"branch_policies": [{"name": "main", "type": "branch"}, {"name": "v*", "type": "tag"}]}
        self.api[f"{path}/deployment-branch-policies"] = [0, json.dumps(policies)]
        self.assertRefused(self.check(), "not exactly branch:main")


class Publish(Base):
    def setUp(self):
        super().setUp()
        self.files = self.dir / "release-files"
        self.files.mkdir()
        names = [f"Pulse-{VERSION}-setup.exe", f"Pulse-{VERSION}-setup.exe.sig", "pulse-windows.json"]
        for name in names:
            (self.files / name).write_text(name)
        sums = "".join(f"{hashlib.sha256(n.encode()).hexdigest()}  {n}\n" for n in names)
        (self.files / f"Pulse-{VERSION}-SHA256SUMS.txt").write_text(sums)
        self.tag = f"repos/n8watkins/pulse/git/ref/tags/v{VERSION}"

    def calls(self):
        lines = (self.dir / "calls").read_text().splitlines()
        return [call for call in map(json.loads, lines) if call[0] == "release"]

    def test_a_draft_with_every_file_then_latest(self):
        # The tag is absent when asked first; publishing makes it.
        gh = self.dir / "bin" / "gh"
        gh.write_text(
            FAKE_GH.replace(
                'elif args[:2] == ["release", "view"]:',
                'elif args[:2] == ["release", "edit"]:\n'
                '    api = json.loads((here / "api.json").read_text())\n'
                f'    api["{self.tag}"] = [0, "{SHA}"]\n'
                '    (here / "api.json").write_text(json.dumps(api))\n'
                'elif args[:2] == ["release", "view"]:',
            )
        )
        self.assertPassed(self.run_script("publish-release.sh", "release-files"))
        create, view, edit = self.calls()
        self.assertIn("--draft", create)
        self.assertEqual(create[create.index("--target") + 1], SHA)
        self.assertEqual(create[create.index("--title") + 1], f"Pulse {VERSION}")
        self.assertEqual(sum("release-files/" in a for a in create), 4)
        self.assertEqual(edit[:3], ["release", "edit", f"v{VERSION}"])
        self.assertIn("--latest", edit)
        self.assertIn("--draft=false", edit)

    def test_the_tag_must_show_up_after_publishing(self):
        # This fake gh publishes without ever making the tag.
        result = self.run_script("publish-release.sh", "release-files", TAG_WAIT="0")
        self.assertRefused(result, "does not show its tag")
        asked = [json.loads(line) for line in (self.dir / "calls").read_text().splitlines()]
        self.assertEqual(sum(call[:2] == ["api", self.tag] for call in asked), 11)

    def test_nothing_is_made_when_something_is_wrong(self):
        self.api[self.tag] = [0, SHA]
        self.assertRefused(self.run_script("publish-release.sh", "release-files"), "already exists")
        del self.api[self.tag]
        (self.files / "pulse-windows.json").write_text("changed")
        self.assertRefused(self.run_script("publish-release.sh", "release-files"), "checksums")
        (self.files / "extra").write_text("x")
        self.assertRefused(self.run_script("publish-release.sh", "release-files"), "other files")
        self.assertFalse((self.dir / "calls").exists() and self.calls())


class VerifyPublished(Base):
    def setUp(self):
        super().setUp()
        self.files = self.dir / "release-files"
        self.files.mkdir()
        self.site = self.dir / "site"
        latest = self.site / "latest" / "download"
        tagged = self.site / "download" / f"v{VERSION}"
        latest.mkdir(parents=True)
        tagged.mkdir(parents=True)
        for name in ["Pulse-setup.exe", "pulse-windows.json"]:
            (self.files / name).write_text(name)
            (tagged / name).write_text(name)
        (latest / "pulse-windows.json").write_text("pulse-windows.json")
        self.latest = latest / "pulse-windows.json"

    def verify(self):
        return self.run_script(
            "verify-published.sh",
            "release-files",
            RELEASES_URL=self.site.as_uri(),
            VERIFY_LIMIT="1",
            VERIFY_WAIT="1",
        )

    def test_the_new_files_are_served(self):
        self.assertPassed(self.verify())

    def test_the_old_feed_or_a_missing_file_fails_after_the_limit(self):
        self.latest.write_text("the previous feed")
        self.assertRefused(self.verify(), "latest/download/pulse-windows.json")
        self.latest.write_text("pulse-windows.json")
        (self.site / "download" / f"v{VERSION}" / "Pulse-setup.exe").unlink()
        self.assertRefused(self.verify(), "Pulse-setup.exe")


class Signer(unittest.TestCase):
    def test_one_tauri_cli_version_everywhere(self):
        package = json.loads((SCRIPTS / "signer" / "package.json").read_text())
        pinned = package["devDependencies"]["@tauri-apps/cli"]
        lock = json.loads((SCRIPTS / "signer" / "package-lock.json").read_text())
        for name, entry in lock["packages"].items():
            if name:
                self.assertIn("integrity", entry, name)
                self.assertEqual(entry["version"], pinned, name)
        workflow = (ROOT / ".github" / "workflows" / "update.yml").read_text()
        tested = re.search(r'TAURI_CLI: "@tauri-apps/cli@([^"]+)"', workflow).group(1)
        self.assertEqual(tested, pinned)

    def test_only_the_signing_job_names_the_secrets(self):
        text = (ROOT / ".github" / "workflows" / "release.yml").read_text()
        text = re.sub(r"(?m)^ *#.*\n", "", text)  # comments may mention them
        jobs = re.split(r"(?m)^  (?=[a-z][a-z-]*:\n)", text.split("\njobs:\n", 1)[1])
        naming = {j.split(":", 1)[0] for j in jobs if "secrets." in j}
        self.assertEqual(naming, {"sign-real"})
        sign = next(j for j in jobs if j.startswith("sign-real:"))
        self.assertIn("environment: release", sign)


if __name__ == "__main__":
    sys.exit(unittest.main())
