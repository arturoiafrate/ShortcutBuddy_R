# Guida all’uso

Questa è la guida dettagliata alle funzioni di ShortcutBuddy. Per una panoramica rapida torna al [README](../README.md).

## Shortcut reminder overlay

ShortcutBuddy detects the foreground application and shows a shortcut profile for it:

- Chrome and Notepad have built-in profiles; other applications use the generic profile. Editable profiles are matched by executable file name.
- Hold **Ctrl** for 300 ms (configurable 200-1000 ms) to show the overlay. The overlay fills about 68% of the target monitor's usable width and 70% of its usable height, uses a subtle translucent acrylic surface with soft shadows, and falls back to blur on Windows versions without Acrylic support.
- Favorites appear first (up to five), followed by the remaining shortcuts in a three-column grid.
- **Arrow keys** select, **Enter** sends the shortcut, **Esc** cancels. Releasing Ctrl without using an arrow key or opening search closes the overlay without showing anything.
- **Space** opens search. Type to filter the current profile's shortcuts; **Tab** accepts ghost completion on the selected shortcut; **Esc** closes search and clears the filter, and a second **Esc** cancels the overlay.
- In a catalog profile, **F2** toggles the selected shortcut's favorite and updates the favorites row. **F3** starts a default-key restore; **Enter** confirms and **Esc** cancels.
- Enter closes the overlay, waits for Ctrl to be released, and sends the selected shortcut only if the original window is still in the foreground.
- **Ctrl+Shift+F12** toggles pause and resume of the shortcut reminder monitor without closing the app.

US and Italian keyboard layouts and mixed-DPI behavior were verified on Windows.

## Buddybar

Press **Ctrl+\\** to open Buddybar on the monitor of the active app. Type to search ShortcutBuddy actions, clipboard history, snippets and installed apps. Use the arrow keys to select, **Enter** to execute, and **Esc** or a click outside to close. Expanded mode shows results immediately; compact mode waits until you type.

Buddybar is enabled by default. Configure its mode, search sources and close-after-execution behavior in **Settings > Buddybar**; change its hotkey in **Settings > Tasti globali**.

### Search, actions and ghost completion

- Built-in actions open Clipboard, the snippet list, the shortcut catalog or Settings. Choosing a clipboard result restores it **without pasting**; choosing a snippet pastes to the original window only if that destination is still valid. App results come from Start Menu shortcuts and registered Windows apps; selecting one launches it. Windows shell icons are shown when available.
- **Ghost completion** follows the selected result and the arrow keys; **Tab** accepts it. It works for module prefixes, script aliases, text expansions, clipboard and shortcut searches, and plain Buddybar results.
- Typing `.` lists the enabled module prefixes (such as `.exec`, `.search`, `.find`, `.ask`, `.ha`, `.kill`, `.shell`) together with saved script aliases. Keep typing to filter; Tab completes the selected prefix, or Enter inserts it with a space.
- Plain Buddybar search completes from the first result whose title starts with the query, even if the selected row matched only in its details.

The default module prefixes are:

| Module | Default prefix | Behavior |
| --- | --- | --- |
| Shell inline | `>` | Run a command and show output inside Buddybar |
| Shell terminal | `.shell` | Open a visible terminal with the command |
| Script | `.exec` | List and run saved JavaScript or PowerShell scripts |
| AI | `.ask` | Ask the selected AI provider a question |
| Web search | `.search` and `?` | Search with the selected engine in the default browser |
| File search | `.find` | Search configured folders |
| Kill processes | `.kill` | List and terminate processes |
| Home Assistant | `.ha` | Search entities and run actions |
| Text expansion | `:` | List built-in and personal text expansions |

Prefixes are editable in Settings and share one collision matrix: Shell, Script, AI, Web search, File search, Kill processes and Home Assistant prefixes must be unique. Modules are off unless enabled, except File search and Text expansion, which are enabled by default. Prefixes starting with `:` are reserved for text expansion.

### Text expansion

