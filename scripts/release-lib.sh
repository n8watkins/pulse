# Sourced by release-check.sh and publish-release.sh: what must be true of a
# version that is about to be published. A lookup that fails for any reason
# other than "not there" refuses: an error never counts as free.
# Needs gh, GH_TOKEN and GITHUB_REPOSITORY.

refuse() {
  echo "::error::$*"
  exit 1
}

is_version() {
  [[ "$1" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]
}

# Refuses when the tag v<version> exists.
require_no_tag() {
  local out
  if out="$(gh api "repos/$GITHUB_REPOSITORY/git/ref/tags/v$1" 2>&1)"; then
    refuse "The tag v$1 already exists: a published version is never replaced, so raise the version."
  elif [[ "$out" != *"HTTP 404"* ]]; then
    refuse "Could not tell whether the tag v$1 exists: $out"
  fi
}

# Refuses when a release (published, or a draft the token can see) has this
# version's tag or title.
require_no_release() {
  local list tag name
  list="$(gh api "repos/$GITHUB_REPOSITORY/releases" --paginate --jq '.[] | [.tag_name, .name] | @tsv' 2>&1)" \
    || refuse "Could not list the releases: $list"
  while IFS=$'\t' read -r tag name; do
    if [ "$tag" = "v$1" ] || [ "$name" = "Pulse $1" ]; then
      refuse "A release for $1 already exists ($name, tag $tag). If it is a draft left by a failed run, delete the draft on the Releases page first."
    fi
  done <<< "$list"
}

# Refuses unless the version is newer than the release GitHub calls latest,
# which is the one installed copies read the update feed from.
require_newer_than_latest() {
  local latest
  if ! latest="$(gh api "repos/$GITHUB_REPOSITORY/releases/latest" --jq .tag_name 2>&1)"; then
    [[ "$latest" == *"HTTP 404"* ]] && return 0
    refuse "Could not read the latest release: $latest"
  fi
  latest="${latest#v}"
  is_version "$latest" || refuse "The latest release's tag (v$latest) is not a version."
  if [ "$latest" = "$1" ] || [ "$(printf '%s\n%s\n' "$latest" "$1" | sort -V | tail -n 1)" != "$1" ]; then
    refuse "$1 is not newer than the latest release, $latest."
  fi
}
