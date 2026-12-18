//! The trigger keys, in one place for both platforms: macOS virtual keycodes,
//! the presets the menu offers, and the name each key is shown by.
//!
//! The config file stores the trigger as a keycode (`null` for Fn, V1's
//! default); every label the user sees goes through [`label`].

use crate::i18n::{tr, Text};

/// Fn / Globe, what the unset `trigger` means.
pub const FN_KEYCODE: i64 = 63;

/// V1's `TRIGGER_PRESETS`, in the order of its menu: what the Trigger submenu offers.
pub const PRESETS: [(Text, i64); 4] = [
    (Text::KeyFn, FN_KEYCODE),
    (Text::KeyRightCommand, 54),
    (Text::KeyRightOption, 61),
    (Text::KeyF13, 105),
];

/// Whether `keycode` is one of the [`PRESETS`].
pub fn is_preset(keycode: i64) -> bool {
    PRESETS.iter().any(|&(_, preset)| preset == keycode)
}

/// V1's `_trigger_label`: the preset's label, in the language in force, when
/// one matches; else V1's `keycode_to_name` for a hand-edited config: a
/// readable name, or `keyNN`.
pub fn label(keycode: i64) -> String {
    if let Some(&(text, _)) = PRESETS.iter().find(|&&(_, preset)| preset == keycode) {
        return tr(text).to_string();
    }
    match NAMES.iter().find(|&&(code, _)| code == keycode) {
        Some((_, name)) => (*name).to_string(),
        None => format!("key{keycode}"),
    }
}

/// V1's `_KEYCODE_TO_NAME` table (`hardware/event_decode.py`).
const NAMES: [(i64, &str); 95] = [
    (0, "a"),
    (1, "s"),
    (2, "d"),
    (3, "f"),
    (4, "h"),
    (5, "g"),
    (6, "z"),
    (7, "x"),
    (8, "c"),
    (9, "v"),
    (11, "b"),
    (12, "q"),
    (13, "w"),
    (14, "e"),
    (15, "r"),
    (16, "y"),
    (17, "t"),
    (18, "1"),
    (19, "2"),
    (20, "3"),
    (21, "4"),
    (22, "6"),
    (23, "5"),
    (24, "="),
    (25, "9"),
    (26, "7"),
    (27, "-"),
    (28, "8"),
    (29, "0"),
    (30, "]"),
    (31, "o"),
    (32, "u"),
    (33, "["),
    (34, "i"),
    (35, "p"),
    (36, "enter"),
    (37, "l"),
    (38, "j"),
    (39, "'"),
    (40, "k"),
    (41, ";"),
    (42, "\\"),
    (43, ","),
    (44, "/"),
    (45, "n"),
    (46, "m"),
    (47, "."),
    (48, "tab"),
    (49, "space"),
    (50, "`"),
    (51, "backspace"),
    (53, "escape"),
    (54, "right_command"),
    (55, "command"),
    (56, "shift"),
    (57, "caps_lock"),
    (58, "option"),
    (59, "control"),
    (60, "right_shift"),
    (61, "right_option"),
    (62, "right_control"),
    (63, "fn"),
    (64, "f17"),
    (72, "volume_up"),
    (73, "volume_down"),
    (74, "mute"),
    (79, "f18"),
    (80, "f19"),
    (90, "f20"),
    (96, "f5"),
    (97, "f6"),
    (98, "f7"),
    (99, "f3"),
    (100, "f8"),
    (101, "f9"),
    (103, "f11"),
    (105, "f13"),
    (106, "f16"),
    (107, "f14"),
    (109, "f10"),
    (111, "f12"),
    (113, "f15"),
    (114, "help"),
    (115, "home"),
    (116, "page_up"),
    (117, "delete"),
    (118, "f4"),
    (119, "end"),
    (120, "f2"),
    (121, "page_down"),
    (122, "f1"),
    (123, "left"),
    (124, "right"),
    (125, "down"),
    (126, "up"),
];


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_shows_its_label_and_another_key_its_name() {
        assert_eq!(label(FN_KEYCODE), "Fn");
        assert_eq!(label(54), "Right Command");
        assert_eq!(label(105), "F13");
        assert_eq!(label(107), "f14");
        assert_eq!(label(250), "key250");
    }

    #[test]
    fn presets_follow_v1s_menu_order() {
        let keycodes: Vec<i64> = PRESETS.iter().map(|&(_, keycode)| keycode).collect();
        assert_eq!(keycodes, [FN_KEYCODE, 54, 61, 105]);
        assert!(is_preset(61));
        assert!(!is_preset(7));
    }

    #[test]
    fn each_keycode_has_one_name() {
        for (i, (code, _)) in NAMES.iter().enumerate() {
            assert!(
                NAMES[i + 1..].iter().all(|(other, _)| other != code),
                "keycode {code} named twice"
            );
        }
    }
}
