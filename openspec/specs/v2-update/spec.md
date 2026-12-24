# v2-update Specification

## Purpose
Updating Whispy V2 from its own menu (macOS menu bar, Linux tray icon, Omarchy bar panel): how it learns a newer release exists, how it offers it, how it installs it (by rebuilding on the machine, or as the package it came from asks), and what it says when that fails.

## Requirements

### Requirement: Whispy checks for a newer release at launch and once a day
The last published version SHALL be the highest `vX.Y.Z` tag of the public repository (`https://github.com/albrones/whispy.git`), read with `git ls-remote --tags --refs`, with no API and no token; other tags SHALL be ignored. Whispy SHALL check at launch, then once a day by the wall clock (a clock set back SHALL make a check due), and on the control socket's `check-update` (see `v2-app-control`). A check SHALL be killed after 20 s. A failed check (offline, timeout) SHALL only be logged: it SHALL add nothing to the menu and SHALL keep an update already offered.

#### Scenario: The highest tag wins, not the last line
- **WHEN** `git ls-remote` lists `v2.10.0`, `v2.9.3` and `v1`, in that order or any other
- **THEN** the latest version SHALL be 2.10.0

_Tier: unit — `update` (`the_latest_tag_is_the_highest_version_not_the_last_line`, `a_check_is_due_once_a_day_or_after_the_clock_went_back`)._

#### Scenario: Offline says nothing
- **WHEN** a check fails while « Update available (2.5.0) » is offered
- **THEN** the offer SHALL stay, and with no offer the row SHALL stay the grey « Whispy X.Y.Z »

_Tier: unit — `update` (`criterion_5_a_failed_check_adds_nothing_and_keeps_an_offered_update`)._

### Requirement: The update row says the version and offers a newer one
Below the settings, the menu SHALL hold one update row, in the interface language. At rest it SHALL be a grey line that cannot be chosen: « Whispy X.Y.Z » before the first answer or offline, « Whispy X.Y.Z · up to date » once a check found nothing newer. When a newer version is published, the row SHALL read « Update available (X.Y.Z) » and SHALL be choosable. Finding a newer version SHALL install nothing: only choosing the row does. The control socket's `status` SHALL carry the row while a release is offered or installing (see `v2-app-control`), which is how the Omarchy panel shows it and sends `update`.

#### Scenario: A newer release is offered, not installed
- **WHEN** the check finds 2.5.0 while 2.4.0 runs
- **THEN** the row SHALL read « Update available (2.5.0) » and nothing SHALL be installed

_Tier: unit — `update` (`criterion_1_a_newer_release_shows_update_available_and_installs_nothing`, `up_to_date_the_row_says_so_in_grey_and_cannot_be_chosen`, `up_to_date_in_french_the_row_says_a_jour`)._

### Requirement: Choosing the offer rebuilds Whispy from that tag
For a Whispy built on the machine (every macOS one), choosing the offer SHALL download that tag's `scripts/bootstrap.sh` and run it with `WHISPY_REF=vX.Y.Z` and `WHISPY_UNATTENDED=1`, detached from the app, its output appended to `~/.whispy/v2/update.log`; the row SHALL read « Updating to X.Y.Z… » and SHALL not be choosable meanwhile. The script SHALL rebuild Whispy on the machine, replace the installed copy and restart it, so the running process SHALL not live to see a success. Under Linux, with a `systemd --user` session, the script SHALL run as a transient unit (`systemd-run --user --wait`, unit `whispy2-update`), since restarting `whispy2.service` stops every process of its cgroup. Under `WHISPY_UNATTENDED=1` the script SHALL never ask for a password: a step that needs one (sudo for system packages) SHALL exit with code 3.

#### Scenario: Choosing the offer installs it
- **WHEN** the user chooses « Update available (2.5.0) »
- **THEN** that tag's `bootstrap.sh` SHALL run unattended with `WHISPY_REF=v2.5.0`, and the row SHALL read « Updating to 2.5.0… »

_Tier: unit — `update` (`criterion_3_choosing_the_offer_installs_it_and_shows_it_running`, `the_install_script_runs_the_tags_bootstrap_unattended`, `the_linux_install_runs_outside_the_service_and_waits`)._

### Requirement: A prebuilt Whispy is never rebuilt next to itself
Whispy SHALL read how it was installed from `share/whispy2/channel` next to the `bin/` it runs from (`archive`, `deb`, `aur`; no file: built on the machine). From the Linux archive, choosing the offer SHALL download that release's archive and `SHA256SUMS`, run its `install-whispy.sh` only when the hash matches, and compile nothing. From a system package, it SHALL run nothing and show the command to run in a terminal. `packaging/linux/reinstall.sh` SHALL refuse to install next to a system package, and a build over an archive install SHALL remove the archive's files and channel.

#### Scenario: The archive does not match its hash
- **WHEN** the downloaded archive differs from `SHA256SUMS`
- **THEN** nothing SHALL be installed and the row SHALL say why

_Tier: unit — `update` (`the_archive_update_checks_the_hash_then_runs_its_installer`, Linux)._

#### Scenario: A package offers a newer release
- **WHEN** the user chooses « Update available (2.9.0) » in a Whispy installed from the `.deb`
- **THEN** the row SHALL show the `apt` command for that version and nothing SHALL run

_Tier: unit — `update` (`a_system_package_is_left_to_its_package_manager`, `the_channel_is_the_file_next_to_the_program`)._

### Requirement: Every end of an update the app lives to see is shown
When the install ends while the app still runs, the row SHALL say how:
- exit code 3, or a system package: « Update needs your password — run in a terminal: <command> », the command being the one-liner for that tag, or the package's own;
- another failure: « Update to X.Y.Z failed: <reason> — try again », the reason being the last `[FAIL]` (or « could not download ») line of the last run in `update.log`, cut to 80 characters, and choosing the row SHALL try again;
- a success that left this old process running: « X.Y.Z is installed — quit and reopen Whispy to finish ».

#### Scenario: A step needs sudo
- **WHEN** `bootstrap.sh` exits 3 under `WHISPY_UNATTENDED=1`
- **THEN** the row SHALL show the command to run in a terminal

_Tier: unit — `update` (`criterion_4_an_install_that_needs_sudo_shows_the_command_to_run`, `the_install_script_reports_the_bootstrap_exit_code`)._

#### Scenario: A failure says why and can be tried again
- **WHEN** the last run of `update.log` ends with `[FAIL] cargo build failed` and exit 1
- **THEN** the row SHALL read « Update to X.Y.Z failed: cargo build failed — try again » and choosing it SHALL run the install again

_Tier: unit — `update` (`the_failure_reason_is_the_last_fail_line_of_the_last_run`, `a_failed_install_can_be_tried_again`)._
