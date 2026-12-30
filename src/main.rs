#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![recursion_limit = "512"]

#[cfg(any(windows, test))]
mod ai;
mod app;
#[cfg(windows)]
mod buddybar_script;
#[cfg(any(windows, test))]
mod clipboard;
#[cfg(any(windows, test))]
mod command;
#[cfg(any(windows, test))]
mod crypto;
#[cfg(any(windows, test))]
mod fs_search;
mod full_backup;
#[cfg(any(windows, test))]
mod history_cache;
#[cfg(any(windows, test))]
mod home_assistant;
#[cfg(any(windows, test))]
mod icons;
#[cfg(any(windows, test))]
mod images;
#[cfg(any(windows, test))]
mod lang;
mod perf;
mod platform;
#[cfg(any(windows, test))]
mod processes;
#[cfg(any(windows, test))]
mod quick_actions;
#[cfg(any(windows, test))]
mod script_dialogs;
mod script_editor;
#[cfg(windows)]
mod script_files;
mod script_highlight;
#[cfg(any(windows, test))]
mod script_storage;
#[cfg(any(windows, test))]
mod search;
#[cfg(any(windows, test))]
mod settings;
mod shortcuts;
#[cfg(any(windows, test))]
mod snippet_transfer;
#[cfg(any(windows, test))]
mod snippets;
#[cfg(any(windows, test))]
mod storage;
mod text_expansion;
#[cfg(windows)]
mod ui;
#[cfg(any(windows, test))]
mod update;
#[cfg(any(windows, test))]
mod writer;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--buddybar-script-worker"))
    {
        return buddybar_script::run_worker().into();
    }
    if let Err(error) = platform::windows::run() {
        eprintln!("ShortcutBuddy Windows input monitor failed: {error}");
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn main() {
    eprintln!("ShortcutBuddy's desktop input adapter is available on Windows only.");
}
