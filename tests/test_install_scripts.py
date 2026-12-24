"""Tests for the install scripts: scripts/bootstrap.sh (the one-liner),
packaging/linux/reinstall.sh (Linux: build, replace V1, systemd --user unit)
and packaging/macos-v2/reinstall.sh, plus the Makefile entry points.

The Linux installer also runs for real here, in a throwaway checkout, with
stubs for cargo and systemctl (Linux only): it must replace a V1 install and
leave whispy2 running as its unit. The real end to end, on a fresh Debian with
systemd, is v2/whispy2/linux-e2e/install.sh.
"""

import os
import platform
import re
import shutil
import signal
import stat
import subprocess
import tempfile
import threading
import time
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
BOOTSTRAP = ROOT / "scripts" / "bootstrap.sh"
LINUX_REINSTALL = ROOT / "packaging" / "linux" / "reinstall.sh"
MAC_REINSTALL = ROOT / "packaging" / "macos-v2" / "reinstall.sh"
WAIT_FOR_MODELS = ROOT / "packaging" / "wait_for_models.sh"
MAKEFILE = ROOT / "Makefile"


def _code(text: str) -> str:
    """The script without its comment lines: ordering assertions look at what it does."""
    return "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))


@pytest.fixture(scope="module")
def bootstrap() -> str:
    return BOOTSTRAP.read_text(encoding="utf-8")


@pytest.fixture(scope="module")
def linux() -> str:
    return LINUX_REINSTALL.read_text(encoding="utf-8")


@pytest.fixture(scope="module")
def makefile() -> str:
    return MAKEFILE.read_text(encoding="utf-8")


@pytest.mark.parametrize("script", [BOOTSTRAP, LINUX_REINSTALL, MAC_REINSTALL])
def test_scripts_are_strict_executable_bash(script: Path):
    assert os.access(script, os.X_OK)
    assert "set -euo pipefail" in script.read_text(encoding="utf-8")
    subprocess.run(["bash", "-n", str(script)], check=True)


# ---------------------------------------------------------------------------
# scripts/bootstrap.sh
# ---------------------------------------------------------------------------


def test_bootstrap_has_no_blocking_prompt(bootstrap: str):
    # Run as `curl | bash`: stdin is the script itself.
    assert "read -r -p" not in bootstrap
    assert "read -p" not in bootstrap


def test_bootstrap_package_manager_never_reads_the_piped_script(bootstrap: str):
    assert '"$@" </dev/null' in bootstrap


def test_bootstrap_installs_linux_build_packages_with_each_package_manager(bootstrap: str):
    assert "apt-get install -y" in bootstrap
    assert "dnf install -y" in bootstrap
    assert "pacman -S --needed --noconfirm" in bootstrap
    assert "WHISPY_SKIP_SYSTEM_PACKAGES" in bootstrap
    # What building whispy2 needs, on each distribution.
    for package in (
        "build-essential",
        "libasound2-dev",
        "libxkbcommon-dev",
        "libclang-dev",
        "libssl-dev",
        "libnotify-bin",
    ):
        assert package in bootstrap, f"apt: {package}"
    for package in ("gcc-c++", "alsa-lib-devel", "libxkbcommon-devel", "clang-devel", "openssl-devel"):
        assert package in bootstrap, f"dnf: {package}"
    for package in ("base-devel", "alsa-lib", "libxkbcommon", "libnotify"):
        assert package in bootstrap, f"pacman: {package}"
    assert "cmake" in bootstrap and "clang" in bootstrap and "pkg-config" in bootstrap


def _stub(directory: Path, name: str, body: str) -> None:
    path = directory / name
    path.write_text("#!/bin/sh\n" + body + "\n", encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IEXEC)


def test_bootstrap_unattended_never_asks_for_sudo_and_exits_3(tmp_path: Path):
    """Whispy's « Update to X.Y.Z » runs bootstrap.sh with WHISPY_UNATTENDED=1:
    missing system packages stop it, before any change, with exit code 3
    (Whispy then shows the command to run), and sudo is never called."""
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    sudo_called = tmp_path / "sudo-called"
    _stub(bin_dir, "uname", "echo Linux")
    _stub(bin_dir, "apt-get", "exit 0")
    _stub(bin_dir, "dpkg-query", "exit 1")  # nothing installed
    _stub(bin_dir, "sudo", f"touch '{sudo_called}'; exit 0")
    _stub(bin_dir, "id", "echo 1000")
    env = {
        "PATH": f"{bin_dir}:/usr/bin:/bin",
        "HOME": str(tmp_path),
        "WHISPY_HOME": str(tmp_path / "whispy"),
        "WHISPY_UNATTENDED": "1",
        "XDG_SESSION_TYPE": "wayland",
    }
    result = subprocess.run(["bash", str(BOOTSTRAP)], env=env, capture_output=True, text=True, timeout=60)
    assert result.returncode == 3, result.stdout + result.stderr
    assert not sudo_called.exists()
    assert "need sudo" in result.stdout and "libasound2-dev" in result.stdout
    assert not (tmp_path / "whispy").exists(), "nothing is cloned before the stop"

    # Attended (the one-liner in a terminal), the same machine goes through sudo.
    del env["WHISPY_UNATTENDED"]
    env["WHISPY_REPO"] = str(tmp_path / "no-such-repo")
    subprocess.run(["bash", str(BOOTSTRAP)], env=env, capture_output=True, text=True, timeout=60)
    assert sudo_called.exists()


