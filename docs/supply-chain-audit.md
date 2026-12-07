# Rust supply-chain audit

Audit of the Rust workspace (`v2/`) made for issue #75 on 2026-11-30,
against `v2/Cargo.lock` at Whispy 2.6.2. It was prompted by the TrapDoor
campaign, which reached crates.io through booby-trapped `build.rs` scripts:
code that runs on the developer's or the CI's machine at compile time,
before any test.

The audit is read-only: no dependency was updated or removed. The
recommendations below are proposals.

## Summary

| Check | Result |
|-------|--------|
| Known vulnerabilities (`cargo audit`, RustSec) | **1**: RUSTSEC-2026-0383 in `webpki-root-certs` 1.0.9, build time only |
| Unsound APIs | 1 warning: RUSTSEC-2026-0486 in `rustix` 1.1.5 |
| Unmaintained crates | 3 warnings: `zvariant`, `zvariant_derive`, `zbus_names` (Linux tray) |
| Licenses (`cargo deny check licenses`) | OK: all permissive, all compatible with GPL-3.0 |
| Sources (`cargo deny check sources`) | OK: crates.io only, no git or alternative registry |
| Duplicate versions (`cargo deny check bans`) | 7 crates in two versions, warning only |
| Crates that run code at build time | 44 on macOS and Linux: 31 `build.rs`, 14 proc-macros (`rustversion` has both) |
| Build scripts that reach the network | **1**: `ort-sys` downloads ONNX Runtime, checked against a SHA-256 hash |
| Supply-chain check in CI | None until now; a `cargo deny` job is added and enabled (see below) |

Tools: `cargo-audit` 0.23.0, `cargo-deny` 0.22.2, `cargo metadata`,
`cargo tree`, and a manual read of the build scripts that run commands or
touch the network.

## What already protects the build

- `Cargo.lock` is committed and CI builds with `--locked`: a new version of
  a dependency cannot slip in without a diff to review.
- The direct dependencies are pinned to exact versions (`=x.y.z`) in the
  three `Cargo.toml` files.
- All 280 locked third-party crates come from crates.io; none from git or
  another registry.

## Vulnerabilities

### RUSTSEC-2026-0383, `webpki-root-certs` 1.0.9 (fails the check)

"Bundled root certificates allow trust in distrusted emSign intermediates."
Patched in `>= 1.0.10`.

Path: `whispy-core` → `ort` → `ort-sys` → (build-dependency) `ureq` →
`webpki-root-certs`. The crate is only compiled into the `ort-sys` build
script, never into the Whispy app. It matters while downloading ONNX
Runtime (see below), and the download is checked against a hash bundled in
the crate, so a forged certificate alone cannot swap the binary.

**Impact: low. Fix: `cargo update -p webpki-root-certs` (a lockfile-only
change, not made here).**

### Warnings (not failing)

- **RUSTSEC-2026-0486, `rustix` 1.1.5 (unsound).** The `xattr` functions
  mark bytes as initialised when given a zero-length buffer. Whispy does not
  call them; `rustix` comes in through the Linux layer (`x11rb`, Wayland,
  `zbus`) and, at build time, through `tempfile` under `ort-sys`. Fixed in a
  newer `rustix`.
- **`zvariant`, `zvariant_derive`, `zbus_names` unmaintained**
  (RUSTSEC-2026-0370, -0371, -0372). Pulled by `ksni` → `zbus`, the Linux
  tray icon. Nothing to do until `ksni` or `zbus` moves to the maintained
  successors; watch the next `ksni` release.

## Licenses

Whispy is GPL-3.0. The licenses met among the dependencies are MIT,
Apache-2.0 (with or without the LLVM exception), BSD-2-Clause,
BSD-3-Clause, ISC, Zlib, 0BSD, Unlicense, Unicode-3.0 and
CDLA-Permissive-2.0, all permissive and compatible. One crate offers
LGPL-2.1-or-later only as one choice among MIT and Apache-2.0. No crate
lacks a license, apart from the three workspace crates (`publish = false`).

## Duplicate versions

`bitflags` (1.3.2, 2.13.2), `foreign-types` (0.3.2, 0.5.0),
`foreign-types-shared` (0.1.1, 0.3.1), `nom` (7.1.3, 8.0.0), `shlex`
(1.3.0, 2.0.1), `smallvec` (1.16.6, 2.0.0-alpha.10), `syn` (2.0.119,
3.0.9). They cost build time and binary size, not safety; they go away as
the upstream crates catch up. `deny.toml` reports them as warnings.

## Code that runs at build time

Each crate below runs its own code on the build machine: a `build.rs`
script before compiling the crate, or a procedural macro while compiling
its users. A trapped release of any of them would run with the developer's
or the CI's rights. The list covers the workspace's normal and build
dependencies on macOS and Linux (Windows-only crates in `Cargo.lock` are
never built). The build-time side was resolved on a macOS host; on a Linux
build machine, `native-tls` also brings `openssl-sys` (build.rs, links the
system OpenSSL), `openssl` (build.rs) and `openssl-macros` (proc-macro).

All come from crates.io.

