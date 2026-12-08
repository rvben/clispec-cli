#!/usr/bin/env bash
# Cases for scripts/release-build.sh with maturin, cargo, rustup, uname and
# arch stubbed, so each target's build commands, the compiler check of the
# built binaries and the run check go without a real build.
set -uo pipefail

script="$(cd "$(dirname "$0")" && pwd)/release-build.sh"
work=$(mktemp -d) && [[ -d "$work" ]] || { echo "release-build: cannot create a work directory" >&2; exit 1; }
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/tree" "$work/home"

pinned_commit=20ddd01716a87c0fcf06ae4752d85a4abc15bcdf
other_commit=0ef1bc386059596dada8fb65b50425aab2ea637a

# rustup resolves the tree's rust-toolchain.toml to a toolchain with every
# target installed, whose rustc reports STUB_PIN_COMMIT.
cat > "$work/bin/rustup" <<'EOF'
#!/usr/bin/env bash
case "$*" in
  "show active-toolchain") echo "1.100.1-stub (overridden by '$(pwd -P)/rust-toolchain.toml')" ;;
  "target list --installed --toolchain 1.100.1-stub") printf '%s\n' aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu x86_64-apple-darwin aarch64-apple-darwin ;;
  "run 1.100.1-stub rustc -vV") printf 'rustc 1.100.1 (stub)\ncommit-hash: %s\n' "$STUB_PIN_COMMIT" ;;
  *) echo "rustup stub: unexpected arguments: $*" >&2; exit 64 ;;
esac
EOF
# maturin writes a wheel into --out holding the binary where maturin puts it,
# built by STUB_WHEEL_COMMIT's compiler. STUB_NO_WHEEL=true leaves it out;
# STUB_SECOND_WHEEL=true writes another beside it.
cat > "$work/bin/maturin" <<'EOF'
#!/usr/bin/env bash
echo "maturin $*" >> "$STUB_LOG"
[[ "${STUB_NO_WHEEL:-false}" == true ]] && exit 0
mkdir -p dist
python3 -c 'import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as wheel:
    wheel.writestr("clispec-9.9.9.dist-info/METADATA", "Name: clispec\n")
    wheel.writestr("clispec-9.9.9.data/scripts/clispec", "#!/bin/sh\n# /rustc/%s/library/std/src/panicking.rs\n" % sys.argv[2])
' dist/clispec-9.9.9-py3-none-any.whl "$STUB_WHEEL_COMMIT"
[[ "${STUB_SECOND_WHEEL:-false}" == true ]] && cp dist/clispec-9.9.9-py3-none-any.whl dist/clispec-9.9.9-py3-none-other.whl
exit 0
EOF
# cargo and cargo-zigbuild write the binary where the real ones do: under
# CARGO_TARGET_DIR (default target/) and the target triple without a glibc
# suffix, built by STUB_BINARY_COMMIT's compiler. STUB_NO_BINARY=true leaves
# it out; STUB_BAD_BINARY=true writes one that fails when run.
cat > "$work/bin/cargo" <<'EOF'
#!/usr/bin/env bash
echo "$(basename "$0") $*" >> "$STUB_LOG"
target=""
while [[ $# -gt 0 ]]; do
  if [[ "$1" == --target ]]; then target="${2%.2.*}"; fi
  shift
done
[[ "${STUB_NO_BINARY:-false}" == true ]] && exit 0
dir="${CARGO_TARGET_DIR:-target}/$target/release"
mkdir -p "$dir"
if [[ "${STUB_BAD_BINARY:-false}" == true ]]; then
  printf '#!/bin/sh\nexit 3\n' > "$dir/clispec"
else
  printf '#!/bin/sh\necho "clispec 9.9.9"\n' > "$dir/clispec"
fi
printf '# /rustc/%s/library/core/src/panicking.rs\n' "$STUB_BINARY_COMMIT" >> "$dir/clispec"
chmod +x "$dir/clispec"
EOF
cat > "$work/bin/uname" <<'EOF'
#!/usr/bin/env bash
case "$1" in -s) echo "$STUB_OS" ;; -m) echo "$STUB_ARCH" ;; esac
EOF
# arch -<arch> succeeds for the architectures the stubbed Mac launches:
# STUB_LAUNCHES, or only the host's own by default.
cat > "$work/bin/arch" <<'EOF'
#!/usr/bin/env bash
[[ " ${STUB_LAUNCHES:-$STUB_ARCH} " == *" ${1#-} "* ]]
EOF
cp "$work/bin/cargo" "$work/bin/cargo-zigbuild"
chmod +x "$work/bin/"*
failures=0

