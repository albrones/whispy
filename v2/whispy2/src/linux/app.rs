//! The Linux composition root: the shared start-up ([`crate::app`]) with the
//! typing inserter; the trigger key under X11, the compositor's binding
//! (through the control socket) under Wayland; the tray icon under X11.
//!
//! The main thread only waits for Quit (the icon's menu). No port is opened:
//! the control socket is the only way in.

use std::sync::mpsc;

use super::inserter::LinuxInserter;
use super::notify;
use super::session::Session;
use super::surface::Surface;
use super::{tray, x11_trigger};
use crate::app::{self, Platform};
use crate::controller::{Input, Source};
use crate::log;
use crate::menu_model::Alert;
use crate::settings::Settings;
use crate::update::Updater;

pub fn run() {
    let session = Session::current();
    let boot = app::boot(&Platform {
        started: format!(", Linux, {} session", session.name()),
        settings_line,
        fixed_trigger: true,
    });

    // The icon first: the controller's feedback and status go through it.
    let (quit, quit_requested) = mpsc::channel::<()>();
    let updater = Updater::new();
    let tray = match session {
        Session::X11 => match tray::spawn(
            quit.clone(),
            updater.clone(),
            boot.settings.clone(),
            boot.settings_path.clone(),
        ) {
            Ok(handle) => Some(handle),
            Err(reason) => {
                log::line(&format!(
                    "tray icon unavailable ({reason}); running with notifications only"
                ));
                notify::post(&Alert::tray_unavailable(&reason));
                None
            }
        },
        Session::Wayland | Session::None => None,
    };
    let surface = Surface::new(tray);
    let status_surface = surface.clone();
    let update_surface = surface.clone();
    let menu_surface = surface.clone();
    updater.set_on_change(move |row| update_surface.update_row(row));

    let controller = boot.start(
        LinuxInserter::new(session),
        surface,
        notify::post,
        move |status| status_surface.status(status),
        &updater,
    );
    let inputs = controller.inputs.clone();
    menu_surface.connect(inputs.clone());

    match session {
        Session::X11 => {
            let forward = inputs.clone();
            let lost = inputs.clone();
            let listening = x11_trigger::listen(
                move |event| {
                    let _ = forward.send(Input::Event(event, Source::Fn));
                },
                move |message| {
                    log::line(&message);
                    let _ = lost.send(Input::Alert(Alert::trigger_key_unavailable(&message)));
                },
            );
            if let Err(message) = listening {
                log::line(&message);
                let _ = inputs.send(Input::Alert(Alert::trigger_key_unavailable(&message)));
            }
        }
        Session::Wayland => log::line(
            "Wayland: no key is listened to; the compositor's key binding drives the control socket",
        ),
        Session::None => log::line(
            "no graphical session: no key is listened to and text cannot be typed; the control socket still answers",
        ),
    }

    updater.start_daily();
    app::spawn_housekeeping(inputs, || None);

    // Only the icon's Quit ends the wait (`quit` stays alive here, so it never
    // disconnects); SIGTERM from `systemd` ends the process directly, and the
    // next start replaces the socket nobody answers on.
    let _ = quit_requested.recv();
    log::line("quit requested");
    drop(quit);
    drop(boot.control);
    controller.stop();
    std::process::exit(0);
}

fn settings_line(settings: &Settings) -> String {
    format!(
        "settings: trigger_mode={}, type_while_speaking={}, clean_text={} (Linux types the text; the trigger key is {} under X11)",
        settings.trigger_mode.as_config(),
        settings.type_while_speaking,
        settings.clean_text,
        x11_trigger::TRIGGER_NAME,
    )
}
