# ShortcutBuddy_R development guide

Build a keyboard-first shortcut reminder and clipboard manager. The [Java project](https://github.com/arturoiafrate/shortcutbuddy/tree/040c7a79feb7d81724d701bc58c4f0dd2fb79615) is the baseline for behavior and data migration.

## Feature development workflow

Follow these steps in order for every feature:

1. Analyze the feature. State the user's goal, the expected behavior and what is out of scope.
2. Define use cases and edge cases. For each case, describe the starting conditions, the user action or event, and the expected outcome.
3. Define the acceptance tests before designing the solution. Cover the main flow, failures and cancellation where applicable. Identify which checks need a real desktop.
4. Only then choose the architecture and write the code. Run the tests and record any checks that still need manual verification.

## Code and dependency rules

- Follow Clean Architecture: keep application rules independent of UI, storage and operating-system APIs. Use names that describe behavior and give each module a clear responsibility.
- Look for existing implementations before writing new code. Keep one implementation of each shared rule. Use a design pattern when it solves a specific problem; introduce an abstraction only when the callers share the same behavior.
- Prefer existing code or the Rust standard library when either meets the requirement. Before adding or updating a crate, check its maintenance status and enable only the features the application needs. Remove unused dependencies and update `Cargo.lock`.
- Run `cargo audit` against the resulting lockfile to check direct and transitive dependencies against known advisories. Do not introduce a dependency with a known vulnerability.

## Completing a feature

1. Record user-visible changes under `Unreleased` in `CHANGELOG.md`. Create the file with the first such change. Update `README.md` when features, prerequisites, installation or usage change.
2. Review the diff. Run the [development checks](#development-checks) and `cargo audit`. Verify every acceptance criterion, including required manual checks. An unperformed check is still open.
3. Once all required checks pass, commit the feature and its documentation together. Include only related changes. Push without asking for further confirmation, then verify CI for that commit.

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

**Current status:** M1 remains in progress. F1–F5 are implemented; overlay
search, tray lifecycle verification on Windows, and verification with the US
keyboard layout and mixed-DPI displays remain open. Do not mark M2 as started
until M1 is closed.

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
