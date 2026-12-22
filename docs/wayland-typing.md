# Typing under GNOME and KDE: feasibility note

Written 2026-12-22. A note only: nothing here is built.

## Where Whispy stands

Under Wayland, Whispy types through `zwp_virtual_keyboard_manager_v1`.
Hyprland and sway offer it. GNOME Shell 50.1 and KWin 6.8.4 do not (checked
with `wayland-info` on both, headless), so there the text goes to the clipboard
with a notification. Neither lets Whispy listen to a key either: the user binds
`whispy2 send toggle` to a shortcut in the desktop's settings.

## The way in: the RemoteDesktop portal

[`org.freedesktop.portal.RemoteDesktop`](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html)
asks the user once for the right to control the keyboard, then hands over a
libei connection (`ConnectToEIS`). Other dictation projects report it working
from GNOME 46 and Plasma 6.1; Ubuntu 24.04 (GNOME 46) and later would be in.

What it takes:

- **Dependencies.** `enigo` 0.6.1, already used, has a `libei_smol` feature
  (crates `reis` and `ashpd`). As read in its source, it is not enough: it
  passes no restore token, so the consent dialog would come back at every
  start, and unwraps portal errors, so a refusal would crash the worker. Whispy
  would drive `ashpd` and `reis` itself.
- **Consent.** One dialog (« allow remote interaction »), then a restore token
  to keep in `~/.whispy`, saved again after each start. A
  [KDE bug](https://bugs.kde.org/show_bug.cgi?id=480235) reports the dialog
  returning despite the token.
- **Characters.** libei sends keys of the *desktop's* layout: unlike the virtual
  keyboard, no private keymap can be sent. « é » cannot be typed on a US layout.
  Typing letter by letter is therefore the wrong use.

## Recommendation

Keep the clipboard, and use the portal for **one key press: Ctrl+V**. The text
arrives whole whatever the layout, as on macOS; a refused dialog falls back to
today's notification. Terminals want Ctrl+Shift+V: `Shift+Insert` reaches both
in many apps, but pastes the primary selection in some, so it needs a test.

The trigger key could follow through the `GlobalShortcuts` portal (GNOME 48,
Plasma 5.27): it reports press and release, so holding would work. Two known
obstacles: an app outside Flatpak must first register an application id with a
matching `.desktop` file, and a [KDE bug](https://bugs.kde.org/show_bug.cgi?id=484525)
ends a hold when another key is tapped.

## First step, if chosen

A throwaway program of a few dozen lines, run on real GNOME and KDE sessions,
that opens the portal, presses Ctrl+V and reopens from its token without a
dialog. A container cannot answer this: someone has to click the dialog.
Go on only if the token holds on both.
