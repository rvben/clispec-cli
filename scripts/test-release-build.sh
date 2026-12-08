#!/usr/bin/env bash
# Cases for scripts/release-build.sh with maturin, cargo, uname and arch
# stubbed, so each target's build commands and the binary check run without a
# real build.
set -uo pipefail

script="$(cd "$(dirname "$0")" && pwd)/release-build.sh"
work=$(mktemp -d) && [[ -d "$work" ]] || { echo "release-build: cannot create a work directory" >&2; exit 1; }
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/tree"

cat > "$work/bin/maturin" <<'EOF'
#!/usr/bin/env bash
echo "maturin $*" >> "$STUB_LOG"
EOF
# cargo and cargo-zigbuild write the binary where the real ones do: under
# CARGO_TARGET_DIR (default target/) and the target triple without a glibc
# suffix. STUB_NO_BINARY=true leaves it out; STUB_BAD_BINARY=true writes one
# that fails when run.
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

# fresh: empty the build tree.
fresh() { rm -rf "$work/tree" && mkdir -p "$work/tree"; }

# run <os> <arch> <target> [VAR=value...]: runs in the current build tree and
# sets $status, $out and $log.
run() {
  local os=$1 arch=$2 target=$3
  shift 3
  : > "$work/log"
  out=$(cd "$work/tree" && env -i PATH="$work/bin:$PATH" STUB_LOG="$work/log" STUB_OS="$os" STUB_ARCH="$arch" "$@" bash "$script" "$target" 2>&1)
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
