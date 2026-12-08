#!/usr/bin/env bash
# Build the release wheel into dist/ and the release binary into
# target/TARGET/release/clispec for one Rust target, check that both were
# built by the toolchain rust-toolchain.toml selects (check-toolchain.sh),
# then run the binary when
# this host can execute it (REQUIRE_RUN=true makes a host that cannot an
# error, as the Release workflow does). Linux wheels and binaries are linked
# through zig against the glibc floor of their wheel's manylinux tag, so they
# run on older distributions and build on any host.
set -euo pipefail

target="${1:-}"
case "$target" in
  aarch64-unknown-linux-gnu | x86_64-unknown-linux-gnu | x86_64-apple-darwin | aarch64-apple-darwin) ;;
  "")
    echo "release-build: usage: release-build.sh TARGET" >&2
    exit 2
    ;;
  *)
    echo "release-build: no release recipe for $target" >&2
    exit 2
    ;;
esac

# The run check below and the workflow's archive step read the binary from
# target/, so Cargo builds there whatever CARGO_TARGET_DIR the host sets.
export CARGO_TARGET_DIR="$PWD/target"

# Only this build's wheel reaches dist/; an sdist elsewhere is kept.
rm -f dist/*.whl

case "$target" in
  # cargo-zigbuild is called directly, not as `cargo zigbuild`: Cargo looks
  # for subcommands in $CARGO_HOME/bin before PATH, where an older install
  # would shadow the pinned one.
  aarch64-unknown-linux-gnu)
    maturin build --release --target "$target" --zig --compatibility manylinux_2_28 --out dist
    cargo-zigbuild zigbuild --release --target "${target}.2.28"
    ;;
  x86_64-unknown-linux-gnu)
    maturin build --release --target "$target" --zig --compatibility manylinux_2_17 --out dist
    cargo-zigbuild zigbuild --release --target "${target}.2.17"
    ;;
  x86_64-apple-darwin | aarch64-apple-darwin)
    maturin build --release --target "$target" --out dist
    cargo build --release --target "$target"
    ;;
esac

binary="target/${target}/release/clispec"
test -x "$binary"

# maturin builds the wheel's copy of the binary in a cargo run of its own.
wheels=(dist/*.whl)
if [[ ${#wheels[@]} -ne 1 || ! -f "${wheels[0]}" ]]; then
  echo "release-build: expected one wheel in dist/, found: ${wheels[*]}" >&2
  exit 1
fi
wheel_binary="target/${target}/wheel/clispec"
mkdir -p "target/${target}/wheel"
unzip -p "${wheels[0]}" '*.data/scripts/clispec' > "$wheel_binary"

# Both copies must come from the compiler rust-toolchain.toml pins, whichever
# one cargo and maturin selected.
"$BASH" "$(dirname "$0")/check-toolchain.sh" "$target" "$binary" "$wheel_binary"

# Linux runs its own architecture. A Mac is asked whether it can launch the
# target's architecture: uname -m reports x86_64 in a shell under Rosetta,
# which still launches arm64, and an Apple Silicon Mac launches x86_64 only
# with Rosetta installed.
host_os="$(uname -s)"
host_arch="$(uname -m)"
case "$host_os:$host_arch:$target" in
  Linux:x86_64:x86_64-unknown-linux-gnu | Linux:aarch64:aarch64-unknown-linux-gnu) runnable=1 ;;
  Darwin:*:aarch64-apple-darwin) arch -arm64 /usr/bin/true 2>/dev/null && runnable=1 || runnable=0 ;;
  Darwin:*:x86_64-apple-darwin) arch -x86_64 /usr/bin/true 2>/dev/null && runnable=1 || runnable=0 ;;
  *) runnable=0 ;;
esac
if [[ "$runnable" == 1 ]]; then
  "$binary" --version
elif [[ "${REQUIRE_RUN:-false}" == true ]]; then
  echo "release-build: this $host_os $host_arch host cannot run $binary, and REQUIRE_RUN=true" >&2
  exit 1
else
  echo "release-build: built $binary; this host cannot run it"
fi
