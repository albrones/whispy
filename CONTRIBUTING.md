# Contributing to Whispy

Thanks for your interest in improving Whispy! This document explains how to set up a
development environment, run the tests, and submit changes.

Whispy is a Rust app (`v2/`) for **macOS and Linux (X11 and Wayland)**. The repository
also holds its packaging (`packaging/`), the installer (`scripts/bootstrap.sh`), the
website (`website/`) and a little Python tooling (`scripts/release.py`,
`scripts/build_site.py`, `scripts/build_docs.py`) with the pytest guards of the website, docs and install scripts.

## Development setup

```bash
git clone https://github.com/albrones/whispy.git
cd whispy
```

You need Rust (<https://rustup.rs>) and cmake. On Linux, also the build libraries the
installer lists (a C/C++ toolchain, clang, pkg-config, the ALSA, xkbcommon and OpenSSL headers:
see the [install guide](https://whispy-dun.vercel.app/docs/install.html)). For the
tooling tests, `make install` creates a `.venv` with pytest and ruff (Python 3.11 or newer),
installed from `requirements-dev.lock` with their hashes checked. After editing
`requirements-dev.txt`, `make lock` (needs [uv](https://docs.astral.sh/uv/)) re-pins the lock.

## Trying a change in the real app

```bash
make reinstall    # rebuild, replace the installed Whispy, relaunch it, wait for its socket
```

On macOS it rebuilds and signs `Whispy V2.app` and replaces `/Applications/Whispy V2.app`;
on Linux it rebuilds `whispy2`, replaces `~/.local/bin/whispy2` and restarts the
`whispy2.service` unit. A plain relaunch reruns the old build. For a quick loop,
`cd v2 && cargo run --release --bin whispy2` runs it in the foreground (stop the
installed one first: the control socket is a single-instance lock).

## Running the tests

```bash
make test         # cargo test (v2/) and the tooling tests (pytest)
make lint         # cargo fmt --check, clippy -D warnings, ruff
```

The app's own tests, end-to-end checks and bench are described in
[`v2/README.md`](v2/README.md). The pytest files under `tests/` guard the repository
around it:

| File | Scope |
|------|-------|
| `tests/test_release.py` | `scripts/release.py`: the next version from the conventional commits |
| `tests/test_install_scripts.py` | `scripts/bootstrap.sh`, `packaging/linux/reinstall.sh`, the macOS packaging and the Makefile |
| `tests/test_check_models.py` | `scripts/check_models.py`: the daily check of the pinned speech models |
| `tests/test_omarchy_adapter.py` | the Omarchy dictation backend (`packaging/omarchy/omarchy-dictation-whispy`) |
| `tests/test_omarchy_panel_model.py` | the Omarchy bar panel's model and its service control |
| `tests/test_website.py` | the home pages, English and French |
| `tests/test_website_try.py` | « Try it yourself » in a headless Chrome (skipped without Chrome), against a fake engine |
| `tests/test_docs.py` | README, CHANGELOG and docs facts that must not drift |
| `tests/test_docs_site.py` | generated docs freshness, determinism, troubleshooting and config reference |
| `tests/test_docs_widgets.py` | the config builder's logic (through node when available) |
| `tests/test_issue_forms.py` | the GitHub issue forms (`.github/ISSUE_TEMPLATE/`) follow GitHub's syntax |
| `tests/test_python_lock.py` | `requirements-dev.lock`: in sync with `requirements-dev.txt`, every pin hashed, no DevGating package |

## Regenerating the docs

The user docs (install, troubleshooting, configuration, usage) live as sources in
`docs/src/` and are published from the generated pages in `website/docs/`.

```bash
make docs    # regenerate the website from docs/site/ and docs/src/
```

The home pages, English at `/` and French at `/fr/`, come from `docs/site/`: one page
(`home.html`) and its texts (`en.json`, `fr.json`). The links to the Linux packages follow
the version by themselves at each release. The address of the site is `SITE_URL` in
`scripts/build_site.py`.

« Try it yourself », under the demo, lives in `website/try/` and is fetched at the click only.
To look at one of its screens without downloading a model, serve the site with the fake engine:
`python tests/trial/serve.py 8231`, then <http://localhost:8231/?fake=slow> (the other screens
are listed in `tests/trial/fake-engine.js`; `--real-engine` serves the site as published).

Commit the regenerated pages together with your change, and never edit them by hand.
`tests/test_website.py` and `tests/test_docs_site.py` fail when they are stale.

## Code style

`cargo fmt` and `cargo clippy -- -D warnings` for Rust; [Ruff](https://docs.astral.sh/ruff/)
for the Python tooling. `make lint` runs all of them, `make format` formats.

## Submitting changes

1. Fork the repo and create a feature branch (`feat/...` or `fix/...`).
2. Add at least one test that covers your change.
3. Make sure `make lint` and `make test` pass locally.
4. Open a pull request describing **what** changed and **why**. Reference any related
   issue. Commit messages follow Conventional Commits: on `main`, a `feat` or `fix`
   publishes a new version.

By contributing, you agree that your contributions are licensed under the project's
GPLv3 license (see [LICENSE](LICENSE)).

## Reporting bugs and requesting features

Use one of the [three forms](https://github.com/albrones/whispy/issues/new/choose): a problem, « it works for me »,
or an idea. They ask for what is needed, in English and French.
