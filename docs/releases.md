# Releases

Vership is the release control plane for `clispec-cli`. GitHub Actions is the
execution plane for cross-platform builds, publication, provenance, and
downstream packaging.

## Create a release

Start from a clean, up-to-date `main` branch and run:

```sh
vership preflight
vership bump patch # or minor/major
tarry cmd --timeout 20m -- vership verify
```

Vership runs `make check`, updates the package version and changelog, creates
the Conventional Commit release commit and tag, and pushes both. The tag starts
the release workflow. Use `vership release` only when the on-disk version was
intentionally set in advance.

Cargo and Python package versions are kept synchronized as one release unit.

## Failure policy

If a release fails before any release, artifact, package, checksum, or
attestation becomes public, delete and recreate the brief tag and retry the
same version. Once anything was published, preserve the tag and issue a patch
release for release-content corrections. Registry and downstream-packaging
jobs are separate recovery domains; retry only the failed job when possible.

## Dry runs

The Release workflow can be dispatched from `main` with `dry_run` enabled. It
uses the package version unless an explicit `version` is supplied, builds the
real artifacts, and exercises registry validation without publishing packages,
creating a GitHub release, generating attestations, or updating downstream
packaging.

The workflow's own checks are make targets that run locally too:
`make release-metadata DRY_RUN=true` checks the version and prints the tag a
release would use. The build steps are make targets too: `make build-tools`
installs the build tools pinned in `requirements-build.txt` into
`.venv-build`, `make release-build TARGET=aarch64-apple-darwin` builds one
target's wheel into `dist/` and its binary into
`target/<target>/release/clispec` and runs the binary when this host can, and
`make release-sdist` builds the sdist into `target/wheels`. After those,
`make pypi-check` runs the strict twine check on the wheels and sdist PyPI
would receive. `make check` covers the metadata and build scripts' cases.