def _run_bootstrap_on(
    tmp_path: Path, stubs: dict[str, str], extra_env: dict[str, str] | None = None
) -> subprocess.CompletedProcess:
    """bootstrap.sh on a stubbed Linux without git, up to its package step."""
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    _stub(bin_dir, "uname", "echo Linux")
    _stub(bin_dir, "id", "echo 1000")
    _stub(bin_dir, "getconf", "echo glibc 2.39")
    for name, body in stubs.items():
        _stub(bin_dir, name, body)
    # Only what the script needs from the system: this machine's own package
    # manager and git stay out of sight.
    for tool in ("bash", "sh", "env", "cat", "grep", "mkdir", "dirname", "touch", "true", "awk", "sort", "head"):
        found = shutil.which(tool)
        assert found, tool
        (bin_dir / tool).symlink_to(found)
    env = {"PATH": str(bin_dir), "HOME": str(tmp_path), "WHISPY_HOME": str(tmp_path / "whispy")}
    env |= extra_env or {}
    return subprocess.run([str(bin_dir / "bash"), str(BOOTSTRAP)], env=env, capture_output=True, text=True, timeout=60)


def test_bootstrap_stops_when_packages_cannot_be_installed(tmp_path: Path):
    result = _run_bootstrap_on(
        tmp_path,
        {"apt-get": 'case "$1" in update) exit 0 ;; esac; exit 100', "dpkg-query": "exit 1", "sudo": 'exec "$@"'},
    )
    assert result.returncode == 1, result.stdout + result.stderr
    assert "[FAIL] Could not install the system packages" in result.stderr
    # The old script went on and blamed git.
    assert "git is not installed" not in result.stdout + result.stderr
    assert not (tmp_path / "whispy").exists()


def test_bootstrap_refuses_a_system_too_old_before_touching_it(tmp_path: Path):
    called = tmp_path / "called"
    stubs = {"getconf": "echo glibc 2.36", "apt-get": f"touch '{called}'", "sudo": f"touch '{called}'"}
    result = _run_bootstrap_on(tmp_path, {**stubs, "dpkg-query": "exit 1"})
    assert result.returncode == 1
    assert "too old for Whispy" in result.stderr and "glibc 2.36" in result.stderr
    assert not called.exists()


def test_bootstrap_a_broken_apt_source_does_not_stop_the_install(tmp_path: Path):
    result = _run_bootstrap_on(
        tmp_path,
        {"apt-get": 'case "$1" in update) exit 100 ;; esac; exit 0', "dpkg-query": "exit 1", "sudo": 'exec "$@"'},
    )
    assert "trying the install anyway" in result.stdout
    assert "[OK] System packages installed" in result.stdout


def test_bootstrap_says_when_the_account_cannot_sudo(tmp_path: Path):
    called = tmp_path / "apt-called"
    result = _run_bootstrap_on(
        tmp_path, {"apt-get": f"touch '{called}'", "dpkg-query": "exit 1", "sudo": "echo not in sudoers >&2; exit 1"}
    )
    assert result.returncode == 1
    assert "cannot run sudo" in result.stderr and "administrator" in result.stderr
    assert not called.exists()


def test_bootstrap_on_an_outdated_arch_says_to_update_and_never_does(tmp_path: Path):
    calls = tmp_path / "pacman.log"
    result = _run_bootstrap_on(tmp_path, {"pacman": f"echo \"$*\" >> '{calls}'; exit 1", "sudo": 'exec "$@"'})
    assert result.returncode == 1
    assert "sudo pacman -Syu" in result.stderr
    installs = [line for line in calls.read_text(encoding="utf-8").splitlines() if line.startswith("-S")]
    assert installs and all(line.startswith("-S --needed --noconfirm ") for line in installs), installs


