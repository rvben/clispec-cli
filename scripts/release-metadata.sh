#!/usr/bin/env bash
# Resolve the release tag and check it against Cargo.toml and the Git ref.
#
# Inputs, all optional, from the environment (the Release workflow passes its
# own): REQUESTED_VERSION (the dispatch `version`, with or without a leading
# v), DRY_RUN (`true` for a rehearsal), and GitHub's GITHUB_EVENT_NAME,
# GITHUB_REF_TYPE and GITHUB_REF_NAME. A tag push must be that tag; a real
# dispatched release must run on that tag; a dry run may run on any ref.
#
# Prints the tag, and writes `tag=<tag>` to GITHUB_OUTPUT when it is set.
set -euo pipefail

fail() {
  echo "release-metadata: $*" >&2
  exit 1
}

manifest=${MANIFEST:-Cargo.toml}
# The first top-level `version = "..."` line, an inline comment allowed.
manifest_version=$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]*)"[[:space:]]*(#.*)?$/\1/p' "$manifest" | head -1)
[[ -n "$manifest_version" ]] || fail "no version in $manifest"

requested=${REQUESTED_VERSION:-}
version=${requested#v}
version=${version:-$manifest_version}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([+-][0-9A-Za-z.-]+)?$ ]] ||
  fail "version $version is not semver"
[[ "$version" == "$manifest_version" ]] ||
  fail "requested version $version does not match $manifest ($manifest_version)"

tag="v${version}"
event=${GITHUB_EVENT_NAME:-}
ref_type=${GITHUB_REF_TYPE:-}
ref_name=${GITHUB_REF_NAME:-}
if [[ "$event" == "push" ]]; then
  [[ "$ref_name" == "$tag" ]] || fail "pushed ref $ref_name is not $tag"
elif [[ "${DRY_RUN:-}" != "true" ]]; then
  [[ "$ref_type" == "tag" && "$ref_name" == "$tag" ]] ||
    fail "a release that is not a dry run must run on tag $tag, not ${ref_type:-no} ref ${ref_name:-unset}"
fi

if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
  echo "tag=${tag}" >> "$GITHUB_OUTPUT"
fi
echo "$tag"
