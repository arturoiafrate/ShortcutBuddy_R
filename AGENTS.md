# ShortcutBuddy_R development guide

Build a keyboard-first shortcut reminder and clipboard manager. The [Java project](https://github.com/arturoiafrate/shortcutbuddy/tree/040c7a79feb7d81724d701bc58c4f0dd2fb79615) is the baseline for behavior and default catalog data.

## Feature development workflow

Follow these steps in order for every feature:

1. Analyze the feature. State the user's goal, the expected behavior and what is out of scope.
2. Define use cases and edge cases. For each case, describe the starting conditions, the user action or event, and the expected outcome.
3. Define the acceptance tests before designing the solution. Cover the main flow, failures and cancellation where applicable. Identify which checks need a real desktop.
4. Only then choose the architecture and write the code. Run the tests and record any checks that still need manual verification.

Use a dedicated branch for each feature and keep `main` stable. Start from the latest `main`, merge the feature after its checks pass, and use a pull request when useful for review and CI. A pull request is optional for solo work; do not create separate branches for small changes within the same feature.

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
| `storage` | Own SQLite queries, schema migrations and default catalog seeding. |
| `ui` | Present Slint views and send user actions to `app`. Keep SQL and native input calls out of views. |

Keep the shortcut and clipboard rules independent of Slint, SQLite and Win32. Add platform adapters only for capabilities that the target desktop supports.

## Behavioral requirements

- Capture the destination before showing the overlay. Account for focus moving to the overlay itself. Cancel delivery if the destination disappears or the user switches applications. Cover this rule with a test.
- Keep clipboard capture optional. Never write clipboard or snippet contents to logs. Ignore self-generated clipboard updates when restoring a history item. Capture images only when no text is present and keep per-image byte and pixel limits; restore them without logging pixels or bytes.
- Seed the shipped catalog from the pinned Java defaults. Seed only missing databases; preserve later local changes.
- Use synthetic data for tests. Keep personal databases, snippet files and logs out of Git.

## Debug driver

Debug builds only expose a headless loopback HTTP/JSON driver (`--debug`,
compiled under `debug_assertions` from `src/platform/windows/debug.rs`). It
tests every keyboard feature without touching the user's desktop. Simulated
foreground windows, virtual modifier state, an in-memory clipboard and
recorded deliveries replace only the OS boundary in `platform/windows`;
`--real-io` swaps in the real foreground window, `SendInput` and the system
clipboard with a temporary visible target window.

- The driver never writes `%LOCALAPPDATA%\ShortcutBuddy`. Its database
  defaults to `%TEMP%\ShortcutBuddyDebug` and accepts `--data-dir <path>`.
- It installs no hooks or tray icon and keeps Slint windows hidden through
  `ui::set_headless`.
- Commands are documented in `README.md`. Key/typing commands go through the
  same `process_key_event`, history/catalog handlers, search query updates
  and Slint key dispatch used by the real keyboard flow.
- Keep debug-only behaviour behind `#[cfg(debug_assertions)]` and preserve the
  normal Windows path unchanged.

After changing keyboard behaviour, build and run the acceptance script:

```powershell
cargo build --locked
powershell -ExecutionPolicy Bypass -File scripts\debug-smoke.ps1
```

`--real-io` briefly steals focus and overwrites the clipboard, so run it
deliberately or pass `-SkipRealIo`. Manual checks on a real desktop remain
required for the physical `WH_KEYBOARD_LL` hook, foreground detection for
arbitrary executables, tray interaction, mixed DPI, visual rendering and copying
and pasting images with third-party applications.

## Roadmap

| Milestone | Deliverable | Acceptance criteria |
| --- | --- | --- |
| M0 — Repository | Minimal Rust executable, README, this guide, license and Windows CI. | A clean checkout builds and passes the checks below. Local `main` and GitHub `main` match. |
| M1 — Windows reminder | Tray, foreground detection, Slint overlay, a small catalog and keyboard navigation. Hold Ctrl for a preview; support release, search, arrows, Enter and Escape. | Ordinary Ctrl+C works. The chosen command reaches the original window or is cancelled. Check IT/US layouts and mixed-DPI displays on Windows before adopting Slint for the editors. |
| M2 — Clipboard alpha | Optional text capture, SQLite history, search, restore, byte and entry limits, deduplication, pause and deletion. | Restore a saved item after restart without duplicating it. No captures occur while paused and no clipboard text appears in logs. |
| M3 — Catalog | Java default presets, app and shortcut editors, favorites, usage ranking and default key restoration. | First launch seeds the pinned Java catalog without duplicates. Profile lookup uses the foreground executable; custom local edits persist across restart. |
| M4 — Stable Windows release | Existing snippet folders, settings, Italian and English UI, configurable hotkeys, notifications, update checks and Windows distribution. | On a clean machine without Rust, install the app, import a profile and complete the main flows by keyboard. Compare overlay latency, idle CPU and resident memory with Java. |
| M5 — Second platform | Implement one macOS or Linux desktop adapter on available test hardware. | Document tested clipboard, hotkey, foreground detection and input capabilities. Allow manual profile selection or read-only shortcut lookup when native capabilities are unavailable. |

**Current status:** M1, M2 and M3 are complete. The remaining M1 desktop
checks (US keyboard layout and mixed-DPI behavior) were verified on Windows.
M3 includes the Java catalog, favorites, usage ranking, default-key restoration,
and profile and shortcut editors. M4 is in progress; configurable hotkeys and
Italian/English UI are already implemented. The first distribution step is a
portable Windows ZIP; installer and uninstaller behavior remain out of scope
for that step.

Clipboard pins and expiration are complete. Clipboard image snapshots are also
implemented: PNG is stored encrypted at rest and restored as registered `PNG`
plus a 24-bit `CF_DIB` fallback, with the same limits, pin and exclusion rules
as text. Profile export/import is deferred. File lists, sync and plugins are
outside the first Windows release.

**Buddybar in progress:** Continue on `feature/command-bar-mock`; do not
merge into `main` until the user confirms the feature is complete. The current
UI follows `prototypes/ui-prototype.html`; README.md documents its behavior
and remaining desktop acceptance checks. Keep subsequent Buddybar changes on
the same branch. Shell is an opt-in Buddybar action: `> command` shows output
inline; `.shell command` opens the selected terminal. The debug driver
simulates both routes without starting processes, including in `--real-io`.
Script is an independent opt-in action: `.exec name "two words"` filters saved
scripts and runs one in a separate Boa worker, passing quoted arguments as
separate strings. The debug driver records simulated script invocations without
starting the worker. Settings include a usage popup and a line-numbered editor
with indentation shortcuts; Slint's plain TextInput has no syntax coloring.
Text expansion is also available through `:` with built-in date/time commands,
encrypted personal expansions and configurable formats. Its settings row has
an enable switch and disclosure control. The default Ctrl+\ shortcut supports
the Italian keyboard keycode; Buddybar activates before focusing search so
typing stays in its field. These behaviors were tried on the user's Windows
desktop. Keep remaining Buddybar desktop checks in README.md open and do not
merge into `main` without an explicit request.

## Development checks

Run these commands from the repository root:

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
```

Test domain rules without a desktop session. Use temporary databases for migration tests. Verify focus, global shortcuts and DPI behavior on a real Windows desktop.
