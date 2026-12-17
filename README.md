# ShortcutBuddy_R

ShortcutBuddy_R is a Windows-first Rust rewrite of [ShortcutBuddy](https://github.com/arturoiafrate/shortcutbuddy). Its goal is to show keyboard shortcuts for the active application and recall recent clipboard text without leaving the keyboard.

**Status:** M1 complete (F1–F6 implemented); M2 is next. The Windows executable
shows a Slint overlay with shortcuts for Chrome or Notepad, detected from the
foreground process. Other apps use a generic shortcut list. Hold Ctrl for
300 ms, use the arrow keys to select, press Enter to send, or Esc to cancel.
Enter closes the overlay, waits for Ctrl to be released, then sends the selected
shortcut only if the original window is still in the foreground. Releasing Ctrl
without using an arrow key closes the overlay.

Press Space in the visible overlay to search the current app profile; release
Ctrl and type to filter its shortcuts. Ctrl+Shift+F12 pauses the monitor without
closing the app. Use the tray menu to resume, pause, or exit. US keyboard-layout
and mixed-DPI verification remain deferred until before adopting Slint for the
editors. M2 — clipboard alpha — has not started.

## Build on Windows

Install [stable Rust](https://rustup.rs/) with the MSVC toolchain and the Visual Studio C++ Build Tools, including a Windows SDK. From the repository root, run:

```powershell
cargo run --locked
```

The input monitor starts active. Ctrl itself is not swallowed, and clipboard
contents are not inspected.

For the same checks as CI, see [Development checks in AGENTS.md](AGENTS.md#development-checks).

Before completing a feature, check `Cargo.lock` against the RustSec advisory database.
Install the audit tool once, then run the check from the repository root:

```powershell
cargo install cargo-audit --locked
cargo audit
```

The check needs access to the advisory database. If the database cannot be fetched, the audit is incomplete.

## Project scope

Windows is the first target. The design reserves platform-specific code for native desktop integration. macOS and Linux support are planned after the Windows release.

See [AGENTS.md](AGENTS.md) for the architecture, roadmap and milestone acceptance criteria. The project uses the [MIT license](LICENSE).
