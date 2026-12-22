//! What the user sees under Linux: the tray icon when there is one (X11), and
//! notifications for alerts in every session.

use std::sync::mpsc::Sender;

use ksni::blocking::Handle;

use super::notify;
use super::tray::WhispyTray;
use crate::controller::{Input, Status};
use crate::feedback::{Feedback, Phase};
use crate::menu_model::Alert;
use crate::update::Row;

/// A handle on the icon, if it started. Cloned into the controller (feedback)
/// and the status callback.
#[derive(Clone, Default)]
pub struct Surface {
    tray: Option<Handle<WhispyTray>>,
}

impl Surface {
    pub fn new(tray: Option<Handle<WhispyTray>>) -> Surface {
        Surface { tray }
    }

    /// The status the icon's menu and tooltip draw their line from
    /// ([`Status::line`]), in the language in force when they are drawn.
    pub fn status(&self, status: &Status) {
        if let Some(tray) = &self.tray {
            let status = status.clone();
            tray.update(|tray| tray.status = Some(status));
        }
    }
}

impl Surface {
    /// The controller has started: a setting changed in the icon's menu
    /// reaches it, one changed before included.
    pub fn connect(&self, inputs: Sender<Input>) {
        if let Some(tray) = &self.tray {
            tray.update(|tray| {
                tray.inputs = Some(inputs);
                tray.tell_settings();
            });
        }
    }

    /// The update row in the icon's menu.
    pub fn update_row(&self, row: &Row) {
        if let Some(tray) = &self.tray {
            let row = row.clone();
            tray.update(|tray| tray.update = row);
        }
    }
}

impl Feedback for Surface {
    fn show(&mut self, phase: Phase) {
        if let Some(tray) = &self.tray {
            tray.update(|tray| tray.listening = phase == Phase::Recording);
        }
    }

    fn level(&mut self, _level: f32) {}

    fn alert(&mut self, alert: Alert) {
        notify::post(&alert);
    }
}
