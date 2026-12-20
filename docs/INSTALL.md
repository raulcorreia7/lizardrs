# Installation

Prebuilt binaries, the Rust crate, the npm package, and package-manager
manifests all come from the same tagged release. Every archive is listed in
`SHA256SUMS.txt` and installers verify that checksum before extracting files.

## npm

Requires Node.js 18 or newer. The `lizardrs` package selects a prebuilt
platform binary from `@lizardrs/*` optional dependencies.

```sh
npm install -g lizardrs
lizardrs --version
npx lizardrs --help
```

Supported npm platforms: Linux x64/arm64, macOS x64/arm64, and Windows x64.
Use `cargo install` or a release archive on other platforms.

## Cargo

```sh
cargo install --locked --bin lizardrs --bin lizardrs-bench lizardrs
```

From a checkout:

```sh
cargo install --locked --path . --bin lizardrs --bin lizardrs-bench
```

The crate has no third-party dependencies and requires Rust 1.88 or newer.
Cargo installs from source, so use a prebuilt archive when a compiler is not
available.

With
[cargo-binstall](https://github.com/cargo-bins/cargo-binstall), install the
prebuilt Linux, macOS, or Windows archive without compiling:

```sh
cargo binstall --bin lizardrs --bin lizardrs-bench lizardrs
```

## Prebuilt archives and installers

Linux and macOS installer:

```sh
curl -fsSL https://raw.githubusercontent.com/raulcorreia7/lizardrs/main/scripts/install.sh | sh
```

Windows PowerShell installer:

```powershell
irm https://raw.githubusercontent.com/raulcorreia7/lizardrs/main/scripts/install.ps1 | iex
```

The Unix installer accepts environment overrides:

```sh
# Install a specific tag and directory
curl -fsSL https://raw.githubusercontent.com/raulcorreia7/lizardrs/main/scripts/install.sh \
  | LIZARDRS_VERSION=v0.1.0 LIZARDRS_INSTALL_DIR="$HOME/.local/bin" sh

# Also install liblizardrs.a and lizardrs.h for the C ABI
curl -fsSL https://raw.githubusercontent.com/raulcorreia7/lizardrs/main/scripts/install.sh \
  | LIZARDRS_WITH_LIBRARY=1 sh
```

The Unix installer installs `lizardrs` and `lizardrs-bench` into
`$HOME/.local/bin` by default. Add that directory to `PATH` if it is not
already there. The Windows installer installs into
`%LOCALAPPDATA%\Programs\lizardrs\bin` by default and supports `-Version`,
`-InstallDir`, and `-WithLibrary` parameters when downloaded as a script.

Direct release downloads are available from
[GitHub Releases](https://github.com/raulcorreia7/lizardrs/releases). Each
target archive contains:

```text
bin/lizardrs
bin/lizardrs-bench
lib/liblizardrs.a or lib/lizardrs.lib
include/lizardrs.h
LICENSE
README.md
CHANGELOG.md
```

Windows archives use `.exe` binaries and `.zip` packaging. Extract an archive
manually if you do not want an installer, then place `bin/lizardrs` on `PATH`.

## Homebrew

Each release publishes a generated `lizardrs.rb` formula that installs the
prebuilt Linux or macOS binary, the benchmark binary, the static library, and
the C header.

```sh
curl -fLO https://github.com/raulcorreia7/lizardrs/releases/download/v0.1.0/lizardrs.rb
brew install --formula ./lizardrs.rb
lizardrs --version
```

Replace `v0.1.0` with the release tag you want. A maintainer can copy the
generated `lizardrs.rb` into a `homebrew-lizardrs` tap and publish it with
`brew tap-new` and `brew create` conventions.

## Scoop

Each release publishes a generated `lizardrs.json` manifest for Windows x64.

```powershell
Invoke-WebRequest https://github.com/raulcorreia7/lizardrs/releases/download/v0.1.0/lizardrs.json -OutFile lizardrs.json
scoop install .\lizardrs.json
lizardrs --version
```

## Arch Linux (AUR)

Each release publishes a generated `PKGBUILD` and `SHA256SUMS.txt` for
building an AUR package.

```sh
mkdir lizardrs && cd lizardrs
curl -fLO https://github.com/raulcorreia7/lizardrs/releases/download/v0.1.0/PKGBUILD
makepkg -si
```

The package installs `lizardrs`, `lizardrs-bench`, `liblizardrs.a`, and
`lizardrs.h`.

## Verify a download manually

```sh
curl -fLO https://github.com/raulcorreia7/lizardrs/releases/download/v0.1.0/SHA256SUMS.txt
curl -fLO https://github.com/raulcorreia7/lizardrs/releases/download/v0.1.0/lizardrs-v0.1.0-x86_64-unknown-linux-gnu.tar.gz
sha256sum --check --ignore-missing SHA256SUMS.txt
```

On macOS use `shasum -a 256 -c SHA256SUMS.txt`.

## From source

```sh
git clone https://github.com/raulcorreia7/lizardrs.git
cd lizardrs
cargo build --locked --release --features ffi --bin lizardrs --bin lizardrs-bench
./target/release/lizardrs --version
```

See [RELEASING.md](RELEASING.md) for the release workflow and package
publication steps.
