//! Typing under Wayland, seen from the compositor: the keymap of a virtual
//! keyboard comes once, before its first key, and never changes afterwards.
//!
//! Hyprland does not pass a changed keymap on to an input method that grabbed
//! the keyboard (fcitx5, on by default in Omarchy), so a character added to the
//! keymap while typing is lost without an error: « 10 %, 125. » arrived as
//! « 1 , 1 ». A stand-in compositor speaks the few messages of the protocol a
//! typing client needs and notes them. Like a real one, it tells the client the
//! keymap of the user's keyboard, here one that only has the letter `a`.
#![cfg(target_os = "linux")]

use std::collections::HashMap;
use std::io::{IoSlice, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};

use rustix::net::{sendmsg, SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
use whispy2::controller::Inserter;
use whispy2::linux::inserter::LinuxInserter;
use whispy2::linux::session::Session;
use whispy2::machine::Delivery;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Seen {
    Keymap,
    Press,
}

#[derive(Clone, Copy)]
enum Object {
    Display,
    Registry,
    Seat,
    Manager,
    Keyboard,
    Other,
}

const GLOBALS: [&str; 2] = ["wl_seat", "zwp_virtual_keyboard_manager_v1"];

/// Laid out as xkbcommon prints a keymap, which is what compositors send.
const USER_KEYMAP: &str = r#"xkb_keymap {
xkb_keycodes "user" {
	minimum = 8;
	maximum = 255;
	<AD01> = 24;
};

xkb_types "user" {
	include "complete"
};

xkb_compatibility "user" {
	include "complete"
};

xkb_symbols "user" {
	name[Group1]="user";
	key <AD01> { [ a ] };
};

};
"#;

/// `wl_keyboard.keymap`: the only event here that carries a descriptor.
fn send_user_keymap(client: &UnixStream, keyboard: u32) {
    let path = std::env::temp_dir().join(format!("whispy-user-keymap-{}", std::process::id()));
    std::fs::write(&path, format!("{USER_KEYMAP}\0")).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let words = [keyboard, 16 << 16, 1, USER_KEYMAP.len() as u32 + 1];
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_ne_bytes()).collect();
    let descriptors = [file.as_fd()];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut ancillary = SendAncillaryBuffer::new(&mut space);
    assert!(ancillary.push(SendAncillaryMessage::ScmRights(&descriptors)));
    sendmsg(
        client,
        &[IoSlice::new(&bytes)],
        &mut ancillary,
        SendFlags::empty(),
    )
    .unwrap();
}

/// One event on the wire: object, size and opcode, then the arguments.
fn event(client: &mut UnixStream, object: u32, opcode: u32, arguments: &[u8]) {
    let size = 8 + arguments.len() as u32;
    let mut bytes = object.to_ne_bytes().to_vec();
    bytes.extend((size << 16 | opcode).to_ne_bytes());
    bytes.extend(arguments);
    let _ = client.write_all(&bytes);
}

/// Serves one client until it leaves; what each virtual keyboard did, in order.
/// The keymaps' descriptors are dropped unread: `read` takes the bytes alone.
fn serve(mut client: UnixStream) -> Vec<Vec<Seen>> {
    let mut objects = HashMap::from([(1u32, Object::Display)]);
    let mut keyboards: Vec<(u32, Vec<Seen>)> = Vec::new();
    let mut header = [0u8; 8];
    while client.read_exact(&mut header).is_ok() {
        let word = |bytes: &[u8], index: usize| {
            u32::from_ne_bytes(bytes[4 * index..4 * index + 4].try_into().unwrap())
        };
        let (object, size_and_opcode) = (word(&header, 0), word(&header, 1));
        let mut body = vec![0u8; (size_and_opcode >> 16) as usize - 8];
        client.read_exact(&mut body).unwrap();
        let last = |body: &[u8]| word(body, body.len() / 4 - 1);
        match (objects[&object], size_and_opcode & 0xffff) {
            // sync: the callback is done, then its id is free again.
            (Object::Display, 0) => {
                let callback = word(&body, 0);
                event(&mut client, callback, 0, &0u32.to_ne_bytes());
                event(&mut client, 1, 1, &callback.to_ne_bytes());
            }
            (Object::Display, _) => {
                let registry = word(&body, 0);
                objects.insert(registry, Object::Registry);
                for (name, interface) in (0u32..).zip(GLOBALS) {
                    let mut arguments = name.to_ne_bytes().to_vec();
                    arguments.extend((interface.len() as u32 + 1).to_ne_bytes());
                    arguments.extend(interface.as_bytes());
                    arguments.push(0);
                    arguments.resize(arguments.len().next_multiple_of(4), 0);
                    arguments.extend(1u32.to_ne_bytes());
                    event(&mut client, registry, 0, &arguments);
                }
            }
            (Object::Registry, _) => {
                let bound = last(&body);
                if word(&body, 0) == 0 {
                    objects.insert(bound, Object::Seat);
                    // Capabilities: a keyboard.
                    event(&mut client, bound, 0, &2u32.to_ne_bytes());
                } else {
                    objects.insert(bound, Object::Manager);
                }
            }
            (Object::Seat, 1) => {
                let keyboard = word(&body, 0);
                objects.insert(keyboard, Object::Other);
                send_user_keymap(&client, keyboard);
            }
            (Object::Manager, 0) => {
                objects.insert(last(&body), Object::Keyboard);
                keyboards.push((last(&body), Vec::new()));
            }
            (Object::Keyboard, opcode) => {
                let seen = match opcode {
                    0 => Some(Seen::Keymap),
                    1 if word(&body, 2) == 1 => Some(Seen::Press),
                    _ => None,
                };
                let keyboard = keyboards.iter_mut().rev().find(|(id, _)| *id == object);
                keyboard.unwrap().1.extend(seen);
            }
            _ => {}
        }
    }
    keyboards.into_iter().map(|(_, seen)| seen).collect()
}

#[test]
fn the_keymap_never_changes_once_a_key_is_typed() {
    let path = std::env::temp_dir().join(format!("whispy-wayland-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).unwrap();
    std::env::set_var("WAYLAND_DISPLAY", &path);
    let compositor = std::thread::spawn(move || serve(listener.accept().unwrap().0));

    let many: String = ('!'..='~').collect();
    let text = format!("10 %, 125. À É 👏\n{many}");
    let typed = LinuxInserter::new(Session::Wayland).deliver(&text, Delivery::Paste);
    let keyboards = compositor.join().unwrap();
    std::fs::remove_file(&path).unwrap();

    assert_eq!(typed, Ok(()));
    let presses = keyboards.iter().flatten().filter(|s| **s == Seen::Press);
    assert_eq!(presses.count(), text.chars().count());
    for seen in keyboards.iter().filter(|seen| !seen.is_empty()) {
        assert_eq!(seen[0], Seen::Keymap);
        let keymaps = seen.iter().filter(|s| **s == Seen::Keymap).count();
        assert_eq!(keymaps, 1, "a keymap changed while typing");
    }
}
