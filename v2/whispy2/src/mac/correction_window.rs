//! « Correct this word… »: the small window. It shows the word selected in the
//! app in front and takes the version to write; without a selection it takes both.
//!
//! It is a panel that takes the keyboard without activating Whispy: the app
//! the word is in stays the active one, with its selection, and has the
//! keyboard back as soon as the panel is put away. What waits for that app
//! (reading the selection, replacing it) runs on a thread of its own.

use std::cell::RefCell;
use std::thread;

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSFloatingWindowLevel, NSFont, NSMenu,
    NSMenuItem, NSPanel, NSTextField, NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};

use super::desktop::{self, MacDesktop};
use super::{inserter, menu_bar};
use crate::correction::{self, Desktop, Failure, Selection};
use crate::i18n::{tr, Text};

const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 178.0;
const MARGIN: f64 = 20.0;
const LABEL_WIDTH: f64 = 110.0;
const FIELD_HEIGHT: f64 = 24.0;
const BUTTON_WIDTH: f64 = 100.0;

/// The word being corrected and the app it is selected in.
struct Origin {
    pid: i32,
    selection: Selection,
}

struct Window {
    panel: Retained<NSPanel>,
    heard: Retained<NSTextField>,
    written: Retained<NSTextField>,
    message: Retained<NSTextField>,
    save: Retained<NSButton>,
    cancel: Retained<NSButton>,
    /// The buttons' target; AppKit holds it weakly.
    _target: Retained<Target>,
    origin: Option<Origin>,
}

enum State {
    Closed,
    /// The selection is being read.
    Opening,
    Open(Window),
    /// Put away while the word is being replaced.
    Replacing(Window),
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State::Closed) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; Target adds no ivars.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "Whispy2CorrectionTarget"]
    struct Target;

    impl Target {
        // SAFETY: the signature matches an AppKit action, `- (void)save:(id)sender`.
        #[unsafe(method(save:))]
        fn save(&self, _sender: &AnyObject) {
            save();
        }

        // SAFETY: the signature matches an AppKit action, `- (void)cancel:(id)sender`.
        #[unsafe(method(cancel:))]
        fn cancel(&self, _sender: &AnyObject) {
            close();
        }
    }
);

/// Opens the window on what is selected in the app in front, or brings back
/// the one already open.
pub fn open(mtm: MainThreadMarker) {
    let is_closed = STATE.with(|state| match &*state.borrow() {
        State::Closed => true,
        State::Open(window) => {
            window.panel.makeKeyAndOrderFront(None);
            false
        }
        State::Opening | State::Replacing(_) => false,
    });
    if !is_closed {
        return;
    }
    install_edit_menu(mtm);
    let Some(pid) = desktop::front_pid().filter(|_| inserter::may_press_keys()) else {
        let message = (!inserter::may_press_keys()).then_some(Text::CorrectNotAllowed);
        show(mtm, None, message);
        return;
    };
    STATE.with(|state| *state.borrow_mut() = State::Opening);
    thread::spawn(move || {
        let selection = MacDesktop::new(pid)
            .selection()
            .and_then(|raw| Selection::of(&raw));
        on_main(move |mtm| {
            show(
                mtm,
                selection.map(|selection| Origin { pid, selection }),
                None,
            )
        });
    });
}

fn show(mtm: MainThreadMarker, origin: Option<Origin>, message: Option<Text>) {
    let window = Window::build(mtm, origin);
    window.say(message.map_or("", tr));
    window.panel.center();
    window.panel.makeKeyAndOrderFront(None);
    let first = if window.origin.is_some() {
        &window.written
    } else {
        &window.heard
    };
    window.panel.makeFirstResponder(Some(first));
    STATE.with(|state| *state.borrow_mut() = State::Open(window));
}

/// Keeps the correction, then replaces the selected word if there is one.
fn save() {
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        let State::Open(window) = &*state else {
            return;
        };
        let text = |field: &NSTextField| field.stringValue().to_string().trim().to_string();
        let (heard, written) = (text(&window.heard), text(&window.written));
        if heard.is_empty() || written.is_empty() || heard == written {
            window.say(tr(Text::CorrectIncomplete));
            return;
        }
        if let Err(error) = menu_bar::add_correction(&heard, &written) {
            window.say(&error);
            return;
        }
        window.panel.orderOut(None);
        let State::Open(mut window) = std::mem::replace(&mut *state, State::Closed) else {
            return;
        };
        let Some(origin) = window.origin.take() else {
            return;
        };
        *state = State::Replacing(window);
        thread::spawn(move || {
            let mut desktop = MacDesktop::new(origin.pid);
            let replaced = correction::replace(&mut desktop, &origin.selection, &written);
            // The clipboard is back before the window says anything.
            drop(desktop);
            on_main(move |_| finish(replaced));
        });
    });
}

