<div align="center">

<img src="resources/assets/splashscreen_16_9.jpg" alt="ShortcutBuddy" width="760">

# ShortcutBuddy

**The shortcuts of the app in front of you, a keyboard command bar and an encrypted clipboard — all in one Windows tray app.**

[![Windows CI](https://img.shields.io/github/actions/workflow/status/arturoiafrate/ShortcutBuddy_R/ci.yml?branch=main&label=CI)](https://github.com/arturoiafrate/ShortcutBuddy_R/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/arturoiafrate/ShortcutBuddy_R?label=release)](https://github.com/arturoiafrate/ShortcutBuddy_R/releases)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)
![Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20Slint-orange)

[Download](#download) · [Features](#features) · [User guide](docs/USAGE.md) · [Script API](docs/SCRIPTS.md) · [Development](docs/DEVELOPMENT.md)

</div>

---

ShortcutBuddy is a Windows-first Rust rewrite of [ShortcutBuddy](https://github.com/arturoiafrate/shortcutbuddy). Hold **Ctrl** to see the shortcuts for the app you are using, press **Ctrl + \\** to open a command bar that searches apps, files, scripts and more, and open **Buddyclip** to find everything you copied — encrypted and stored only on your PC.

No account, no telemetry, no installer: extract the portable ZIP and run it.

## Preview

<table>
  <tr>
    <td align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="resources/assets/tutorial/reminder-dark.png"><img src="resources/assets/tutorial/reminder-light.png" alt="Shortcut reminder overlay" width="420"></picture><br><sub><b>Shortcut reminder</b> — hold Ctrl</sub></td>
    <td align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="resources/assets/tutorial/buddyclip-dark.png"><img src="resources/assets/tutorial/buddyclip-light.png" alt="Buddyclip clipboard manager" width="420"></picture><br><sub><b>Buddyclip</b> — encrypted clipboard history and snippets</sub></td>
  </tr>
  <tr>
    <td align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="resources/assets/tutorial/buddybar-dark.png"><img src="resources/assets/tutorial/buddybar-light.png" alt="Buddybar command bar" width="180"></picture><br><sub><b>Buddybar</b> — one bar, many commands</sub></td>
    <td align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="resources/assets/tutorial/information-dark.png"><img src="resources/assets/tutorial/information-light.png" alt="Settings and tutorial" width="420"></picture><br><sub><b>Settings & tutorial</b> — light and dark themes</sub></td>
  </tr>
</table>

## Features

- **Shortcut reminder** — hold **Ctrl** to show the shortcuts for the foreground app. Three-column overlay, search, favorites, custom profiles and icons. Releasing Ctrl cancels; the chosen shortcut is sent only to the original window.
- **Buddybar** — press **Ctrl + \\** to search apps and files, run scripts, ask AI, query Home Assistant, open a Shell, search the web, expand text and more. Every module has its own editable prefix.
- **Buddyclip** — encrypted clipboard history with text and image snapshots, pinning, expiration, search, editing, quick actions and snippets. Capture is optional.
- **Scripts** — JavaScript and PowerShell 7 scripts with arguments, aliases, consent, approved folders, dialogs, notifications, background mode and a syntax-highlighted expanded editor.
- **Catalog editor** — built-in Chrome and Notepad profiles plus editable custom profiles, favorites, usage ranking, default-key restoration and icons.
- **Personal** — light/dark/system theme, six accent colors, Italian/English UI, configurable global hotkeys and reduced-motion support.
- **Portable and private** — AES-256-GCM encryption at rest, DPAPI-protected key, automatic pre-migration backups, full JSON backup/import without API keys or tokens, and no network calls except the features you enable.
- **First-run tutorial** — four short steps over Settings, shown only on a new database and reopenable from **Informazioni > Rivedi il tutorial**.

## Download

Grab the portable Windows x64 ZIP from [GitHub Releases](https://github.com/arturoiafrate/ShortcutBuddy_R/releases), extract it and run `shortcutbuddy-r.exe`. The ZIP contains the executable, this README and `sample-script.md`; it does not install anything and leaves your data in `%LOCALAPPDATA%\ShortcutBuddy`.

Requirements: **Windows 10 or 11** with an available OpenGL driver (Slint uses the OpenGL renderer). PowerShell scripts need PowerShell 7 (`pwsh`).

On first launch a four-step tutorial introduces shortcut reminder, Buddyclip and Buddybar. Existing databases do not show it automatically.

## Default shortcuts

All shortcuts can be changed in **Settings > Tasti globali**.

| Action | Default |
| --- | --- |
| Show shortcuts for the active app | Hold `Ctrl` |
| Open Buddybar | `Ctrl` + `\` |
| Open Buddyclip | `Ctrl` + `Shift` + `V` |
| Toggle clipboard capture | `Ctrl` + `Shift` + `F11` |
| Pause/resume shortcut reminder | `Ctrl` + `Shift` + `F12` |

In the shortcut overlay: arrows select, `Enter` sends the shortcut, `Space` searches, `Esc` cancels. In Buddybar: type to search, arrows select, `Enter` runs, `Esc` closes.

## Buddybar at a glance

| Prefix | Module |
| --- | --- |
| `>` | Run a command and show output in Buddybar |
| `.shell` | Open a visible terminal |
| `.exec` | List and run scripts |
| `.ask` | Ask the configured AI provider |
| `.search`, `?` | Web search |
| `.find` | Search configured folders (Everything optional) |
| `.kill` | Find and terminate processes |
| `.ha` | Home Assistant entities and actions |
| `:` | Date/time and personal text expansions |

Type `.` to list enabled prefixes and script aliases. Modules are off unless enabled, except File search and Text expansion. Prefixes are editable and share one collision matrix.

## Scripts

JavaScript and PowerShell 7 are supported. Save a script from **Settings > Buddybar > Azioni disponibili > Script**, then run it with `.exec name arg1 "two words"`.

```js
export async function main(args) {
  console.log("Hello from ShortcutBuddy", args);
  return 0;
}
```

Scripts run in a worker process, ask for approval on first run and after source changes, and can use clipboard, notifications, dialogs, snippets, approved folders and persistent encrypted storage. See [Script API](docs/SCRIPTS.md) and [sample-script.md](sample-script.md).

## Privacy and backups

- Clipboard history, snippets, expansions, script sources, API keys, Home Assistant tokens and script storage are encrypted with **AES-256-GCM**. The key lives in `history.key`, protected by Windows DPAPI.
- Nothing is sent anywhere unless you use a feature that needs it (AI, Home Assistant, web search, update check). Questions, answers and Home Assistant states are not saved.
- Before every database migration ShortcutBuddy creates a backup in `history.backups` and keeps the latest five encrypted copies.
- **Settings > Generale > Esporta tutto / Importa tutto** moves profiles, shortcuts, scripts, snippets and portable settings to another PC. API keys, tokens and script storage are excluded; the exported file is not encrypted.
- Uninstalling is deleting the folder: no registry keys, services or hidden installers.

Read the full [user guide](docs/USAGE.md) for every option, backup format, exclusion rule and catalog behavior.

## Development

Build and run from source with stable Rust, the MSVC toolchain and the Visual Studio C++ Build Tools (including the Windows SDK):

```powershell
cargo run --locked
cargo build --release --locked
```

Checks used by CI:

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
```

The debug driver, smoke tests, performance measurements, release workflow and manual verification checklist are in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). Architecture, roadmap and contribution rules are in [AGENTS.md](AGENTS.md).

Pushing a `v*` tag builds and publishes a portable Windows x64 ZIP with GitHub Actions.

## License and credits

ShortcutBuddy_R is released under the [MIT License](LICENSE).

It is a Rust rewrite of the original Java [ShortcutBuddy](https://github.com/arturoiafrate/shortcutbuddy) by Arturo Iafrate, also MIT-licensed. The Java project is the baseline for behavior and the default catalog; the original logo and splash image are bundled under `resources/assets`. The default catalog contains 17 applications and 526 shortcuts.
