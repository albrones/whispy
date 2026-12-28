# Whispy V2: decisions and pitfalls

What the code does on purpose and the specs alone would not tell a rebuild:
the values tuned on the bench, the product choices, and the platform traps
already paid for. Each line names where it lives and the pull request or
issue (`#N`) that set it. The requirements themselves are in
`openspec/specs/v2-*`; the numbers behind the bench are in
[`bench/REPORT.md`](bench/REPORT.md).

## Values tuned on the bench

Changing one of these is a bench run (`cargo run --release --bin banc`,
`banc --labelled`, `banc --streaming`), not a code review.

### Gates and preparation (`whispy-core`)

| Value | Where | Why | Set by |
|---|---|---|---|
| RMS 0.005 on the loudest 0.5 s window | `audio.rs` `SILENCE_RMS_THRESHOLD`, `PEAK_RMS_WINDOW_S` | Silence gate. The loudest window, so one word in a long hold is not averaged away (V1). | #31 |
| 0.20 s of voiced frames | `vad.rs` `MIN_SPEECH_DURATION_S` | V1 measured at most 0.12 s on 125 noise realisations, at least 0.33 s on the shortest word (« non »). | #31 |
| 0.3 s margin around the voiced span | `vad.rs` `TRIM_MARGIN_S` | Silence around a lone word makes Parakeet return nothing (V1: 12/15 words with 0.6 s of tail, 3-5/15 with 10 s). | #31 |
| louder towards RMS 0.05 | `audio.rs` `LOUDNESS_TARGET_RMS` | Quiet speech gets a louder try before it counts as lost. | #31 |
| 0.5 s of silence each side under 3 s | `pipeline.rs` `PAD_S`, `SHORT_CLIP_S` | A short clip makes Parakeet drop phrases or answer in English. Stacks with the 0.25 s below: kept as measured. | #31 |
| 0.25 s of silence each side, every input | `parakeet.rs` `FRAME_S` | Same symptom, every input; V1 measured it (fcf7861), criterion 3 holds with it. | #35 |
| whisper no-speech > 0.6 or mean log prob < −1 dropped | `whisper.rs` | Real dictations read 0.07-0.09 and −0.41 to −0.80; fillers (« Thank you. ») and noise 0.91 or −3.6 to −7.8. | #31 |
| whisper input padded to 1.1 s | `whisper.rs` `MIN_INPUT_S` | whisper.cpp refuses input under 1 s. | #31 |
| 20 s per engine call | `split.rs` `MAX_PIECE_S` | Bounds memory and latency; the bench checks a 180 s dictation stays under 1.5 GB. | #31 |
| whisper loaded on the first miss, freed after 30 s idle | `lazy.rs` `FALLBACK_IDLE` | A retry right after a miss finds it warm; an idle Mac gets the memory back. | #33 |

### French gone to English, heard again (`whispy-core/src/relisten.rs`)

| Value | Constant | Why | Set by |
|---|---|---|---|
| pieces of at most 6 s | `SHORT_PIECE_S` | Readings with English in them, same instants of 7 real voices: 0 % over 4 s and 6 s, 10 % over 7 s, 17 % over 10 s, 51 % over 20 s. | #155 |
| kept when English at least halves and French rises | `prefers` | English that was said comes back in the second reading, so the first stays: 28 French sentences with English in them and 20 English dictations unchanged. | #155 |
| no more after 2 confirmations in a row, until French comes back | `CONFIRMED_ENOUGH` | An English dictation was heard twice to its end. | #155 |

### « émoji » heard again (`whispy-core/src/second_look.rs`)

