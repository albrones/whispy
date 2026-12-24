# v2-linux-app Specification

## Purpose
Whispy V2 under Linux: dictation with Right Ctrl under X11, through the
control socket under Wayland (the compositor's binding), the text typed
one key at a time, an X11 tray icon that never stops dictation, and clear words when the
key cannot be listened to.

## Requirements

### Requirement: Dictation with Right Ctrl under X11
Under an X11 session, `whispy2` SHALL listen to Right Ctrl (keysym `Control_R`) through XInput 2 raw key events selected on the root window, without grabbing the key. Holding it SHALL record and releasing it SHALL insert the text into the focused window (hold mode), or a press SHALL start and the next one stop (toggle mode). An autorepeat of the held key SHALL NOT be a new press, and another key pressed while Right Ctrl is held SHALL cancel the dictation as a shortcut.

#### Scenario: « Ajouter trois tests » under X11
- **WHEN** Right Ctrl is held, « Ajouter trois tests » is spoken and Right Ctrl is released, with a terminal focused
- **THEN** « Ajouter 3 tests. » SHALL be typed into that terminal

_Tier: e2e — `whispy2/linux-e2e/x11.sh` (Xvfb, XTest, PulseAudio null sink, real models)._

#### Scenario: Autorepeat and shortcuts
- **WHEN** the X server repeats the held key, or C goes down while Right Ctrl is held
- **THEN** no second press SHALL be produced, and the C press SHALL be `OtherKeyDown`

_Tier: unit — `linux::x11_trigger` `Decoder`._

### Requirement: Dictation through the control socket under Wayland
Under a Wayland session, `whispy2` SHALL listen to no key: the compositor's binding SHALL drive the dictation through the control socket (`start`, `stop`, `toggle`). The text SHALL be typed through the virtual-keyboard protocol, one key at a time, and never a second time through XWayland. A virtual keyboard's keymap SHALL be sent once, before its first key, and SHALL NOT change: under Hyprland an input method (fcitx5) is not told of a change, and characters would be lost.

#### Scenario: Socket start and stop under Wayland
- **WHEN** `start` is sent to the socket, « Ajouter trois tests » is spoken, then `stop` is sent, with a terminal focused
- **THEN** « Ajouter 3 tests. » SHALL be typed into that terminal

_Tier: e2e — `whispy2/linux-e2e/wayland.sh` (sway headless, foot); Hyprland at the user's recette._

#### Scenario: One keymap per keyboard
- **WHEN** a text with digits, punctuation, accented capitals and an emoji is typed under a French layout
- **THEN** the compositor SHALL receive one keymap per virtual keyboard, before its first key

_Tier: integration — `whispy2/tests/wayland_keymap.rs` (a fake compositor); unit — `linux::virtual_keyboard`._

### Requirement: A microphone PipeWire keeps out of reach is said
Whispy records through ALSA. When PipeWire runs the sound and nothing points ALSA's default device at it (the package `pipewire-alsa`), `scripts/bootstrap.sh` SHALL install that package with the others, `packaging/linux/reinstall.sh` and the packages SHALL say to install it, and a dictation whose microphone does not open, or hears nothing, SHALL raise an alert that names it.

#### Scenario: PipeWire without its ALSA plugin
- **WHEN** a dictation starts and the microphone cannot be opened or hears nothing
- **THEN** the alert SHALL name the package `pipewire-alsa`

_Tier: unit — controller, `linux::sound`; `tests/test_install_scripts.py` for the installers._

### Requirement: A text that cannot be typed is copied, and said
When no typing backend answers (GNOME and KDE offer no virtual keyboard under Wayland), or typing fails, `whispy2` SHALL put the dictation's whole text on the clipboard (`wl-copy`, else `xclip` or `xsel`) and post one notification « Text copied: paste it » naming Ctrl+V; the journal SHALL say `clipboard`. It SHALL call the text copied only once the clipboard tool has exited with success, within 3 s. With « Type while speaking », the passes SHALL stop trying after the first one and only the stop's whole text SHALL be announced. When the copy fails too, the notification SHALL be « Can't type into apps », with the reason and `whispy2 send last`. The README, the docs and the site SHALL name the desktops where the text is copied.

#### Scenario: A dictation under GNOME or KDE
- **WHEN** « Ajouter trois tests » is dictated through the socket under GNOME Shell or KWin (Wayland)
- **THEN** « Ajouter 3 tests. » SHALL be on the clipboard and exactly one notification SHALL say to paste it

_Tier: e2e — `whispy2/linux-e2e/desktops.sh` (both compositors, headless); manual-ui — a real session._

#### Scenario: Typing while speaking
- **WHEN** the first passage cannot be typed but is copied
- **THEN** no later passage SHALL be delivered and the stop SHALL deliver the whole text

_Tier: unit — controller (`a_desktop_that_lets_nothing_type_gets_the_whole_text_once_on_the_clipboard`); `linux::inserter` (`a_text_that_cannot_be_typed_is_copied_and_said`)._

### Requirement: The X11 tray icon shows the state and offers Quit
Under X11, `whispy2` SHALL show a StatusNotifierItem icon: a grey ring at rest, a red dot while listening; its menu SHALL show the status line, a « Clean up the text » check mark (see `v2-settings`), the « Emojis to dictate » submenu (see `v2-menu-bar-app`) and a Quit item that ends Whispy and removes its socket. If the icon cannot start, Whispy SHALL log why, post one notification « Tray icon unavailable », and keep running.

#### Scenario: Icon, menu and Quit
- **WHEN** a panel hosts status icons and Right Ctrl is held, then Quit is clicked
- **THEN** the icon SHALL turn from a grey ring to a red dot, and after Quit the process SHALL have exited and the socket SHALL be gone

_Tier: e2e — `whispy2/linux-e2e/x11.sh` (a minimal watcher, read and clicked over D-Bus)._

#### Scenario: No tray host
- **WHEN** no StatusNotifierWatcher runs
- **THEN** Whispy SHALL keep running, answer on its socket and post exactly one notification « Tray icon unavailable »

_Tier: e2e — `whispy2/linux-e2e/x11-degraded.sh`._

### Requirement: An unavailable X11 key is said, not a crash
If Right Ctrl cannot be listened to (no X server, no XInput 2, no Right Ctrl in the layout, the connection lost later), Whispy SHALL keep running, post a notification « Trigger key unavailable » with a sentence that names the key, the reason and that the socket still works, and show that sentence as the status's last problem.

#### Scenario: X server unreachable
- **WHEN** Whispy starts in an X11 session whose `DISPLAY` answers nothing
- **THEN** it SHALL keep running, its socket status SHALL carry « Whispy cannot listen to the Right Ctrl key: the X server is unreachable … », and one notification SHALL say so

_Tier: e2e — `whispy2/linux-e2e/x11-degraded.sh`._