/// After the replacement: nothing to say, or the window back with why the word
/// is still there. The correction is kept either way.
fn finish(replaced: Result<(), Failure>) {
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        let State::Replacing(window) = std::mem::replace(&mut *state, State::Closed) else {
            return;
        };
        let Err(failure) = replaced else {
            return;
        };
        window.say(tr(match failure {
            Failure::NotAllowed => Text::CorrectSavedNotAllowed,
            Failure::NotReplaced => Text::CorrectNotReplaced,
        }));
        window.written.setEditable(false);
        window.save.setHidden(true);
        window
            .cancel
            .setTitle(&NSString::from_str(tr(Text::CorrectClose)));
        window.panel.makeKeyAndOrderFront(None);
        *state = State::Open(window);
    });
}

fn close() {
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        if let State::Open(window) = &*state {
            window.panel.orderOut(None);
            *state = State::Closed;
        }
    });
}

impl Window {
    fn build(mtm: MainThreadMarker, origin: Option<Origin>) -> Window {
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect(0.0, 0.0, WIDTH, HEIGHT),
            NSWindowStyleMask::Titled | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: the panel is owned by `Window`; AppKit must not release it on close.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setTitle(&NSString::from_str(tr(Text::CorrectTitle)));
        panel.setLevel(NSFloatingWindowLevel);
        panel.setHidesOnDeactivate(false);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        // SAFETY: plain allocation and `init` of an NSObject subclass.
        let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };

        let content = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, WIDTH, HEIGHT));
        let row = |text: Text, value: &str, y: f64| {
            let label = NSTextField::labelWithString(&NSString::from_str(tr(text)), mtm);
            label.setFrame(rect(MARGIN, y, LABEL_WIDTH, FIELD_HEIGHT - 4.0));
            content.addSubview(&label);
            let field = NSTextField::textFieldWithString(&NSString::from_str(value), mtm);
            let x = MARGIN + LABEL_WIDTH;
            field.setFrame(rect(x, y, WIDTH - MARGIN - x, FIELD_HEIGHT));
            content.addSubview(&field);
            field
        };
        let word = origin
            .as_ref()
            .map_or("", |origin| origin.selection.heard.as_str());
        let heard = row(Text::CorrectHeard, word, HEIGHT - 44.0);
        // The selected word is shown, not edited: it is the one replaced.
        heard.setEditable(origin.is_none());
        let written = row(Text::CorrectWritten, "", HEIGHT - 78.0);

        let message = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        message.setFrame(rect(MARGIN, 52.0, WIDTH - 2.0 * MARGIN, 44.0));
        message.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        message.setTextColor(Some(&NSColor::secondaryLabelColor()));
        content.addSubview(&message);

        let button = |text: Text, action, key: &str, x: f64| {
            let target: &AnyObject = &target;
            // SAFETY: Target implements both actions and `Window` keeps it alive.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(tr(text)),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            button.setFrame(rect(x, 12.0, BUTTON_WIDTH, 32.0));
            button.setKeyEquivalent(&NSString::from_str(key));
            content.addSubview(&button);
            button
        };
        let right = WIDTH - MARGIN - BUTTON_WIDTH;
        let save = button(Text::CorrectSave, sel!(save:), "\r", right);
        let cancel = button(
            Text::CorrectCancel,
            sel!(cancel:),
            "\u{1b}",
            right - BUTTON_WIDTH - 8.0,
        );
        panel.setContentView(Some(&content));
        Window {
            panel,
            heard,
            written,
            message,
            save,
            cancel,
            _target: target,
            origin,
        }
    }

    fn say(&self, message: &str) {
        self.message.setStringValue(&NSString::from_str(message));
    }
}

/// ⌘X, ⌘C, ⌘V, ⌘A and ⌘Z in the fields come from an Edit menu, which a menu bar
/// app does not have. It is never on screen. Pasting is also how a dictation
/// lands in the field.
fn install_edit_menu(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    if app.mainMenu().is_some() {
        return;
    }
    let item = |title: &str, action, key: &str| {
        // SAFETY: standard AppKit actions, sent to the field being edited.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                action,
                &NSString::from_str(key),
            )
        }
    };
    let edit = NSMenu::new(mtm);
    edit.addItem(&item("Undo", Some(sel!(undo:)), "z"));
    edit.addItem(&item("Cut", Some(sel!(cut:)), "x"));
    edit.addItem(&item("Copy", Some(sel!(copy:)), "c"));
    edit.addItem(&item("Paste", Some(sel!(paste:)), "v"));
    edit.addItem(&item("Select All", Some(sel!(selectAll:)), "a"));
    let holder = item("Edit", None, "");
    holder.setSubmenu(Some(&edit));
    let main = NSMenu::new(mtm);
    main.addItem(&holder);
    app.setMainMenu(Some(&main));
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn on_main(work: impl FnOnce(MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
        work(mtm);
    });
}
