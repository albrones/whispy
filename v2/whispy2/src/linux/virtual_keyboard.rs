//! Types a text through a Wayland virtual keyboard
//! (`zwp_virtual_keyboard_v1`: Hyprland, sway).
//!
//! The rule that matters: **a keyboard's keymap is sent once, before its first
//! key, and never changes** ([`batches`]). An input method (fcitx5, which
//! Omarchy starts by default) grabs the keyboard and reads the keys with the
//! keymap the compositor hands it, and Hyprland hands it one only when the
//! keyboard changes, not when the keymap of the same keyboard does
//! (`CInputMethodKeyboardGrabV2::sendKeyboardData`). enigo adds each character
//! the layout lacks to the keymap while it types: on a French layout, digits,
//! `.`, `%`, emojis and some capitals then vanished, without an error.
//!
//! So the keymap is ours, whatever the user's layout: one key per distinct
//! character, on one level. The characters take the keys that print something
//! on a real keyboard, because some apps give the others a meaning of their
//! own. A text with more distinct characters than those keys goes on with a
//! new virtual keyboard.
//!
//! The compositor confirms it handled the keys, never that an app took them.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::AsFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_keyboard::{KeyState, KeymapFormat};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{delegate_noop, Connection, Dispatch, QueueHandle};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};

/// Linux key codes (`input-event-codes.h`). These three keep their real key.
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
/// In the keymap, never pressed: see [`keymap`].
const KEY_LEFTSHIFT: u32 = 42;

/// The other keys that print a character on a real keyboard: the digits row,
/// the three letter rows, and the key next to the left Shift.
fn printing_keys() -> impl Iterator<Item = u32> {
    (2..=13)
        .chain(16..=27)
        .chain(30..=41)
        .chain(43..=53)
        .chain([86])
}

/// XKB counts key codes from 8.
const XKB_OFFSET: u32 = 8;

/// How long a keyboard stays the current one after its last key. An X11 app
/// (XWayland) asks for the keymap when it gets to the first key: had another
/// keyboard taken over by then, it would read these keys with the wrong keymap.
/// 20 ms was too short under Hyprland, 50 ms was enough.
const SETTLE: Duration = Duration::from_millis(100);

/// What one virtual keyboard types: its keymap, then the keys, in order.
#[derive(Debug, PartialEq, Eq)]
pub struct Batch {
    pub keymap: String,
    pub keys: Vec<u32>,
}

/// `text` as keyboards and their keys. Line breaks are Return, tabs are Tab; a
/// carriage return and the other control characters type nothing.
pub fn batches(text: &str) -> Vec<Batch> {
    let mut batches = Vec::new();
    let mut assigned: Vec<(char, u32)> = Vec::new();
    let mut free = printing_keys();
    let mut keys = Vec::new();
    for c in text.chars() {
        let key = match c {
            '\n' => KEY_ENTER,
            '\t' => KEY_TAB,
            ' ' => KEY_SPACE,
            c if c.is_control() => continue,
            c => match assigned.iter().find(|(known, _)| *known == c) {
                Some((_, key)) => *key,
                None => {
                    let key = free.next().unwrap_or_else(|| {
                        batches.push(Batch {
                            keymap: keymap(&assigned),
                            keys: std::mem::take(&mut keys),
                        });
                        assigned.clear();
                        free = printing_keys();
                        free.next().expect("there are printing keys")
                    });
                    assigned.push((c, key));
                    key
                }
            },
        };
        keys.push(key);
    }
    if !keys.is_empty() {
        batches.push(Batch {
            keymap: keymap(&assigned),
            keys,
        });
    }
    batches
}

/// The XKB keymap with `assigned` and the three keys every keyboard has.
///
/// It names a modifier, Shift, for XWayland's sake: `xkbcomp` leaves the
/// compatibility section out of a keymap without one, and the X server then
/// drops the whole keymap for its default, a US keyboard (« 10 % » arrives as
/// `12 3`, with `wtype` as well).
fn keymap(assigned: &[(char, u32)]) -> String {
    let named = [
        (KEY_TAB, "Tab".to_string()),
        (KEY_ENTER, "Return".to_string()),
        (KEY_SPACE, "space".to_string()),
        (KEY_LEFTSHIFT, "Shift_L".to_string()),
    ];
    let characters = assigned
        .iter()
        .map(|(c, key)| (*key, format!("U{:04X}", u32::from(*c))));
    let (mut codes, mut symbols) = (String::new(), String::new());
    for (key, symbol) in named.into_iter().chain(characters) {
        codes += &format!("<K{key}> = {};\n", key + XKB_OFFSET);
        symbols += &format!("key <K{key}> {{ [ {symbol} ] }};\n");
    }
    format!(
        "xkb_keymap {{\n\
         xkb_keycodes \"whispy\" {{\nminimum = 8;\nmaximum = 255;\n{codes}}};\n\
         xkb_types \"whispy\" {{ include \"complete\" }};\n\
         xkb_compatibility \"whispy\" {{ include \"complete\" }};\n\
         xkb_symbols \"whispy\" {{\n{symbols}\
         modifier_map Shift {{ <K{KEY_LEFTSHIFT}> }};\n}};\n\
         }};\n"
    )
}

