#!/usr/bin/env bash
# Refuses to go on unless the GitHub environment `release` is set up the way
# docs/RELEASING.md "One-time setup" describes, so a run that would sign with the updater key
# never meets an environment GitHub made on the spot (GitHub creates a missing
# environment, with no rules, the first time a job names it) or one whose
# rules were loosened:
#
#   - exactly one required-reviewers rule, whose only reviewer is the
#     repository owner (no other user, no team), and admins cannot bypass;
#   - "Prevent self-review" off: the owner starts the runs he approves, so
#     with it on nobody could approve and every run would wait 30 days;
#   - only the branch `main` may deploy to it.
#
# The approval itself is GitHub's: the signing job names the environment, and
# GitHub holds it until the owner approves. This check only makes sure that
# rule exists before a run asks for it. The same check as Traybay's.
#
#   GH_TOKEN=... GITHUB_REPOSITORY=owner/repo OWNER=owner scripts/release-environment.sh
#
# Needs a token that can read the repository's environments (in a workflow:
# `permissions: actions: read`).
set -euo pipefail

repo="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}"
owner="${OWNER:?OWNER is not set}"
allowed="branch:main"
how='docs/RELEASING.md, "One-time setup"'

if ! env_json="$(gh api "repos/$repo/environments/release" 2>&1)"; then
  echo "::error::$repo has no readable environment 'release' ($env_json). Nothing that signs runs until it exists with $owner as its only required reviewer: see $how."
  exit 1
fi

problems=()
if [ "$(jq -r '.can_admins_bypass' <<< "$env_json")" != "false" ]; then
  problems+=("admins can bypass it (turn off \"Allow administrators to bypass configured protection rules\")")
fi
if ! jq -e --arg owner "$owner" \
  '[.protection_rules[]? | select(.type == "required_reviewers")]
   | length == 1
     and (.[0].reviewers | length == 1)
     and .[0].reviewers[0].type == "User"
     and .[0].reviewers[0].reviewer.login == $owner' \
  <<< "$env_json" > /dev/null; then
  problems+=("its required reviewers are not exactly $owner (one rule, one reviewer, no other user or team)")
fi
if [ "$(jq -r '[.protection_rules[]? | select(.type == "required_reviewers") | .prevent_self_review] | any' <<< "$env_json")" != "false" ]; then
  problems+=("\"Prevent self-review\" is on: $owner starts the runs he approves, so nobody could approve them and each would wait 30 days (turn it off)")
fi
if [ "$(jq -r '.deployment_branch_policy.custom_branch_policies // false' <<< "$env_json")" != "true" ]; then
  problems+=("it does not limit which branches may deploy (it must allow only $allowed)")
else
  if ! policies_json="$(gh api "repos/$repo/environments/release/deployment-branch-policies" 2>&1)"; then
    echo "::error::Could not read the deployment rules of the environment 'release' of $repo ($policies_json); nothing that signs runs until they can be checked: see $how."
    exit 1
  fi
  policies="$(jq -r '[.branch_policies[] | "\(.type // "branch"):\(.name)"] | sort | join(" ")' <<< "$policies_json")"
  if [ "$policies" != "$allowed" ]; then
    problems+=("its deployment rules are '$policies', not exactly $allowed")
  fi
fi

if [ "${#problems[@]}" -gt 0 ]; then
  for problem in "${problems[@]}"; do
    echo "::error::The environment 'release' of $repo: $problem. See $how."
  done
  exit 1
fi
echo "The environment 'release' waits for $owner's approval alone, admins cannot bypass it, and only $allowed may use it."