Type `:` to list `:date`, `:time`, `:datetime`, `:weekday` and your saved expansions. Continue typing to filter by name (for example, `:fi` finds `:firma`); ghost completion shows the rest of the selected name and Tab accepts it. Choose with the arrow keys and **Enter**, or cancel with **Esc**.

**Enter** pastes the expanded text into the app that was active when Buddybar opened, only if that original window is still available and focus has not moved to another application. The text is copied to the clipboard to paste and is not written to logs.

Configure expansions in **Settings > Buddybar > Azioni disponibili > Text expansion**: add, edit and delete personal commands and choose the date format (DD/MM/YYYY, ISO or long Italian), time format (24- or 12-hour) and combined `:datetime`/`:weekday` behavior. Names are unique without case, built-in names are reserved, and personal text is encrypted in the local database. Turning the module off keeps saved entries.

### Shell

Enable **Shell** in **Settings > Buddybar > Azioni disponibili** and choose **PowerShell** (default), **CMD** or **WSL** on the same row.

- Type `> echo Hello` and press **Enter** to run the command in Buddybar. The bar stays open and shows the combined output and exit code; use the arrow keys to scroll. Inline commands run without interactive input or a PowerShell profile, keep up to 64 KiB of output, and stop after 15 seconds. Press **Esc** or edit the query to cancel a running command. Output is not saved or logged.
- Type `.shell echo Hello` to run a command in a visible terminal that stays open. Type `.shell` without a command to open the terminal.
- Change the default prefixes (`>` and `.shell`) by expanding the **Shell** row in Settings. Prefixes must be different, contain no spaces, and are saved when you press Enter or leave the field. Include a space between the prefix and the command; `>echo` and `.shellecho` are treated as regular searches.
- WSL requires a working default Linux distribution. Commands run through `/bin/sh`; the terminal opens an interactive prompt after a visible command finishes. Closing Buddybar or reaching the inline time limit stops the Windows WSL client, while detached Linux processes can continue.

### Web search

Enable **Web search** in **Settings > Buddybar > Azioni disponibili** (after Shell) and choose **DuckDuckGo** (default) or **Google**. The editable prefixes are `.search` and `?`; a space is required after the prefix.

Type `.search <text>` or `? <text>` and press **Enter**. The selected engine opens in the default browser and Buddybar closes according to **Close after execution**. Queries are URL-encoded, limited to 2000 characters, and are not saved or logged. If the browser cannot be opened, Buddybar stays open and shows an error.

Use `.search @google <text>` or `.search @duckduckgo <text>` (alias `@ddg`) to override the engine for one search. `.search ` or `.search @` lists the engines with ghost completion: typing filters the list, Tab completes `@name `, and Enter on a row inserts the reference without searching. Unknown engine references show an error. `@` is treated as a reference only as the first token after the prefix.

### File search

**File search** is enabled by default in **Settings > Buddybar > Azioni disponibili** with the editable `.find` prefix. Expand its row to choose the engine, change the prefix and manage folders.

- Default folders are Desktop, Documents and Downloads. Use **Aggiungi cartella.** to pick one with the native Windows folder picker. A folder already listed, or inside a listed folder, is rejected; adding a parent folder replaces the listed children.
- Type `.find <name>` and press **Enter** on a result to open the file with its default application or the folder in Explorer. Buddybar closes according to **Close after execution**.
- Every whitespace-separated token must appear in the name or path (case-insensitive). Results whose name matches come first, then shorter paths, up to 50 rows.
- Typing again cancels the previous search after a short debounce. The internal engine walks the listed folders live, stores nothing, and skips symlinks and unreadable folders. It caches directory listings between keystrokes and refreshes them when a folder changes.
- The optional **Everything** backend queries a running Voidtools Everything through its IPC window message protocol (no SDK DLL needed) and limits each configured folder to a `path:` query. If Everything is missing or not running, Buddybar shows an error and launches nothing.

### Kill processes

