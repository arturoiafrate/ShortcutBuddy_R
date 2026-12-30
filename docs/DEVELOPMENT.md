# Sviluppo, test e release

Per architettura, roadmap e regole di contribuzione vedi [AGENTS.md](../AGENTS.md).

## Build, checks and release

Install stable Rust with the MSVC toolchain and Visual Studio C++ Build Tools (including the Windows SDK), then run from the repository root:

```powershell
cargo run --locked
cargo build --release --locked
```

Run the development checks used by CI:

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
```

Before a feature is complete, check `Cargo.lock` against the RustSec advisory database:

```powershell
cargo install cargo-audit --locked
cargo audit
```

The audit needs access to the advisory database; if it cannot fetch it, the audit is incomplete. Dependency policy and the feature workflow are in [AGENTS.md](../AGENTS.md).

Pushing a `v*` tag (for example `v1.3.0`) starts the GitHub Actions Windows release workflow. It builds the release executable, packages a portable Windows x64 ZIP containing `shortcutbuddy-r.exe`, `README.md` and `sample-script.md`, and publishes it on GitHub Releases. It does not install the app or delete user data. `main` pushes also run the Windows CI workflow; documentation-only changes are skipped by CI.

## Debug driver

Debug builds expose a headless HTTP/JSON driver for testing without touching the real desktop or personal data. Release builds do not include it.

- `--debug` enables the driver. The database defaults to `%TEMP%\ShortcutBuddyDebug`, or the directory passed with `--data-dir <path>`; the personal `%LOCALAPPDATA%\ShortcutBuddy` database is never touched. The listening port is written to `<data-dir>\debug-port.txt`.
- `--real-io` keeps the same commands but swaps in the real foreground window, `SendInput` and the Windows clipboard through a small visible target window that briefly takes focus. It overwrites the clipboard and needs an interactive desktop; use it deliberately.
- `--lang it|en|auto` overrides the UI language for the session. `auto` (or no flag) resolves the saved preference against the Windows display language, as in a normal start.
- Debug mode installs no keyboard or clipboard hooks, shows no tray icon, and keeps Slint windows hidden. Script invocations are recorded with parsed arguments and do not start the Boa worker. It drives the same key handling, history/catalog handlers, search updates and Slint key dispatch as the real keyboard flow.

`GET http://127.0.0.1:<port>/state` returns a JSON snapshot of internal state and view models (`runtime`, `overlay`, `history`, `catalog_editor`, `settings`, `debug`). `POST /command` accepts a JSON object with `cmd`:

| `cmd` | Fields | Effect |
| --- | --- | --- |
| `state` | — | Return the snapshot. |
| `key` | `key`, optional `action` = `down`/`up`/`tap` | Inject a key (`Ctrl`, `Shift`, `Tab`, `Enter`, `Esc`, `F2`, `F3`, `F11`, `F12`, arrows, letters, digits, symbols) into the hook and UI path. |
| `type` | `text`, optional `field` | Type literal text into the active search or focused Slint field. |
| `focus` | `field` | Focus an editor field (`snippet-title`, `snippet-content`, `snippet-tags`, `clipboard-content`, `app-name`, `display-name`, `filter`/`shortcut-filter`, `profile-filter`, `description`), or `script-source` for the script editor. |
| `foreground` | `exe` or `id` | Create or switch to a simulated destination (or the real target with `--real-io`). |
| `close-window` | optional `id` | Destroy the destination, as when the user closes it. |
| `clipboard-set` | `text`, or `image` (`width`, `height`, optional `seed`, `header_only`, `dib_only`) | Simulate an external copy through normal capture rules. `image` stages a synthetic PNG; `header_only` skips encoding for size-cap checks; `dib_only` writes only `CF_DIB` in `--real-io`. |
| `clipboard-get` | — | Read the simulated (or real) clipboard and report `text`, `kind` (`text`/`image`/`empty`) and image metadata (`width`, `height`, `bytes`). |
| `open-buddybar` | — | Open Buddybar using synthetic app entries in simulated mode. |
| `buddybar-query` | `text` | Update Buddybar's clipboard, snippet, app, catalog, Shell, Script, AI, Home Assistant, file-search and `:` text-expansion results. |
| `buddybar-select` | `index` | Execute the selected simulated result. |
| `buddybar-close` | — | Close Buddybar. |
| `notification-show` | `text` | Show a simulated script notification. |
| `notification-click` | — | Click the current script notification. |
| `notification-viewer-copy` / `notification-viewer-close` / `notification-viewer-cancel` | — | Copy, close or cancel the notification viewer. |
| `background-complete` | optional `text`, `exit_code` | Complete the latest simulated background script job. |
| `ai-respond` | optional `index`, or `error`; or `title`, `answer` | Resolve a simulated AI request with an answer or error. |
| `wait` | `ms` | Let real timers (preview delay, 10 ms delivery) run. |
| `target-reset` | — | Clear the `--real-io` target log. |
| `quit` | — | Exit the app cleanly. |

