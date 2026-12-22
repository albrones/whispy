"""A keyboard for a headless GNOME Shell, held open for the whole check.

A headless seat has no keyboard, so no window ever has the focus: nothing like
a desk. Mutter's own remote desktop interface gives one. Each line on stdin
presses a chord: evdev key codes, joined by « + ».
"""

import sys
import time

import dbus

NAME = "org.gnome.Mutter.RemoteDesktop"
bus = dbus.SessionBus()
manager = dbus.Interface(bus.get_object(NAME, "/org/gnome/Mutter/RemoteDesktop"), NAME)
session = dbus.Interface(bus.get_object(NAME, manager.CreateSession()), NAME + ".Session")
session.Start()


def press(codes: list[int]) -> None:
    for code in codes:
        session.NotifyKeyboardKeycode(dbus.UInt32(code), True)
        time.sleep(0.05)
    for code in reversed(codes):
        session.NotifyKeyboardKeycode(dbus.UInt32(code), False)
        time.sleep(0.05)


press([42])  # Shift alone: the seat has its keyboard from here on.
print("ready", flush=True)
for line in sys.stdin:
    press([int(code) for code in line.split("+")])