# fresh: empty the build tree, but for its rust-toolchain.toml.
fresh() { rm -rf "$work/tree" && mkdir -p "$work/tree" && touch "$work/tree/rust-toolchain.toml"; }

# run <os> <arch> <target> [VAR=value...]: runs in the current build tree and
# sets $status, $out and $log.
run() {
  local os=$1 arch=$2 target=$3
  shift 3
  : > "$work/log"
  out=$(cd "$work/tree" && env -i HOME="$work/home" PATH="$work/bin:$PATH" STUB_LOG="$work/log" STUB_OS="$os" STUB_ARCH="$arch" \
    STUB_PIN_COMMIT="$pinned_commit" STUB_BINARY_COMMIT="$pinned_commit" STUB_WHEEL_COMMIT="$pinned_commit" "$@" "$BASH" "$script" "$target" 2>&1)
  status=$?
  log=$(cat "$work/log")
}

fail() {
  echo "FAIL: $1 (status $status)"
  echo "  output: $out"
  echo "  commands: $log"
  failures=$((failures + 1))
}

# expect_build <os> <arch> <target> <maturin args> <binary build command>
#   [VAR=value...]
expect_build() {
  local os=$1 arch=$2 target=$3
  local want="maturin $4
$5"
  shift 5
  fresh
  run "$os" "$arch" "$target" "$@"
  [[ $status -eq 0 ]] || fail "$target on $os $arch should build"
  [[ "$log" == "$want" ]] || fail "$target on $os $arch should run: $want"
  [[ "$out" == *"clispec 9.9.9"* ]] || fail "$target on $os $arch should run the binary"
}

# Each Linux wheel keeps its manylinux tag (2_28 on arm64, 2_17 on x86_64)
# and its binary the same glibc floor, built by the pinned cargo-zigbuild on
# PATH, never a `cargo zigbuild` that Cargo may resolve to an older install
# in $CARGO_HOME/bin.
expect_build Linux aarch64 aarch64-unknown-linux-gnu \
  "build --release --target aarch64-unknown-linux-gnu --zig --compatibility manylinux_2_28 --out dist" \
  "cargo-zigbuild zigbuild --release --target aarch64-unknown-linux-gnu.2.28"
expect_build Linux x86_64 x86_64-unknown-linux-gnu \
  "build --release --target x86_64-unknown-linux-gnu --zig --compatibility manylinux_2_17 --out dist" \
  "cargo-zigbuild zigbuild --release --target x86_64-unknown-linux-gnu.2.17"
expect_build Darwin arm64 aarch64-apple-darwin \
  "build --release --target aarch64-apple-darwin --out dist" \
  "cargo build --release --target aarch64-apple-darwin"
# An Apple Silicon Mac with Rosetta runs the x86_64 binary; an Intel Mac its
# own; a shell under Rosetta reports x86_64 and still runs arm64.
expect_build Darwin arm64 x86_64-apple-darwin \
  "build --release --target x86_64-apple-darwin --out dist" \
  "cargo build --release --target x86_64-apple-darwin" STUB_LAUNCHES="arm64 x86_64"
expect_build Darwin x86_64 x86_64-apple-darwin \
  "build --release --target x86_64-apple-darwin --out dist" \
  "cargo build --release --target x86_64-apple-darwin"
expect_build Darwin x86_64 aarch64-apple-darwin \
  "build --release --target aarch64-apple-darwin --out dist" \
  "cargo build --release --target aarch64-apple-darwin" STUB_LAUNCHES="x86_64 arm64"

# A binary this host cannot run is a note locally and an error under REQUIRE_RUN.
fresh; run Darwin arm64 aarch64-unknown-linux-gnu
[[ $status -eq 0 && "$out" == *"cannot run"* && "$out" != *"clispec 9.9.9"* ]] || fail "a Linux binary built on a Mac is not run"
fresh; run Darwin arm64 x86_64-apple-darwin
[[ $status -eq 0 && "$out" == *"cannot run"* && "$out" != *"clispec 9.9.9"* ]] || fail "an x86_64 Mac binary is not run without Rosetta"
fresh; run Darwin arm64 x86_64-apple-darwin REQUIRE_RUN=true
[[ $status -ne 0 ]] || fail "REQUIRE_RUN rejects an x86_64 Mac binary without Rosetta"
fresh; run Darwin x86_64 aarch64-apple-darwin
[[ $status -eq 0 && "$out" == *"cannot run"* && "$out" != *"clispec 9.9.9"* ]] || fail "an Intel Mac does not run an arm64 binary"
fresh; run Linux x86_64 aarch64-unknown-linux-gnu REQUIRE_RUN=true
[[ $status -ne 0 ]] || fail "REQUIRE_RUN rejects an arm64 binary on x86_64 Linux"
fresh; run Linux aarch64 x86_64-unknown-linux-gnu REQUIRE_RUN=true
[[ $status -ne 0 ]] || fail "REQUIRE_RUN rejects an x86_64 binary on arm64 Linux"

