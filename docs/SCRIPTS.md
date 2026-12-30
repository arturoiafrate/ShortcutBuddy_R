# Script: guida e API

Per abilitare gli script, alias, permessi ed editor vedi [Buddybar e script](USAGE.md#scripts). Esempi completi in [sample-script.md](../sample-script.md).

## Script API reference

Scripts receive parsed arguments (`main(args)` in JavaScript; `param([string[]]$Arguments)` in PowerShell). Return an integer exit code from 0 to 255. JavaScript scripts have a 15-second limit; background scripts have 10 minutes. Use `console.log()`/`console.error()` or `Write-Output`/`Write-Error` for output. API calls pause the timeout while waiting.

### JavaScript (`buddy`)

- Clipboard: `buddy.clipboard.readText()`, `buddy.clipboard.writeText(text)`. Uses the system text clipboard without per-call prompts.
- Notifications: `buddy.notify(text)` shows a temporary non-activating bubble in the lower-right corner of the foreground monitor for five seconds without adding to output or Windows notification history. Click it to open the full text in a viewer with **Copia** and Esc/close.
- Files (only inside folders approved for the script): `buddy.files.readText(folder, path)`, `writeText(folder, path, text)`, `list(folder, subfolder?)`, `createDir(folder, subfolder)`, `removeFile(folder, path)`, `removeDir(folder, subfolder)`, `rename(folder, oldPath, newPath)`, `readBase64(folder, path)`, `writeBase64(folder, path, base64Text)`. Paths are relative to the approved folder; attempts to escape it, including through links, are rejected. Text, binary files and writes are limited to 256 KiB (decoded bytes for binary).
- Snippets: `buddy.snippets.pick(initialSearch?)` opens a searchable picker over saved snippets and returns only the selected content, or stops the script on cancel. Initial search is limited to 200 characters; typing filters by title, content and tags.
- Dialogs: `buddy.dialogs.message(text)` returns `null` after **Continua**; `confirm(text)` returns boolean; `text(text, initial?)` and `password(text)` return text (password input is masked and never logged/stored); `choice(text, options)` returns the chosen option. Prompts allow up to 500 characters, choices 2-20 options, and text/password answers up to 4096 characters. Dialogs pause the timeout.
- Background: `buddy.background(label?)` detaches the script, closes Buddybar, raises the limit to ten minutes, and shows notifications on completion/error/timeout. Interactive dialogs and the snippet picker are unavailable in background mode.
- Storage: `buddy.storage.get(key)`, `buddy.storage.set(key, value)`, `buddy.storage.remove(key)`. Keys are 1-64 ASCII letters, digits, `.`, `_` or `-`; values are UTF-8 strings up to 64 KiB; at most 50 keys and 256 KiB per script. Requires API approval; survives restarts and alias-only edits; deleting the script deletes its values.

### PowerShell 7 helpers

PowerShell scripts run in `pwsh` with these helpers:

- Clipboard: `Buddy-ReadClipboard`, `Buddy-WriteClipboard`
- Notification: `Buddy-Notify`
- Snippets: `Buddy-PickSnippet`
- Files: `Buddy-ReadFile`, `Buddy-WriteFile`, `Buddy-ListFiles`, `Buddy-RemoveFile`, `Buddy-CreateFolder`, `Buddy-RemoveFolder`, `Buddy-RenameFile`, `Buddy-ReadFileBase64`, `Buddy-WriteFileBase64`
- Dialogs: `Buddy-ShowMessage`, `Buddy-Confirm`, `Buddy-ReadInput`, `Buddy-ReadPassword`, `Buddy-Choose`
- Background: `Buddy-Background label`
- Storage: `Buddy-StorageGet key`, `Buddy-StorageSet key value`, `Buddy-StorageRemove key`

PowerShell scripts require PowerShell 7 (`pwsh`). Missing `pwsh` reports an error while JavaScript scripts continue to work. PowerShell is trusted code and can access files and the system outside approved folders; approved folders restrict only the Buddybar API helpers. See [sample-script.md](../sample-script.md) for complete examples.

## Tray menu and global hotkeys

Default global hotkeys (all configurable in **Settings > Tasti globali**):

| Action | Default |
| --- | --- |
| Open Buddybar | Ctrl+\\ |
| Open clipboard/snippet manager | Ctrl+Shift+V |
| Toggle clipboard capture | Ctrl+Shift+F11 |
| Pause/resume shortcut reminder | Ctrl+Shift+F12 |

ShortcutBuddy runs as a single instance: launching it again opens **Impostazioni** in the running process. The tray menu contains **Modifica catalogo**, **Abilita/Disabilita cattura**, **Impostazioni.** and **Esci**. Right-click the tray icon to open it; it follows the selected theme and accent color and supports mouse, Up/Down, Enter/Space and Escape. It closes on an outside click or focus loss. The reminder monitor starts active; Ctrl itself is not swallowed; clipboard contents are not read while capture is disabled or paused.

