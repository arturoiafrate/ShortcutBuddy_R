# ShortcutBuddy_R

ShortcutBuddy_R is a Windows-first Rust rewrite of [ShortcutBuddy](https://github.com/arturoiafrate/shortcutbuddy). Its goal is to show keyboard shortcuts for the active application and recall recent clipboard text without leaving the keyboard.

**Status:** M1 and M2 complete; M3 catalog work in progress.
The Windows executable
shows a Slint overlay with shortcuts for Chrome or Notepad, detected from the
foreground process. Other apps use a generic shortcut list. Hold Ctrl for
300 ms to show the overlay. It fills about 68% of the target monitor's usable
width and 70% of its usable height. Favorites appear first (up to five), then
the other shortcuts appear in a three-column grid. Use the arrow keys to select,
press Enter to send, or Esc to cancel. The overlay uses a subtle translucent
acrylic surface with soft shadows and a brighter glow around the selected
shortcut. It falls back to blur on Windows versions without Acrylic support.
The overlay uses Slint's OpenGL renderer for real window transparency and
requires an available OpenGL driver.
Enter closes the overlay, waits for Ctrl to be released, then sends the selected
shortcut only if the original window is still in the foreground. Releasing Ctrl
without using an arrow key or opening search closes the overlay.

Press Space in the visible overlay to show search; type to filter the current
app profile's shortcuts. Esc closes search and clears the filter; press Esc
again to cancel the overlay. Ctrl+Shift+F12 pauses the shortcut
reminder monitor without closing the app. Clipboard controls remain independent.
Use the tray menu to resume, pause, or exit. US keyboard-layout and mixed-DPI
behavior still require verification on a Windows desktop.
In a catalog overlay, F2 toggles the selected shortcut's favorite and updates
the favorites row. F3 starts a default-key restore; press Enter to confirm or
Esc to cancel.

Clipboard capture is off on first launch. Press **Ctrl+Shift+F11** or use the
tray menu to enable or disable it; that choice persists across restarts. The
tray menu can also pause and resume capture temporarily. ShortcutBuddy stores
text history locally in `%LOCALAPPDATA%\ShortcutBuddy\history.sqlite`, with
limits of 1 MiB per entry, 500 entries and 10 MiB total. History entries expire
30 days after their last copy; copying the same text again refreshes its age.
The database is local and unencrypted. ShortcutBuddy captures text only.

Open history from the tray or with **Ctrl+Shift+V**. This global shortcut is
reserved by ShortcutBuddy instead of being passed through as “paste as plain
text.” In the history window, type to search, use the arrows to select, **F2**
to pin or unpin an entry, Enter to paste into the app that opened the history,
Delete to remove an entry, and Esc to close. Pinned entries do not expire and
are protected from automatic eviction, but still count toward the history
limits. If pinned entries leave no room, new captures are ignored. If
ShortcutBuddy cannot safely restore that app's focus, the text stays in the
clipboard for a manual paste.
Press **Ctrl+Space** or **Arrow Up** from the first result to focus the search
bar. Both views show the selected item's full text in a preview panel that
slides in on the right.

Press **Tab** in the history window to switch between Clipboard and Snippet.
Snippets are stored in the same local, unencrypted database, but do not expire
and are not affected by clipboard capture being off. Search matches the title,
text and tags. Select a snippet with the arrows and press **Enter** to paste it
to the app that opened the manager. Use **Insert** or **+ Nuovo snippet** to add
one, **F2** or **Modifica** to edit it, and **Delete** or **Elimina** to request
deletion; press Enter to confirm or Esc to cancel. A snippet requires a title
and text. Text is limited to 1 MiB. Add comma-separated hashtags, up to 32 tags
of 64 bytes each.

Choose **Modifica catalogo** from the tray menu to edit application profiles
and shortcuts. A profile is matched by a unique executable file name (for
example, `myapp.exe`). Select a profile or shortcut, edit its fields, and use
**Press keys…** to record a combination. Press Esc to cancel key recording.
Catalog profiles and their default shortcuts can be edited; default profiles
and shortcuts cannot be deleted. Deleting a custom profile or shortcut requires
confirming the delete action a second time. The shortcut reminder pauses while
the editor is open and resumes on close if it was active before.

The Java catalog is seeded automatically in ShortcutBuddy's database from the
pinned Java project defaults (17 applications and 526 shortcuts). Personal
Java database changes are not imported.

ShortcutBuddy shows the original Java splash image while it starts. The
original logo is used for the Windows executable, tray and application
windows. Both assets are bundled under `resources/assets`.

## Build on Windows

Install [stable Rust](https://rustup.rs/) with the MSVC toolchain and the Visual Studio C++ Build Tools, including a Windows SDK. From the repository root, run:

```powershell
cargo run --locked
```

Debug builds keep the console for diagnostics. To create a Windows executable
without a console window, run `cargo build --release --locked` and launch
`target\release\shortcutbuddy-r.exe`.

The shortcut monitor starts active. Ctrl itself is not swallowed. Clipboard
contents are not read while capture is disabled or paused.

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