Enable **Kill processes** in **Settings > Buddybar > Azioni disponibili** (off by default, `.kill` prefix editable; listed under File search).

Type `.kill ` (the space is required) to list running processes with their PID. Keep typing to filter by name; ghost completion and Tab complete the name. Press **Enter** on a row to terminate that exact process. ShortcutBuddy itself, protected Windows processes and processes requiring higher privileges are refused with a clear message, and the PID and creation time are checked again before termination. After a successful kill the list updates and the feedback stays visible.

### Home Assistant

Enable **Home Assistant** in **Settings > Buddybar > Azioni disponibili** (off by default, `.ha` prefix editable). Set one or both base URLs (internal and external) and save a long-lived access token. The ⓘ button beside the start prefix opens a quick guide to the main commands and options.

- URLs must be `http://` or `https://`; trailing slashes are removed. The token is stored encrypted in the database and never shown or logged. Over `http://` the token travels unencrypted on the local network.
- **Test connection** runs in the background and reports the URL and Home Assistant version when `/api/config` is reachable, or an error for invalid tokens, HTTP 403 denials, missing endpoints or network failures.
- With both URLs set, requests try the internal URL first with a short timeout and fall back to the external URL only on network or timeout errors; failed authentication is not retried while Buddybar stays open.
- Type `.ha` to list recently used entities (only entity IDs are stored), or `.ha <text>` to search by display name or `entity_id`. Rows show the current state and action hints; states are fetched on demand into memory (about 15 seconds fresh, no polling or disk persistence) and discarded when Buddybar closes.
- Type `.ha <entity> <action>` to execute directly. Supported actions: `on`, `off`, `toggle` (lights, switches, fans, input_booleans, media players, humidifiers); `run` (scenes and scripts); `trigger`, `on`, `off` (automations); `press` (buttons). Sensors, zones, persons and other read-only domains open a state viewer; locks and alarms are never commanded.
- Executing an action closes Buddybar (unless **Keep Buddybar open after a command** is enabled in the Home Assistant options) and calls the service in the background. With keep-open enabled, the query and row stay visible, a short "Comando inviato" message confirms the command, and entity states and icons refresh afterward. Errors and timeouts open the notification viewer.

### Scripts

Enable **Script** independently of Shell in **Settings > Buddybar > Azioni disponibili** and expand its row to change the `.exec` prefix or manage scripts. JavaScript and PowerShell 7 scripts are supported.

- Type `.exec ` to list scripts and filter by name. Ghost completion shows the missing suffix of the selected script; the arrow keys move the selection and update the hint; **Tab** completes the name and starts the argument list. Open **?** beside the prefix for usage notes and synchronous/asynchronous examples.
- Press **Enter** to run the selected script. For example, `.exec sample first "two words"` passes `["first", "two words"]` to `export function main(args)`. Return an integer exit code from 0 to 255; use `console.log()` and `console.error()` for output. Scripts run in a separate worker with a fifteen-second limit, so code does not block Buddybar. The database seeds `sample` once; source is encrypted at rest, and deleting the sample does not recreate it on restart.
- Each script has an optional unique **Alias** (for example `.bw` for a Bitwarden script), editable in the script editor or from the alias badge in the script list. `.bw get password "github"` passes `["get", "password", "github"]`; a bare `.bw` shows the script row and Enter runs it without arguments while Script is enabled. Typing a partial alias lists matching scripts and offers ghost completion with Tab. Aliases are case-insensitive, cannot reuse a built-in prefix or another alias, and are removed with the script. Editing only the alias keeps consent; changing code or language asks again. Changing a built-in prefix to an existing alias is rejected.
- New scripts request approval before their first run and again when their source changes. Existing JavaScript scripts continue to run after migration without new permissions; use **Revoca permessi** and approve again to grant new Buddybar APIs. An approved script can use the [Script API](SCRIPTS.md).
- The script editor switches between JavaScript and PowerShell 7, updates the starter template and shows the trusted-code warning. Both code fields highlight JavaScript and PowerShell 7 keywords, strings, comments and numbers, and use Cascadia Mono when installed (Consolas otherwise). The icon in the bottom-right corner of the code field opens an expanded editor popup with line numbers; closing it keeps the edits in the script form. The saved script list marks each entry with a colored **JS** or **PS** badge. **Guida agli script** includes a PowerShell example and **Apri sample-script.md** opens the full guide (or an embedded fallback if the file is missing).
- The script editor shows line numbers (up to 10,000 lines), supports Tab/Shift+Tab indentation, automatic indentation after Enter, and Undo for the last 16 assisted edits. Syntax coloring and full redo are not available in Slint's plain-text input.
- PowerShell scripts require PowerShell 7 (`pwsh`) and run separately from the JavaScript engine. PowerShell is trusted code: it can access files and the system outside authorized folders, which limit only the Buddybar API helpers. If `pwsh` is missing, Buddybar reports that PowerShell 7 is unavailable while JavaScript scripts keep working.

