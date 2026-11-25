#!/usr/bin/env bash
# Cases for scripts/release-metadata.sh against a throwaway manifest.
set -uo pipefail

script="$(cd "$(dirname "$0")" && pwd)/release-metadata.sh"
work=$(mktemp -d) && [[ -d "$work" ]] || { echo "release-metadata: cannot create a work directory" >&2; exit 1; }
trap 'rm -rf "$work"' EXIT
printf '[package]\nname = "x"\nversion = "1.2.3"\n' > "$work/Cargo.toml"
printf '[package]\nname = "x"\nversion = "1.2.3" # patch release\n' > "$work/commented.toml"
failures=0

# expect <want: tag or "fail"> <VAR=value...>
expect() {
  local want=$1
  shift
  local out status
  out=$(cd "$work" && env -i PATH="$PATH" GITHUB_OUTPUT="$work/out" "$@" bash "$script" 2>/dev/null)
  status=$?
  if [[ "$want" == fail ]]; then
    if [[ $status -eq 0 ]]; then
      echo "FAIL: expected rejection, got $out for: $*"
      failures=$((failures + 1))
    fi
  elif [[ $status -ne 0 || "$out" != "$want" ]] || ! grep -qx "tag=$want" "$work/out"; then
    echo "FAIL: expected $want, got status $status and '$out' for: $*"
    failures=$((failures + 1))
  fi
  rm -f "$work/out"
}

# A tag push must be the manifest's tag.
expect v1.2.3 GITHUB_EVENT_NAME=push GITHUB_REF_TYPE=tag GITHUB_REF_NAME=v1.2.3
expect fail GITHUB_EVENT_NAME=push GITHUB_REF_TYPE=tag GITHUB_REF_NAME=v1.2.4
# A dry run on a branch uses the manifest version, or the requested one.
expect v1.2.3 GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF_TYPE=branch GITHUB_REF_NAME=main DRY_RUN=true
expect v1.2.3 GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF_TYPE=branch GITHUB_REF_NAME=main DRY_RUN=true REQUESTED_VERSION=v1.2.3
expect v1.2.3 GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF_TYPE=branch GITHUB_REF_NAME=main DRY_RUN=true REQUESTED_VERSION=1.2.3
expect fail GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF_TYPE=branch GITHUB_REF_NAME=main DRY_RUN=true REQUESTED_VERSION=1.2.4
expect fail GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF_TYPE=branch GITHUB_REF_NAME=main DRY_RUN=true REQUESTED_VERSION=latest
# A real dispatched release must run on the tag.
expect v1.2.3 GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF_TYPE=tag GITHUB_REF_NAME=v1.2.3 DRY_RUN=false
expect fail GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF_TYPE=branch GITHUB_REF_NAME=main DRY_RUN=false
expect fail GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF_TYPE=tag GITHUB_REF_NAME=v1.2.2 DRY_RUN=false
# An inline comment after the manifest version is still that version.
expect v1.2.3 GITHUB_EVENT_NAME=push GITHUB_REF_TYPE=tag GITHUB_REF_NAME=v1.2.3 MANIFEST="$work/commented.toml"
# Locally, with no GitHub context, only a dry run resolves.
expect v1.2.3 DRY_RUN=true
expect fail

if [[ $failures -ne 0 ]]; then
  echo "$failures release-metadata case(s) failed"
  exit 1
fi
echo "release-metadata: all cases passed"
