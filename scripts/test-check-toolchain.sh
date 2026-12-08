#!/usr/bin/env bash
# Cases for scripts/check-toolchain.sh with rustup stubbed. The stub resolves
# the checkout's toolchain the way rustup does: an override in
# RUSTUP_TOOLCHAIN wins over the file, and a missing toolchain is installed
# unless RUSTUP_AUTO_INSTALL=0.
set -uo pipefail

script="$(cd "$(dirname "$0")" && pwd)/check-toolchain.sh"
work=$(mktemp -d) && [[ -d "$work" ]] || { echo "check-toolchain: cannot create a work directory" >&2; exit 1; }
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/shim" "$work/mise" "$work/tree" "$work/home" "$work/cargo/bin" "$work/other"
tree="$(cd "$work/tree" && pwd -P)"
touch "$tree/rust-toolchain.toml" "$work/other/rust-toolchain.toml"

pinned_commit=20ddd01716a87c0fcf06ae4752d85a4abc15bcdf
other_commit=0ef1bc386059596dada8fb65b50425aab2ea637a

# STUB_PIN is the toolchain the file selects and STUB_INSTALLED the installed
# ones; STUB_SOURCE replaces the file as the reported source, STUB_TARGETS
# lists the installed targets (STUB_TARGETS_FAIL=true fails the query), and
# STUB_COMMIT is the commit hash the pinned rustc reports (STUB_RUSTC_FAIL=true
# fails it).
cat > "$work/bin/rustup" <<'STUB'
#!/usr/bin/env bash
if [[ -n "${RUSTUP_LOG:-}" ]]; then
  echo "2026-12-08T21:00:00.000000Z DEBUG rustup: $*" >&2
fi
case "$*" in
  "show active-toolchain")
    if [[ -n "${RUSTUP_TOOLCHAIN:-}" ]]; then
      echo "$RUSTUP_TOOLCHAIN (overridden by environment variable RUSTUP_TOOLCHAIN)"
    elif [[ " $STUB_INSTALLED " != *" $STUB_PIN "* && "${RUSTUP_AUTO_INSTALL:-1}" == 0 ]]; then
      echo "error: override toolchain '$STUB_PIN' is not installed" >&2
      exit 1
    else
      echo "$STUB_PIN (overridden by '${STUB_SOURCE:-$(pwd -P)/rust-toolchain.toml}')"
    fi
    ;;
  "toolchain list") printf '%s\n' $STUB_INSTALLED ;;
  "run $STUB_PIN rustc -vV")
    if [[ "${STUB_RUSTC_FAIL:-false}" == true ]]; then
      echo "error: rustc failed" >&2
      exit 1
    fi
    printf 'rustc %s (stub)\nbinary: rustc\ncommit-hash: %s\nhost: aarch64-apple-darwin\n' "${STUB_PIN%%-*}" "$STUB_COMMIT"
    ;;
  "target list --installed --toolchain $STUB_PIN")
    if [[ "${STUB_TARGETS_FAIL:-false}" == true ]]; then
      echo "error: could not read the rustup home" >&2
      exit 1
    fi
    printf '%s\n' $STUB_TARGETS
    ;;
  *)
    echo "rustup stub: unexpected arguments: $*" >&2
    exit 64
    ;;
esac
STUB
# A version manager's shim: it runs rustup with its own RUSTUP_TOOLCHAIN.
cat > "$work/shim/rustup" <<STUB
#!/usr/bin/env bash
RUSTUP_TOOLCHAIN=1.100.1-aarch64-apple-darwin exec "$work/bin/rustup" "\$@"
STUB
# mise's shim installs a missing tool before it runs, unless told not to.
cat > "$work/mise/rustup" <<STUB
#!/usr/bin/env bash
if [[ "\${MISE_EXEC_AUTO_INSTALL:-true}" != false ]]; then
  echo "mise installing rustup" >&2
fi
exec "$work/bin/rustup" "\$@"
STUB
chmod +x "$work/bin/"* "$work/shim/"* "$work/mise/"*
failures=0

# built <name> <commit...>: writes a binary-like file that embeds each
# commit's /rustc/<commit>/ paths between bytes that are not text, and prints
# its path. No commit writes one that embeds none.
built() {
  local path="$work/built-$1" commit
  shift
  printf '\177ELF\000\001' > "$path"
  for commit in "$@"; do
    printf '\000/rustc/%s/library/std/src/panicking.rs\000\377' "$commit" >> "$path"
  done
  printf '\000\002' >> "$path"
  echo "$path"
}