### AI

Enable **AI** in **Settings > Buddybar > Azioni disponibili**, expand its row and choose the **Provider**: **OpenAI**, **OpenCode Go**, **Claude** or **Gemini**. Each provider keeps its own encrypted API key and model (defaults: `gpt-4o-mini`, `deepseek-v4.1-flash`, `claude-sonnet-5-6`, `gemini-3.8-flash`), so switching providers does not lose them. The prefix defaults to `.ask` and is editable.

- For OpenCode Go, create a personal API key in OpenCode Console for the workspace with the Go subscription; the app sends a stable `x-opencode-session` header automatically. For Claude use an Anthropic API key from Claude Console. For Gemini use a Gemini API key from Google AI Studio (OpenAI-compatible endpoint).
- Type `.ask <question>` and press **Enter**: Buddybar closes, a notification shows that the model is being asked, and the answer opens in the viewer with a title, full answer and **Copia**. Questions and answers go to the selected provider and are not saved or logged. A second `.ask` cancels the previous request; errors appear in the same viewer.
- Type `.ask @chatgpt <question>` (aliases `@openai`, `@opencode`/`@go`, `@claude`, `@gemini`) to use a provider for one request without changing the default. Unknown references and providers without a saved key show an error.
- `.ask ` or `.ask @` lists the configured providers (those with a saved key) with ghost completion for the `@name` reference: typing filters the list, Tab completes `@name `, and Enter on a row inserts the reference without sending a request. `@` is a reference only as the first token after the prefix.

## Buddyclip: clipboard history and snippets

Open the clipboard manager with **Ctrl+Shift+V**. This global shortcut is reserved by ShortcutBuddy instead of being passed through as "paste as plain text". The Settings section for this feature is named **Buddyclip**. The window has two tabs: **Clipboard** for history and **Snippet** for saved texts.

### Clipboard history

Clipboard capture is **off on first launch**. Toggle it with **Ctrl+Shift+F11**, the tray menu or Settings; the choice persists across restarts.

