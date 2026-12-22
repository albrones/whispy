# v2-linux-install Specification

## Purpose
How Whispy V2 gets onto a Linux machine and stays there: the one-line
installer (`scripts/bootstrap.sh`) installs the build tools, builds `whispy2`
and runs it as the `systemd --user` unit `whispy2.service`
(`packaging/linux/reinstall.sh`), replacing a Python V1 install. Card 3/3 of
the Linux switch to V2 (albrones/whispy#54).

## Requirements

### Requirement: One command installs V2 on a fresh Linux
On Linux, `scripts/bootstrap.sh` SHALL install the missing build packages with apt, dnf or pacman through sudo (a C/C++ toolchain, cmake, clang, pkg-config, the ALSA and xkbcommon headers, curl, notify-send and the session's clipboard tool; `WHISPY_SKIP_SYSTEM_PACKAGES=1` opts out), install Rust with rustup when `cargo` is missing, build `whispy2`, install it as `~/.local/bin/whispy2`, write, enable and start the unit `whispy2.service`, wait until the control socket answers `status`, then until the speech models are loaded, showing how much is on disk. `wget -qO- … | bash` SHALL work as well as `curl`.

#### Scenario: Fresh Debian
- **WHEN** the one-liner runs on a Debian with no Rust, compiler or cmake
- **THEN** `whispy2.service` SHALL be enabled and active, and a Right Ctrl dictation under X11 SHALL type its text

_Tier: live — `v2/whispy2/linux-e2e/install.sh`._

#### Scenario: After a new login
- **WHEN** the user logs out and in again
- **THEN** the unit SHALL start with the session (wanted by `graphical-session.target` when the installing session had it active, else `default.target`) and a dictation SHALL type its text

_Tier: live — `v2/whispy2/linux-e2e/install.sh` (user manager stopped and started)._

### Requirement: The installer succeeds only when Whispy can dictate
`scripts/bootstrap.sh` SHALL stop with a `[FAIL]` line and a non-zero exit, and never say « Whispy is installed », when:
- the system is too old (glibc under 2.38, which the prebuilt ONNX Runtime needs: Debian 12, Ubuntu 22.04): it SHALL say so before installing anything;
- the system packages cannot be installed: it SHALL stop before cloning anything. When the account cannot use sudo it SHALL say so; with pacman it SHALL say that the system is probably out of date and name `sudo pacman -Syu`, and SHALL never run it itself. An `apt-get update` that fails SHALL only warn;
- the speech models fail, or make no progress for 180 s, or Whispy stops answering meanwhile: it SHALL print the app's reason and how to try again, and leave Whispy installed.
Without a `systemd --user` session it SHALL say that Whispy is built but not running.

#### Scenario: A model is gone from its server
- **WHEN** the model download answers 404 during an install
- **THEN** the installer SHALL print `curl: (22) … 404` and exit non-zero

_Tier: live — `v2/whispy2/linux-e2e/fresh.sh` (Ubuntu, Fedora, Arch; the success); unit-mocked — `tests/test_install_scripts.py` (`test_the_install_fails_with_the_apps_reason_when_the_models_do`, `test_linux_reinstall_fails_when_the_models_are_missing`)._

#### Scenario: Outdated Arch
- **WHEN** pacman cannot fetch the packages
- **THEN** the installer SHALL name `sudo pacman -Syu`, run no system update and exit non-zero

_Tier: unit-mocked — `tests/test_install_scripts.py` (`test_bootstrap_on_an_outdated_arch_says_to_update_and_never_does`)._

### Requirement: Prebuilt packages for x86_64 and arm64
`packaging/linux/build_packages.sh` SHALL build, for the machine's architecture, `whispy2-X.Y.Z-linux-ARCH.tar.gz` (installed per user by its `install-whispy.sh`, without sudo or compiler), `whispy2_X.Y.Z_DEBARCH.deb` (`/usr/bin/whispy2`, the `systemd --user` unit enabled for every user) and `SHA256SUMS-ARCH`, and SHALL fail when the binary needs a glibc newer than Ubuntu 24.04's (2.39). Every release SHALL carry them for both architectures: they are built and installed before the version is published, and no version SHALL be published without them. The archive's installer SHALL name missing libraries, and end only when Whispy can dictate.

#### Scenario: Fresh machines without a compiler
- **WHEN** the `.deb` is installed on Debian 13 and Ubuntu, and the archive on Fedora and Arch
- **THEN** `status` SHALL say `"models":"ready"`, and removing it SHALL leave the models and settings only

_Tier: live — `v2/whispy2/linux-e2e/package.sh`, `.github/workflows/packages.yml`._

### Requirement: An AUR package ready to push
`packaging/aur/make.sh` SHALL write `PKGBUILD`, `.SRCINFO` and the install messages of `whispy2-bin` for a release, from its archives' hashes; every release SHALL carry them as `whispy2-bin-aur.tar.gz`. The package SHALL install the prebuilt archive's files system-wide, provide the `whispy` command Omarchy looks for, and leave the Omarchy links to `/usr/share/whispy2/packaging/omarchy/link.sh`, run once per user. Nothing SHALL push it to the AUR.

#### Scenario: The package on Arch
- **WHEN** `makepkg -si` runs on the files of a build
- **THEN** `.SRCINFO` SHALL match, `status` SHALL say `"models":"ready"` once the unit is started, and a build next to it SHALL be refused

_Tier: live — `v2/whispy2/linux-e2e/package.sh` (Arch), `.github/workflows/packages.yml`; unit — `tests/test_install_scripts.py` (`test_the_aur_package_is_written_for_a_release`)._

### Requirement: Another program named whispy is left alone
The installer and the uninstaller SHALL only create, replace or remove `~/.local/bin/whispy` when it is absent, V2's own link or V1's wrapper. Any other file or link SHALL be kept, with a warning at install.

#### Scenario: A foreign whispy
- **WHEN** `~/.local/bin/whispy` belongs to another program
- **THEN** it SHALL be unchanged after an install and after an uninstall

_Tier: unit-mocked — `tests/test_install_scripts.py` (`test_linux_install_and_uninstall_leave_another_whispy_alone`)._

### Requirement: A V1 install is replaced
When the installer finds Whispy V1 (its `whispy.service` unit, a running `whispy_daemon.py`, its `.venv`, its `whispy` wrapper or its API token), it SHALL stop and remove them, after V2 is built and before V2 starts; the shared `~/.config/whispy/config.json` and the Parakeet cache V1 downloaded SHALL be kept. A failed build SHALL leave the V1 install untouched.

#### Scenario: Rerun over V1
- **WHEN** the one-liner runs where the one-liner of the tag `v1` installed V1
- **THEN** `whispy.service` SHALL be stopped, disabled and its file removed, no `whispy_daemon.py` SHALL run, and `whispy2.service` SHALL be active

_Tier: live — `v2/whispy2/linux-e2e/install.sh`; unit-mocked — `tests/test_install_scripts.py` (the script on stubbed `cargo` and `systemctl`)._

### Requirement: Uninstall keeps the user's data
`bootstrap.sh --uninstall` (and `packaging/linux/reinstall.sh --uninstall`) SHALL disable and remove `whispy2.service`, `~/.local/bin/whispy2`, the `whispy` link and the Omarchy links, and keep `~/.config/whispy` and `~/.whispy`.

#### Scenario: Uninstall
- **WHEN** the uninstaller runs
- **THEN** the unit and the binary SHALL be gone and the settings SHALL remain

_Tier: unit-mocked — `tests/test_install_scripts.py`._
