# ShortcutBuddy_R

ShortcutBuddy_R is a Windows-first Rust rewrite of [ShortcutBuddy](https://github.com/arturoiafrate/shortcutbuddy). Its goal is to show keyboard shortcuts for the active application and recall recent clipboard text without leaving the keyboard.

**Status:** early development (M1 F1). The Windows executable monitors global
keyboard input and tracks a Ctrl-hold preview session. The visual overlay,
shortcut catalog and command delivery are not implemented yet; use the Java
application for those features today.

## Build on Windows

Install [stable Rust](https://rustup.rs/) with the MSVC toolchain and the Visual Studio C++ Build Tools, including a Windows SDK. From the repository root, run:

```powershell
cargo run --locked
```

The input monitor stays active until you press **Ctrl+Shift+F12**. It does not
swallow Ctrl or inspect clipboard contents. It logs session state to the
terminal for development; it does not yet show an overlay.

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