- History is stored locally in `%LOCALAPPDATA%\ShortcutBuddy\history.sqlite`. Defaults: 1 MiB per text entry, 500 entries, 10 MiB total and 30 days of retention for unpinned entries. Entry count (50-2000), total size (1-50 MiB) and retention (1-365 days) are configurable in Settings; the per-text-entry and per-image limits are fixed.
- Copying the same text again refreshes its age and moves it to the top. Text that differs only in line endings or trailing whitespace counts as the same entry and keeps the latest version.
- When the clipboard has no text, ShortcutBuddy captures an image snapshot: it prefers the registered `PNG` format and converts `CF_DIB`/`CF_DIBV5` bitmaps to PNG. Image capture is on by default and can be turned off independently; text capture still works when it is off, and existing images remain usable. Limits: 8 MiB, 16384 px per side, 16 megapixels. Oversized, over-dimension or invalid images stay on the clipboard but are not captured; image bytes count toward total size. File copies (`CF_HDROP`) are not captured.
- **Search**: type in the window to filter history or snippets. The search field shows ghost completion for the selected entry or snippet title, and Tab accepts it. Press **Ctrl+Space** or **Arrow Up** from the first result to focus the search bar. Holding Ctrl while the manager is open does not open the shortcut overlay.
- **Keyboard**: arrows select, **Enter** pastes into the app that opened the manager, **F2** edits the selected text entry, **F3** pins or unpins it, **Delete** removes it, **Esc** closes. **Ctrl+C** copies the selected entry or snippet without closing the manager. **Ctrl+T** cycles the filter (all entries, text only, images only) and shows the active filter as a status message. **Ctrl+Shift+Delete** asks for confirmation and clears unpinned history while keeping pinned entries.
- **Images** show dimensions and size in the list, render in the preview panel, and cannot be edited with F2 or used with quick actions. Enter copies the PNG snapshot and a 24-bit `CF_DIB` fallback back to the clipboard before the normal paste-or-keep-copied flow.
- **Editor**: **F2** opens a text-only modal editor. **Ctrl+S** or **Salva modifiche** saves, and **Esc** or **Annulla** discards. Editing updates stored text, content kind and size in place while keeping position, pin, capture date and expiry; it does not write to the clipboard or paste. Empty text, text over 1 MiB, duplicates (ignoring line endings and trailing whitespace), and edits that push history over 10 MiB are rejected with an inline error without changing entries.
- Pinned entries do not expire and are protected from automatic eviction, but still count toward history limits. If pins leave no room, new captures are ignored. If ShortcutBuddy cannot safely restore the target app's focus, the text stays in the clipboard for manual paste.

### Preview and quick actions

Both tabs show the selected item's full text in a preview panel on the right. JSON, XML/HTML and code use a monospace font with a type badge; links, emails and plain text keep the interface font. The stored text is never reformatted.

The preview offers an action based on content kind: open an `http`/`https` link, compose an email, format JSON, format XML/HTML conservatively, or tidy code by normalizing line endings and trimming trailing spaces and tabs. Press **Ctrl+Enter** to run the action or **Ctrl+K** to open the action menu; use arrows, Enter and Esc in the menu. Formatting copies the result to the clipboard, keeps the manager open and leaves the stored entry or snippet unchanged; pressing Enter then pastes the formatted result. Opening a link or email closes the manager. Invalid content shows an error without changing the clipboard; plain text has no quick action. JSON preserves key order, string tokens and number text; XML/HTML preserves text nodes, CDATA and `pre`/`textarea`/`script`/`style` blocks and only indents structural tags.

### Snippets

Press **Tab** in the manager to switch between Clipboard and Snippet. Snippets are stored in the same encrypted local database, do not expire, and are not affected by clipboard capture being off. Search matches title, text and tags.

Select a snippet with the arrows and press **Enter** to paste it into the app that opened the manager. Use **Insert** or **+ Nuovo snippet** to create one, **F2** or **Modifica** to edit, and **Delete** or **Elimina** to request deletion; Enter confirms and Esc cancels. The snippet editor saves with **Ctrl+S**. A snippet requires a title and text; text is limited to 1 MiB, and comma-separated hashtags are limited to 32 tags of 64 bytes each.

The lists render only a window of rows around the current selection, so long histories stay responsive; the section header shows the total number of matching rows.

## Catalog editor and icons

Choose **Modifica catalogo** from the tray menu to edit application profiles and shortcuts. The window has a searchable profile rail, a searchable shortcut list for the selected profile, and an editor panel for the selected shortcut.

- A profile is matched by a unique executable file name (for example `myapp.exe`); create or edit profiles in their dialog. Shortcut rows show the key combination, description, usage count and favorite star.
- **F2** toggles the favorite, **Tab** switches the active list, the arrow keys navigate, **Enter** edits, and `/` focuses search. Use **Press keys.** in the editor to record a combination; Esc cancels recording. **Ctrl+S** saves the shortcut.
- **Ripristina predefiniti** loads default keys into the draft and requires saving. Default profiles and shortcuts cannot be deleted; deleting a custom profile or shortcut opens a confirmation dialog.
- Unsaved shortcut changes block switching to another profile, shortcut or filter until saved; closing the window discards them. The shortcut reminder pauses while the editor is open and resumes on close only if it was active before.