| Crate | Version | Runs at build time | Platform |
|-------|---------|--------------------|----------|
| `alsa-sys` | 0.3.1 | build.rs | Linux |
| `async-io` | 2.6.0 | build.rs | Linux |
| `async-recursion` | 1.2.0 | proc-macro | Linux |
| `async-trait` | 0.1.92 | proc-macro | Linux |
| `bindgen` | 0.72.1 | build.rs | macOS, Linux |
| `clang-sys` | 1.9.1 | build.rs | macOS, Linux |
| `cpal` | 0.16.0 | build.rs | macOS, Linux |
| `crc32fast` | 1.5.2 | build.rs | macOS, Linux |
| `crossbeam-utils` | 0.8.23 | build.rs | Linux |
| `enumflags2_derive` | 0.7.12 | proc-macro | Linux |
| `foreign-types-macros` | 0.2.4 | proc-macro | macOS |
| `futures-macro` | 0.3.34 | proc-macro | Linux |
| `generic-array` | 0.14.7 | build.rs | macOS, Linux |
| `getrandom` | 0.4.3 | build.rs | macOS, Linux |
| `httparse` | 1.10.1 | build.rs | macOS, Linux |
| `libc` | 0.2.190 | build.rs | macOS, Linux |
| `matrixmultiply` | 0.3.11 | build.rs | macOS, Linux |
| `native-tls` | 0.2.18 | build.rs | macOS, Linux |
| `num-traits` | 0.2.19 | build.rs | macOS, Linux |
| `objc2` | 0.6.5 | build.rs | macOS |
| `ort-sys` | 2.0.0-rc.10 | build.rs | macOS, Linux |
| `pastey` | 0.2.3 | proc-macro | Linux |
| `prettyplease` | 0.2.37 | build.rs | macOS, Linux |
| `proc-macro2` | 1.0.107 | build.rs | macOS, Linux |
| `quote` | 1.0.47 | build.rs | macOS, Linux |
| `rustix` | 1.1.5 | build.rs | macOS, Linux |
| `rustversion` | 1.0.23 | build.rs + proc-macro | Linux |
| `serde` | 1.0.229 | build.rs | Linux |
| `serde_core` | 1.0.229 | build.rs | Linux |
| `serde_derive` | 1.0.229 | proc-macro | Linux |
| `serde_repr` | 0.1.21 | proc-macro | Linux |
| `tracing-attributes` | 0.1.31 | proc-macro | Linux |
| `wayland-backend` | 0.3.17 | build.rs | Linux |
| `wayland-client` | 0.31.15 | build.rs | Linux |
| `wayland-scanner` | 0.31.11 | proc-macro | Linux |
| `wayland-sys` | 0.31.11 | build.rs | Linux |
| `webrtc-vad` | 0.4.0 | build.rs | macOS, Linux |
| `whisper-rs` | 0.16.0 | build.rs | macOS, Linux |
| `whisper-rs-sys` | 0.15.0 | build.rs | macOS, Linux |
| `zbus_macros` | 5.19.0 | proc-macro | Linux |
| `zvariant_derive` | 5.15.1 | proc-macro | Linux |

### The build scripts worth a closer look

The rest only probe the compiler version or emit `cfg` flags. These do
more:

- **`ort-sys` (network).** With the `download-binaries` feature that
  `whispy-core` enables, its build script downloads a prebuilt ONNX Runtime
  1.22.0 from `cdn.pyke.io`, a CDN run by the `ort` maintainers, not by
  Microsoft. The URL and its SHA-256 hash are written in the crate
  (`dist.txt`) and the script refuses a file whose hash differs. With
  `copy-dylibs`, the downloaded `libonnxruntime` is copied next to the
  binary and ships in the app. So the integrity rests on the crate release
  itself (pinned in `Cargo.lock`), and the provenance of the binary on a
  third party. It is the only build script that touches the network.
  `ORT_LIB_LOCATION` lets a build use an ONNX Runtime built or downloaded
  separately instead.
- **`whisper-rs-sys` (CMake + bindgen).** Builds the whisper.cpp sources
  shipped inside the crate with CMake, and generates bindings with
  `bindgen` (which loads `libclang` through `clang-sys`). No download.
- **`webrtc-vad` (C compiler, git).** Compiles the bundled `libfvad` C
  sources with `cc`. Before that it runs `git submodule update --init` in
  its own directory when `resources/libfvad/.git` is missing, which is
  always the case for a crates.io download; the command fails quietly and
  the bundled sources are used.
- **`alsa-sys`, `wayland-sys`, `clang-sys`, `openssl-sys`.** Look up
  system libraries with `pkg-config` or by path; no download.

## Recommendations

1. **Update `webpki-root-certs`** to `>= 1.0.10` (`cargo update -p
   webpki-root-certs`), in its own change. It is the one finding that
   fails the check.
2. **Enable the CI job** `.github/workflows/supply-chain.yml` once (1) is
   merged: on every pull request, and weekly so an advisory published after
   a merge is caught. The `advisories` leg fails on a known vulnerability;
   the `bans licenses sources` leg fails on a new license, a git or foreign
   source, or a wildcard version.
