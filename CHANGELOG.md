# Changelog — Whispy

## [Unreleased]

## [2.13.5] — 2026-12-28

### Fixes

- **v2:** French that turned into English is heard again and stays French (#157)

## [2.13.4] — 2026-12-28

### Fixes

- **v2:** a loop of the engine is written once, a repetition said stays (#156)

## [2.13.3] — 2026-12-26

### Fixes

- **v2:** « les les les points » is written « les points » (#153)

## [2.13.2] — 2026-12-24

### Fixes

- **linux:** Omarchy: exact text with fcitx5, a reachable microphone, the bar icon (#149)

## [2.13.1] — 2026-12-24

### Fixes

- **v2:** a spoken emoji is recognised, shows sooner and stays (#135)
- **v2:** « soixante et un », « neuf heures », a stuck toggle and a refused text (#141)

## [2.13.0] — 2026-12-24

### Features

- **v2:** the speech models have a second source, a copy in this repository (#128)

## [2.12.0] — 2026-12-23

### Features

- **linux:** an AUR package, whispy2-bin, written for each release (#129)

## [2.11.0] — 2026-12-23

### Features

- **linux:** prebuilt packages, an archive and a .deb, for x86_64 and arm64 (#127)

## [2.10.0] — 2026-12-22

### Features

- **v2:** a dictionary of your own corrections, filled from the menu (#134)

## [2.9.0] — 2026-12-22

### Features

- **v2:** hesitations, corrections and spoken emojis are cleaned (#133)

### Fixes

- **install:** the installer ends only when Whispy can dictate (#124)
- **linux:** where no program may type, the text goes to the clipboard (#126)

## [2.8.11] — 2026-12-22

### Fixes

- **v2:** a new install downloads its speech model again (#123)

## [2.8.10] — 2026-12-19

### Fixes

- **v2:** the dictated text stays on the clipboard (#122)

## [2.8.9] — 2026-12-18

### Fixes

- **v2:** stop looking for Whispy V1 (#115)

## [2.8.8] — 2026-12-18

### Fixes

- **v2:** native macOS paste, ⌘V by layout, clipboard given back (#117)

## [2.8.7] — 2026-12-18

### Fixes

- **v2:** typed states and one source of status; the menu keeps « Loading model… » (#118)

## [2.8.6] — 2026-12-18

### Fixes

- **v2:** lost clips are private and bounded (#110) (#116)

## [2.8.5] — 2026-12-13

### Fixes

- **v2:** the stop types every word the caption showed (#104) (#105)

## [2.8.4] — 2026-12-13

### Fixes

- **v2:** the log says why each recording stopped (#103)

## [2.8.3] — 2026-12-13

### Fixes

- **v2:** the Language setting is named Interface language (#101)

## [2.8.2] — 2026-12-13

### Fixes

- **v2:** Restart relaunches Whispy on macOS (#100)

## [2.8.1] — 2026-12-11

**No more repeated word while you speak.** With « Type while speaking », the
last word of a sentence was sometimes typed again at the start of the next one
(« moins de temps. Temps. Donc… »). It is now typed once. A word you really
say twice is still typed twice.

### Fixes

- **v2:** the last word typed is no longer typed again after it (#96)

## [2.8.0] — 2026-12-08

### Features

- **v2:** paste with a native ⌘V and leave the text on the clipboard (#94)

## [2.7.0] — 2026-12-07

### Features

- **v2:** Whispy uses a third less CPU with ONNX Runtime 1.31 (#89) (#92)

## [2.6.4] — 2026-12-03

### Fixes

- **v2:** the stop always types the end of the sentence, however quiet (#83) (#84)

## [2.6.3] — 2026-11-30

### Fixes

- **v2:** a held modifier no longer garbles the typed text (#77) (#79)

## [2.6.2] — 2026-11-30

### Fixes

- **v2:** no word waits more than 3 s to be typed while speaking (#72) (#74)

## [2.6.1] — 2026-11-28

### Fixes

- **v2:** the menu always shows a grey "Whispy X.Y.Z · up to date" line (#73)

## [2.6.0] — 2026-11-28

### Features

- **v2:** Whispy V2 speaks French or English, with a Language setting (#71)

## [2.5.3] — 2026-11-28

### Fixes

- **v2:** leave no second launchable Whispy V2.app in dist/ after an install (#70)

## [2.5.2] — 2026-11-27

### Fixes

- **v2:** the macOS update from the menu quits and replaces the running app (#69)

## [2.5.1] — 2026-11-27

### Fixes

- **v2:** offer an update only when there is one, install on its own click (#68)

## [2.5.0] — 2026-11-27

### Features

- **v2:** update Whispy from its menu (macOS and Linux) (#65)

## [2.4.0] — 2026-11-27

### Changed
- **Whispy V2 on Linux.** The one-line installer now builds Whispy V2 on Linux
  too: it installs the build tools (apt, dnf or pacman) and Rust if needed,
  installs `~/.local/bin/whispy2` and runs it as the `systemd --user` unit
  `whispy2.service`. A Python install is stopped and replaced; settings are
  kept. On Omarchy, the bar panel gets its power switch and Start at login
  back, on that unit.

### Removed
- **The Python app (V1).** Its code, packaging and tests are gone; its last
  state is the git tag `v1`. Not carried over to V2: `custom_vocabulary`,
  `POST /transcribe` and `GET /level` (the control socket's `status` carries
  the level).

### Features

- **v2-linux:** installation de la V2 sous Linux, retrait de la V1 (3/3) (#62)

## [2.3.0] — 2026-11-26

### Features

- **v2-linux:** Omarchy keys and bar panel on the V2 control socket (2/3) (#61)

### Fixes

- **v2:** live dictation holds exactly what a number decision still reads (« million », « heures ») (#60)

## [2.2.0] — 2026-11-26

### Features

- **v2-linux:** whispy2 sous X11 et Wayland (1/3) (#59)

## [2.1.0] — 2026-11-26

### Added
- **Every merged feat or fix is a version.** On each push to `main`, the
  release workflow runs the CI, then publishes the next semantic version from
  the conventional commits since the last tag (`fix` → patch, `feat` → minor;
  `chore` or `docs` alone → none): tag, GitHub release and CHANGELOG entry,
  with no manual step. Whispy V2's menu header now shows it
  (« Whispy 2.1.0 · voice dictation »), as does the bundle's version.
- **One command installs Whispy V2 on macOS.** `scripts/bootstrap.sh` now
  installs Rust (rustup) and cmake when they are missing, builds and signs
  `Whispy V2.app`, installs it to `/Applications` and launches it; an older
  `Whispy.app` (V1) is quit and moved to the Trash. Linux keeps V1 until V2
  reaches it. Whispy V2 downloads its models at first launch (Parakeet and
  whisper small, pinned revisions, SHA-256 checked) into `~/.whispy/models`,
  and still reuses the Parakeet cache V1 filled.
- **One command on Linux too.** `scripts/bootstrap.sh` installs the missing
  system packages with apt, dnf or pacman through sudo (typing and clipboard
  tools for the session, PortAudio, git, python3-venv, and what pip needs to
  build evdev); `WHISPY_SKIP_SYSTEM_PACKAGES=1` opts out.

- **The Linux tray never blocks dictation.** If the X11 tray icon cannot start
  (no pystray backend, no display, a GTK error), Whispy now logs the reason,
  posts one notification and keeps running with notification-only feedback
  instead of exiting. New `tray_icon` config key (default on): set it to
  `false` to skip the tray entirely; `whispy --doctor` gains a `tray icon` check.
- **Omarchy bar widget.** Whispy's icon on the right of the Omarchy bar (the
  macOS braille waveform: ready, listening, transcribing, stopped); a panel
  with the dictation key (Right Option, Right Ctrl or F9 held, Left Option +
  Space toggle), Copy to clipboard, Start at login, the last dictation and a
  way to start Whispy when it is stopped; and the waveform pill at the bottom
  of the screen while recording, which never takes the keyboard focus. The
  key is written by `omarchy-dictation-whispy trigger <preset>` to
  `~/.config/whispy/shortcuts.lua` (new `omarchy_trigger` config key); `install.sh`
  rewrites it for the saved key. The widget polls only while Whispy works.
- **`GET /level`.** The live input level (0 to 1) while recording.
- **Linux Wayland sessions (Omarchy / Hyprland).** Under Wayland the
  compositor's key binding drives `POST /start` / `POST /stop`, Whispy types
  with `wtype` (clipboard mode also copies with `wl-copy`) and errors arrive as
  desktop notifications instead of a tray. `packaging/omarchy/omarchy-dictation-whispy`
  is an Omarchy dictation backend (`omarchy-dictation-use whispy`, then hold
  F9); the installer also puts a `whispy` command in `~/.local/bin`, which
  Omarchy requires before it binds the dictation keys; it notifies « Whispy ne répond pas » when the daemon is down. The
  `systemd --user` unit follows `graphical-session.target` when the session
  activates it.
- **`POST /transcribe`.** Uploads a raw `audio/wav` (16 kHz mono 16-bit) and
  returns `{"text": …}` — no typing, no file kept.
- **Whispy says when the microphone heard nothing.** A recording of half a
  second or more that only caught background noise now plays a failure sound
  (Basso) and posts « Microphone heard nothing », naming the input device —
  instead of ending with no text and no sound, which looked like a crash. The
  noise-floor threshold rises from 0.05 to 0.1 peak level so a 72 s deaf take
  at 0.055 is caught.
- **Lost speech can be replayed.** A clip that clears every gate but comes
  back empty from the model is now kept in `~/.whispy/lost/` (newest 20,
  readable only by you) and named in its `Lost speech` warning;
  `scripts/replay_lost.py` replays those clips untouched, trimmed and
  gain-normalized. Successful transcriptions are logged too (duration and
  length, never the text), so the loss rate can be read from `~/.whispy.log`.
- **Interactive docs site at `/docs`.** An install checklist with an OS switcher,
  a troubleshooting tree mapped to `make doctor`, a config builder and a
  streaming visualizer, generated from `docs/src/` into `website/docs/`.
- **`make docs`** regenerates the docs site; `tests/test_docs_site.py` fails
  when the committed output is stale.

### Changed
- **README shortened.** It now carries the pitch, the one-line install, links to
  the docs, platform support, the model and the license; the install,
  troubleshooting, configuration and API detail moved to the docs site, and the
  test-suite table moved to `CONTRIBUTING.md`.
- **Config keys are declared in one schema.** The loader, the docs and the
  config builder read the same declaration. No behavior change.

### Fixed
- **The signing certificate is created on a Mac without Homebrew's OpenSSL.**
  `create_signing_cert.sh` passed `-legacy`, which the LibreSSL shipped with
  macOS rejects, so a fresh Mac fell back to ad-hoc signing and lost its
  permissions at every rebuild.
- **The V2 bundle builds from a fresh clone.** `build_bundle.sh` generates the
  app icon when it is missing instead of failing on it.
- **Quiet dictation is no longer dropped.** When the model returns nothing
  twice for a clip that cleared every gate, Whispy now tries once more on the
  clip scaled to a normal loudness. On 20 real lost clips this recovered all 4
  that held clear speech; the other 16 were noise or too faint to tell.
- **The test suite no longer rewrites your real config.** Tests that build an
  `Engine()` without a config path saved to `~/.config/whispy/config.json`,
  resetting `streaming_enabled` to false on the installed app after every
  `make test`. The default test tier now runs under a throwaway `HOME`.
- **Type while speaking survives an old config.** A `streaming_enabled: false`
  left by an older build silently turned live typing off. Config migration v3
  sets it back to true once, for configs that ask for live typing, and keeps the
  previous file as `config.json.v2.bak`.
- **`make app` / `make reinstall` refuse a stale build.** The bundle holds the
  `src/` the venv imports, uncommitted edits included, so a rebuild from a
  branch behind `origin/main` silently reinstalled code without fixes merged
  since. The build now stops on a branch behind `origin/main`, on uncommitted
  `src/` changes, and on a venv wired to another checkout;
  `WHISPY_ALLOW_STALE_BUILD=1` builds anyway.
- **The macOS app can download the model again.** py2app's boot script points
  `SSL_CERT_FILE` at a file that does not exist, and the old `setdefault` kept
  it, so every HTTPS request failed with a bare `[Errno 2] No such file or
  directory` and the menu bar stayed on "Model not loaded" whenever the model
  was not already cached. A missing CA path is now replaced with certifi's.

### Features

- **audio:** keep lost speech for replay and log successes
- **audio:** say when the microphone heard nothing
- **docs:** interactive docs site + fix macOS model download (SSL) (#30)
- **v2:** Rust transcription core, Parakeet and whisper engines, and a bench against V1 (#31)
- **v2:** macOS app — Fn to dictate, text inserted, menu bar, V1 cohabitation (#32)
- **v2:** lazy whisper fallback and an oracle for the lost clips that hold speech (#33)
- **v2:** banc --labelled scores criterion 3 on the user's labelled clips (#34)
- **v2:** frame Parakeet's input with silence so criterion 3 holds (#35)
- **linux:** Wayland sessions, Omarchy F9 backend and POST /transcribe (#36)
- **v2:** make V2 trial-ready — installable app, control socket, trial report (#38)
- **omarchy:** bar panel, dictation key picker and waveform pill (#39)
- **v2:** l'interface de la V1 dans l'app Rust — touche, mode, pastille, menu, notifications (#41)
- **v2:** Type while speaking — le texte s'écrit pendant la dictée, en mode bascule (#42)
- **linux:** the X11 tray icon is optional and can no longer stop Whispy (#44)
- **v2:** Type while speaking re-transcribes in context and the pill shows the words live (#45)
- **v2:** spoken French numbers are written in digits (#46)
- **install:** one command installs Whispy V2 on macOS and Whispy on Linux; website updated (#52)
- **release:** every feat or fix merged to main publishes a version (#56) (#58)

### Fixes

- **doctor:** stop giving a Linux user macOS advice, and check what Linux needs
- **menu:** show Type while speaking as off when streaming is disabled
- keep Type while speaking alive across stale configs and stale builds
- **build:** declare certifi, which the macOS bundle force-includes
- **build:** cap setuptools below 84, which py2app 0.28 cannot build with
- **tests:** run the default tier under a throwaway HOME
- **audio:** give quiet speech a louder last try before calling it lost
- **install:** put a whispy command on PATH so Omarchy binds F9 (#37)
- **omarchy:** no idle polling; install restores the dictation key file (#40)
- **v2:** the bench ranks its pick on the user's labelled clips (criterion 7 holds again) (#43)
- **v2:** « four »/« but » are French, and live dictation holds a number whose window reaches the held zone (#55)

## [2.0.0] — 2026-10-06

### Added
- **Linux install checks what the daemon actually needs.** `install.sh` now
  reports a Wayland session, a missing `DISPLAY`, and any of `xdotool`,
  `xclip`/`xsel` and PortAudio that is absent, naming the package to install —
  before the systemd branch, so the notes print on every Linux path. Without
  them the install reported success and dictation typed nothing, with the only
  clue in a log file nobody had been told to open.

- **Toggle trigger mode.** A new `trigger_mode` config key — `"hold"` (default,
  push-to-talk, unchanged) or `"toggle"` — lets a trigger press start
  dictation and the next press stop it, so recording can outlive the key
  press. Exposed as a **Toggle mode** checkbox in the menu bar / tray
  Settings, and composable with any trigger.
- **Modifier-combination triggers** (`ctrl+alt+cmd+<key>`) are decoded on both
  platforms when written by hand into `config.json`. They are deliberately not
  offered as menu presets: the macOS event tap is listen-only and cannot consume
  the event, so a combination the focused app also binds would fire that app's
  own shortcut too. The Trigger submenu stays Fn / Right Command / Right Option /
  F13.
- **Silence gate.** Near-silent audio is now discarded before it reaches the
  model. Parakeet is far better behaved than Whisper on non-speech — no corpus
  artifacts, no repetition loops — but it does invent short fillers (`Yeah.`,
  `Okay.`, `Mm-hmm.`, `No.`, `Thank you.`) on silence and on a realistic
  quiet-room noise floor, which would otherwise be typed into the active field.
  The gate measures energy, not text, because `Okay.` and `No.` are legitimate
  one-word dictations. Every observed false positive measured ≤0.00065
  normalized RMS against ≥0.147 for real speech, so the 0.005 threshold has a
  220× margin, and it fails open — an unmeasurable clip is still transcribed.
- **Speech gate.** Non-speech that is merely *loud* clears the silence gate — a
  noisy room, a fan, mains hum all measure 0.010–0.035 normalized RMS against the
  0.005 threshold — and reached the model, which answered roughly 3% of
  realizations with a filler (3 of 100 measured). A clip now also needs 0.20 s of
  WebRTC-VAD voiced frames, which took that to 0 of 100 with no effect on real
  speech. Reuses the `webrtcvad` dependency the streaming segmenter already
  pulls, and fails open like the silence gate. Deliberately an absolute duration
  and not a voiced/silent ratio: one word inside a 10 s key-hold is 6% voiced,
  the same ratio as steady noise, while its voiced duration (0.66 s) is
  unmistakable. Known ceiling — past ~0.04 RMS the VAD labels steady noise
  voiced, so louder rooms are still the model's problem.

  Platform-neutral: `webrtcvad-wheels` carries no platform marker and publishes
  manylinux x86_64/aarch64 wheels, the gate sits in the shared core, and the
  capture format is the same 16 kHz mono int16 on both. Wayland is unaffected —
  the gate runs upstream of text injection, which is where Wayland's existing
  limitation lives.

- **Type while speaking.** New config key `type_while_speaking` (bool, default
  `true`), also shown as a **Settings → Type while speaking** menu row right
  after **Toggle mode**. In toggle mode, each streaming chunk's text is now
  typed as soon as it is transcribed — text appears about a second after each
  pause in speech — instead of all at once when dictation stops; hold mode is
  unaffected, text still types once on release. Set the key to `false` (or
  flip the menu row) to restore type-once-at-stop in toggle mode. Trade-off:
  text goes to whatever field is focused at that moment, so switching windows
  mid-dictation scatters text across them.
- **Each recording logs its input device and peak level.** `capture open:
  input 'Micro MacBook Pro' (native 44100 Hz), stream 16000 Hz` at start and
  `capture closed: 12.3s, peak level 0.412` at stop, with a "noise floor"
  hint when the whole recording stayed under the silence gate — so a
  microphone that did not hear the user (lid closed, stale input after
  sleep, wrong device) is readable in `~/.whispy.log` instead of looking like
  a dictation of nothing.
- **Serialized text injection.** Text injections now run through a single
  FIFO worker inside the injector, in call order, so streaming chunks typed
  live can never interleave with one another or with the stop-time injection.
- **New config key `soft_gap_ms` (default `350`), replacing the hardcoded
  ~200 ms soft-flush gap.** Past `max_chunk_s`, the segmenter now waits for at
  least `soft_gap_ms` of silence before cutting, instead of the previous fixed
  200 ms — short enough to occur *inside* ordinary speech. Measured on a live
  French dictation at `vad_aggressiveness: 3`, the old threshold cut the word
  *Régie* in half — the chunk ended `...je suis dans Rég.` and the next began
  `la version app`, with the final syllable lost outright. Lowering
  `max_chunk_s` from 12 s to 8 s made the cut fire roughly half again as often,
  which turned a rare defect into a visible one. Retunable at runtime, like the
  other streaming parameters. Trade-off: a higher gap threshold routes more
  run-on speech to the unconditional hard cap (`max_chunk_s * 1.5`), which
  still cuts at an arbitrary frame — a rarer failure, not no failure.

### Changed

- **BREAKING — transcription now runs on NVIDIA Parakeet TDT 0.6b v3.**
  `faster-whisper` is removed, not kept behind a flag. The model is loaded as
  int8 ONNX through `onnx-asr`, pinned to `CPUExecutionProvider`. Measured on an
  Apple M1 Pro against the committed fixtures: a 0.5 s chunk goes from 0.529 s to
  0.037 s, a 2.2 s clip from 0.628 s to 0.075 s, and a 6–8 s dictation split into
  1.5 s chunks from 2.5–7.9 s to 0.26–0.36 s. Costs: resident memory rises from
  ~923 MB to ~1366 MB, the download from 466 MB to 639 MB, and language coverage
  drops from 99 languages to 25 European ones.
- **BREAKING — five config keys are gone**: `model_size`, `language`,
  `beam_size`, `best_of`, `auto_detect_min_duration`. Parakeet ships in one size,
  decodes greedily, and detects language itself, so none of them configured
  anything any more. Existing config files keep loading — unknown keys were
  already dropped by validation — and lose the stale keys on the next save.
- **BREAKING — the Model and Language submenus are gone** from the macOS menu bar
  and the Linux tray, along with the `WHISPER_MODEL` environment variable in
  `install.sh` / `scripts/bootstrap.sh`.
- `custom_vocabulary` now corrects near misses *after* transcription instead of
  biasing the decoder through `initial_prompt`. A word is corrected when its
  **spelling** or its **pronunciation** matches one of your terms — so `wispy`
  becomes `Whispy` and `parakite` becomes `Parakeet`, the latter being a case
  spelling similarity alone scores too low to catch. Stdlib only (character
  cutoff 0.80, phonetic cutoff 0.90, tokens under 4 characters skipped).
  Measured false-correction rate: 139 of 234 335 dictionary words (0.059%).
  Weaker than decoder biasing on distant misrenderings, but it can no longer
  leak vocabulary terms into text you did not say — which the prompt
  demonstrably did. **Put proper nouns, brand names and anglicisms here**; it is
  the intended fix for them.
- `POST /config` no longer triggers a model reload; no setting selects a model.

- **BREAKING — `copy_to_clipboard` now defaults to `true`.** Clipboard-paste
  hands the transcript over as data and never resolves it against a keyboard
  layout; keystroke mode (`osascript keystroke`) does, and is only correct on
  a US layout — measured on a French AZERTY layout over a 178-second
  dictation, every `,` arrived as `.` and every `â` as `q`. Keystroke mode
  stays available as an explicit opt-out, documented as US-layout-only. A
  one-time `_version` 1→2 config migration sets `copy_to_clipboard` to `true`
  unconditionally on first launch after the upgrade, so existing installs
  pick up the fix without user action. Rollback leaves `_version: 2` and
  `copy_to_clipboard: true` on disk — harmless, since the old build reads and
  honours both keys — but the setting does not revert itself.
- **`max_chunk_s` default lowered from 12 s to 8 s**, pulling the hard cap
  (`max_chunk_s * 1.5`) from 18 s to 12 s with it. The backend resolves
  language once per model call, so a long chunk bets a lot of audio on a
  single guess: over one daemon log of 610 chunks from a French dictation,
  the chunks that came back in English had a median duration of 12.03 s
  against 7.0 s overall. The same migration lowers `max_chunk_s` to `8.0` when
  it is still at the old `12.0` default; a value already tuned away from
  `12.0` is left untouched.
- **macOS install consolidated on `Whispy.app`.** A single command
  (`curl … | bash`) detects the OS: on macOS it builds and installs the
  signed `Whispy.app` bundle into `/Applications`; Linux/X11 keeps venv +
  `systemd --user`. `install.sh` no longer creates a LaunchAgent on macOS
  (autostart is the in-app "Start at login" toggle). Existing installs have
  their `com.whispy` LaunchAgent removed automatically (ending the
  double-daemon-on-`:9090` issue).
- Extracted `load_config`/`save_config` from `engine.py` into `config.py`.
- Unified model loading (`_load_model_async` + `_load_model_on_device` →
  `_load_model_async`).
- Clarified the active visualization (indicator by default).
- Improved logging of FSM transitions.
- Fixed hanging tests (mocked the `afplay` subprocess).

### Fixed
- **`make doctor` addressed a Linux user as if they were on macOS.** Input
  Monitoring, Accessibility and Microphone each failed at their import and fell
  through to "check System Settings → Privacy & Security", a settings app that
  machine does not have. They now report "not required on this platform", and
  the Linux run gains the two checks it was missing: the X11 session (Wayland
  and a missing `DISPLAY` are reported as failures) and `xclip`/`xsel`. The
  daemon hint names `systemctl --user start whispy` rather than `./install.sh`.
- **`systemctl --user restart whispy` killed the daemon on a traceback.** The
  SIGTERM handler called `app.quit()`, which neither the Linux tray nor the
  macOS menu bar defined — and the `TrayUI` port only required `run`, so
  nothing caught it. Both now implement `quit`, and the port requires it.
- **A machine with no systemd user bus aborted the install.** `systemctl --user
  daemon-reload` ran unguarded under `set -e` on SSH, container and WSL
  sessions, skipping the package and X11 notes that follow it.
- **`install.sh` could abort before installing anything on Linux**, because it
  hashed `pyproject.toml` with `shasum`, a macOS-only binary. It now prefers
  `sha256sum`.
- The systemd unit no longer hides `~/.local/bin` from the daemon, and passes
  `DISPLAY`/`XAUTHORITY` through from the session.

- **The trigger key was named after the wrong key.** The keycode-to-name table
  was written from memory and was wrong from keycode 9 onward: the right-hand
  modifier block carried `f1`–`f4`, so a Right Option trigger was shown as
  `f3` in the menu bar, Right Command was missing entirely although it is an
  offered preset, and keycode 255 claimed to be `command`. The same table
  resolves a hand-written string trigger such as `ctrl+alt+cmd+p`, which bound
  the quote key instead of `p`. Rebuilt against Carbon's `<HIToolbox/Events.h>`,
  with a test asserting every name resolves back to the keycode it came from.
- **A corrupted config file reset every setting on the next change.** A config
  update re-reads the file to merge onto, and an unparseable file read as the
  defaults meant the next menu toggle persisted those defaults over everything
  the user had set. The merge now falls back to the configuration the app is
  running with, so a bad file costs only the edits that broke it.
- **The config file was rewritten on every launch, destroying the migration
  backup.** The migration ran unconditionally, so each start copied the
  already-migrated config over `config.json.v<n>.bak` — replacing the only
  snapshot of the pre-upgrade settings with a copy of the current ones. It is
  now a no-op when there is nothing to migrate.
- **The line confirming the trigger listener came up never reached the log.** It
  was printed to stdout, which the bundled `.app` discards, so the first thing
  to check when the hotkey is dead was missing from `~/.whispy.log`. It now goes
  through the logger, on macOS and Linux.
- **French dictation could come back partly in English.** Not a
  language-detection failure: streaming transcribes every chunk as an
  independent model call, and the guard meant to stop over-short chunks
  measured the wrong quantity. It compared *total buffered* seconds against
  `min_chunk_s` (0.4 s), but the same condition already required 0.6 s of
  silence, so at the shipped defaults the guard could never bind — a single
  short word followed by a pause became a chunk of its own, and the
  multilingual transducer resolved it into another language. Measured through
  the production transcription gates: an isolated "oui" chunk of 1.11 s total
  but **0.39 s voiced** came back as `We` in 5 of 5 realizations, and "bref"
  (0.51 s, all voiced) as `Dress.` in 6 of 6, while the same speech inside the
  19.45 s dictation was correct on every word. Prepending 0.5 s of preceding
  speech — 1.61 s total, **0.72 s voiced** — fixed it 5/5, so elapsed duration
  is not the discriminator and voiced duration is. The guard now measures
  voiced seconds, exposed as the new `min_speech_s` key (default 0.7, between
  the two measured regimes); a chunk holding less simply is not emitted at a
  pause, so the short word rides along with its neighbour. `max_chunk_s` still
  force-flushes and the tail flush is unchanged, so no audio is held
  indefinitely and a dictation of one short word is still transcribed. The
  default comes from synthesized speech with a single voice, which is why it is
  a config key: a real microphone or room may move where VAD counts a frame as
  voiced.
- **The five-minute recording limit no longer discards your text.** The
  watchdog that stops a recording at `RECORDING_MAX_S` used to recover by
  clearing `_chunk_texts`, silently throwing away everything transcribed so
  far — a backstop written back when "no push-to-talk hold lasts minutes," an
  assumption toggle mode below breaks. It now stops the recording gracefully,
  assembles the transcript, copies it to the clipboard, and shows a
  notification instead of typing into a field that may no longer be focused
  after five minutes.
- **Long recordings were silently truncated.** In the non-streaming path a
  22-second recording transcribed to a single sentence, dropping roughly 90% of
  the audio with no error and no log line. If you ever dictated a long passage
  and found most of it missing, this was why.
- **A configured language could mistranslate.** With `language="fr"` set — a
  supported value — English speech was transcribed *into French* rather than
  recognized ("the test is done" → "le test est fait").
- **Short chunks could produce runaway repetition.** Streaming chunks of ~1.5 s
  could make the decoder loop, injecting text like `"grand"` repeated a hundred
  times into the active field. The transducer architecture cannot fail this way.
- `AudioEngine.transcribe` had a `language="auto"` default that raised
  `ValueError`, unreachable only because config validation restricted the value
  to `fr`/`en`.

- **Long chunks no longer cut mid-word.** Past `max_chunk_s` the segmenter
  waits for the first ~200 ms gap in speech before cutting (unconditional cut
  at 1.5× `max_chunk_s`). A cut placed at an arbitrary frame split a word in
  two, and the halves came back duplicated ("mais" / "Mais") or empty —
  visible as lost words while typing live.
- **A model call that returns no text is now logged**, and a transcription
  exception goes to the log instead of a stderr the bundled app never shows.
- **A single word is no longer lost or typed 12 s late.** The near-silence
  gate now measures the loudest half-second of a clip instead of the whole-clip
  mean, which drowned one word in the silence around it (measured 0.00496
  against the 0.005 gate). And a chunk holding less than `min_speech_s` of
  voice is emitted on its own once the silence after it reaches 2 s, instead of
  waiting for the next utterance or the length cap.
- **The model no longer receives the silence around an utterance.** Each clip
  is trimmed to its voice-detected span (plus 0.3 s each side) before
  recognition. Measured on isolated synthesized words, recognition fell from
  12/15 with 0.6 s of trailing silence to 3–5/15 with 10 s; trimmed, it holds
  at 10–12/15 whatever the tail. A lone word always arrived with seconds of
  silence attached and came back empty 7 times out of 9 on a live drive.
- **Trigger key selection from the menu (macOS).** The **Settings → Trigger**
  menu lets you pick the push-to-talk key from presets (Fn, Right Command,
  Right Option, F13); the change applies live, with no restart.
- **A migration now backs up the config file it replaces.** Before persisting
  a migrated config, `config.json` is copied to
  `config.json.v<previous_version>.bak` beside it, and the keys the migration
  changed are logged at INFO. Previously, a migration that changed settings
  left nothing on disk to compare against and no log line naming what changed,
  so the cause of an unexpected reset could not be established after the fact.
  A backup that cannot be written is logged at WARNING and does not block the
  migration.
- Module `src/whispy/core/config.py`: config validation and migration.
- Module `src/whispy/core/text_cleaner.py`: text cleaning.
- Error-handling tests (`test_error_handling.py`): missing sox, unavailable
  microphone, engine without a model.
- Automatic config migration (versioning via `_version`).
- Validation of config values.

- **Ghost checkmark in the menu.** An unchecked row kept its green checkmark
  (AppKit's `attributedTitle` takes priority over `.title`); also affected
  Model/Language and the clipboard toggle.
- **Bug: freeze at recording start.** `_wait_for_recording_ready` never
  unblocked the main thread when sox failed or timed out (missing
  `ready.set()`) — the daemon could freeze. `ready.set()` is now guaranteed
  via `finally`.
- **Audio visualization replaced.** The old ferrofluid visualization never
  rendered (the renderer targeted nonexistent APIs:
  `NSApplication.mainScreen`, `NSApplication.graphicsContext`, a mix of
  NSBezierPath/CGContext). Replaced with a simple, reliable **waveform**
  indicator (`ui/waveform_window.py`): a pill centered at the bottom of the
  screen with bars reacting to the mic, rendered with NSBezierPath/NSColor.
  Rewired into the menu bar lifecycle.
- Fixed 21 broken/blocking tests (event tap callback signature, FSM recovery
  behavior, ferrofluid wiring, API fixture that hung on transcription).
- Cleaned up duplicate keycodes in `event_tap.py` (`51` mapped both `m` and
  `backspace`, `f13`-`f20` were duplicated).

### Removed

- Whisper watermark/credit stripping and the hallucination phrase blocklist in
  `text_cleaner.py`. Those phrases had a single emitter and it is gone; the
  replacement failure mode is handled by the silence gate above instead.
- Dependencies `faster-whisper`, `ctranslate2`, `tokenizers`, and `av`, including
  from the macOS `.app` bundle. `onnx-asr` replaces them and adds no native
  dependency the bundle did not already carry.

- **Homebrew formula.** `packaging/homebrew/whispy.rb`, the tap bump in
  `release.yml`, the `HOMEBREW_TAP_TOKEN` secret, `docs/homebrew.md` and its
  test. (A *Cask* — the correct tool for a GUI app — remains a future option,
  blocked on notarization.)
- `whispy_legacy.py` (redundant with `whispy_daemon.py`).

### Notes for upgraders

- First run after upgrading downloads the new model (639 MB).
- The old cache at `~/.cache/huggingface/hub/models--Systran--faster-whisper-*`
  is no longer used. `./install.sh --uninstall` points at it but will not delete
  another era's data — remove it by hand to reclaim the space.
- The model is licensed CC-BY-4.0 (© NVIDIA); Whispy stays GPLv3. Weights are
  fetched at runtime and never redistributed. See `NOTICE`.

## [1.0.0] — 2026-07-04

### Tooling & quality
- Diagnostic command `python whispy_daemon.py --doctor` (`make doctor`):
  checks sox, the model, the 3 macOS permissions, and the daemon status.
- Migrated linting to **Ruff** (lint + format); removed flake8.
- `Makefile`, `.pre-commit-config.yaml`, dev dependency `ruff`.
- CI: Python 3.10/3.11/3.12 matrix, `ruff check` + `ruff format --check`.

### Open source
- `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, issue and PR templates.
- Real repository URLs (`albrones/whispy`); placeholders removed.
- `graphify-out/` removed from version control (generated artifact, ~7.6 MB)
  and ignored.
- Documentation moved under `docs/`; model storage documented.

### Documentation
- `AGENTS.md` updated with the actual project structure.
- `SPECIFICATION.md`: obsolete sections marked.
- README.md: up-to-date install instructions.

## [Cross-platform] — macOS + Linux/X11 (2026-06-17)

### Added
- **Linux (X11) support.** Whispy now runs on macOS **and** Linux/X11.
- **Ports-and-adapters layer** (`src/whispy/platform/`): `Protocol`
  interfaces for the OS-coupled seams (hotkey, injection, audio, tray) bound
  at runtime by `platform.detect()`.
- **Linux/X11 adapters**: hotkey via `pynput`, text injection via `xdotool`
  (+ `xclip`/`xsel`), tray via `pystray`. X11 session detection.
- **Configurable trigger key** (push-to-talk): default **Fn** on macOS,
  **Right Ctrl** on Linux; decoding by key match in addition to the Fn flag.
- **Cross-platform doctor**: checks the audio backend, `xdotool` (Linux),
  the model, platform permissions, and daemon status.

### Changed
- **Cross-platform audio backend.** Capture via `sounddevice` (PortAudio)
  instead of the `sox` subprocess, unified across macOS and Linux.
- **Per-OS dependencies** via PEP 508 environment markers:
  `pyobjc-framework-Quartz`/`rumps` on macOS, `pynput`/`pystray`/`Pillow` on
  Linux; `sox` removed.
- **macOS-only overlay.** On Linux in v1, state is exposed via the tray
  (no floating window).

### Documentation
- Promotional website and living docs (README, ROADMAP) updated: Whispy is
  no longer presented as macOS-only.

**Not covered (deferred):** Wayland, Windows, native Linux packaging, Linux
overlay.

## V1 Exit Criteria

- [x] All tests pass (297 passed, 0 failures, 0 hangs)
- [x] `install.sh` checks sox, permissions, LaunchAgent
- [x] Daemon starts and stops cleanly
- [x] Recording → transcription → injection works
- [x] Default config works without a config file
- [x] README.md up to date with install instructions
- [x] macOS permissions documented
- [x] CHANGELOG.md for V1
- [x] CI configured (GitHub Actions: Ruff lint + tests on Python 3.10–3.12)