The overlay header and catalog editor show the application's icon when available, otherwise a glyph or the profile initial. Icons are normalized PNG images (up to 128 px, 1 MiB input) stored in the local database. ShortcutBuddy extracts the foreground executable's icon in the background and caches it per profile; the first overlay may show the fallback until extraction finishes. In a profile dialog, **Carica icona.** imports PNG or ICO, **Da eseguibile.** extracts from a chosen `.exe`, and **Ripristina** returns to the automatic icon or fallback. Changes stay in the dialog draft until **Salva profilo**; manual icons take precedence over automatic ones, and deleting a profile deletes its icon.

## Settings

Choose **Impostazioni.** from the tray menu. Settings has six sections:

1. **Generale**: Ctrl hold delay (200-1000 ms), overlay scale (75-125%), animations (**Attive**, **Disattive**, **Segui Windows**), theme (**Segui Windows**, **Chiaro**, **Scuro**), accent color (blue, indigo, violet, green, orange, pink or **Segui Windows**), language (**Segui Windows**, **Italiano**, **Inglese**) and full backup export/import.
2. **Buddyclip**: capture switch, image capture switch, retention days, maximum entries, maximum history size, and the current history summary.
3. **Snippet**: snippet backup JSON export/import and ZIP export.
4. **Esclusioni**: **Scorciatoie escluse** and **Esclusi da Buddyclip**, two independent lists.
5. **Tasti globali**: the four configurable global shortcuts.
6. **Informazioni**: installed version, data folder, encryption note, automatic update checks and manual checks.

Changes are validated, applied and saved immediately; there is no Save button. A failed save keeps the previous value and shows an inline error. Language, theme and accent color apply immediately to every open window without a restart. Settings, Catalog and the clipboard/snippet manager have minimize, maximize/restore and close buttons; double-clicking a custom title bar toggles maximize. All main windows use rounded corners, a subtle border and the same footer bar. Settings and Catalog behave like normal windows; the clipboard/snippet manager stays always on top. Lowering retention or a limit asks for confirmation and reports how many unpinned entries will be removed; pinned entries never expire and can exceed a lowered limit.

Global shortcuts require Ctrl, Alt or Shift plus a supported key, must be unique among the four actions, and stop being intercepted immediately when changed. Conflicts with other programs cannot be detected because the shortcuts use a global hook. While Settings is open, the reminder is suspended and resumes on close only if it was active before; the clipboard manager remains available. The Settings window is a single instance.

Automatic update checks are off by default; when enabled they run at startup and every six hours. Manual checks are always available. ShortcutBuddy only opens the portable release page or a newer release page and never downloads or installs an update.

### Full backup

The full backup card is at the bottom of **Generale**. **Esporta tutto** writes one JSON file with catalog profiles and shortcuts, scripts, snippets and portable settings (theme, accent, language, hotkeys, module toggles, prefixes, limits and exclusions). API keys, Home Assistant tokens, AI session data, script storage, script approvals and profile icons are not exported. The file is not encrypted.

**Importa tutto** validates the format and version, adds missing profiles, scripts and snippets, skips existing ones, and writes the settings from the backup. Existing data is not deleted or overwritten. Imported scripts need approval before their first run. Restart ShortcutBuddy after importing to load the new data and settings.

### Snippet backup and ZIP export

The **Snippet** section exports and imports the whole snippet collection using native file dialogs; cancelling changes nothing.

