#!/usr/bin/env bash
# check-toolchain.sh TARGET [BUILT...]
#
# Check that rustup resolves the toolchain rust-toolchain.toml selects and has
# TARGET installed for it, without installing either, so a host that lacks
# them fails here, by name, with the toolchains it does have. rustup reads the
# file, as it does for every build in this checkout, so any valid spelling of
# the pin is read as that pin.
#
# Each BUILT file is a binary already built: every compiler commit it embeds
# must be that toolchain's. The standard library is compiled with its sources
# remapped to /rustc/<commit>/, and those paths stay in a stripped release
# binary as panic locations, so the binary names the compiler that built it
# whatever RUSTC, Cargo config or PATH selected.
set -euo pipefail

target="${1:-}"
if [[ -z "$target" ]]; then
  echo "check-toolchain: usage: check-toolchain.sh TARGET [BUILT...]" >&2
  exit 2
fi
shift

# Nothing in this check installs a toolchain, through rustup or through a
# version manager's shim for it.
export RUSTUP_AUTO_INSTALL=0 MISE_AUTO_INSTALL=false MISE_EXEC_AUTO_INSTALL=false MISE_NOT_FOUND_AUTO_INSTALL=false

# The toolchain the file selects, resolved by rustup without an override from
# the environment. In CI that is the rustup on PATH, the one the job's setup
# provides. Locally rustup runs from its own install location when it has one,
# in CARGO_HOME or its default under HOME, since a version manager's shim on
# PATH sets RUSTUP_TOOLCHAIN again.
rustup=rustup
if [[ "${CI:-}" != true ]]; then
  if [[ -n "${CARGO_HOME:-}" && -x "$CARGO_HOME/bin/rustup" ]]; then
    rustup="$CARGO_HOME/bin/rustup"
  elif [[ -x "$HOME/.cargo/bin/rustup" ]]; then
    rustup="$HOME/.cargo/bin/rustup"
  fi
fi
file="$(pwd -P)/rust-toolchain.toml"
# Only stdout is parsed; rustup's and rustc's errors and logging go to stderr
# as they are.
if ! active="$(env -u RUSTUP_TOOLCHAIN "$rustup" show active-toolchain)"; then
  echo "check-toolchain: rustup cannot use the toolchain $file selects; installed toolchains:" >&2
  "$rustup" toolchain list >&2 || true
  exit 1
fi
# rustup names the file it read, which is this one by any spelling of its path
# (a case-insensitive volume, a symlinked directory).
toolchain="${active%% *}"
from="${active#"$toolchain"}"
case "$from" in
  " (overridden by '"*"')") from="${from#" (overridden by '"}" && from="${from%"')"}" ;;
  *) from="" ;;
esac
if [[ -z "$from" || ! "$from" -ef "$file" ]]; then
  echo "check-toolchain: rustup does not take the toolchain from $file: $active" >&2
  exit 1
fi

if ! installed="$("$rustup" target list --installed --toolchain "$toolchain")"; then
  echo "check-toolchain: rustup cannot list the installed targets of $toolchain" >&2
  exit 1
fi
# Matched in memory, as one whole line: a here-string needs a temporary file
# in macOS's bash 3.2.
newline=$'\n'
case "$newline$installed$newline" in
  *"$newline$target$newline"*) ;;
  *)
    echo "check-toolchain: $target is not installed for $toolchain" >&2
    exit 1
    ;;
esac

if [[ $# -eq 0 ]]; then
  echo "check-toolchain: $toolchain with $target"
  exit 0
fi

if ! verbose="$("$rustup" run "$toolchain" rustc -vV)"; then
  echo "check-toolchain: rustc of $toolchain, which $file selects, fails" >&2
  exit 1
fi
commit=""
case "$newline$verbose" in
  *"${newline}commit-hash: "*) commit="${verbose#*commit-hash: }" && commit="${commit%%"$newline"*}" ;;
esac
if [[ ! "$commit" =~ ^[0-9a-f]{40}$ ]]; then
  echo "check-toolchain: rustc of $toolchain reports no commit hash: ${commit:-none}" >&2
  exit 1
fi

for built in "$@"; do
  if [[ ! -f "$built" ]]; then
    echo "check-toolchain: $built does not exist" >&2
    exit 1
  fi
  # grep exits 1 when it finds nothing, which is reported below; anything
  # else means part of the file went unread.
  scan=0
  matches="$(LC_ALL=C grep -aoE '/rustc/[0-9a-f]{40}/' "$built")" || scan=$?
  if [[ $scan -gt 1 ]]; then
    echo "check-toolchain: cannot read $built" >&2
    exit 1
  fi
  found="$(printf '%s\n' "$matches" | LC_ALL=C sort -u)"
  if [[ -z "$found" ]]; then
    echo "check-toolchain: $built names no compiler commit, so its compiler cannot be checked" >&2
    exit 1
  fi
  if [[ "$found" != "/rustc/$commit/" ]]; then
    echo "check-toolchain: $built was built by rustc commit(s) $(printf '%s\n' "$found" | sed 's|^/rustc/||; s|/$||' | paste -sd ' ' -), not $commit of $toolchain, which $file selects" >&2
    exit 1
  fi
done
echo "check-toolchain: $toolchain with $target built $*"
