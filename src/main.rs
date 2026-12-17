mod app;
mod platform;
mod shortcuts;
#[cfg(windows)]
mod ui;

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