# check <pin> <installed targets> <target> [VAR=value...] [-- BUILT...]: runs
# with <pin> selected by the file and installed, and sets $status and $out.
check() {
  local pin=$1 targets=$2 target=$3
  shift 3
  local vars=()
  while [[ $# -gt 0 && "$1" != -- ]]; do vars+=("$1"); shift; done
  [[ $# -gt 0 ]] && shift
  out=$(cd "$work/tree" && env -i HOME="$work/home" PATH="$work/bin:$PATH" STUB_PIN="$pin" STUB_INSTALLED="$pin" STUB_TARGETS="$targets" STUB_COMMIT="$pinned_commit" ${vars[@]+"${vars[@]}"} "$BASH" "$script" "$target" "$@" 2>&1)
  status=$?
}

fail() {
  echo "FAIL: $1 (status $status)"
  echo "  output: $out"
  failures=$((failures + 1))
}

pin=1.100.1-aarch64-apple-darwin
both="aarch64-apple-darwin x86_64-apple-darwin"

# Before a build: the file's toolchain, resolved by rustup, with the target.
check $pin "$both" x86_64-apple-darwin
[[ $status -eq 0 && "$out" == "check-toolchain: $pin with x86_64-apple-darwin" ]] || fail "the selected toolchain with the target passes"
# Before a build nothing asks for the compiler's commit.
check $pin "$both" x86_64-apple-darwin STUB_RUSTC_FAIL=true
[[ $status -eq 0 ]] || fail "the check before a build does not run the pinned rustc"
check 1.101.0-aarch64-apple-darwin "$both" aarch64-apple-darwin
[[ $status -eq 0 && "$out" == *"1.101.0-aarch64-apple-darwin with"* ]] || fail "a bumped pin is read from the file"

# rustup's logging on stderr is not read as the toolchain.
check $pin "$both" aarch64-apple-darwin RUSTUP_LOG=debug
[[ $status -eq 0 && "$out" == *"DEBUG rustup"* ]] || fail "rustup's stderr logging leaves the check passing"

# An override in the environment does not change what the file selects.
check $pin "$both" aarch64-apple-darwin RUSTUP_TOOLCHAIN=1.100.0-aarch64-apple-darwin
[[ $status -eq 0 && "$out" == *"$pin with"* ]] || fail "an environment override is not taken as the pin"

# A shim on PATH that sets RUSTUP_TOOLCHAIN again is passed over for rustup's
# own install, in CARGO_HOME or its default under HOME; with neither, the
# shim's override is refused rather than read as the file's toolchain.
check $pin "$both" aarch64-apple-darwin PATH="$work/shim:$work/bin:$PATH"
[[ $status -ne 0 && "$out" == *"does not take the toolchain from $tree/rust-toolchain.toml"* ]] \
  || fail "a shim's override is refused"
ln -s "$work/bin/rustup" "$work/cargo/bin/rustup"
check $pin "$both" aarch64-apple-darwin PATH="$work/shim:$work/bin:$PATH" CARGO_HOME="$work/cargo"
[[ $status -eq 0 ]] || fail "rustup in CARGO_HOME is used over a shim on PATH"
mkdir -p "$work/home/.cargo/bin" && ln -s "$work/bin/rustup" "$work/home/.cargo/bin/rustup"
check $pin "$both" aarch64-apple-darwin PATH="$work/shim:$work/bin:$PATH"
[[ $status -eq 0 ]] || fail "rustup in HOME's default CARGO_HOME is used over a shim on PATH"
# A CARGO_HOME without rustup (a separate cache) still finds the default one.
mkdir -p "$work/cache-only"
check $pin "$both" aarch64-apple-darwin PATH="$work/shim:$work/bin:$PATH" CARGO_HOME="$work/cache-only"
[[ $status -eq 0 ]] || fail "rustup in HOME's default CARGO_HOME is used when CARGO_HOME has none"
rm "$work/home/.cargo/bin/rustup"
# mise's shim runs without installing anything.
check $pin "$both" aarch64-apple-darwin PATH="$work/mise:$work/bin:$PATH"
[[ $status -eq 0 && "$out" != *"installing"* ]] || fail "a mise shim does not install"
# In CI, a rustup left in the job's CARGO_HOME is never trusted over the
# runner's own on PATH.
mkdir -p "$work/cache/bin"
cat > "$work/cache/bin/rustup" <<'STUB'
#!/usr/bin/env bash
echo "1.42.0 (overridden by '$(pwd -P)/rust-toolchain.toml')"
STUB
chmod +x "$work/cache/bin/rustup"
check $pin "$both" aarch64-apple-darwin CI=true CARGO_HOME="$work/cache"
[[ $status -eq 0 && "$out" == *"$pin with"* ]] || fail "CI uses the rustup on PATH, not one in CARGO_HOME"

# A pinned toolchain the runner does not have is named, with what it has,
# and never installed.
check $pin "$both" aarch64-apple-darwin STUB_INSTALLED="1.100.0-aarch64-apple-darwin"
[[ $status -ne 0 && "$out" == *"override toolchain '$pin' is not installed"* && "$out" == *"installed toolchains:"*"1.100.0-aarch64-apple-darwin"* ]] \
  || fail "a pin that is not installed is named with the installed toolchains"

# rustup must name this checkout's file, by any spelling of its path.
check $pin "$both" aarch64-apple-darwin STUB_SOURCE="directory override for '/elsewhere'"
[[ $status -ne 0 && "$out" == *"does not take the toolchain from $tree/rust-toolchain.toml"* ]] \
  || fail "a toolchain not taken from a file is refused"
check $pin "$both" aarch64-apple-darwin STUB_SOURCE="$work/other/rust-toolchain.toml"
[[ $status -ne 0 && "$out" == *"does not take the toolchain from $tree/rust-toolchain.toml"* ]] \
  || fail "a toolchain from another rust-toolchain.toml is refused"
ln -s "$tree" "$work/alias"
check $pin "$both" aarch64-apple-darwin STUB_SOURCE="$work/alias/rust-toolchain.toml"
[[ $status -eq 0 ]] || fail "this file under another spelling of its path passes"

# Targets: missing, an inconclusive query, and an option-like name.
check $pin "aarch64-apple-darwin" x86_64-apple-darwin
[[ $status -ne 0 && "$out" == *"x86_64-apple-darwin is not installed for $pin"* ]] || fail "a missing target is refused"
check $pin "$both" aarch64-apple-darwin STUB_TARGETS_FAIL=true
[[ $status -ne 0 && "$out" == *"cannot list the installed targets"* && "$out" != *"not installed"* ]] \
  || fail "a failed target query is reported as such, not as a missing target"
check $pin "$both" aarch64-apple
[[ $status -ne 0 && "$out" == *"aarch64-apple is not installed"* ]] || fail "a target is matched as a whole name, not a prefix"
check $pin "$both" --version
[[ $status -ne 0 && "$out" == *"--version is not installed"* ]] || fail "an option-like target is matched literally"
check $pin "$both" ""
[[ $status -eq 2 ]] || fail "no target is a usage error"

# After a build: every compiler commit a binary embeds is the pinned one.
good=$(built good "$pinned_commit" "$pinned_commit")
check $pin "$both" aarch64-apple-darwin -- "$good"
[[ $status -eq 0 && "$out" == *"$pin with aarch64-apple-darwin built $good"* ]] || fail "a binary from the pinned compiler passes"
stale=$(built stale "$other_commit")
check $pin "$both" aarch64-apple-darwin -- "$stale"
[[ $status -ne 0 && "$out" == *"$stale was built by rustc commit(s) $other_commit, not $pinned_commit of $pin, which $tree/rust-toolchain.toml selects"* ]] \
  || fail "a binary from another compiler is refused, naming both commits"
mixed=$(built mixed "$pinned_commit" "$other_commit")
check $pin "$both" aarch64-apple-darwin -- "$mixed"
[[ $status -ne 0 && "$out" == *"commit(s) $other_commit $pinned_commit, not"* ]] || fail "a binary with any other compiler's commit is refused"
bare=$(built bare)
check $pin "$both" aarch64-apple-darwin -- "$bare"
[[ $status -ne 0 && "$out" == *"$bare names no compiler commit"* ]] || fail "a binary that names no commit is refused"
check $pin "$both" aarch64-apple-darwin -- "$good" "$stale"
[[ $status -ne 0 && "$out" == *"$stale was built by"* ]] || fail "every binary given is checked"
# A scan that fails after finding the pinned commit has not read the rest.
mkdir -p "$work/badgrep"
cat > "$work/badgrep/grep" <<STUB
#!/usr/bin/env bash
"$(command -v grep)" "\$@"
echo "grep: read error" >&2
exit 2
STUB
chmod +x "$work/badgrep/grep"
check $pin "$both" aarch64-apple-darwin PATH="$work/badgrep:$work/bin:$PATH" -- "$good"
[[ $status -ne 0 && "$out" == *"cannot read $good"* ]] || fail "a failed scan is refused, whatever it found first"
check $pin "$both" aarch64-apple-darwin -- "$work/absent"
[[ $status -ne 0 && "$out" == *"$work/absent does not exist"* ]] || fail "a missing binary is refused"
check $pin "$both" aarch64-apple-darwin STUB_COMMIT=unknown -- "$good"
[[ $status -ne 0 && "$out" == *"reports no commit hash: unknown"* ]] || fail "a pinned rustc without a commit hash is refused"
check $pin "$both" aarch64-apple-darwin STUB_RUSTC_FAIL=true -- "$good"
[[ $status -ne 0 && "$out" == *"rustc of $pin, which $tree/rust-toolchain.toml selects, fails"* ]] || fail "a failing pinned rustc is refused"
# The binary is checked against the file's toolchain, not an override.
check $pin "$both" aarch64-apple-darwin RUSTUP_TOOLCHAIN=1.100.0-aarch64-apple-darwin -- "$stale"
[[ $status -ne 0 && "$out" == *"not $pinned_commit of $pin"* ]] || fail "an override does not choose the commit a binary is checked against"

if [[ $failures -ne 0 ]]; then
  echo "$failures check-toolchain case(s) failed"
  exit 1
fi
echo "check-toolchain: all cases passed"
