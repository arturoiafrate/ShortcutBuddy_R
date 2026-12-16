# ShortcutBuddy_R development guide

Build a keyboard-first shortcut reminder and clipboard manager. The [Java project](https://github.com/arturoiafrate/shortcutbuddy/tree/040c7a79feb7d81724d701bc58c4f0dd2fb79615) is the baseline for behavior and data migration.

## Architecture

Use one Cargo binary crate and one process. Introduce each module when its first feature needs it. Evaluate Slint in M1; introduce SQLite through `rusqlite` in M2.

| Module | Responsibility |
| --- | --- |
| `app` | Coordinate overlay sessions, capture the original destination and handle user actions. |
| `shortcuts` | Manage profiles, combinations, search, favorites and usage. Keep a profile ID separate from its platform-specific application identifiers. |
| `clipboard` | Apply capture, retention and deduplication rules. Keep snippet folders separate from acquired clipboard history. |
| `platform/windows` | Own Win32 handles, tray integration, global input, clipboard notifications, focus detection and command delivery. |
| `storage` | Own SQLite queries, schema migrations and import of legacy data. |
| `ui` | Present Slint views and send user actions to `app`. Keep SQL and native input calls out of views. |

Keep the shortcut and clipboard rules independent of Slint, SQLite and Win32. Add platform adapters only for capabilities that the target desktop supports.

## Behavioral requirements

- Capture the destination before showing the overlay. Account for focus moving to the overlay itself. Cancel delivery if the destination disappears or the user switches applications. Cover this rule with a test.
- Keep clipboard capture optional. Never write clipboard or snippet contents to logs. Ignore self-generated clipboard updates when restoring a history item.
- Open the legacy database read-only. Import into a separate database in a transaction. Repeat imports without duplicating records. Import clipboard history only with explicit user consent.
- Use synthetic data for tests. Keep personal databases, snippet files and logs out of Git.

## Roadmap

| Milestone | Deliverable | Acceptance criteria |
| --- | --- | --- |
| M0 — Repository | Minimal Rust executable, README, this guide, license and Windows CI. | A clean checkout builds and passes the checks below. Local `main` and GitHub `main` match. |
| M1 — Windows reminder | Tray, foreground detection, Slint overlay, a small catalog and keyboard navigation. Hold Ctrl for a preview; support release, search, arrows, Enter and Escape. | Ordinary Ctrl+C works. The chosen command reaches the original window or is cancelled. Check IT/US layouts and mixed-DPI displays on Windows before adopting Slint for the editors. |
| M2 — Clipboard alpha | Optional text capture, SQLite history, search, restore, byte and entry limits, deduplication, pause and deletion. | Restore a saved item after restart without duplicating it. No captures occur while paused and no clipboard text appears in logs. |
| M3 — Catalog and migration | Presets, app and shortcut editors, favorites, usage ranking, default key restoration and legacy import. | Import a fixture with modified presets, custom apps, preferences, favorites and counters. Retry without duplicates; interrupt without partial changes. The Java database remains usable. |
| M4 — Stable Windows release | Existing snippet folders, settings, Italian and English UI, configurable hotkeys, notifications, update checks and Windows distribution. | On a clean machine without Rust, install the app, import a profile and complete the main flows by keyboard. Compare overlay latency, idle CPU and resident memory with Java. |
| M5 — Second platform | Implement one macOS or Linux desktop adapter on available test hardware. | Document tested clipboard, hotkey, foreground detection and input capabilities. Allow manual profile selection or read-only shortcut lookup when native capabilities are unavailable. |

After M2, prioritize pinned items, expiration and profile export based on daily use. Images, sync and plugins are outside the first Windows release.

## Development checks

Run these commands from the repository root:

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
```

Test domain rules without a desktop session. Use temporary databases for migration tests. Verify focus, global shortcuts and DPI behavior on a real Windows desktop.
