# ci-cd-pipeline Specification

## Purpose
How a change to Whispy is checked, released and published: the CI suite on every pull request, a version for every `feat` or `fix` merged on `main`, the supply-chain checks, the install one-liner, and the website deployed by Vercel. Requirements that described V1's Python suite (pytest tiers on a real Mac, coverage floor, `setup_app.py`, sox) went with V1, kept at the git tag `v1`.

Scenario test tiers follow the convention in `../TESTING-TIERS.md`.

## Requirements

### Requirement: Every pull request runs the CI suite
`.github/workflows/ci.yml` SHALL run on every pull request to `main`, and SHALL be called by the release workflow on every push to `main`. It SHALL hold four jobs:
- `lint` (Ubuntu): ruff check and format on the Python tooling, and a syntax check of the shell scripts;
- `tooling` (Ubuntu): the pytest guards of `tests/` (website, docs, install scripts, release script, Omarchy packaging), each test bounded by a 120 s timeout (`pyproject.toml`);
- `v2` (macOS): `cargo fmt --check`, `cargo test --release --locked` and `cargo clippy --release --locked --all-targets -- -D warnings` on the whole workspace, then the Intel build (see below);
- `v2-linux` (Ubuntu): `cargo test` and clippy on `whispy2` and `whispy-core` under Linux.

The model files SHALL NOT be needed by any of these jobs: tests that need them are `#[ignore]`d or skip, and the bench runs on a Mac with the models.

#### Scenario: A failing test blocks the pull request
- **WHEN** a Rust test or a pytest guard fails on a pull request
- **THEN** its CI job SHALL fail

_Tier: script — `.github/workflows/ci.yml`._

### Requirement: A new commit cancels the checks of the one before
On a pull request, a new commit SHALL cancel the checks still running or waiting for the previous commit. A run outside a pull request (a push to `main`, a release, the schedule, a run by hand) SHALL never be cancelled this way, nor wait for another one.

#### Scenario: A pull request receives a second commit
- **WHEN** a commit is pushed to a pull request whose checks still run
- **THEN** those checks SHALL be cancelled and the checks of the new commit SHALL run

#### Scenario: Two merges follow each other
- **WHEN** a second pull request is merged while the release run of the first one is in progress
- **THEN** the checks of both runs SHALL go to their end

_Tier: unit — `tests/test_workflow_concurrency.py`._

