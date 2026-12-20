# Security policy

## Supported versions

Security fixes are applied to the latest release in the current major version
line. The current release series is `0.1.x`.

## Reporting a vulnerability

Report suspected vulnerabilities privately through GitHub's security advisory
feature for
[raulcorreia7/lizardrs](https://github.com/raulcorreia7/lizardrs/security/advisories/new).
Do not open a public issue for a vulnerability until a fix or mitigation is
available.

Include the affected version, operating system and architecture, a minimal
reproduction, and the impact you believe is possible. Avoid including secrets,
credentials, or private source code in reports.

The maintainer will acknowledge the report, investigate it, and coordinate a
fix and disclosure through the advisory.

## Scope and hardening notes

`lizardrs` has no third-party crate dependencies. Security-relevant areas
include:

- Parsing untrusted source files without panics or excessive resource use.
- The optional C ABI (`--features ffi`), which validates null pointers and
  unwinds panics at the FFI boundary.
- Release artifacts, which are built in GitHub Actions and distributed with
  `SHA256SUMS.txt` checksums.
- npm packages and install scripts, which should verify downloaded archive
  checksums before installation.

When reporting an FFI issue, include the C caller's compiler and memory model
where relevant. When reporting a parser hang, include the input file or a
minimal synthetic reproduction and note any timeout or memory observations.
