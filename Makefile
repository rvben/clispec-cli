.PHONY: build release test test-scripts lint msrv fmt check clean install nix-fmt-check nix-eval nix-shell-check nix-check nix-ci release-metadata toolchain-check build-tools sdist-tools release-build release-sdist pypi-check release-patch release-minor release-major

build:
	cargo build

release:
	cargo build --release

test:
	cargo test

test-scripts:
	scripts/test-release-metadata.sh
	scripts/test-release-build.sh
	scripts/test-check-toolchain.sh
	# The Mac release jobs run these scripts under macOS's own /bin/bash 3.2.
	if [ "$$(uname -s)" = Darwin ]; then \
		/bin/bash scripts/test-release-build.sh && /bin/bash scripts/test-check-toolchain.sh; \
	fi

lint:
	cargo fmt -- --check
	cargo clippy -- -D warnings

# The rust-version Cargo.toml declares, checked with that exact toolchain.
MSRV := $(shell sed -n 's/^rust-version *= *"\(.*\)"/\1/p' Cargo.toml)

msrv:
	cargo +$(MSRV) check --locked --all-targets

fmt:
	cargo fmt

check: lint test test-scripts

# The Nix job of CI, one step per target; `make nix-ci` runs them all.
nix-fmt-check:
	nix fmt -- --check flake.nix nix/*.nix

# Evaluate every supported platform without building during evaluation.
nix-eval:
	nix flake check --all-systems --no-build --no-update-lock-file --option allow-import-from-derivation false

# The development shell provides the tools the Makefile and editors use.
nix-shell-check:
	nix develop --command bash -euc 'cargo --version; rustc --version; cargo nextest --version; test -d "$$RUST_SRC_PATH"'

# Build and test the native packages.
nix-check:
	nix flake check --print-build-logs --no-update-lock-file

nix-ci: nix-fmt-check nix-eval nix-shell-check nix-check

clean:
	cargo clean

install: release
	cp target/release/clispec ~/.local/bin/clispec

# Resolve the release tag and check it against Cargo.toml and the Git ref. The
# Release workflow passes REQUESTED_VERSION, DRY_RUN and GitHub's ref context;
# locally, `make release-metadata DRY_RUN=true` checks the manifest version.
release-metadata:
	scripts/release-metadata.sh

# Check that rustup resolves the toolchain rust-toolchain.toml selects and has
# TARGET installed for it, e.g. `make toolchain-check TARGET=aarch64-apple-darwin`.
# It installs nothing; release-build checks the binaries it built against the
# same toolchain.
toolchain-check:
	@test -n "$(TARGET)" || { echo "toolchain-check: set TARGET" >&2; exit 2; }
	scripts/check-toolchain.sh "$(TARGET)"

# Install the pinned release build tools into BUILD_VENV: everything
# release-build needs, or only maturin for release-sdist. The release targets
# below run them from there.
BUILD_VENV ?= .venv-build
build-tools:
	uv venv --allow-existing "$(BUILD_VENV)"
	uv pip install --python "$(BUILD_VENV)/bin/python" -r requirements-build.txt

sdist-tools:
	uv venv --allow-existing "$(BUILD_VENV)"
	uv pip install --python "$(BUILD_VENV)/bin/python" -r requirements-sdist.txt

# Build one target's release wheel (dist/) and binary
# (target/TARGET/release/clispec), e.g.
# `make release-build TARGET=aarch64-apple-darwin`. Fails unless the binary and
# the wheel's copy were built by the toolchain rust-toolchain.toml selects;
# REQUIRE_RUN=true also fails when this host cannot run the binary it built.
release-build:
	@test -n "$(TARGET)" || { echo "release-build: set TARGET" >&2; exit 2; }
	venv="$$(cd "$(BUILD_VENV)" && pwd)" && PATH="$$venv/bin:$$PATH" REQUIRE_RUN="$(REQUIRE_RUN)" scripts/release-build.sh "$(TARGET)"

release-sdist:
	venv="$$(cd "$(BUILD_VENV)" && pwd)" && PATH="$$venv/bin:$$PATH" maturin sdist --out target/wheels

# Check the wheels and sdist PyPI would receive. Locally, build them first
# with `make release-build` (into dist/) and `make release-sdist`.
PYPI_ARTIFACTS ?= dist/*.whl target/wheels/*.tar.gz
pypi-check:
	uvx --from twine==6.2.0 twine check --strict $(PYPI_ARTIFACTS)

release-patch:
	vership bump patch

release-minor:
	vership bump minor

release-major:
	vership bump major