### Requirement: Intel Macs build with ONNX Runtime 1.22
The `v2` job SHALL build `whispy2` for `x86_64-apple-darwin` through `packaging/macos-v2/intel_ort.sh`, with clippy, and SHALL check that the Intel target resolves `ort` 2.0.0-rc.10 while Apple Silicon and Linux resolve `ort` 2.0.0-rc.15, and that the build left `Cargo.lock` and `whispy-core/Cargo.toml` unchanged. ONNX Runtime ships no Intel macOS build after 1.23 (issue #89).

#### Scenario: The swap leaves the tree clean
- **WHEN** the Intel build has run
- **THEN** `git diff --exit-code -- Cargo.lock whispy-core/Cargo.toml` SHALL pass

_Tier: script — `.github/workflows/ci.yml`, step « Intel build »._

### Requirement: Every feat or fix merged to main publishes a version
The release workflow (`.github/workflows/release.yml`) SHALL run on every push to `main`, run the CI suite on the pushed commit within the same run (whole, but for the macOS job when the next requirement lets it be skipped), and only then publish the next semantic version computed by `scripts/release.py` from the conventional commits since the last `vX.Y.Z` tag.

#### Scenario: A fix publishes a patch, a feat a minor
- **WHEN** a push to `main` brings a `fix(...)` commit since the last tag
- **THEN** the workflow SHALL commit `chore(release): vX.Y.Z` (the version stamped into `v2/whispy2/Cargo.toml`, its `v2/Cargo.lock` and `packaging/macos-v2/intel-ort.lock` entries, the home pages with their links to the Linux packages, and the CHANGELOG), tag it `vX.Y.Z` and create the GitHub release, the patch number bumped
- **AND** a `feat(...)` commit SHALL bump the minor number instead, and a `!` or `BREAKING CHANGE:` footer the major

_Tier: unit — `tests/test_release.py` (`test_a_fix_publishes_the_patch_after_the_last_tag`, `test_a_feat_publishes_a_minor_and_chores_alone_publish_nothing`)._

#### Scenario: Chores alone publish nothing
- **WHEN** the commits since the last tag are only `chore`, `docs`, `test`, `refactor` or other non-feat, non-fix commits
- **THEN** no tag, release or CHANGELOG entry SHALL be created

_Tier: unit — `tests/test_release.py`._

#### Scenario: A failing CI job blocks the release
- **WHEN** any job invoked by the release workflow's CI gate, or the build or trial of the Linux packages, fails
- **THEN** the `release` job SHALL NOT run, and no version SHALL be published for that push

_Tier: script — `.github/workflows/release.yml` (`needs: [ci, packages]`)._

#### Scenario: One version across the checkout
- **WHEN** the files `scripts/release.py` stamps are read on a checkout
- **THEN** they SHALL all state the same version, and the app's menu header SHALL read « Whispy X.Y.Z · voice dictation » with it

_Tier: unit — `tests/test_release.py` (`test_the_checkout_states_one_version`); `menu_model` (`the_header_names_the_version_of_the_last_release`)._

### Requirement: A merge does not run again the macOS checks its pull request passed
On a push to `main`, the release workflow SHALL skip the `v2` (macOS) job only when `scripts/macos_validated.py` establishes that the push is the merge of one pull request from a branch of this repository, that the branch's last commit has the same git tree as the pushed commit and contains the `main` it was merged into, and that every macOS job of the latest pull request run of each workflow on that commit succeeded, `v2` among them, at most 7 days before the merge. In any other case, an API error included, the job SHALL run. Pull requests SHALL always run it. Only the `release` job SHALL hold a write permission.

#### Scenario: The same content was just checked
- **WHEN** an up-to-date pull request with green macOS checks is merged
- **THEN** the `v2` job SHALL be skipped, the Ubuntu jobs SHALL run, and the `release` job SHALL follow them

#### Scenario: Any doubt runs the checks
- **WHEN** the push is direct, comes from a fork, has another tree, or a macOS check is missing, cancelled, red or unreadable
- **THEN** the `v2` job SHALL run, and a failure or cancellation SHALL block the release

_Tier: unit — `tests/test_macos_validated.py`; script — `.github/workflows/release.yml`._

### Requirement: Supply-chain checks run on every pull request and weekly
`.github/workflows/supply-chain.yml` SHALL check the Rust workspace with `cargo deny` (RustSec advisories apart from licenses, sources and bans, as configured in `v2/deny.toml`) and the Python tooling's hash-locked `requirements-dev.lock` with `pip-audit`, on every pull request, every Monday and by hand. A known vulnerability SHALL fail the advisories leg; unsound or unmaintained notices of transitive crates SHALL only warn.

#### Scenario: A new advisory is caught without a code change
- **WHEN** a RustSec advisory is published for a crate in `v2/Cargo.lock` after a merge
- **THEN** the next weekly run SHALL fail its advisories leg

_Tier: script — `.github/workflows/supply-chain.yml`._

### Requirement: One-liner install succeeds under curl | bash
`scripts/bootstrap.sh` SHALL complete when piped from `curl` (a non-interactive shell with no TTY), without a prompt that defaults to aborting, and no package manager SHALL read the piped script as its input. Under `WHISPY_UNATTENDED=1` it SHALL never ask for a password and SHALL exit 3 when a step needs one (see `v2-update`).

#### Scenario: Non-interactive install
- **WHEN** `bootstrap.sh` runs via `curl … | bash` with no controlling TTY
- **THEN** it SHALL NOT block on or abort due to an unanswered prompt

_Tier: unit-mocked — `tests/test_install_scripts.py` (`test_bootstrap_has_no_blocking_prompt`, `test_bootstrap_package_manager_never_reads_the_piped_script`, `test_bootstrap_unattended_never_asks_for_sudo_and_exits_3`); live — `v2/whispy2/linux-e2e/install.sh`._

### Requirement: The one-liner runs on fresh machines
`.github/workflows/install.yml` SHALL run `scripts/bootstrap.sh`, at the commit under test, on a fresh Ubuntu, Fedora and Arch (x86_64, and arm64 for the first two; systemd in a container, a sudo user) and on a hosted Mac, with the speech models downloaded for real: on the pull requests that touch the installer, the packaging, the pinned models or the dependencies, every Monday and by hand. Each SHALL end with `"models":"ready"`, survive a second run and uninstall.

#### Scenario: A pinned model disappears
- **WHEN** the installer runs while a pinned model file answers 404
- **THEN** the job SHALL fail

_Tier: script — `.github/workflows/install.yml`, `v2/whispy2/linux-e2e/fresh.sh`._

### Requirement: The pinned speech models are checked every day
`.github/workflows/models.yml` SHALL run `scripts/check_models.py` daily, on the pull requests that touch the pins, and by hand. It SHALL compare the size and SHA-256 the server gives for each file of `v2/whispy-core/src/models.rs` with the pinned ones, without downloading the large files, and fail when a file is gone or differs. Once the `models-1` release exists, it SHALL compare its files too.

#### Scenario: The history of the models' repository is rewritten
- **WHEN** a pinned revision answers 404
- **THEN** the next daily run SHALL fail and name the URL

_Tier: unit — `tests/test_check_models.py`; script — `.github/workflows/models.yml`._

### Requirement: Website deployment via Vercel Git integration
The `website/` directory SHALL be deployed by Vercel's Git integration, with no GitHub Actions workflow and no repository secret, configured by the root `vercel.json` (`framework: null`, no build command, `outputDirectory: website`). Every push to `main` SHALL deploy to production; preview deployments SHALL be skipped (`ignoreCommand` on `VERCEL_ENV=preview`). A workflow run that is green SHALL NOT be taken as proof of a deployment: the production deployment's state and the commit it serves are.

#### Scenario: Production deploy on push to main
- **WHEN** a commit is pushed to `main`
- **THEN** Vercel SHALL build and deploy `website/` as a production deployment

_Tier: manual — the deployment READY on Vercel for that commit, and the page fetched._

#### Scenario: No preview deployment
- **WHEN** a pull request is opened or updated
- **THEN** Vercel SHALL skip its preview build

_Tier: review — `vercel.json` `ignoreCommand`._
