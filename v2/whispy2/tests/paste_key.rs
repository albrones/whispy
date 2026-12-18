//! The ⌘V key in the layouts macOS ships. Text Input Sources abort off the
//! main thread, where libtest runs its tests: this file has its own `main`.
//!
//!     cargo test -p whispy2 --test paste_key

#[cfg(target_os = "macos")]
fn main() {
    use whispy2::mac::paste_key::{key, layout_key, watch};
    /// kVK_ANSI_V, and kVK_ANSI_Period: where Dvorak puts « v ».
    const ANSI_V: u16 = 9;
    const ANSI_PERIOD: u16 = 47;
    for (layout, expected) in [
        ("com.apple.keylayout.US", ANSI_V),
        ("com.apple.keylayout.French", ANSI_V),
        ("com.apple.keylayout.Dvorak", ANSI_PERIOD),
        // Dvorak, but QWERTY while Command is held.
        ("com.apple.keylayout.DVORAK-QWERTYCMD", ANSI_V),
    ] {
        assert_eq!(layout_key(layout), Some(expected), "{layout}");
        println!("{layout}: ⌘V on key {expected} ... ok");
    }
    // What the app does at launch: the layout in use is read, and switches watched.
    watch(objc2::MainThreadMarker::new().expect("main runs on the main thread"));
    println!("layout in use: ⌘V on key {} ... ok", key());
}

#[cfg(not(target_os = "macos"))]
fn main() {}
