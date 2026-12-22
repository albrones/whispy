//! The macOS composition root: the shared start-up ([`crate::app`]) with the
//! macOS adapters (event tap, paste inserter, pill, menu bar), and the AppKit
//! loop on the main thread.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use whispy_core::Dictionary;

use crate::app::{self, Platform};
use crate::control::{self, Control};
use crate::controller::{Controller, Input, Source};
use crate::dictionary_file;
use crate::log;
use crate::mac::{
    inserter::PasteInserter, menu_bar, notify, paste_key, pill::PillFeedback, trigger_tap,
};
use crate::menu_model::Alert;
use crate::settings::Settings;
use crate::update::Updater;

pub fn run() {
    let boot = app::boot(&Platform {
        started: String::new(),
        settings_line,
        fixed_trigger: false,
    });
    let mtm = MainThreadMarker::new().expect("whispy2 must start on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    // A menu bar app: no Dock icon, no main window.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    notify::request_authorization();
    paste_key::watch(mtm);
    let updater = Updater::new();
    let controller = boot.start(
        PasteInserter::new(),
        PillFeedback,
        notify::post,
        |status| menu_bar::show(status.clone()),
        &updater,
    );
    let inputs = controller.inputs.clone();
    let dictionary_path = dictionary_file::default_path();
    let dictionary = dictionary_path
        .as_deref()
        .map_or(Ok(Dictionary::default()), dictionary_file::load)
        .unwrap_or_else(|error| {
            log::line(&format!("no correction is made: {error}"));
            Dictionary::default()
        });
    let _ = inputs.send(Input::Dictionary(dictionary.clone()));
    let initial_keycode = boot.settings.trigger.keycode;
    // Quit must free the models before `exit`: see `Controller::stop`.
    let running: Rc<RefCell<Option<Controller>>> = Rc::new(RefCell::new(Some(controller)));
    let to_stop = Rc::clone(&running);
    let control: Rc<RefCell<Option<Control>>> = Rc::new(RefCell::new(boot.control));
    let socket_to_remove = Rc::clone(&control);

    let forward = inputs.clone();
    let trigger = trigger_tap::install(initial_keycode, move |event| {
        let _ = forward.send(Input::Event(event, Source::Fn));
    });
    let tap_health = match &trigger {
        Ok(trigger) => Some(trigger.health.clone()),
        Err(error) => {
            log::line(error);
            let _ = inputs.send(Input::Alert(Alert::missing_permission(
                "input_monitoring",
                error,
            )));
            None
        }
    };

    menu_bar::install(
        mtm,
        menu_bar::Handles {
            settings: Rc::new(RefCell::new(boot.settings)),
            settings_path: boot.settings_path,
            dictionary: RefCell::new(dictionary),
            dictionary_path,
            trigger_key: trigger.as_ref().ok().map(|tap| tap.key.clone()),
            inputs: inputs.clone(),
            socket: control::default_path(),
            updater: updater.clone(),
        },
        move || {
            // `terminate:` exits without running destructors: remove the socket here.
            drop(socket_to_remove.borrow_mut().take());
            if let Some(controller) = to_stop.borrow_mut().take() {
                controller.stop();
            }
        },
    );

    // After the menu exists: the first check's row lands in it.
    updater.set_on_change(|_| menu_bar::refresh());
    updater.start_daily();

    app::spawn_housekeeping(inputs, move || {
        tap_health.as_ref().and_then(|health| health.revive())
    });

    app.run();
    // `terminate:` exits inside `run`; this only runs if the loop ever returns.
    drop(trigger);
    drop(control.borrow_mut().take());
    let still_running = running.borrow_mut().take();
    if let Some(controller) = still_running {
        controller.stop();
    }
}

fn settings_line(settings: &Settings) -> String {
    format!(
        "settings: copy_to_clipboard={}, trigger_mode={}, trigger={}, type_while_speaking={}, clean_text={}",
        settings.copy_to_clipboard,
        settings.trigger_mode.as_config(),
        crate::keys::label(settings.trigger.keycode),
        settings.type_while_speaking,
        settings.clean_text,
    )
}
