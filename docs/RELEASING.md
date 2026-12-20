# Releasing lizardrs

Releases are cut from a clean `main` commit with a signed or annotated tag
matching `v<version>`. The version in `Cargo.toml` is the source of truth;
`scripts/check_release.py` verifies that the changelog, npm package metadata,
and tag agree.

## Prerequisites

- `Cargo.toml` package metadata and `Cargo.lock` committed.
- `npm/lizardrs/package.json` updated to the same version and all
  `optionalDependencies` versions.
- `CHANGELOG.md` contains a dated `## [<version>] - YYYY-MM-DD` section.
- Repository secrets configured when automated publishing is wanted:
  - `NPM_TOKEN`: npm automation token with publish rights to `lizardrs` and
    the `@lizardrs` scope.
  - `CARGO_REGISTRY_TOKEN`: crates.io API token with publish rights for
    `lizardrs`.
  - `GITHUB_TOKEN` is provided by GitHub Actions; no extra secret is needed
    for GitHub Releases.

Without `NPM_TOKEN` or `CARGO_REGISTRY_TOKEN`, the workflow still builds,
attaches the GitHub release assets, and prints a notice that the corresponding
publisher was skipped.

## Release checklist

1. Update `Cargo.toml` `version` and `CHANGELOG.md`.
2. Update `npm/lizardrs/package.json` and every version in
   `optionalDependencies` to the same version.
3. Run the release checks:

   ```sh
   python3 scripts/check_release.py
   python3 scripts/check_release.py --tag v0.1.0
   just check
   sh benches/golden.sh
   ```

4. Commit the version and changelog changes, merge them to `main`, and create
   a tag from that exact commit:

   ```sh
   git switch main
   git pull --ff-only
   git tag -a v0.1.0 -m "lizardrs 0.1.0"
   git push origin main v0.1.0
   ```

5. Watch the `Release` workflow. It runs verification first, builds five
   targets, packages archives, generates checksums and package manifests, and
   publishes the GitHub release. Optional publish jobs run when the secrets
   above are present.

## What the release workflow produces

- Archives:
  - `lizardrs-v<version>-x86_64-unknown-linux-gnu.tar.gz`
  - `lizardrs-v<version>-aarch64-unknown-linux-gnu.tar.gz`
  - `lizardrs-v<version>-x86_64-apple-darwin.tar.gz`
  - `lizardrs-v<version>-aarch64-apple-darwin.tar.gz`
  - `lizardrs-v<version>-x86_64-pc-windows-msvc.zip`
- `SHA256SUMS.txt` for every archive.
- Generated package manifests: `lizardrs.rb` (Homebrew), `lizardrs.json`
  (Scoop), and `PKGBUILD` (Arch Linux AUR).
- npm packages: `lizardrs` plus `@lizardrs/linux-x64`,
  `@lizardrs/linux-arm64`, `@lizardrs/darwin-x64`, `@lizardrs/darwin-arm64`,
  and `@lizardrs/win32-x64`.
- A crates.io package of the library and binaries when
  `CARGO_REGISTRY_TOKEN` is set.

The workflow uploads archives, checksums, and generated manifests to the
GitHub release. npm and crates.io publish jobs run only for tag pushes, not
for `workflow_dispatch` builds.

## Local dry runs

Package scripts work with any directory of built target binaries or existing
archives:

```sh
# Build and package a local Linux x64 archive from a staged tree
python3 scripts/package_archive.py \
  --target x86_64-unknown-linux-gnu \
  --tag v0.1.0 \
  --staged-dir dist/stage \
  --out dist/release

# Stage npm packages from release archives (all five targets required)
python3 scripts/package_npm.py \
  --version 0.1.0 \
  --tag v0.1.0 \
  --artifacts dist/release \
  --out dist/npm

# Generate Homebrew, Scoop, and AUR manifests from release archives
python3 scripts/generate_manifests.py \
  --version 0.1.0 \
  --tag v0.1.0 \
  --artifacts dist/release \
  --out dist/release/manifests
```

The install scripts can be tested without publishing by pointing
`LIZARDRS_DOWNLOAD_BASE` at a local HTTP server or `file://` directory that
contains the archives and `SHA256SUMS.txt`:

```sh
LIZARDRS_VERSION=v0.1.0 \
LIZARDRS_DOWNLOAD_BASE=file:///tmp/lizardrs-release \
LIZARDRS_INSTALL_DIR=/tmp/lizardrs-bin \
sh scripts/install.sh
```

## Failure handling

If a publish job fails, fix the cause and re-run that job from the GitHub
Actions run. Do not delete or move a published git tag. If a GitHub release
asset needs replacement, use `gh release upload <tag> <file> --clobber` and
update the release notes with the corrected checksum. Yanked crates or npm
versions must be handled through those registries and documented in
`CHANGELOG.md`.