/// No event of the protocol matters here: a refusal is a connection error.
struct Typist;

impl Dispatch<WlRegistry, GlobalListContents> for Typist {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Typist: ignore WlSeat);
delegate_noop!(Typist: ZwpVirtualKeyboardManagerV1);
delegate_noop!(Typist: ZwpVirtualKeyboardV1);

/// Types `text` into the focused window. `Ok` says that the compositor handled
/// every key, not that an app wrote them.
pub fn type_text(text: &str) -> Result<(), String> {
    let connection = Connection::connect_to_env().map_err(|error| error.to_string())?;
    let (globals, mut queue) =
        registry_queue_init::<Typist>(&connection).map_err(|error| error.to_string())?;
    let handle = queue.handle();
    let seat: WlSeat = globals
        .bind(&handle, 1..=1, ())
        .map_err(|error| format!("seat: {error}"))?;
    let manager: ZwpVirtualKeyboardManagerV1 = globals
        .bind(&handle, 1..=1, ())
        .map_err(|error| format!("virtual keyboard: {error}"))?;

    let started = Instant::now();
    let now = || u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
    for batch in batches(text) {
        let keyboard = manager.create_virtual_keyboard(&seat, &handle, ());
        let (file, size) = shared(&batch.keymap)
            .map_err(|error| format!("the keymap could not be written: {error}"))?;
        keyboard.keymap(KeymapFormat::XkbV1.into(), file.as_fd(), size);
        keyboard.modifiers(0, 0, 0, 0);
        for key in batch.keys {
            keyboard.key(now(), key, KeyState::Pressed.into());
            keyboard.key(now(), key, KeyState::Released.into());
            // One key at a time: the compositor is never flooded, and an error
            // stops the text where it happens.
            queue
                .roundtrip(&mut Typist)
                .map_err(|error| error.to_string())?;
        }
        std::thread::sleep(SETTLE);
        keyboard.destroy();
    }
    queue
        .roundtrip(&mut Typist)
        .map(drop)
        .map_err(|error| error.to_string())
}

/// `keymap` in a file without a name, for the compositor to map: its content
/// (the characters of the dictation) goes away with the last descriptor.
fn shared(keymap: &str) -> std::io::Result<(File, u32)> {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let path = dir.join(format!(
        "whispy-keymap-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    fs::remove_file(&path)?;
    file.write_all(keymap.as_bytes())?;
    file.write_all(&[0])?;
    let size = u32::try_from(keymap.len() + 1).map_err(std::io::Error::other)?;
    Ok((file, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text `batches` types, read back with each keyboard's own keymap.
    fn read_back(batches: &[Batch]) -> String {
        let mut text = String::new();
        for batch in batches {
            for key in &batch.keys {
                let line = format!("key <K{key}> {{ [ ");
                let symbol = batch.keymap.split(&line).nth(1).expect("the key is mapped");
                text.push(match symbol.split(' ').next().unwrap() {
                    "Return" => '\n',
                    "Tab" => '\t',
                    "space" => ' ',
                    code => char::from_u32(u32::from_str_radix(&code[1..], 16).unwrap()).unwrap(),
                });
            }
        }
        text
    }

    #[test]
    fn every_character_is_in_the_keymap_sent_before_the_first_key() {
        let text = "Réunion à 14 h 30, 10 % de plus.\n\tÀ É Ç € 👏";
        let batches = batches(text);
        assert_eq!(batches.len(), 1);
        assert_eq!(read_back(&batches), text);
    }

    #[test]
    fn the_keymap_has_a_shift_so_that_xwayland_reads_it() {
        let batches = batches("a");
        assert!(batches[0].keymap.contains("modifier_map Shift"));
        assert!(!batches[0].keys.contains(&KEY_LEFTSHIFT));
    }

    #[test]
    fn a_character_keeps_its_key() {
        let batches = batches("abba");
        assert_eq!(batches[0].keys, [2, 3, 3, 2]);
    }

    #[test]
    fn too_many_characters_for_one_keyboard_take_another() {
        let text: String = ('!'..='~').chain('À'..='ÿ').collect();
        let batches = batches(&text);
        assert!(batches.len() > 1);
        assert_eq!(read_back(&batches), text);
        let most = printing_keys().count();
        for batch in &batches {
            assert!(batch.keymap.matches("[ U").count() <= most);
            assert!(batch.keys.iter().all(|key| key + XKB_OFFSET <= 255));
        }
    }

    #[test]
    fn control_characters_type_nothing() {
        assert_eq!(read_back(&batches("a\r\n\u{7}b")), "a\nb");
        assert_eq!(batches("\r"), []);
    }
}
