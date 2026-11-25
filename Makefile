.PHONY: build release test test-scripts lint fmt check clean install release-metadata pypi-check release-patch release-minor release-major

build:
	cargo build

release:
	cargo build --release

test:
	cargo test

test-scripts:
	scripts/test-release-metadata.sh

lint:
	cargo fmt -- --check
	cargo clippy -- -D warnings

fmt:
	cargo fmt

check: lint test test-scripts

clean:
	cargo clean

install: release
	cp target/release/clispec ~/.local/bin/clispec

# Resolve the release tag and check it against Cargo.toml and the Git ref. The
# Release workflow passes REQUESTED_VERSION, DRY_RUN and GitHub's ref context;
# locally, `make release-metadata DRY_RUN=true` checks the manifest version.
release-metadata:
	scripts/release-metadata.sh

# Check the wheels and sdist PyPI would receive. Locally, build them first
# with `maturin build --release` and `maturin sdist`.
PYPI_ARTIFACTS ?= target/wheels/*.whl target/wheels/*.tar.gz
pypi-check:
	uvx --from twine==6.2.0 twine check --strict $(PYPI_ARTIFACTS)

release-patch:
	vership bump patch

release-minor:
	vership bump minor

release-major:
	vership bump major
