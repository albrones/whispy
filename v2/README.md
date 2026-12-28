# Whispy V2 (Rust)

Whispy, rewritten in Rust and compared against V1 on a bench before it replaced
it. V1, the Python app, is gone from the repository (its last state is the git
tag `v1`); it is still named below where V2 kept its behaviour or its files.

It holds the transcription engines and the audio pipeline (`whispy-core`),
the bench (`banc`), and the app built on them (`whispy2`): macOS, and Linux
under X11 and Wayland (see [Under Linux](#under-linux)). What it must do is
specified in `openspec/specs/v2-*`; why its numbers are what they are, and the
traps already paid for, in [`DECISIONS.md`](DECISIONS.md).

```
v2/
├── whispy-core/   library: engines, gates, splitting, PCM → text pipeline
├── whispy2/       the app: V1's menu, a trigger key to dictate, text inserted
├── banc/          the bench binary
├── TRIAL.md       how the V1 → V2 trial runs and what decides it
├── DECISIONS.md   values tuned on the bench, product choices, platform pitfalls
└── bench/
    ├── reference/ synthetic reference clips with a known text (+ generate.sh)
    ├── v1_replay.py   runs V1's own engine on the same clips (read-only)
    ├── oracle.py  a larger reference model says which lost clips hold speech
    ├── oracle/    its output and a listening page (gitignored: the user's voice)
    └── REPORT.md  the last bench run: numbers and the default engine
```

## Build, test, bench

```bash
cd v2
cargo test --release
cargo clippy --release --all-targets -- -D warnings
cargo run --release --bin banc -- --skip-v1
```

The bench can still run V1 on the same clips: V1 lives at the git tag `v1`.
Check it out next to this repository and install it once
(`git worktree add ../whispy-v1 v1 && make -C ../whispy-v1 install`), then
run `WHISPY_V1_PYTHON=../../whispy-v1/.venv/bin/python cargo run --release --bin banc`.

The first build downloads ONNX Runtime's prebuilt library (the `ort` crate)
and compiles whisper.cpp (needs `cmake`). ONNX Runtime is 1.31 (`ort`
2.0.0-rc.15), except on Intel Macs, which keep 1.22 (`ort` 2.0.0-rc.10):
ONNX Runtime ships no Intel macOS build after 1.23. There,
`packaging/macos-v2/build_bundle.sh` builds through
`packaging/macos-v2/intel_ort.sh`, which swaps in that `ort` line and its
lockfile for the build (issue #89). At run time nothing leaves the Mac:
the models are the files already downloaded, and the V1 replay runs with
`HF_HUB_OFFLINE=1`.

| model | where V2 looks | override |
|---|---|---|
| Parakeet TDT 0.6b v3, int8 ONNX | the Hugging Face cache V1 filled (`~/.cache/huggingface/hub/models--istupakov--parakeet-tdt-0.6b-v3-onnx`) | `WHISPY_PARAKEET_DIR` |
| whisper small (`ggml-small.bin`) | `~/.whispy/models/`, then `~/.jarvis/models/` | `WHISPY_WHISPER_MODEL` |

Looking a model up never downloads: a missing one is an error naming the
paths looked at (the bench relies on this). The app (`whispy2`) downloads the
missing ones at launch, before it loads them: the three Parakeet files into
`~/.whispy/models/parakeet-tdt-0.6b-v3-int8/` and `ggml-small.bin` into
`~/.whispy/models/`, from pinned Hugging Face revisions, each checked against
its SHA-256 (`whispy_core::models::download_missing`, through the system
`curl`). Check it for real, once, with
`cargo test --release -p whispy-core -- --ignored --exact models::network::a_fresh_home_downloads_both_models_and_the_pipeline_loads`.

## The app: `whispy2`

**Install (the way to use it day to day):** `scripts/bootstrap.sh`, or from the
repository root,

```bash
make reinstall
```

On macOS it builds `dist/Whispy V2.app` (bundle id `com.whispy.v2`, signed with
the « Whispy Local Signing » identity, see `packaging/macos-v2/create_signing_cert.sh`),
installs it as `/Applications/Whispy V2.app` (an older `Whispy.app` is never
modified, its executable's checksum is checked), launches it and waits until
it answers on its control socket and its models are loaded. Run it again after every change: a plain
relaunch reruns the old build. `make app` only builds the bundle. Under Linux,
see [Under Linux](#under-linux).

For development, `cargo build --release && ./target/release/whispy2` still
works; it then logs to the terminal as well, and macOS attributes its
permissions to that terminal.

V1's braille waveform appears in the menu bar (no Dock icon, no window); it
scrolls while V2 records or transcribes. Then, in any app, with the trigger key
(Fn by default):

- **Hold mode** (V1's default): hold the key while you speak; on release the
  text is inserted where the cursor is. A press under 0.3 s is discarded.
- **Toggle mode**: one press starts a dictation, the next press stops it and
  inserts the text; releases are ignored.
- **Numbers in digits**: French numbers are written in digits in every dictation (« quatorze heures trente » → « 14 h 30 », « dix pour cent » → « 10 % »), always on; « un » and « une » stay in letters, English is untouched. A number is never cut between two typed passages.
- **Clean text** (`clean_text`, on by default): hesitations (« euh », « hum », « je je », « les les les ») are dropped, a correction between two days, months, hours or numbers keeps the second (« mardi, non, mercredi » → « mercredi »), and « smiley » or « émoji » followed by a known name writes the emoji. Parakeet seldom writes « émoji »: where it may have been said, `whispy-core/src/second_look.rs` asks the decoder again, for that word and a known name only, and keeps the emoji when the sound makes it nearly as likely. The names are in the menu, « Emojis to dictate ». Rules (`whispy-core/src/clean.rs`) run before the numbers; in doubt the text stays, English is untouched. Typed live, only the words that may still change wait.
- **My dictionary** (macOS): the user's corrections, « cloud code » → « Claude Code », made last, after the numbers, on whole words and whatever the case (`whispy-core/src/dictionary.rs`); the longest one wins. « Correct this word… » in the menu adds one from the selected word and replaces it in place. The list is `~/.config/whispy/dictionary.json` (mode 0600), filled by hand only and never logged. Typed live, a word that may start a longer correction waits for the next one.
- **Type while speaking** (toggle mode only, V1's `type_while_speaking`, on by
  default): while you dictate, the last seconds are re-transcribed about every
  0.6 s with the time of each word: the audio not typed yet, after about 5 s
  already typed, so the model hears it in its sentence. A word is typed once
  two consecutive passes agree on it, word for word, and the model has heard
  1.5 s and three words past it (2 s of silence for the last word): its
  punctuation is decided with what follows, so a thinking pause does not become
  a period. Words go out four or more at a time, or at the end of a phrase or a
  pause, each passage one paste. No word waits more than 3 s for that: once
  the oldest word not typed yet was heard 3 s ago, the last pass is trusted
  alone (one word after it is enough), up to the first gap of 1 s or more. A
  passage's first word lands about 3 s after you said it, rarely more than
  4 s (bench: median 3.1 s, p95 3.8 s, max 5.0 s; its last word: median
  1.9 s). The pill shows the words as they are heard (see below): faded
  until typed, white once typed. Nothing typed is ever erased or
  rewritten. The stopping press hears
  what is not typed yet once more, in its context, and types it (bench: p95
  0.6 s). Text goes through the same paste (or typing) as a whole dictation, so
  the clipboard holds the last passage pasted. If the 5-minute watchdog
  stops the dictation, the whole text goes to the clipboard; if a passage could
  not be typed, the stop inserts the whole text again rather than lose it. Hold
  mode is never typed live: the key is held meanwhile. The log holds one line
  of counts per pass (live or not, window, time, words, committed, how long
  the oldest word typed waited), never the text.

While you record, V1's pill sits at the bottom centre of the screen with 11
bars that follow your voice; it hides when the recording stops, never takes
the focus and shows over full-screen apps too. In every dictation (hold mode
and « Type while speaking » off included) the words heard appear in the pill
as one small centred line under the bars, the latest words visible: the pill
keeps its size, the bars rise and shrink in a quarter of a second to make room. The same re-transcription passes produce them
(about a third of the audio's duration in CPU); words the passes agree on are
white, the others faded. With « Type while speaking » off, what is inserted is
unchanged: the whole dictation transcribed once at the stop. A dictation of half a second or
more in which the microphone heard nothing (no 30 ms window above RMS 0.01,
V1's noise floor) inserts nothing, plays the Basso sound and posts
« Microphone heard nothing » with the input device's name. Each dictation opens
the current default input device, so a change in System Settings applies to
the next one.

**The menu is V1's**, top to bottom: « Whispy 2.1.0 · voice dictation » (the
version of the last release, stamped by `scripts/release.py`), the status
line (« ●  Ready », « Recording », « Transcribing… », or the last problem), the
« ⚠ Missing permission — fix in System Settings… » item (shown only after a
permission alert; it opens the right Privacy pane), **Correct this word…** (grey
during a dictation) and **My dictionary** (each correction opens on **Remove**),
then under **SETTINGS**:

- **Copy to clipboard** — on: the text is pasted through the clipboard (⌘V)
  and stays there afterwards; off: the text is typed (key events
  Whispy posts with no modifier, so a key still held cannot change a
  character) and the clipboard is not touched;
- **Toggle mode** — the mode above;
- **Type while speaking** — in toggle mode, the text is typed as it becomes
  stable instead of all at once at the stop (on by default, V1's setting); it
  does nothing in hold mode. The pill shows the words live either way;
- **Clean up the text** — drops hesitations and corrected values and writes
  the emojis said by name (on by default); applies to the next dictation;
- **Trigger: <key>** — V1's presets: Fn, Right Command, Right Option, F13
  (a key set by hand in V1's file shows its name);
- **Interface language: <choice>** — System, Français or English: the language of the
  whole interface (menu, pill, notifications, update row), never the dictation,
  whose language is detected. System follows
  macOS's first preferred language: French when it is French, English for any
  other. A choice applies at once, without a restart, and is kept in
  `language`;
- **Start at login** — registers the installed app as a login item (disabled
  outside the installed bundle; if macOS asks for approval, the menu says so);

then **Restart** (the new instance starts once this one has freed its control
socket) and **Quit** (frees the models and exits). Toggles show a trailing
green ✓, presets a leading one; the green follows the menu's appearance.

**Settings are V1's file.** V2 reads `~/.config/whispy/config.json` at start
and writes only the six keys its menu changes: `copy_to_clipboard`, `trigger_mode`
(`"hold"` or `"toggle"`), `trigger` (`null` for Fn, else a keycode),
`type_while_speaking` (`true` by default, as in V1), `clean_text` (`true` by
default) and `language`
(`"system"` by default, `"fr"` or `"en"`). Each
save re-reads the file, changes one key and writes every other key back as it
found it (temporary file + rename, mode 0600), so a choice made in V1 or V2
holds in the other at its next start. A menu change applies to the next
dictation without a restart. A broken or unreadable value falls back to V1's
default with a note in the log; an unreadable file is never replaced.
**Start at login** stays per app: V1's `start_at_login` key is not V2's.

**Alerts are notifications**, as in V1: title « Whispy », the alert as subtitle
and body, through the Notification Center. Allow them for **Whispy V2** in
System Settings → Notifications; outside the installed bundle they are skipped
(the log and the menu still show the problem).

**Permissions, once.** Grant them to **Whispy V2** (System Settings → Privacy &
Security); they stay granted across `make reinstall`, because the signing
identity does not change:

| permission | for | if missing |
|---|---|---|
| Input Monitoring | reading the trigger key (a listen-only event tap) | the menu says « The trigger key is not available… » |
| Microphone | recording | macOS asks at the first dictation |
| Accessibility | pasting (a posted ⌘V) or typing (posted key events) | the menu says « macOS refused the paste… »; a pasted text stays on the clipboard |

With Fn as the trigger, set **Keyboard → « Press 🌐 key to » → Do Nothing**:
otherwise every Fn tap also opens the emoji picker or switches the input
source (the tap only listens, it cannot swallow the key).

**Files.** Everything is local and readable only by you:

| path | what |
|---|---|
| `~/.whispy/v2/whispy2.log` | status lines, errors, one line per dictation (never its text); rotated to `whispy2.log.1` past 5 MB |
| `~/.whispy/v2/dictations.jsonl` | one JSON line per dictation for the trial: time, duration, latency, trigger, outcome, engine, text length — never the text |
| `~/.whispy/v2/control.sock` | the control socket (below) |
| `~/.whispy/v2-lost/` | dictations whose speech came back empty or failed, as WAV, for the bench: 0600 in a 0700 folder, the 50 newest and none past 30 days (`keep_lost_audio: false` keeps none) |

**Control socket.** V2 listens on a Unix socket at `~/.whispy/v2/control.sock`
(override with `WHISPY_V2_SOCKET`), in an owner-only directory, and opens no
network port. One request per line, one reply line:

```bash
printf 'status\n' | nc -U ~/.whispy/v2/control.sock
# {"state":"idle","models_loaded":true,"models":"ready","yielded":false,"last_problem":null,"trigger_mode":"hold","lang":"en","level":0.000}
printf 'start\n'  | nc -U ~/.whispy/v2/control.sock   # like pressing the trigger down
printf 'stop\n'   | nc -U ~/.whispy/v2/control.sock   # like releasing it (always a hold)
printf 'toggle\n' | nc -U ~/.whispy/v2/control.sock   # like one Toggle-mode press and release
printf 'last\n'   | nc -U ~/.whispy/v2/control.sock   # {"text":"…"}: the last dictation, or null
whispy2 send status                                   # the same, without nc
```

`level` is the input level while recording (V1's scale, 10 × RMS; 0 otherwise),
read by the Omarchy pill; `lang` the interface's language in force (`en` or
`fr`), which the Omarchy panel follows. `yielded` is always `false`: V2 no
longer steps aside for V1, and the field stays for the readers that still parse it. `last` answers the whole text of the last dictation
since V2 started: it lives in memory only, never on disk (the journal keeps
lengths, not text). `whispy2 send <request>` exits 0 on an answer, 1 on an
`error`/`refused` reply, 2 when no V2 answers.

Requests go through the same state machine as the trigger key: a `stop` with nothing
recording is ignored. The
socket is also the single-instance lock: a second V2 finds the first one
answering and exits; a socket left by a crash is replaced. It replaces V1's
`:9090` API, and it is what a Linux compositor key binding and the Omarchy bar panel call.

**What V1 taught, kept here.**

- One explicit state machine (`whispy2/src/machine.rs`: idle, recording,
  transcribing, inserting), pure and unit-tested. A modifier
  trigger (Fn, Right Command, Right Option) is decoded from its device flag
  bits on each event, never from a diff with the previous one; another key
  (F13) from key down/up, its autorepeat ignored. If macOS disables the tap,
  it is re-enabled within a second and a release missed meanwhile is
  replayed, so the app cannot freeze in recording. A watchdog stops a
  recording after 5 minutes and leaves its text on the clipboard instead of
  inserting it into whatever is focused by then.
- In hold mode, the trigger used as a modifier (Fn+Delete, Fn+arrow) cancels
  the dictation it started; in toggle mode, typing never cancels one.
- Insertion: with Copy to clipboard on, text on the clipboard through
  NSPasteboard (no `pbcopy` process per passage, no locale to force), then
  ⌘V posted from a private event source with the Command flag alone (#87:
  V1's System Events paste waited 150 ms to restore the clipboard, about
  0.35 s per insertion). The ⌘V goes on the key that gives « v » with ⌘ in the
  layout in use (`UCKeyTranslate`; V's place in QWERTY and AZERTY, « . » in
  Dvorak), read on the main thread at launch and at each input source
  switch. The text stays on the clipboard afterwards: the restore #117 added
  took the dictated text away from ⌘V (#114). Off, each character is a key event
  carrying it as a Unicode string, posted with empty modifier flags from a
  private event source: a held Right Option (the toggle's stop) no longer
  turns « a » into « å » (#77).
- A dictation whose speech came back empty, or failed, is kept as a WAV in
  `~/.whispy/v2-lost/`, ready for the bench. It is the user's voice: 0600 in a
  0700 folder, the 50 newest only and none older than 30 days (`lost.rs`), and
  none at all with `keep_lost_audio: false`.

**Latency (criterion 4).** `whispy2/tests/latency.rs` runs the whole app path —
state machine, threads, resampling from 48 kHz, default pipeline with the real
models — with a WAV in place of the microphone and a recorder in place of the
paste, and measures Fn release → text delivered:

```bash
cargo test --release -p whispy2 --test latency -- --ignored --nocapture
```

2026-10-25, M1 Pro, macOS 26.5, 43 dictations of 6.5–6.8 s (two reference sentences
back to back): **p50 0.31 s, p95 0.32 s, max 0.32 s** (target p95 < 1.5 s); the
first dictation after loading 0.32 s (2026-10-17, before Parakeet's 0.25 s frame:
p95 0.37 s). The real paste adds the clipboard write and the posted ⌘V.

**Paste time, before and after #87** (the app's own log,
`~/.whispy/v2/whispy2.log`, Copy to clipboard on, one M1 Pro). The `banc`
bench measures transcription only, so the paste is read from the log: each
`stream typed: … in Xs` line is one passage pasted while speaking, each
`stop: … typed=… in Xs total=Ys` line the stop's paste and its whole delay.

| Build | Passages pasted while speaking (median) | Stop's paste (median) | Stop's whole delay (median) |
|-------|------|------|------|
| Before: System Events ⌘V + restore 150 ms later (2.6.4, 2.7.0; 2026-12-03 → 12-08) | 0.34 s (1,245) | 0.35 s (60) | 0.64 s (60) |
| After: native ⌘V, no restore (branch builds, 2026-12-04 and 12-08) | 0.02 s (40) | 0.02 s (1) | 0.29 s (1) |

The paste is about 0.33 s faster. The stop's whole delay after rests on a
single stop for now; the release's own log will add to it.

### Under Linux

The same binary, built on Linux (`cargo build --release -p whispy2`), with a
Linux layer next to `src/mac` (`src/linux`). Build needs `cmake`, `clang`,
`pkg-config` and the ALSA, xkbcommon and OpenSSL headers (`libasound2-dev
libxkbcommon-dev libssl-dev` on Debian/Ubuntu, `alsa-lib libxkbcommon openssl`
on Arch; OpenSSL for the ONNX Runtime download at build time). Logs,
journal, models, settings and the control socket are the macOS ones, under
`~/.whispy/` and `~/.config/whispy/`.

**Install:** `scripts/bootstrap.sh` installs the missing packages (apt, dnf or
pacman; `pipewire-alsa` too where PipeWire runs the sound without it, since
Whispy records through ALSA) and Rust, then runs `packaging/linux/reinstall.sh` (also `make
reinstall`): it builds `whispy2`, replaces a V1 install (its `whispy.service`
unit is stopped and removed, its venv deleted, its settings kept), copies the
binary to `~/.local/bin/whispy2` (with `~/.local/bin/whispy` linked to it, the
program Omarchy looks for), links the Omarchy backend and bar panel when
Omarchy is there, writes the `systemd --user` unit `whispy2.service`
(`WantedBy=graphical-session.target` when the session activates it, else
`default.target`; the session's display variables imported), enables and
restarts it, and waits until the socket answers `status` and the models are
loaded (`packaging/wait_for_models.sh`; it fails with the reason when they are
not). A `~/.local/bin/whispy` that is another program is left alone. `--uninstall` undoes
it and keeps `~/.whispy` and `~/.config/whispy`. Checked end to end in a fresh
container: `whispy2/linux-e2e/install.sh` (see below).

**Packages:** `packaging/linux/build_packages.sh` makes the archive and the
`.deb` in `dist/`, on Ubuntu 24.04 (`.github/workflows/packages.yml` runs it for
x86_64 and arm64, installs the result on fresh machines, and `release.yml`
attaches it to the release). A `channel` file in `share/whispy2/` tells the app
how it was installed, hence how it updates (`src/update.rs`).

- **X11**: hold **Right Ctrl** (V1's Linux default) to dictate, release to
  insert; toggle mode works as on macOS. The key is read from XInput 2 raw
  events on the root window: nothing is grabbed, Right Ctrl keeps working as a
  modifier, and Right Ctrl + another key is a shortcut, not a dictation. If the
  key cannot be listened to (no X server, no XInput 2, no Right Ctrl in the
  layout) Whispy says so in a notification and in the status, and keeps running:
  the socket still drives it. The `trigger` key of the settings file is a macOS
  keycode and is ignored here.
- **Wayland** (Omarchy/Hyprland, sway): no client may listen to a global key,
  so the compositor's binding drives the control socket:
  `whispy2 send start`, then `whispy2 send stop` (or `toggle`). Any socket
  client works too: `echo start | socat - UNIX-CONNECT:$HOME/.whispy/v2/control.sock`.
- **Omarchy**: the dictation backend
  (`packaging/omarchy/omarchy-dictation-whispy`, selected with
  `omarchy-dictation-use whispy`) calls `whispy2 send start|stop|toggle`, and
  the bar panel (`packaging/omarchy/whispy-panel`) reads the socket itself
  (Quickshell's `Socket`): `status` for the icon and the pill's level, `last`
  for the last dictation. Its dictation key picker writes `omarchy_trigger` to
  `~/.config/whispy/config.json` and the Hyprland binding to
  `~/.config/whispy/shortcuts.lua`; it needs no running Whispy. Its switch
  starts or stops the `whispy2.service` unit (`systemctl --user`), and **Start
  at login** enables or disables it.
- **Typing**: one key at a time, so the text reaches terminals too: XTest
  through [enigo](https://crates.io/crates/enigo) under X11, a virtual keyboard
  of our own under Wayland (as `wtype`). Its keymap holds the whole text's
  characters, is sent before the first key and never changes: an input method
  such as fcitx5 does not see a change under Hyprland, and characters vanish
  (`src/linux/virtual_keyboard.rs`). Some Chromium and Electron apps running
  natively under Wayland drop emojis typed this way. « Copy to clipboard » is ignored. The
  clipboard (`wl-copy`, else `xclip` or `xsel`) is used by the 5-minute watchdog,
  and when the text cannot be typed: GNOME and KDE do not offer that protocol,
  and Whispy knows no other way there yet, so the whole text is copied at the stop and one notification
  says to paste it. Checked headless under both: `whispy2/linux-e2e/desktops.sh`.
- **Tray icon (X11)**: a grey ring at rest, a red dot while listening; its menu
  shows the status line, **Interface language** (System / Français / English, as on
  macOS) and **Quit**. It needs a StatusNotifierItem host in the
  panel (KDE, XFCE, most bars). Without one Whispy posts one notification
  (« Tray icon unavailable ») and runs on without it. No icon under Wayland;
  on Omarchy, the bar panel shows the state.
- **Notifications**: every alert goes through `notify-send` (libnotify).
- **Language**: with `language` at `"system"`, the interface follows the
  locale of the session (`LC_ALL`, then `LC_MESSAGES`, then `LANG`): French
  for `fr_*`, English otherwise. The Omarchy panel speaks Whispy's language
  when it answers, else the one `language` forces, else the session's.
- **No network port**: the control socket is the only way in. Not ported:
  `custom_vocabulary` and V1's `/transcribe`; V1's `/level` is the `level` of
  the socket's `status`, and `/last-transcription` its `last` (the text is kept
  in memory only, never on disk).

**End-to-end checks** (Docker, any host): `whispy2/linux-e2e/run.sh <models-dir>`
builds the Linux binary in a container and runs a real dictation of « Ajouter
trois tests » (a `say` clip played into a PulseAudio null sink) under X11
(Xvfb, Right Ctrl through XTest, a fake panel for the icon) and under Wayland
(sway headless, the socket), plus the two degraded starts (no tray host, no X
server). `<models-dir>` holds `parakeet/` and `ggml-small.bin`; nothing is
downloaded.

## The interface the app uses

```rust
use whispy_core::{Pipeline, Transcriber, Strategy, EngineKind};

// The configuration the bench picked (DEFAULT_ENGINE, DEFAULT_FALLBACK, DEFAULT_STRATEGY).
let mut pipeline = Pipeline::load_default()?;

// 16 kHz mono f32 samples in -1.0..1.0, the whole dictation (Fn pressed → released).
let transcript = pipeline.transcribe(&samples)?;
transcript.text;   // text to insert; empty when there was nothing to transcribe
transcript.engine; // Some("parakeet") / Some("whisper"), None when empty
```

- `Transcriber` is the engine trait (`name`, `transcribe(&[f32]) -> String`);
  `Parakeet` and `Whisper` implement it, and a test double can too.
- `Pipeline::new(primary, fallback, strategy)` builds any other configuration.
- `Pipeline::transcribe` splits a long dictation into pieces of at most
  20 s, cut in pauses (`split::pieces`), so memory stays bounded whatever the
  length; each piece goes through the strategy, the primary engine, then the
  fallback engine when the primary returns nothing.
- A reading with English words in it is made again over pieces of at most 6 s
  (`relisten`), in one block as while speaking, and kept only when it puts
  French in the place of the English: see « Long audio turns French into
  English » below.
- `load_default` loads Parakeet (about a second): call it once at startup, on
  a worker thread, and keep the pipeline. `Pipeline` is `Send`, not `Sync`:
  one dictation at a time.
- whisper, the fallback, is **lazy** (`Lazy`, `EngineKind::lazy`): its model
  file is checked at `load_default`, but it is loaded only the first time
  Parakeet returns nothing (a *reprise*), and freed after `FALLBACK_IDLE`
  (30 s) without a call, by a short-lived thread that exists only while it is
  loaded. Outside a reprise the process holds Parakeet alone (~1.1 GB); a
  reprise briefly holds both (~1.8 GB) and the first one waits for whisper to
  load. The bench measures both (`REPORT.md`, criterion 5).
- `audio::read_wav` reads the 16 kHz mono 16-bit WAVs V1 records and keeps.

### Strategies

| strategy | what the engine receives |
|---|---|
| `Raw` | the clip as captured |
| `Gated` | nothing for near-silence (peak RMS < 0.005) or too little voice (< 0.20 s voiced, WebRTC VAD); otherwise the clip cut to its voiced span ± 0.3 s |
| `Louder` | `Gated`, and a clip quieter than RMS 0.05 scaled up to it |
| `Padded` | `Louder`, and a clip under 3 s with 0.5 s of silence on each side (the default) |

Whatever the strategy, Parakeet itself frames every input with 0.25 s of
digital silence (`parakeet::FRAME_S`), and an answer without a letter or a
digit (Parakeet's « ... ») counts as empty, so the fallback tries.

The thresholds are V1's, measured on real dictation (see the comments in
`whispy-core/src/audio.rs` and `vad.rs`).

## What V1 taught, kept here

- **CPU provider only for Parakeet.** Under CoreML a 180 s clip reached 25 GB
  and took the Mac down.
- **One model call never gets an unbounded clip.** V1 measured 3.5 GB for 180 s
  in one call.
- **Silence and noise never reach an engine** once gated: Parakeet invents
  "Yeah." and "Thank you." on them, Whisper "Sous-titres réalisés par la
  communauté d'Amara.org".
- **Silence around a lone word makes Parakeet return nothing**: the clip is cut
  to its voiced span.
- **…but no silence at all makes it drop phrases or answer French in English**:
  V1 (fcf7861) and V2 frame every Parakeet input with 0.25 s of digital
  silence. On the user's labelled clips (`banc --labelled`) it took V2's WER
  from 18.9 % to 15.4 %.
- **Quiet dictation is the real loss**: V1's lost clips that held speech sat at
  RMS 0.010–0.013 and came back at 0.05.
- **Language is detected, never forced**: forcing one made Whisper translate.

## What V2 learnt

- **Long audio turns French into English.** Parakeet leaves French half-way
  through a sentence and translates: never over 6 s of audio, 17 % of the time
  over 10 s, 51 % over 20 s, on the same instants of real voices (#155). The
  English is already in the encoder's output, so neither forbidding English
  words nor starting the decoder in French brings the French back; a shorter
  call does. Hearing everything in short calls costs words elsewhere, so only a
  reading with English in it is heard again.
- **Each call writes its first word as the start of a sentence.** Where two
  calls meet mid-sentence, that capital goes when the word is no name
  (`join::lowercase_opener`, `relisten::append_piece`). « la rue » +
  « Traverse » keeps it: nothing there tells a verb from a name.

## Bench

`cargo run --release --bin banc` replays:

- the clips V1 lost (`~/.whispy/lost/`, or `WHISPY_LOST_DIR`);
- reference clips with a known text: **synthetic voices** generated with macOS
  `say` (FR and EN, short, ~5 s and long), plus V1's two validation fixtures;
- the same references turned down to the level of real lost dictation;
- silence and noise, where any text is invented;
- your own labelled clips, when they are on this machine (`~/.whispy/bench`,
  or `WHISPY_LABELLED_DIR`; see « Criterion 3 on your own labelled clips »);

through both engines and every strategy, alone and with the other engine as
fallback, and runs V1 on the same clips through `bench/v1_replay.py` with V1's
venv (`WHISPY_V1_PYTHON`, a checkout of the tag `v1`; `--skip-v1` without it). It measures, each in a fresh process, the memory
of a 180 s dictation per engine, and the default pipeline through a 180 s
dictation, two reprises and 30 s of quiet (normal peak, reprise peak, the
latency the first whisper load adds, whether whisper was freed). It writes
`bench/REPORT.md`, and exits with code 2 when its pick differs from the
library's default.

The pick is ranked on your labelled clips first, each configuration replaying
them as a whole pipeline (split and joined as the app does): a configuration that returns
text on a clip you labelled noise is out, then come the ones that hold
criterion 3, the most lost speech back, the fewest word errors. The clips of
`~/.whispy/lost/` have no label and V1 keeps rotating that folder, so they
rank only when there are no labelled clips: text there may be invented, and a
pick resting on it changed from one day to the next. Only counts from the
labelled clips reach `bench/REPORT.md`.

### Which lost clips hold speech (criterion 3)

V1 lost breath, clicks and silence as well as speech. Criterion 3 counts only
the lost clips that really hold speech, as judged by a referee far larger than
the shipped engines: whisper large-v3-turbo (MLX, `~/models/whisper-large-v3-turbo-asr-fp16`,
override `WHISPY_ORACLE_MODEL`). It runs in a throwaway venv, never in the app:

```bash
uv venv -p 3.12 /tmp/oracle-venv && uv pip install -p /tmp/oracle-venv/bin/python mlx-audio
ls ~/.whispy/lost/*.wav | HF_HUB_OFFLINE=1 /tmp/oracle-venv/bin/python -I -B bench/oracle.py bench/oracle
open bench/oracle/listen.html   # settle the doubtful clips by ear
pbpaste > bench/oracle/verdicts.tsv   # after "Copy" on the page
```

It classes each clip **speech** (a confident French or English decode that is
not one of whisper's stock one-liners), **no speech** (a failed decode of a
stock one-liner such as « so » or « you ») or **doubtful**. The page plays
every clip, doubtful first; the verdicts it copies override the oracle. The
bench reads `bench/oracle/` and adds the "lost speech" columns; without it,
criterion 3 is reported as not measured. Everything in `bench/oracle/` is the
user's voice or words: it is gitignored and never committed.

### Type while speaking

```bash
cargo run --release --bin banc -- --streaming
```

Two French reference sentences with one second of silence between them are
fed to `split::LiveSplitter` 50 ms at a time, as the app drains the
microphone; each piece goes through the default pipeline, and the joined text's
word error rate is compared with the same audio transcribed in one block. Then
a 180 s dictation goes the same way in a fresh process, and its peak memory
must stay under 1.5 GB. It also prints, for information, the longest French
reference cut by the 8 s limit and joined as typed. Exits 1 when fewer than two pieces carry text, when
the joined WER is worse than one block, or over the memory bound.

### What the cleaning takes away

```bash
cargo run --release --bin banc -- --cleaning
```

The reference clips hold no hesitation, correction or emoji, so any word
`clean.rs` takes from their transcripts is a word lost. Prints that count and
the longest cleaning, exits 1 when a word is lost or one takes 10 ms. Your
labelled clips, when they are on this machine, give counts only.

### Emojis said aloud (macOS)

```bash
cargo run --release --bin banc -- --emojis [--all] [émoji|smiley]
```

macOS's French voices say the emojis at the end and in the middle of a
sentence, streamed at real-time pace. Prints how many are written, how many go
back to words in the caption, and how long after its last sound an emoji shows,
then is typed. One emoji in five per voice (about a minute), or all of them.
Exits 1 when one goes back. Synthetic voices: a person's may do better or worse.

### Criterion 3 on your own labelled clips

```bash
cargo run --release --bin banc -- --labelled [dir]   # default ~/.whispy/bench
```

The directory is the corpus of V1's `scripts/quality_bench.py`: `<id>.wav`
next to `<id>.json` (`{"ref": ..., "kind": "chunk" | "noise" | "dictation",
"reviewed": true}`) and V1's `baseline.json`. Through the default pipeline it
prints, per clip, the words V2 returned, then three parts: (a) the share of
`lost-*` chunk clips that came back with text (target 70 %), (b) the noise clips
that got invented text, (c) the word error rate over chunk and dictation clips
against V1's baseline, normalized the way V1's bench does. It reads and writes
nothing, exits 1 when a part fails, and prints no text unless
`WHISPY_BANC_SHOW_LOST_TEXT=1` (a local read of references and V2's texts).
The clips and labels stay in `~/.whispy/bench`, never in the repository.

### The trial report

```bash
cargo run --release --bin banc -- --trial [--since YYYY-MM-DD] [--journal PATH] [--v1-log-dir DIR]
```

Reads `~/.whispy/v2/dictations.jsonl` and prints the dictation count, the days
with dictation, each outcome's count and share, the release-to-delivery latency
p50/p95/max over sent dictations, and the clips kept in `~/.whispy/v2-lost/`
over the period. Next to it, the lost-speech share weighted by audio seconds,
for V2 and for V1 (from `~/.whispy.log` and `~/.whispy.log.1`, whose lines carry
no date, so read whole). [`TRIAL.md`](TRIAL.md) says how the trial runs and
which of these numbers decide it.

See [`bench/REPORT.md`](bench/REPORT.md) for the latest numbers and the pick.
Lost clips are real dictation: the report gives their word counts, never their
text, unless `WHISPY_BANC_SHOW_LOST_TEXT=1` is set for a local read (do not
commit that report). The work copies of the clips are deleted when the bench
ends.