The `action` command takes `name`, optional `index`, `text`, `text2` and `text3`. Available actions:

- **General and settings**: `toggle-capture`, `capture-pause`, `capture-resume`, `pause-monitor`, `resume-monitor`, `open-history`, `open-buddybar`, `open-catalog-editor`, `open-settings`, `settings-set-delay`, `settings-set-scale`, `settings-set-animations` (`index` 0 on, 1 off, 2 Windows), `settings-set-theme` (`index` 0 Windows, 1 light, 2 dark), `settings-set-accent` (`index` 0 Windows, 1 blue, 2 indigo, 3 violet, 4 green, 5 orange, 6 pink), `settings-set-language` (`index` 0 auto, 1 Italian, 2 English), `settings-tab`, `settings-toggle-capture`, `settings-toggle-images`, `settings-toggle-auto-update`, `settings-check-updates`, `settings-open-releases`, `settings-open-github`, `settings-open-linkedin`, `settings-open-script-examples`, `settings-open-folder`, `settings-close`, `settings-retention-step`, `settings-max-entries-step`, `settings-max-history-step`, `settings-start-record`, `settings-record-key` (`text` key token, `text2` = `down`/`up`), `settings-confirm-limit`, `settings-cancel-limit`, `settings-pick-shortcut-window`, `settings-pick-clipboard-window`, `settings-finish-window-pick` (`index` simulated window id), `settings-cancel-window-pick`, `settings-add-shortcut-exclusion`, `settings-remove-shortcut-exclusion`, `settings-add-clipboard-exclusion`, `settings-remove-clipboard-exclusion`.
- **Buddybar**: `open-buddybar`, `buddybar-query`, `buddybar-select`, `buddybar-close`, `settings-toggle-buddybar`, `settings-toggle-buddybar-mode` (`index` 0 compact, 1 expanded), `settings-toggle-buddybar-content`, `settings-toggle-buddybar-apps`, `settings-toggle-buddybar-close`.
- **Shell**: `settings-toggle-buddybar-shell`, `settings-set-buddybar-shell-terminal` (`index` 0 PowerShell, 1 CMD, 2 WSL), `settings-set-buddybar-shell-prefix` (`index` 0 inline, 1 terminal, `text` prefix), `buddybar-shell-unavailable` (`index` 1 fail, 0 restore).
- **Kill processes**: `settings-toggle-buddybar-kill`, `settings-set-kill-prefix` (`text`).
- **Home Assistant**: `settings-toggle-buddybar-ha`, `settings-set-ha-prefix`, `settings-set-ha-url-internal`, `settings-set-ha-url-external`, `settings-set-ha-token`, `settings-remove-ha-token`, `settings-toggle-buddybar-ha-keep-open`, `settings-test-ha-connection`, `buddybar-ha-network-fail` (`index` 1 fail, 0 restore). Simulated `.ha` actions are recorded in `debug.ha_actions`.
- **Scripts**: `settings-toggle-buddybar-scripts`, `settings-set-buddybar-script-prefix`, `settings-new-script`, `settings-edit-script` (`index`), `settings-save-script` (`text` name, `text2` source, `text3` alias), `settings-cancel-script`, `settings-delete-script` (`index`), `settings-confirm-script-delete`, `settings-cancel-script-delete`, `settings-edit-script-alias` (`index`), `settings-save-script-alias` (`text`), `settings-cancel-script-alias`, `settings-revoke-script-permissions` (`index`), `settings-open-script-examples`.
- **Script consent**: `buddybar-script-add-folder` (`text` path), `buddybar-script-remove-folder` (`index`), `buddybar-script-approve` (optional `text` path), `buddybar-script-refuse`.
- **Text expansion**: `settings-toggle-expansion`, `settings-set-expansion-date-format` (`index` 0 short, 1 ISO, 2 long), `settings-set-expansion-time-format` (`index` 0 24-hour, 1 12-hour), `settings-new-expansion`, `settings-edit-expansion` (`index`), `settings-save-expansion` (`text` name, `text2` content), `settings-cancel-expansion`, `settings-delete-expansion` (`index`), `settings-confirm-expansion-delete`, `settings-cancel-expansion-delete`.
- **AI**: `settings-toggle-buddybar-ai`, `settings-set-ai-provider` (`index`), `settings-set-ai-prefix`, `settings-set-ai-model`, `settings-set-ai-key`, `settings-remove-ai-key`. Use the `ai-respond` command to answer or fail a simulated request.
- **Web search**: `settings-toggle-buddybar-web-search`, `settings-set-web-search-engine` (`index`), `settings-set-web-search-prefix` (`index` 0 default, 1 quick).
- **File search**: `settings-toggle-buddybar-file-search`, `settings-set-file-search-backend` (`index`), `settings-set-file-search-prefix`, `settings-add-file-search-root` (`text`), `settings-remove-file-search-root` (`index`).
- **History, snippets and quick actions**: `history-mode-clipboard`, `history-mode-snippet`, `snippet-new`, `snippet-save`, `snippet-edit` (`index`), `snippet-delete` (`index`), `snippet-delete-confirm`, `snippet-delete-cancel`, `snippet-editor-cancel`, `clipboard-edit`, `clipboard-save`, `clipboard-cancel`, `history-pin`, `history-close`, `history-up`, `history-down`, `quick-primary`, `quick-menu-toggle`, `quick-menu-execute`, `quick-menu-up`, `quick-menu-down`, `quick-menu-close`.
- **Catalog editor**: `editor-select-profile`, `editor-select-shortcut`, `editor-filter`, `editor-filter-profile`, `editor-new-profile`, `editor-edit-profile`, `editor-save-profile`, `editor-delete-profile`, `editor-confirm-delete-profile`, `editor-cancel-delete-profile`, `editor-new-shortcut`, `editor-save-shortcut`, `editor-delete-shortcut`, `editor-confirm-delete-shortcut`, `editor-cancel-delete-shortcut`, `editor-restore-keys`, `editor-start-capture`, `editor-close`, `editor-close-panel`, `editor-toggle-favorite-selected`, `editor-toggle-favorite` (`index`), `editor-escape`, `editor-f2`, `editor-upload-icon`, `editor-extract-icon`, `editor-reset-icon`, `editor-set-app-name`, `editor-set-display-name`, `editor-set-description`, `editor-cancel-profile`.