def _asks_for_pipewire_alsa(tmp_path: Path, stubs: dict[str, str], conf: str | None = None) -> bool:
    """Whether bootstrap.sh installs pipewire-alsa, with `conf` as ALSA's 99-pipewire-default.conf."""
    calls = tmp_path / "pacman.log"
    alsa = tmp_path / "alsa"
    alsa.mkdir()
    # What pipewire-audio ships by itself: a device, not the default one.
    (alsa / "50-pipewire.conf").write_text("pcm.pipewire {\n}\n", encoding="utf-8")
    if conf is not None:
        (alsa / "99-pipewire-default.conf").write_text(conf, encoding="utf-8")
    pacman = f"echo \"$*\" >> '{calls}'; exit 1"
    _run_bootstrap_on(tmp_path, {"pacman": pacman, "sudo": 'exec "$@"', **stubs}, {"WHISPY_ALSA_CONF_DIR": str(alsa)})
    log = calls.read_text(encoding="utf-8")
    assert "-S --needed" in log
    return any("pipewire-alsa" in line for line in log.splitlines() if line.startswith("-S"))


def test_bootstrap_installs_the_plugin_pipewire_needs_for_the_microphone(tmp_path: Path):
    assert _asks_for_pipewire_alsa(tmp_path, {"pipewire": "exit 0"})


@pytest.mark.parametrize(
    ("stubs", "conf"),
    [
        ({}, None),  # no PipeWire
        ({"pipewire": "exit 0", "pulseaudio": "exit 0"}, None),  # PulseAudio runs the sound
        ({"pipewire": "exit 0"}, "pcm.!default {\n    type pipewire\n}\n"),  # already routed
    ],
)
def test_bootstrap_leaves_the_plugin_out_where_it_is_not_needed(tmp_path: Path, stubs: dict[str, str], conf):
    assert not _asks_for_pipewire_alsa(tmp_path, stubs, conf)


# ---------------------------------------------------------------------------
# packaging/wait_for_models.sh: an install ends when Whispy can dictate
# ---------------------------------------------------------------------------


def _wait_for_models(tmp_path: Path, replies: str, stall: int = 180) -> subprocess.CompletedProcess:
    """Runs wait_for_models on a `status` command whose body is `replies` ($n: the call's number)."""
    counter = tmp_path / "n"
    _stub(
        tmp_path, "status", f"n=$(( $(cat '{counter}' 2>/dev/null || echo 0) + 1 )); echo $n > '{counter}'\n{replies}"
    )
    script = f"set -euo pipefail; . '{WAIT_FOR_MODELS}'; if wait_for_models '{tmp_path}/status'; then exit 0; else exit 7; fi"
    env = {"PATH": "/usr/bin:/bin", "HOME": str(tmp_path), "WHISPY_MODELS_STALL_S": str(stall)}
    return subprocess.run(["bash", "-c", script], env=env, capture_output=True, text=True, timeout=60)


def test_the_install_waits_until_the_models_are_ready(tmp_path: Path):
    result = _wait_for_models(
        tmp_path, """[ "$n" -ge 3 ] && echo '{"models":"ready"}' || echo '{"models":"loading"}'"""
    )
    assert result.returncode == 0, result.stderr
    assert (tmp_path / "n").read_text().strip() == "3"
    assert "Speech models: 0 MB" in result.stdout


def test_the_install_fails_with_the_apps_reason_when_the_models_do(tmp_path: Path):
    reply = '{"models":"failed","yielded":false,"last_problem":"curl: (22) error: 404","trigger_mode":"hold"}'
    result = _wait_for_models(tmp_path, f"echo '{reply}'")
    assert result.returncode == 7
    assert result.stderr.strip() == "curl: (22) error: 404"


def test_the_install_fails_when_the_models_stop_progressing(tmp_path: Path):
    result = _wait_for_models(tmp_path, """echo '{"models":"loading"}'""", stall=2)
    assert result.returncode == 7
    assert "made no progress for 2 s" in result.stderr


def test_an_older_whispy_without_the_field_is_not_waited_for(tmp_path: Path):
    assert _wait_for_models(tmp_path, """echo '{"state":"idle"}'""").returncode == 0


def test_bootstrap_linux_builds_v2_and_never_v1(bootstrap: str):
    code = _code(bootstrap)
    linux = code[code.index("install_linux() {") :]
    linux = linux[: linux.index("\n}\n")]
    assert "ensure_rust" in linux and "ensure_cmake" in linux
    assert '"$WHISPY_HOME/packaging/linux/reinstall.sh"' in linux
    # No Python on the Linux route any more.
    assert "python3" not in linux and 'install.sh"' not in linux.replace("reinstall.sh", "")
    assert "python3-venv" not in bootstrap and "libportaudio2" not in bootstrap


def test_bootstrap_installs_v2_on_macos(bootstrap: str):
    assert "packaging/macos-v2/reinstall.sh" in bootstrap
    assert "sh.rustup.rs" in bootstrap
    # V1 must not linger: its login item would bring it back and keep the key.
    assert "retire_v1" in bootstrap and ".Trash" in bootstrap


