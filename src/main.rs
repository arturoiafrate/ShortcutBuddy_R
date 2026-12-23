#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![recursion_limit = "256"]

mod app;
#[cfg(any(windows, test))]
mod clipboard;
#[cfg(any(windows, test))]
mod crypto;
#[cfg(any(windows, test))]
mod history_cache;
#[cfg(any(windows, test))]
mod icons;
#[cfg(any(windows, test))]
mod images;
#[cfg(any(windows, test))]
mod lang;
mod platform;
#[cfg(any(windows, test))]
mod quick_actions;
#[cfg(any(windows, test))]
mod settings;
mod shortcuts;
#[cfg(any(windows, test))]
mod snippet_transfer;
#[cfg(any(windows, test))]
mod snippets;
#[cfg(any(windows, test))]
mod storage;
#[cfg(windows)]
mod ui;
#[cfg(any(windows, test))]
mod update;
#[cfg(any(windows, test))]
mod writer;

#[cfg(windows)]
fn main() {
    if let Err(error) = platform::windows::run() {
        eprintln!("ShortcutBuddy Windows input monitor failed: {error}");
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("ShortcutBuddy's desktop input adapter is available on Windows only.");
}
