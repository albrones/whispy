//! Whispy V2, the app: hold the trigger key to dictate, release to insert.
//!
//! - [`machine`]: the dictation state machine, pure.
//! - [`controller`]: runs it against a microphone, the pipeline and an inserter (ports).
//! - [`app`]: the start-up both platforms share, around their adapters.
//! - [`mac`]: the macOS adapters behind those ports, and the menu bar.
//! - [`linux`]: the Linux adapters (X11 key, typing, tray icon, notifications).
//! - [`microphone`]: the default input device through cpal, both platforms.
//! - [`control`]: the local socket that drives V2 and keeps it single.
//! - [`correction`]: « Correct this word… »: what is selected, and its replacement in place.
//! - [`dictionary_file`]: the user's corrections on disk.
//! - [`feedback`]: the indicator and alert sound, behind a port.
//! - [`i18n`]: the interface in French or English, from `i18n/*.json`.
//! - [`keys`]: the trigger keys, their presets and names, for both platforms.
//! - [`journal`] and [`log`]: what V2 records about its dictations and itself.
//! - [`lost`]: the clips of lost dictations, kept private and bounded for the bench.
//! - [`update`]: checks for a newer release and installs it from the menu.

pub mod app;
pub mod control;
pub mod controller;
pub mod correction;
pub mod dictionary_file;
pub mod feedback;
pub mod i18n;
pub mod journal;
pub mod keys;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod log;
pub mod lost;
#[cfg(target_os = "macos")]
pub mod mac;
pub mod machine;
pub mod menu_logic;
pub mod menu_model;
pub mod microphone;
pub mod pill_geometry;
pub mod resample;
pub mod settings;
pub mod theme;
pub mod title_anim;
pub mod trigger_key;
pub mod update;