def test_bootstrap_uninstall_removes_the_linux_unit(bootstrap: str):
    block = bootstrap[bootstrap.index('if [[ "${1:-}" == "--uninstall" ]]') :]
    block = block[: block.index("\nfi\n")]
    assert '"$WHISPY_HOME/packaging/linux/reinstall.sh" --uninstall' in block
    # A checkout from before V2 reached Linux still has V1's own uninstaller.
    assert '"$WHISPY_HOME/install.sh" --uninstall </dev/null' in block


# ---------------------------------------------------------------------------
# packaging/linux/reinstall.sh, as text
# ---------------------------------------------------------------------------


def test_linux_reinstall_builds_before_touching_the_install(linux: str):
    code = _code(linux)
    build = code.index("cargo build --release --locked -p whispy2")
    assert build < code.index("\nretire_v1\n")
    assert build < code.index('install -m 755 "$BUILT"')
    assert build < code.index('systemctl --user restart "$UNIT"')


def test_linux_reinstall_retires_the_v1_unit_and_venv(linux: str):
    retire = linux[linux.index("retire_v1() {") :]
    retire = retire[: retire.index("\n}\n")]
    assert 'systemctl --user disable --now "$V1_UNIT"' in retire
    assert 'rm -f "$v1_unit_path"' in retire
    assert 'rm -rf "$REPO_ROOT/.venv"' in retire
    assert 'V1_UNIT="whispy.service"' in linux
    # The settings V1 and V2 share stay.
    assert "config.json" not in retire.replace("config.json is kept", "").replace("config.json are kept", "")


def test_linux_unit_runs_whispy2_with_the_session(linux: str):
    unit = linux[linux.index("<< UNITEOF") : linux.index("\nUNITEOF")]
    assert "ExecStart=%h/.local/bin/whispy2" in unit
    assert "Restart=on-failure" in unit
    assert "PassEnvironment=DISPLAY XAUTHORITY WAYLAND_DISPLAY XDG_SESSION_TYPE" in unit
    assert "WantedBy=$START_TARGET" in unit
    assert 'START_TARGET="graphical-session.target"' in linux
    assert 'UNIT="whispy2.service"' in linux


def test_linux_reinstall_enables_restarts_and_waits_for_the_socket(linux: str):
    code = _code(linux)
    assert 'systemctl --user enable "$UNIT"' in code
    assert code.index('systemctl --user enable "$UNIT"') < code.index('systemctl --user restart "$UNIT"')
    assert code.index('systemctl --user restart "$UNIT"') < code.index('"$BIN" send status')


def test_linux_reinstall_links_omarchy_when_present(linux: str):
    assert '"$REPO_ROOT/packaging/omarchy/link.sh" --quiet' in linux
    link = (ROOT / "packaging" / "omarchy" / "link.sh").read_text(encoding="utf-8")
    assert "command -v omarchy-dictation" in link
    assert '"$HERE/omarchy-dictation-whispy" "$BIN_DIR/omarchy-dictation-whispy"' in link
    assert '"$HERE/whispy-panel" "$PLUGIN_DIR/whispy-panel"' in link
    # Omarchy binds the keys only when the backend's own program is on PATH.
    assert 'ln -sfn "$BIN" "$BIN_DIR/whispy"' in linux
    assert "is_our_whispy_command" in linux


# ---------------------------------------------------------------------------
# packaging/linux/reinstall.sh, run for real on stubs
# ---------------------------------------------------------------------------

V1_UNIT = """[Unit]
Description=Whispy voice dictation daemon
[Service]
ExecStart=/home/me/.local/share/whispy/.venv/bin/python3 /home/me/.local/share/whispy/whispy_daemon.py
[Install]
WantedBy=default.target
"""

FAKE_WHISPY2 = """#!/bin/sh
[ "$1" = send ] && [ "$2" = status ] && { echo '{"state":"idle","models_loaded":true,"models":"ready"}'; exit 0; }
exit 2
"""