# A binary that runs and fails, or a build that leaves none, fails the build.
fresh; run Linux x86_64 x86_64-unknown-linux-gnu STUB_BAD_BINARY=true
[[ $status -ne 0 ]] || fail "a binary that fails to run fails the build"
fresh; run Linux x86_64 x86_64-unknown-linux-gnu STUB_NO_BINARY=true
[[ $status -ne 0 ]] || fail "a missing binary fails the build"

# The binary and the wheel's copy must both come from the pinned compiler,
# checked before the binary runs; a wheel must be there to check.
fresh; run Linux x86_64 x86_64-unknown-linux-gnu
[[ $status -eq 0 && "$out" == *"1.100.1-stub with x86_64-unknown-linux-gnu built target/x86_64-unknown-linux-gnu/release/clispec target/x86_64-unknown-linux-gnu/wheel/clispec"* ]] \
  || fail "the binary and the wheel's binary are checked against the pinned compiler"
fresh; run Linux x86_64 x86_64-unknown-linux-gnu STUB_BINARY_COMMIT="$other_commit"
[[ $status -ne 0 && "$out" == *"target/x86_64-unknown-linux-gnu/release/clispec was built by rustc commit(s) $other_commit"* && "$out" != *"clispec 9.9.9"* ]] \
  || fail "a binary from another compiler fails the build before it runs"
fresh; run Darwin arm64 x86_64-apple-darwin STUB_BINARY_COMMIT="$other_commit"
[[ $status -ne 0 && "$out" == *"built by rustc commit(s) $other_commit"* ]] || fail "a binary this host cannot run is checked too"
fresh; run Linux x86_64 x86_64-unknown-linux-gnu STUB_WHEEL_COMMIT="$other_commit"
[[ $status -ne 0 && "$out" == *"target/x86_64-unknown-linux-gnu/wheel/clispec was built by rustc commit(s) $other_commit"* ]] \
  || fail "a wheel binary from another compiler fails the build"
fresh; run Linux x86_64 x86_64-unknown-linux-gnu STUB_NO_WHEEL=true
[[ $status -ne 0 && "$out" == *"expected one wheel in dist/"* ]] || fail "a build that leaves no wheel fails"
fresh; run Linux x86_64 x86_64-unknown-linux-gnu STUB_SECOND_WHEEL=true
[[ $status -ne 0 && "$out" == *"expected one wheel in dist/"* ]] || fail "a build that leaves two wheels fails"

# The binary lands in the repository's target/ whatever CARGO_TARGET_DIR says.
fresh; run Linux x86_64 x86_64-unknown-linux-gnu CARGO_TARGET_DIR="$work/elsewhere"
[[ $status -eq 0 && -x "$work/tree/target/x86_64-unknown-linux-gnu/release/clispec" && ! -e "$work/elsewhere" ]] \
  || fail "the binary is built into target/ when CARGO_TARGET_DIR points elsewhere"

# An unknown target or no target is refused before anything is built or removed.
for bad in riscv64gc-unknown-linux-gnu ""; do
  fresh; mkdir -p "$work/tree/dist" && touch "$work/tree/dist/kept.whl"
  run Linux x86_64 "$bad"
  [[ $status -eq 2 && -z "$log" && -e "$work/tree/dist/kept.whl" ]] || fail "target '$bad' is refused before building or cleaning"
done

# Stale wheels never reach the upload; an sdist built earlier is kept.
fresh; mkdir -p "$work/tree/dist" "$work/tree/target/wheels"
touch "$work/tree/dist/stale.whl" "$work/tree/target/wheels/clispec-9.9.9.tar.gz"
run Linux x86_64 x86_64-unknown-linux-gnu
[[ $status -eq 0 && ! -e "$work/tree/dist/stale.whl" ]] || fail "a stale dist/ wheel is removed"
[[ -e "$work/tree/target/wheels/clispec-9.9.9.tar.gz" ]] || fail "an sdist built earlier is kept"

if [[ $failures -ne 0 ]]; then
  echo "$failures release-build case(s) failed"
  exit 1
fi
echo "release-build: all cases passed"