| Value | Constant | Why | Set by |
|---|---|---|---|
| « émoji <name> » taken up to 7 below the first reading (natural logarithm) | `MARGIN` | On 600 clips of macOS voices saying one, 274 found. On 600 trap clips (« et moi j'y crois », « et mon cœur bat »), one false emoji, at 5.6, on a clip whose sentence was already misheard; the next ones are at 8.7 and 8.8. | #131 |
| only from a word with an « m » in its first 5 letters | `may_be_a_call` | Every mishearing seen keeps it; the other words cost nothing, and the reference clips take the same time. | #131 |

### Type while speaking (`whispy-core/src/stream.rs`)

| Value | Constant | Why | Set by |
|---|---|---|---|
| a pass every 0.6 s of new audio | `PASS_EVERY_S` | Fresh enough for the pill; each pass is one Parakeet call. | #45 |
| 1.5 s heard past a word, with 3 words after it | `LOOKAHEAD_S`, `LOOKAHEAD_WORDS` | Punctuation is decided with right context: « dernière. Mais » became « dernière, mais ». | #45 |
| at least 4 words per commit | `MIN_COMMIT_WORDS` | Each commit is a paste (about half a second, the clipboard swapped). | #45 |
| 2 s of silence commits the last word | `COMMIT_PAUSE_S` | A pause that long ends the passage. | #45 |
| 5 s of typed audio kept as context | `LEFT_CONTEXT_S` | The model hears the open text inside its sentence, so a commit may fall anywhere. | #45 |
| 0.5 s of leading silence kept | `LEADING_SILENCE_KEPT_S` | The next word needs its lead-in. | #45 |
| context ends 0.15 s past the last committed word | `BOUNDARY_MARGIN_S` | Untranscribed speech in the gap (« Euh... ça aurait ») was lost when cut mid-gap. | #45 |
| after 3 s, the last pass is trusted alone | `PATIENCE_S` | Agreement can fail for many passes; whole sentences landed up to 10 s late. | #72, #74 |
| a 1 s gap between heard words stops such a commit | `UNHEARD_GAP_S` | The gap may hold speech not transcribed yet. | #72, #74 |
| at most 3 re-heard words dropped | `MAX_REHEARD_WORDS` | The last typed word was typed again after it. | #96 |
| an emoji's name is over after 0.4 s of silence, 0.6 s of audio with a word after it, 1.2 s otherwise | `EMOJI_PAUSE_S`, `EMOJI_LOOKAHEAD_S`, `EMOJI_NOISY_S` | « cœur » may go on with « brisé ». Then the emoji is typed at once and later passes cannot take it back: the hearing changes from pass to pass. | #131 |

### The app (`whispy2`)

| Value | Where | Why | Set by |
|---|---|---|---|
| in hold mode, a press under 0.3 s is discarded | `machine.rs` `MIN_HOLD` | A slip, not a dictation (V1's `min_recording_duration`). | #41 |
| a recording stops at 5 min, text left on the clipboard | `machine.rs` `RECORDING_LIMIT` | Five minutes almost always means a forgotten toggle (V1's bound). | #41 |
| deaf take: a recording of 0.5 s or more whose loudest 30 ms stays under 0.1 (V1's scale, 10 × RMS) | `controller.rs` `NOISE_FLOOR`, `HEARD_NOTHING_MIN_SECONDS` | V1 measured deaf takes at 0.008-0.055, speech from 0.2. | #38 |
| lost clips: 50 newest, 30 days, 0600 in 0700 | `lost.rs` | The user's voice, bounded and private. | #116 |

## Product decisions

- **The dictated text stays on the clipboard.** With « Copy to clipboard »,
  the pasted text stays there once the dictation is over: ⌘V pastes it again.
  Spec: `v2-settings`. #87 dropped V1's restore, #94 chose to leave the text,
  #117 put the restore back, and the trial found ⌘V no longer gave the
  dictation (#114): it is gone again.
- **The pill captions every dictation**, hold mode included: one Parakeet
  pass about every 0.6 s while recording, for the caption alone. No setting
  turns it off. Spec: `v2-menu-bar-app`, « The pill shows the words as they
  are heard ».
- **A passage that could not be typed is not lost.** The stop then inserts
  the whole dictation, so part of it may appear twice, and the journal says
  failed. Spec: `v2-menu-bar-app`, « Type while speaking in toggle mode ».
- **The open audio is heard again at the stop however quiet** (#83): the end
  of a sentence is often under the dictation's noise floor.
- **Settings apply at the next rest.** A menu change during a dictation,
  « Type while speaking » included, waits for the next one. Spec: `v2-settings`.
- **French numbers in digits, on every text.** The normaliser runs whatever
  the interface language; words English shares (« six », « cent ») stay in
  letters with English around them. Spec: `v2-transcription-core`.
- **Clean text: rules, and doubt keeps the word** (#131). Written on what
  Parakeet was seen to write, then run over the 733,767 French and 2,043,615
  English sentences of Tatoeba (2026-12-22): 40 French ones change, each a
  hesitation or a doubled word, no English one. A doubled « les », « des » or
  « pour » needs no French word near: no other language of Tatoeba doubles it
  on purpose (2026-12-26: 44 French ones change). Kept on purpose: « mardi, non
  mercredi » (no pause after « non »: also « and not mercredi »), « pas mardi,
  non, mercredi », « um » and « uh » (« um » is a German and Portuguese word),
  « Smile et… », which Parakeet writes for a « smiley » it misheard, and « et
  moi j'ai… », unless a name no sentence says there ends the clause
  (`NEVER_AFTER_J_AI`): the sound decides, not the text. Spec: `v2-transcription-core`.
- **The dictionary is filled by hand, and applied last** (#132). Nothing is
  learnt: V1's adaptive correction poisoned itself (#8). It has its own file,
  because the docs' configuration builder writes `config.json` whole, and V1's
  `custom_vocabulary` (words without a heard version) is left alone.
- **A correction puts the clipboard back; a dictation does not** (#132, #114).
  The selection is read through Accessibility first, by ⌘C only when the app
  does not answer. A copied line break means nothing was selected (VS Code
  copies the line). After ⌘V the selection is read again: still there, the
  text cannot be edited and the window says so.
- **What the second reading does not cover** (#155). French that follows an
  English sentence with no pause may stay translated: nothing French is left to
  start listening again. Italian, German or Dutch share a few listed words with
  English, so some of it is heard twice; it was not measured. Spec:
  `v2-transcription-core`, « French stays in French ».
- **A capital goes only with a proof** (#155). Where two calls meet
  mid-sentence, a word loses the capital the engine gave it when it is one of a
  closed list that never opens a name, or when the long reading has it in
  lowercase. Any other word keeps it: a name in lowercase is worse than a verb
  with a capital. A wrong period stays too, unless one of the readings shows
  the sentence going on. Spec: `v2-transcription-core`, « French stays in
  French ».
- **The interface language is not the dictation language.** The engines
  detect the spoken language; `language` only changes the interface. Spec:
  `v2-settings`.
- **Under Linux the text is always typed**: `copy_to_clipboard` is ignored, so
  it reaches terminals. The exception is a desktop that lets no program type
  (GNOME and KDE under Wayland): the text is copied, once per dictation, and a
  notification says to paste it. Typing there: `docs/wayland-typing.md`. Spec:
  `v2-linux-app`.
- **Models are downloaded by the app, never by the core**, from pinned
  revisions, SHA-256 checked. A pinned revision can vanish (December 2026), so
  an unmodified copy, with its licenses, backs it up in the `models-1` release.
  Spec: `v2-transcription-core`.
- **An update follows the way Whispy was installed.** Built here, it rebuilds
  from the tag's `bootstrap.sh`; from the Linux archive, it takes the next
  archive; from a system package, it only shows the command: a rebuild would put
  a second Whispy in `~/.local`, hiding the package's. Spec: `v2-update`.
- **Linux packages are built on Ubuntu 24.04**: a binary runs on systems with
  the same glibc or a newer one, so the oldest supported one builds. ONNX
  Runtime 1.31 does not link on Debian 12 or Ubuntu 22.04. Spec:
  `v2-linux-install`.

## macOS pitfalls

- **A stable signature keeps the permissions.** An ad-hoc signature has no
  stable identity, so TCC forgets Microphone, Accessibility and Input
  Monitoring at every build. `packaging/macos-v2/create_signing_cert.sh`
  makes the local « Whispy Local Signing » identity the bundle is signed with.
  Spec: `v2-macos-install`.
- **Intel Macs stay on ONNX Runtime 1.22** (`ort` 2.0.0-rc.10): no ONNX
  Runtime build for Intel macOS after 1.23. `packaging/macos-v2/intel_ort.sh`
  swaps the `ort` line of `whispy-core/Cargo.toml` (which must stay on one
  line) and `intel-ort.lock` in for the build; CI builds it (#89).
- **ONNX Runtime on the CPU only.** CoreML took a 180 s clip to 25 GB in V1.
  Spec: `v2-transcription-core`.
- **Free the models before `exit`.** whisper.cpp's Metal device aborts the
  process when torn down with a model loaded: Quit stops the controller and
  the worker first (`Controller::stop`).
- **Never block the event tap's callback.** macOS disables a slow tap; the
  work goes to the controller thread, and a tap disabled anyway is re-enabled
  within a second with the missed release replayed.
- **Posted keys carry no modifier.** A key still held (the trigger, Shift)
  would alter typed characters, so each typed key is posted with empty
  modifier flags and its character as a Unicode string (#77).
- **⌘V follows the keyboard layout**, found through the active layout, not
  keycode 9 (Dvorak puts « v » elsewhere); the clipboard is written through
  NSPasteboard, not `pbcopy`, whose locale under launchd turned « ç » into
  « √ß » (#117).
- **Start at login needs the installed bundle** (SMAppService); the row is
  disabled elsewhere, and says so when macOS waits for approval.

## Linux pitfalls

- **The update runs outside `whispy2.service`.** Restarting the unit stops
  every process of its cgroup, the update script included, so the script runs
  as a transient `systemd-run --user` unit. Spec: `v2-update`.
- **The unit needs a display.** Under X11, `systemctl --user
  import-environment DISPLAY XAUTHORITY`; under Wayland the unit follows
  `graphical-session.target` and the compositor's binding drives the socket.
  Spec: `v2-linux-install`, `linux-support`.