def _write_exe(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


@pytest.fixture
def sandbox(tmp_path: Path):
    """A checkout holding V1 leftovers, a HOME with V1's unit, and stub tools."""
    repo = tmp_path / "repo"
    shutil.copytree(ROOT / "packaging", repo / "packaging")
    (repo / "v2").mkdir()
    (repo / ".venv" / "bin").mkdir(parents=True)
    home = tmp_path / "home"
    units = home / ".config" / "systemd" / "user"
    units.mkdir(parents=True)
    (units / "whispy.service").write_text(V1_UNIT, encoding="utf-8")
    (home / ".config" / "whispy").mkdir(parents=True)
    (home / ".config" / "whispy" / "config.json").write_text('{"trigger_mode": "toggle"}', encoding="utf-8")
    (home / ".config" / "whispy" / "config.token").write_text("secret", encoding="utf-8")
    _write_exe(home / ".local" / "bin" / "whispy", "#!/bin/sh\nexec python3 whispy_daemon.py\n")
    stubs = tmp_path / "stubs"
    log = tmp_path / "calls.log"
    target = tmp_path / "target"
    # cargo "builds" a whispy2 that answers `send status`.
    _write_exe(
        stubs / "cargo",
        f'#!/bin/sh\necho "cargo $*" >> {log}\nmkdir -p {target}/release\n'
        f"cat > {target}/release/whispy2 <<'EOF'\n{FAKE_WHISPY2}EOF\nchmod +x {target}/release/whispy2\n",
    )
    _write_exe(stubs / "systemctl", f'#!/bin/sh\necho "systemctl $*" >> {log}\nexit 0\n')
    # Never a real process of this machine: pkill only says whether one matched.
    _write_exe(stubs / "pkill", f'#!/bin/sh\necho "pkill $*" >> {log}\nexit 1\n')
    env = {
        "HOME": str(home),
        "PATH": f"{stubs}:/usr/bin:/bin",
        "CARGO_TARGET_DIR": str(target),
        "XDG_CONFIG_HOME": str(home / ".config"),
        "DISPLAY": ":0",
    }
    return {"repo": repo, "home": home, "units": units, "log": log, "env": env}


linux_only = pytest.mark.skipif(platform.system() != "Linux", reason="packaging/linux/reinstall.sh is Linux only")


@linux_only
def test_linux_reinstall_replaces_a_v1_install(sandbox):
    result = subprocess.run(
        [str(sandbox["repo"] / "packaging" / "linux" / "reinstall.sh")],
        env=sandbox["env"],
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    calls = sandbox["log"].read_text(encoding="utf-8")
    home, units = sandbox["home"], sandbox["units"]

    # Criterion 2: the V1 unit is stopped and removed, its venv and wrapper gone, settings kept.
    assert "systemctl --user disable --now whispy.service" in calls
    assert not (units / "whispy.service").exists()
    assert not (sandbox["repo"] / ".venv").exists()
    assert not (home / ".config" / "whispy" / "config.token").exists()
    assert (home / ".config" / "whispy" / "config.json").read_text(encoding="utf-8") == '{"trigger_mode": "toggle"}'

    # Criterion 1: whispy2 installed and run as its unit, which answers.
    assert "cargo build --release --locked -p whispy2" in calls
    installed = home / ".local" / "bin" / "whispy2"
    assert installed.is_file() and os.access(installed, os.X_OK)
    assert (home / ".local" / "bin" / "whispy").resolve() == installed.resolve()
    unit = (units / "whispy2.service").read_text(encoding="utf-8")
    assert "ExecStart=%h/.local/bin/whispy2" in unit
    assert "systemctl --user enable whispy2.service" in calls
    assert "systemctl --user restart whispy2.service" in calls
    assert "systemctl --user import-environment DISPLAY" in calls
    assert "Whispy is ready to dictate" in result.stdout


@linux_only
@pytest.mark.parametrize("routed", [False, True])
def test_linux_reinstall_says_when_pipewire_keeps_the_microphone(sandbox, tmp_path: Path, routed: bool):
    alsa = tmp_path / "alsa"
    alsa.mkdir()
    if routed:
        (alsa / "99-pipewire-default.conf").write_text("pcm.!default {\n}\n", encoding="utf-8")
    _write_exe(tmp_path / "stubs" / "pipewire", "#!/bin/sh\n")
    result = subprocess.run(
        [str(sandbox["repo"] / "packaging" / "linux" / "reinstall.sh")],
        env={**sandbox["env"], "WHISPY_ALSA_CONF_DIR": str(alsa)},
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    assert ("pipewire-alsa" in result.stderr) is not routed


@linux_only
def test_linux_reinstall_fails_when_the_models_are_missing(sandbox):
    stubs = Path(sandbox["env"]["PATH"].split(":")[0])
    cargo = (stubs / "cargo").read_text(encoding="utf-8")
    failed = '"models":"failed","yielded":false,"last_problem":"error: 404","trigger_mode":"hold"'
    _write_exe(stubs / "cargo", cargo.replace('"models":"ready"', failed))
    result = subprocess.run(
        [str(sandbox["repo"] / "packaging" / "linux" / "reinstall.sh")],
        env=sandbox["env"],
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert result.returncode == 1, result.stdout + result.stderr
    assert "error: 404" in result.stderr and "[FAIL] The speech models are missing" in result.stderr
    assert "systemctl --user restart whispy2" in result.stderr
    assert "ready to dictate" not in result.stdout


@linux_only
@pytest.mark.parametrize("kind", ["file", "link"])
def test_linux_install_and_uninstall_leave_another_whispy_alone(sandbox, kind: str):
    command = sandbox["home"] / ".local" / "bin" / "whispy"
    command.unlink()
    if kind == "file":
        _write_exe(command, "#!/bin/sh\necho another program\n")
    else:
        command.symlink_to("/opt/another/whispy")
    before = command.read_text(encoding="utf-8") if kind == "file" else os.readlink(command)
    script = str(sandbox["repo"] / "packaging" / "linux" / "reinstall.sh")
    for arguments in ([], ["--uninstall"]):
        result = subprocess.run([script, *arguments], env=sandbox["env"], capture_output=True, text=True, timeout=60)
        assert result.returncode == 0, result.stdout + result.stderr
        after = command.read_text(encoding="utf-8") if kind == "file" else os.readlink(command)
        assert after == before
        if not arguments:
            assert "is another program: left alone" in result.stderr


@linux_only
def test_linux_uninstall_removes_unit_and_binary_and_keeps_data(sandbox):
    script = str(sandbox["repo"] / "packaging" / "linux" / "reinstall.sh")
    subprocess.run([script], env=sandbox["env"], check=True, capture_output=True, timeout=60)
    result = subprocess.run([script, "--uninstall"], env=sandbox["env"], capture_output=True, text=True, timeout=60)
    assert result.returncode == 0, result.stdout + result.stderr
    home = sandbox["home"]
    assert "systemctl --user disable --now whispy2.service" in sandbox["log"].read_text(encoding="utf-8")
    assert not (sandbox["units"] / "whispy2.service").exists()
    assert not (home / ".local" / "bin" / "whispy2").exists()
    assert not (home / ".local" / "bin" / "whispy").exists()
    assert (home / ".config" / "whispy" / "config.json").exists()


@linux_only
def test_linux_reinstall_leaves_the_install_alone_when_the_build_fails(sandbox):
    stubs = Path(sandbox["env"]["PATH"].split(":")[0])
    _write_exe(stubs / "cargo", "#!/bin/sh\nexit 101\n")
    result = subprocess.run(
        [str(sandbox["repo"] / "packaging" / "linux" / "reinstall.sh")],
        env=sandbox["env"],
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert result.returncode != 0
    assert "Build failed" in result.stderr
    assert (sandbox["units"] / "whispy.service").exists(), "V1 must stay until a V2 is built"
    assert (sandbox["repo"] / ".venv").exists()


def _archive(sandbox) -> Path:
    """The unpacked Linux archive, as packaging/linux/build_packages.sh lays it out."""
    folder = sandbox["home"].parent / "whispy2-2.9.0-linux-x86_64"
    shutil.copytree(sandbox["repo"] / "packaging", folder / "packaging")
    shutil.copy2(ROOT / "packaging" / "linux" / "archive-install.sh", folder / "install-whispy.sh")
    _write_exe(folder / "bin" / "whispy2", FAKE_WHISPY2)
    (folder / "channel").write_text("archive\n", encoding="utf-8")
    for tool in ("curl", "git", "notify-send"):
        _write_exe(Path(sandbox["env"]["PATH"].split(":")[0]) / tool, "#!/bin/sh\nexit 0\n")
    return folder


@linux_only
def test_the_archive_installs_without_building_and_leaves_cleanly(sandbox):
    folder, home = _archive(sandbox), sandbox["home"]
    result = subprocess.run(
        [str(folder / "install-whispy.sh")], env=sandbox["env"], capture_output=True, text=True, timeout=60
    )
    assert result.returncode == 0, result.stdout + result.stderr
    assert "cargo" not in sandbox["log"].read_text(encoding="utf-8")
    kept = home / ".local" / "share" / "whispy2"
    # Where the running whispy2 reads how it was installed (update.rs, Channel).
    assert (kept / "channel").read_text(encoding="utf-8") == "archive\n"
    assert (home / ".local" / "bin" / "whispy2").read_text(encoding="utf-8") == FAKE_WHISPY2
    # An update runs a newer archive's install-whispy.sh over it.
    shutil.rmtree(folder)
    shutil.copytree(kept, folder)
    (folder / "NEW").touch()
    subprocess.run([str(folder / "install-whispy.sh")], env=sandbox["env"], check=True, capture_output=True, timeout=60)
    assert (kept / "NEW").exists()

    subprocess.run([str(kept / "install-whispy.sh"), "--uninstall"], env=sandbox["env"], check=True, timeout=60)
    assert not kept.exists() and not (home / ".local" / "bin" / "whispy2").exists()


@linux_only
def test_a_build_replaces_an_archive_and_its_update_channel(sandbox):
    subprocess.run([str(_archive(sandbox) / "install-whispy.sh")], env=sandbox["env"], check=True, timeout=60)
    script = str(sandbox["repo"] / "packaging" / "linux" / "reinstall.sh")
    subprocess.run([script], env=sandbox["env"], check=True, capture_output=True, timeout=60)
    assert not (sandbox["home"] / ".local" / "share" / "whispy2").exists()


@linux_only
def test_nothing_is_installed_next_to_a_system_package(sandbox):
    share = sandbox["home"].parent / "usr-share-whispy2"
    share.mkdir()
    (share / "channel").write_text("deb\n", encoding="utf-8")
    env = {**sandbox["env"], "WHISPY_SYSTEM_SHARE": str(share)}
    script = str(sandbox["repo"] / "packaging" / "linux" / "reinstall.sh")
    result = subprocess.run([script], env=env, capture_output=True, text=True, timeout=60)
    assert result.returncode == 1
    assert "already installed as a system package" in result.stderr
    assert not (sandbox["home"] / ".local" / "bin" / "whispy2").exists()


def test_the_package_unit_runs_like_the_installers(linux: str):
    """Same service, but for the path and the PATH a home install needs."""
    unit = (ROOT / "packaging" / "linux" / "whispy2.service").read_text(encoding="utf-8")
    written = linux[linux.index("[Unit]\n") : linux.index("\nUNITEOF")]
    skipped = ("#", "ExecStart=", "Environment=", "WantedBy=")

    def shared(text: str) -> list[str]:
        return [line for line in text.splitlines() if line and not line.startswith(skipped)]

    assert shared(unit) == shared(written)
    assert "ExecStart=/usr/bin/whispy2" in unit


def test_the_aur_package_is_written_for_a_release(tmp_path: Path):
    for arch, digit in (("x86_64", "a"), ("aarch64", "b")):
        line = f"{digit * 64}  whispy2-2.9.0-linux-{arch}.tar.gz\n{'c' * 64}  whispy2_2.9.0.deb\n"
        (tmp_path / f"SHA256SUMS-{arch}").write_text(line, encoding="utf-8")
    make = ROOT / "packaging" / "aur" / "make.sh"
    out = tmp_path / "aur"
    subprocess.run([str(make), "2.9.0", str(tmp_path), str(out)], check=True, timeout=60)
    assert sorted(f.name for f in out.iterdir()) == [".SRCINFO", "PKGBUILD", "whispy2-bin.install"]
    for name in ("PKGBUILD", ".SRCINFO"):
        text = (out / name).read_text(encoding="utf-8")
        assert "2.9.0" in text and "a" * 64 in text and "b" * 64 in text
        assert "@VERSION@" not in text and "@SHA256" not in text
    # A release without its hashes gives no package.
    result = subprocess.run([str(make), "2.9.1", str(tmp_path), str(out)], capture_output=True, timeout=60)
    assert result.returncode != 0


def test_a_release_carries_the_packages_the_app_downloads():
    """The names in update.rs, build_packages.sh and release.yml are one contract."""
    update = (ROOT / "v2" / "whispy2" / "src" / "update.rs").read_text(encoding="utf-8")
    build = (ROOT / "packaging" / "linux" / "build_packages.sh").read_text(encoding="utf-8")
    release = (ROOT / ".github" / "workflows" / "release.yml").read_text(encoding="utf-8")
    assert 'name="whispy2-$version-linux-$arch"' in update and '"SHA256SUMS-$arch"' in update
    assert 'NAME="whispy2-$VERSION-linux-$ARCH"' in build and '"SHA256SUMS-$ARCH"' in build
    assert "whispy2_{version}_{arch}.deb" in update and "whispy2_${VERSION}_$DEB_ARCH.deb" in build
    assert "needs: [ci, packages]" in release and '"$RUNNER_TEMP"/packages/*' in release


# ---------------------------------------------------------------------------
# packaging/macos-v2 and the Makefile
# ---------------------------------------------------------------------------


macos_only = pytest.mark.skipif(platform.system() != "Darwin", reason="packaging/macos-v2/reinstall.sh is macOS only")

_FAKE_SOCKET_SERVER = """
import os, socket, sys
server = socket.socket(socket.AF_UNIX)
server.bind(sys.argv[1])
server.listen()
while True:
    connection, _ = server.accept()
    connection.recv(64)
    connection.sendall(b'{"state":"idle","models":"ready"}\\n')
    connection.close()
"""


@macos_only
def test_macos_reinstall_quits_the_app_that_runs_it():
    """An update chosen in the menu runs reinstall.sh as a descendant of the
    app it replaces. macOS pgrep skips its own ancestors unless -a: the 2.5.0
    update found Whispy « not running », installed 2.5.1 under the running
    2.5.0, and its socket answered as if 2.5.1 had started (#50).
    Unattended, the app is quit with SIGTERM, never an Apple Event."""
    # A short root: a Unix socket path must stay under 104 bytes.
    root = Path(tempfile.mkdtemp(prefix="wsp", dir="/tmp"))
    try:
        repo = root / "repo"
        scripts = repo / "packaging" / "macos-v2"
        scripts.mkdir(parents=True)
        shutil.copy2(MAC_REINSTALL, scripts / "reinstall.sh")
        shutil.copy2(WAIT_FOR_MODELS, scripts.parent / "wait_for_models.sh")
        built = repo / "dist" / "Whispy V2.app" / "Contents" / "MacOS"
        _stub(scripts, "build_bundle.sh", f'mkdir -p "{built}" && echo new > "{built}/whispy2"')
        app = root / "Applications" / "Whispy V2.app"
        (app / "Contents" / "MacOS").mkdir(parents=True)
        (app / "Contents" / "MacOS" / "whispy2").write_text("old\n", encoding="utf-8")
        sock, opened, apple_event = root / "c.sock", root / "opened", root / "apple-event"
        server_pid = root / "server.pid"
        server_py = root / "server.py"
        server_py.write_text(_FAKE_SOCKET_SERVER, encoding="utf-8")
        bin_dir = root / "bin"
        bin_dir.mkdir()
        _stub(bin_dir, "osascript", f'touch "{apple_event}"; exit 1')
        _stub(
            bin_dir,
            "open",
            f'touch "{opened}"; python3 "{server_py}" "{sock}" >/dev/null 2>&1 & echo $! > "{server_pid}"',
        )
        env = {
            "PATH": f"{bin_dir}:/usr/bin:/bin:/usr/sbin:/sbin",
            "HOME": str(root),
            "WHISPY_V2_APP": str(app),
            "WHISPY_V2_SOCKET": str(sock),
            "WHISPY_UNATTENDED": "1",
        }
        log, code = root / "reinstall.log", root / "code"
        run = f'"{scripts}/reinstall.sh" > "{log}" 2>&1; echo $? > "{code}"'
        # The fake app: named like the installed binary, it starts the update
        # as its child and waits, as Whispy does.
        fake_app = subprocess.Popen(
            [
                "perl",
                "-e",
                "$0 = shift; defined(my $pid = fork) or die; exec @ARGV unless $pid; sleep 60;",
                str(app / "Contents" / "MacOS" / "whispy2"),
                "sh",
                "-c",
                run,
            ],
            env=env,
        )
        # Reap it as soon as it exits, as launchd does: a zombie still answers kill -0.
        reaper = threading.Thread(target=fake_app.wait, daemon=True)
        reaper.start()
        try:
            deadline = time.monotonic() + 60
            while not code.exists() or not code.read_text().strip():
                assert time.monotonic() < deadline, log.read_text() if log.exists() else "no log"
                time.sleep(0.2)
            output = log.read_text(encoding="utf-8")
            assert code.read_text().strip() == "0", output
            assert f"running as pid(s): {fake_app.pid}" in output, output
            reaper.join(timeout=5)
            assert fake_app.returncode == -signal.SIGTERM, "the app running the update was quit"
            assert not apple_event.exists(), "unattended: no Apple Event"
            assert opened.exists()
            assert (app / "Contents" / "MacOS" / "whispy2").read_text(encoding="utf-8") == "new\n"
            assert not (repo / "dist" / "Whispy V2.app").exists(), "no second launchable copy left in dist/"
        finally:
            if fake_app.poll() is None:
                fake_app.kill()
            if server_pid.exists():
                subprocess.run(["kill", server_pid.read_text().strip()], check=False)
    finally:
        shutil.rmtree(root, ignore_errors=True)


def test_macos_bundle_uses_its_own_signing_script_and_committed_icon():
    build = (ROOT / "packaging" / "macos-v2" / "build_bundle.sh").read_text(encoding="utf-8")
    assert '"$SCRIPT_DIR/create_signing_cert.sh"' in build
    assert '"$SCRIPT_DIR/whispy.icns"' in build
    assert (ROOT / "packaging" / "macos-v2" / "whispy.icns").is_file()
    assert "packaging/macos/" not in build
    assert not (ROOT / "packaging" / "macos").exists()


def test_makefile_reinstall_routes_by_os(makefile: str):
    assert re.search(r"^reinstall:", makefile, re.M)
    assert "./packaging/macos-v2/reinstall.sh" in makefile
    assert "./packaging/linux/reinstall.sh" in makefile
    for gone in ("whispy_daemon.py", "packaging/macos/", "doctor", "validate"):
        assert gone not in makefile


def test_v1_sources_are_gone():
    for gone in ("src", "whispy_daemon.py", "install.sh", "packaging/macos"):
        assert not (ROOT / gone).exists(), f"{gone} is V1 and must be gone (it lives at the tag v1)"