- **Esporta backup.** writes a versioned JSON file with each snippet's title, tags and exact content (text and Unicode preserved).
- **Importa backup.** accepts only that format, validates the whole file before writing (rejecting malformed data, unknown versions, invalid snippets, more than 100,000 entries or files over 256 MiB) and inserts new snippets in one transaction. Identical snippets and duplicates in the backup are skipped; existing snippets are never overwritten. The result reports how many snippets were added and skipped.
- **Esporta ZIP.** creates one UTF-8 `.txt` file per snippet with exact content and a filename derived from the title; invalid Windows characters are replaced, reserved names get a `_` prefix and duplicate titles get ` (2)`, ` (3)` and so on. Tags are not included; ZIP export is export-only.

Exported backups and ZIP files are **not encrypted** and contain snippet text in clear.

### Exclusions

The **Esclusioni** section holds two independent lists: **Scorciatoie escluse** and **Esclusi da Buddyclip**. Each accepts a manual `name.exe` entry, an executable chosen with a file dialog, or **Scegli finestra.**.

The window picker minimizes Settings and shows an instruction prompt; clicking an app window consumes that click, reads the executable name and adds it to the chosen list. Esc or right-click cancels; clicks on ShortcutBuddy itself, the desktop or the taskbar are ignored; unreadable executables report an inline error. UWP windows hosted by `ApplicationFrameHost.exe` and higher-privilege windows can resolve to the host or fail to expose an executable, so manual entry and the file dialog remain available. Names are case-insensitive, stored without paths, and duplicate or invalid entries are rejected inline.

In the shortcut list, holding Ctrl in an excluded application does not start the reminder overlay. In the clipboard list, text copied from an excluded application is not saved and does not refresh duplicates; existing entries remain, and pasting into an excluded app still works. Clipboard source detection uses the clipboard owner window executable, with the current foreground window as fallback, so programs that copy through a service process without a recognizable window may not be excluded. Both lists apply immediately and persist across restarts.

## Data, encryption and privacy

ShortcutBuddy keeps its data in `%LOCALAPPDATA%\ShortcutBuddy`:

- `history.sqlite` - clipboard history, snippets, text expansions, script sources, settings and metadata in SQLite with WAL and `synchronous=NORMAL`.
- `history.key` - random data key protected for the current Windows user with Windows DPAPI.
- `history.backups\history-v<schema>-<unix time>.sqlite` - automatic backup made before a schema migration, keeping the latest five encrypted backups. Backups of pre-encryption schemas are deleted after a successful migration.

To restore a backup, exit ShortcutBuddy from the tray, copy the chosen backup file over `history.sqlite`, delete `history.sqlite-wal` and `history.sqlite-shm` if present, then start ShortcutBuddy again.

Clipboard text, image snapshots, snippet titles/contents/tags, text expansions and script sources are encrypted at rest with AES-256-GCM. Timestamps, pin state, content kind, image dimensions, entry count and byte sizes remain in plaintext. Script API keys, Home Assistant tokens and script storage are also encrypted. Encrypted script storage survives restarts and alias edits and is deleted with the script.

The data key protects database copies, backups and other Windows users, but programs running as the same Windows user can still decrypt data while the app runs. Do not delete `history.key`: losing it or the Windows user profile makes encrypted data unrecoverable, and startup stops with an error instead of overwriting the database. Copies or backups made before the encryption upgrade may still contain plaintext.

ShortcutBuddy keeps decrypted text lists in memory while running and updates them in place after changes. Image bytes are decrypted only to render the selected preview or restore the entry. Clipboard and snippet contents, script output, script storage values, API keys and Home Assistant tokens are never written to logs. AI questions/answers and Home Assistant states are not saved to disk. Database writes run on a background writer thread; a sudden power loss may lose the latest changes, while pending writes are flushed on normal exit.

For responsiveness, script metadata, aliases, expansions and AI key state stay in memory and refresh after edits; application icons load in the background; the clipboard cache loads on the writer thread; image previews decrypt and decode on a worker thread; and file search caches directory listings between keystrokes. AI, Home Assistant and update-check requests reuse one HTTP agent per timeout.

