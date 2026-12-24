//! Puts the text where the user is: enigo's XTest under X11, a virtual keyboard
//! of our own under Wayland ([`virtual_keyboard`]: Hyprland, sway).
//!
//! The text is always typed, as the cadrage chose: « Copy to clipboard » is a
//! macOS paste and is not honoured here. The clipboard is touched, through
//! `wl-copy` (Wayland) or `xclip` / `xsel` (X11), the tools V1 uses, only by the
//! watchdog's [`Delivery::Clipboard`] and when the text cannot be typed: GNOME
//! and KDE offer no virtual keyboard to a Wayland client, so there the text is
//! left on the clipboard and the user is told to paste it ([`or_copied`]).
//!
//! One session, one way in: under Wayland, going through XWayland's `DISPLAY`
//! as well would type the text twice, so enigo is built with X11 alone.
//!
//! Neither way says whether an app took the keys.

use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use enigo::{Direction, Enigo, Key, Keyboard, Settings};

use super::session::Session;
use super::virtual_keyboard;
use crate::controller::{InsertError, Inserter};
use crate::i18n::{fill, tr, Text};
use crate::log;
use crate::machine::Delivery;

pub struct LinuxInserter {
    session: Session,
}

impl LinuxInserter {
    pub fn new(session: Session) -> LinuxInserter {
        LinuxInserter { session }
    }
}

impl Inserter for LinuxInserter {
    fn deliver(&mut self, text: &str, delivery: Delivery) -> Result<(), InsertError> {
        if delivery == Delivery::Clipboard {
            return Ok(copy(self.session, text)?);
        }
        or_copied(self.type_text(text), || copy(self.session, text))
    }
}

/// What a delivery that should have typed ends as: a text that could not be
/// typed goes to the clipboard, and the error says where it is.
fn or_copied(
    typed: Result<(), String>,
    copy: impl FnOnce() -> Result<(), String>,
) -> Result<(), InsertError> {
    let Err(reason) = typed else { return Ok(()) };
    log::line(&reason);
    match copy() {
        Ok(()) => Err(InsertError::OnClipboard(
            tr(Text::InsertOnClipboard).to_string(),
        )),
        Err(detail) => Err(InsertError::CannotType(fill(
            Text::InsertNeitherTypedNorCopied,
            &[("detail", &detail)],
        ))),
    }
}

impl LinuxInserter {
    fn type_text(&self, text: &str) -> Result<(), String> {
        match self.session {
            Session::Wayland => virtual_keyboard::type_text(text),
            Session::X11 | Session::None => type_with_xtest(text),
        }
        .map_err(|error| {
            format!(
                "the text could not be typed ({}: {error})",
                self.session.name()
            )
        })
    }
}

fn type_with_xtest(text: &str) -> Result<(), String> {
    // A fresh connection per delivery: enigo's is not `Send`, and an X server
    // restarted since the last one is picked up.
    let mut enigo = Enigo::new(&Settings::default()).map_err(|error| error.to_string())?;
    for key in keys(text) {
        enigo
            .key(key, Direction::Click)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The X11 keys that type `text`: a line break is Return, a tab is Tab, any other
/// character its own key (enigo maps it to a free keycode when the layout lacks it).
pub fn keys(text: &str) -> impl Iterator<Item = Key> + '_ {
    text.chars().filter(|c| *c != '\r').map(|c| match c {
        '\n' => Key::Return,
        '\t' => Key::Tab,
        other => Key::Unicode(other),
    })
}

/// The clipboard commands to try for `session`, in order.
pub fn copy_commands(session: Session) -> &'static [&'static [&'static str]] {
    match session {
        Session::Wayland => &[&["wl-copy"]],
        Session::X11 | Session::None => &[
            &["xclip", "-selection", "clipboard"],
            &["xsel", "--clipboard", "--input"],
        ],
    }
}

/// How long a clipboard tool may take to set the selection.
const COPY_TIMEOUT: Duration = Duration::from_secs(3);

fn exit_within(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => return None,
        }
    }
}

/// A failed tool's last words, else its exit status. Only read once it failed:
/// on success, the process that holds the selection keeps the pipe open.
fn why_it_failed(tool: &str, status: ExitStatus, child: &mut Child) -> String {
    let mut words = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut words);
    }
    match words.lines().rfind(|line| !line.trim().is_empty()) {
        Some(line) => format!("{tool}: {}", line.trim()),
        None => format!("{tool}: {status}"),
    }
}

fn copy(session: Session, text: &str) -> Result<(), String> {
    let mut last_error = String::new();
    for command in copy_commands(session) {
        let child = Command::new(command[0])
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(error) => {
                last_error = format!("{}: {error}", command[0]);
                continue;
            }
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        // The tool holds the selection in a process of its own and exits at
        // once: only then is the text there to paste.
        match exit_within(&mut child, COPY_TIMEOUT) {
            Some(status) if status.success() => return Ok(()),
            Some(status) => last_error = why_it_failed(command[0], status, &mut child),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                last_error = format!("{}: no answer", command[0]);
            }
        }
    }
    Err(format!(
        "the text could not be put on the clipboard ({last_error})"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_character_is_one_key_and_line_breaks_are_return() {
        let keys: Vec<Key> = keys("é 3\r\n\t").collect();
        assert_eq!(
            keys,
            [
                Key::Unicode('é'),
                Key::Unicode(' '),
                Key::Unicode('3'),
                Key::Return,
                Key::Tab
            ]
        );
    }

    #[test]
    fn a_text_that_cannot_be_typed_is_copied_and_said() {
        let refused = || Err("no Wayland input connection".to_string());
        assert_eq!(
            or_copied(Ok(()), || panic!("typed: nothing to copy")),
            Ok(())
        );
        let Err(InsertError::OnClipboard(message)) = or_copied(refused(), || Ok(())) else {
            panic!("the text is on the clipboard");
        };
        assert!(message.contains("Ctrl+V"), "{message}");
        let Err(InsertError::CannotType(message)) =
            or_copied(refused(), || Err("wl-copy: not found".to_string()))
        else {
            panic!("the text is nowhere");
        };
        assert!(message.contains("wl-copy: not found") && message.contains("whispy2 send last"));
    }

    #[test]
    fn a_failed_clipboard_tool_says_why() {
        let run = |script: &str| {
            let mut child = Command::new("sh")
                .args(["-c", script])
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let status = child.wait().unwrap();
            why_it_failed("wl-copy", status, &mut child)
        };
        assert_eq!(
            run("echo 'This seat has no keyboard' >&2; exit 1"),
            "wl-copy: This seat has no keyboard"
        );
        assert_eq!(run("exit 1"), "wl-copy: exit status: 1");
    }

    #[test]
    fn a_clipboard_tool_that_hangs_is_given_up() {
        let mut quick = Command::new("true").spawn().unwrap();
        assert!(exit_within(&mut quick, Duration::from_secs(5))
            .unwrap()
            .success());
        let mut stuck = Command::new("sleep").arg("30").spawn().unwrap();
        assert!(exit_within(&mut stuck, Duration::from_millis(50)).is_none());
        stuck.kill().unwrap();
        stuck.wait().unwrap();
    }

    #[test]
    fn the_clipboard_tool_follows_the_session() {
        assert_eq!(copy_commands(Session::Wayland)[0][0], "wl-copy");
        assert_eq!(copy_commands(Session::X11)[0][0], "xclip");
    }
}