Each `/command` waits for queued database writes and applies their results before responding, so snapshots stay deterministic despite the background writer.

In simulated mode, shortcut deliveries and pastes are recorded in `debug.delivered`; foreground windows are virtual and the clipboard lives in memory. Quick actions that open links or compose email are recorded in `debug.opened`; external applications are never launched. Buddybar Shell records terminal launches in `debug.shell_launches` and simulates inline results in `debug.inline_shell_runs`; it does not start commands even in `--real-io`. Simulated mode uses synthetic data for script effects, notifications and update checks.

After changing keyboard behavior, build and run the acceptance script:

```powershell
cargo build --locked
powershell -ExecutionPolicy Bypass -File scripts\debug-smoke.ps1
```

It drives simulated mode end to end (overlay, search, catalog favorites/reset, clipboard text and image capture, editing and paste, snippets, settings and persistence, hotkeys, pause/resume, text expansion, file search, Kill processes, Home Assistant, scripts, exclusions and English UI across restarts) and then the opt-in `--real-io` checks (real foreground activation, `SendInput`, system clipboard and paste into the debug target window). Pass `-SkipRealIo` to avoid the temporary focus change, or `-SkipSimulated` to run only real-I/O checks.

### Performance measurements

`scripts\perf-measure.ps1` runs the release executable on a temporary data directory with `SHORTCUTBUDDY_PERF_LOG` pointing to a temporary log. It reports startup time until tray and hooks are ready, idle CPU and working-set/private memory over 60 seconds, and ten overlay triggers measured from the Show action to the moment the overlay window is told to show. At 60 Hz, add one frame (about 16.7 ms) for the first displayed frame; Slint's renderer does not expose a rendering notifier here, so that last step is not timed. Without the environment variable the perf hooks do nothing.

## Manual checks and project scope

The debug driver verifies application logic and view models, but it does not replace manual checks on a real Windows desktop for:

- the physical `WH_KEYBOARD_LL` hook with IT/US layouts, focus changes, tray interaction and mixed-DPI displays;
- foreground detection for arbitrary executables, installed app discovery/launch and icon fallbacks with real apps;
- visual Slint rendering across themes, animations and window placement;
- Shell terminal launch on PowerShell/CMD/WSL, including cancellation and interactive prompts, and the missing-WSL error;
- text expansion and clipboard paste into third-party apps, including multiline text, focus changes and closed destinations;
- real system clipboard image formats with third-party apps;
- clickable notification viewers, real AI provider requests and default-browser opening for web search;
- the Everything file-search backend on a machine with Everything installed and running.

Previously verified on Windows: script consent/refusal and clipboard read/write, script source-change re-consent, folder selection, file operations, snippet picker, script dialogs, JS/PS selector, PowerShell 7 execution and badges, sample guide opening, notification bubble styling, and the 1.2 overlay/Buddybar flows checked during development. Text expansion, clipboard paste and third-party image formats still need final real-desktop verification where applicable.

The Java catalog is seeded from the pinned Java project defaults (17 applications and 526 shortcuts). Personal Java database changes are not imported. The original Java splash image and logo are bundled under `resources/assets`.

Interface transitions use short, low-motion fades and slides that never delay keyboard actions. They can be forced **Attive** or **Disattive**, or follow **Segui Windows** (default), which disables them when Windows "Show animations" is off.

Windows is the first target. macOS and Linux adapters are planned after the Windows release (M5). See [AGENTS.md](../AGENTS.md) for architecture, roadmap and milestone criteria. The project uses the [MIT license](../LICENSE).