3. **Look closely at any new crate with a `build.rs` or proc-macro** when
   reviewing a `Cargo.lock` diff. `cargo deny` checks where a crate comes
   from, not what its build script does.
4. **Decide on the ONNX Runtime provenance.** Keep the hash-checked download
   from `cdn.pyke.io` (today), or build against an ONNX Runtime fetched from
   Microsoft's own releases through `ORT_LIB_LOCATION`. The second removes a
   third party from the chain at the cost of more packaging work.
5. **Later, if wanted:** `cargo vet` or `cargo crev` to record who reviewed
   which crate version. Heavier; not needed at Whispy's size.

## Decisions (2026-11-30)

Taken on issue #75 after the audit:

1. **`webpki-root-certs` updated** to 1.0.10 in its own change (PR #80);
   RUSTSEC-2026-0383 is fixed and no other dependency moved.
2. **CI job enabled**: `.github/workflows/supply-chain.yml` runs on every
   pull request and weekly. The `rustix` and `zvariant` notices stay
   warnings, not failures.
3. **ONNX Runtime keeps coming from `cdn.pyke.io`**, checked against the
   SHA-256 hash bundled in `ort-sys`. No switch to Microsoft's binaries
   through `ORT_LIB_LOCATION`: nothing changes in the build.

## The CI job

- `v2/deny.toml`: the `cargo-deny` configuration (targets macOS and Linux,
  license allow-list, crates.io only, wildcard versions denied, duplicates
  reported).
- `.github/workflows/supply-chain.yml`: runs `cargo deny check` in two
  legs, on every pull request, every Monday (`schedule`) and by hand
  (`workflow_dispatch`). The action is pinned to a commit, not a tag.

Run locally from `v2/`:

```bash
cargo deny --locked check          # what the CI job runs
cargo audit                        # same RustSec database, other tool
```

# Python tooling supply-chain audit

Audit of the Python side made for issue #90 on 2026-12-07, after the
DevGating campaign (Island, 2026-12-02): eight PyPI packages, in pairs of a
front package and a helper, whose payload only decrypts once a module of
`requests` is loaded, so analysis sandboxes see nothing.

Whispy itself is Rust; Python is repository tooling only
(`scripts/release.py`, `scripts/build_docs.py`, the pytest guards). Those
scripts use the standard library alone; the third-party packages are the
test and lint tools of `requirements-dev.txt`. The audit was read-only:
nothing was installed, the dependency tree was resolved from PyPI metadata
(`uv pip compile --only-binary :all:`, wheels only, so no build script ran)
and the versions were checked against OSV, the database pip-audit reads.

## Summary

| Check | Result |
|-------|--------|
| Direct dependencies | 4: `pytest`, `pytest-timeout`, `ruff` (exact pin), `pre-commit` |
| Transitive dependencies | 14 for Python ≥ 3.11 (18 packages locked in all) |
| DevGating packages (`webreader`, `pafer`, `resion`, `pafex`, `colook`, `basic-crypt`, `mailreader`, `confext`) | **None**, in the tree or in the local tooling venv; no `py_abi2-log.pth` / `py_log2` launcher found |
| Pinning before this change | Floors only (`pytest>=7.0`…) except `ruff`; no lock, no hashes: each install took the newest release of every package |
| Known vulnerabilities | **None** in the locked versions. On Python 3.10 the resolver falls back to `filelock` 4.1.0, which has 44 advisories (fixed in 4.3.0, which needs Python ≥ 3.11) |

## What changes

- **`requirements-dev.lock`**: every package, direct and transitive,
  pinned with its SHA-256 hashes, for Python ≥ 3.11 on macOS, Linux and
  Windows. `requirements-dev.txt` stays the list of what the tooling needs;
  `make lock` regenerates the lock from it (needs `uv`).
- **Installs go through the lock with `--require-hashes`**: `make install`
  and both Python jobs of `ci.yml`. pip then refuses a package whose
  archive does not match its recorded hash, or any package not in the lock.
- **The tooling needs Python ≥ 3.11**, to stay off the vulnerable
  `filelock` 4.1.0.
- **`pip-audit` job in `supply-chain.yml`**: fails on a known vulnerability
  or a locked package without a hash, on every pull request and weekly.
  pip-audit is itself installed from a hash-locked file
  (`.github/supply-chain/pip-audit.lock`) and audits that file too.
- **`tests/test_python_lock.py`**: fails when the lock misses a package of
  `requirements-dev.txt` or disagrees with its exact pins, when a pin has no
  hash or does not come from PyPI, and when a DevGating package appears.

## Not covered

- **`pre-commit` hooks** (`.pre-commit-config.yaml`) are pinned by git tag,
  not commit, and install their own dependencies (`ruamel.yaml` for
  `check-yaml`) without hashes. They only run on a developer's machine after
  `pre-commit install`; pinning `rev` to commit SHAs would close it.
- **The interpreter and pip themselves** come from the system or
  `actions/setup-python`, outside the lock.

Run locally:

```bash
make lock                                     # re-pin both locks after editing requirements-dev.txt
pip-audit --strict --require-hashes --disable-pip -r requirements-dev.lock   # what the CI job runs
```
