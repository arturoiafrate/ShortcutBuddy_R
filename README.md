# ShortcutBuddy_R

ShortcutBuddy_R is a Windows-first Rust rewrite of [ShortcutBuddy](https://github.com/arturoiafrate/shortcutbuddy). Its goal is to show keyboard shortcuts for the active application and recall recent clipboard text and images without leaving the keyboard.

**Status:** M1, M2 and M3 complete; M4 is in progress.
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
app profile's shortcuts. Ghost completion shows the rest of the selected
shortcut and Tab accepts it. Esc closes search and clears the filter; press Esc
again to cancel the overlay. Ctrl+Shift+F12 toggles pause and resume of the
shortcut reminder monitor without closing the app. Clipboard controls remain
independent. The tray menu has only **Modifica catalogo**, **Abilita/Disabilita
cattura**, **Impostazioni…** and **Esci**. US keyboard-layout and mixed-DPI
behavior have been verified on Windows.
In a catalog overlay, F2 toggles the selected shortcut's favorite and updates
the favorites row. F3 starts a default-key restore; press Enter to confirm or
Esc to cancel.

## Buddybar (work in progress)

Press **Ctrl+\** to open Buddybar on the monitor of the active app. Type to
search ShortcutBuddy actions, clipboard history, snippets and installed apps;
use ↑/↓ to select, Enter to execute, Esc or clicking outside closes it. Expanded mode shows
results immediately; compact mode waits until you type. Buddybar is enabled
by default. Settings → Buddybar controls the mode, search sources and whether
it closes after execution; Settings → Tasti globali changes its hotkey.

Actions open Clipboard, the snippet list, the shortcut catalog or Settings.
Choosing a clipboard result restores it **without pasting**; choosing a snippet
pastes to the original window only if that destination is still valid. App
results come from Start Menu shortcuts and registered Windows apps; selecting
one launches it. Windows shell icons are shown when available. The UI design
reference is `prototypes/ui-prototype.html` (Barra comandi).

Typing `.` lists the enabled module prefixes (`.exec`, `.ask`, `.search`, `?`,
`.find`, `.kill`, `.ha`, `.shell`, `>`) together with saved script aliases.
Keep typing to filter, use the arrows to choose, Tab to complete or Enter to
insert the prefix and a space. Plain search also offers ghost completion from
the first prefix-matching result title, even when the selected row only
matched in its detail.

**Text expansion:** Type `:` to list `:date`, `:time`, `:datetime`,
`:weekday`, and your saved expansions. Keep typing to filter by command name
(for example, `:fi` finds `:firma`); ghost completion shows the rest of the
selected name and Tab accepts it. Choose with ↑/↓ and Enter or cancel with
Esc. Enter pastes the exact text into the app that was active when Buddybar
opened, only while that original window is still available and focus has not
switched to another app. Settings → Buddybar → Available actions → Text
expansion lets you add, edit and delete personal commands and choose the date
format (DD/MM/YYYY, ISO or long Italian) and 24/12-hour time format.
`:datetime` combines those formats; `:weekday` returns an Italian weekday.
Text expansion is enabled by default; turn it off using its switch in
Available actions without deleting saved entries.
Names are unique without case, built-in names are reserved, and personal text
is encrypted in the local database. The text is copied to the clipboard to
paste; it is not written to logs. Existing Shell/Script prefixes starting
with `:` take precedence; new prefixes starting with `:` cannot be saved.

**Shell:** In Settings → Buddybar → Available actions, enable **Shell** and
select **PowerShell** (the default), **CMD**, or **WSL** on the same row. The
module is off by default. Type `> echo Hello` and press Enter to run the command
in Buddybar. The bar stays open and shows the combined output and exit code.
Use the arrow keys to scroll through the output. Inline commands run without
interactive input or a PowerShell profile. Buddybar keeps up to 64 KiB of
output and stops the command after 15 seconds. Press Esc or edit the query to
cancel a running command. Buddybar does not save or log the output.

Use `.shell echo Hello` to run a command in a visible terminal that stays open.
Search for `Shell` or type `.shell` to open the terminal without a command.
Expand the **Shell** row in Settings → Buddybar → Available actions to change
the default prefixes (`>` and `.shell`). Enter or leaving the field saves a
valid prefix. Choose two different prefixes without spaces. In Buddybar,
include a space between the active prefix and the command. Buddybar treats
`>echo` and `.shellecho` as regular searches with the default prefixes.

WSL requires a working default Linux distribution. Buddybar runs commands with
`/bin/sh` in that distribution. After a visible command finishes, the terminal
opens an interactive prompt. Closing Buddybar or reaching the inline time limit
stops the Windows WSL client. Detached Linux processes can continue running.

**Web search:** In Settings → Buddybar → Available actions, enable **Web
search** (after Shell), expand its row and choose the engine in the dropdown:
**DuckDuckGo** (default) or **Google**. The two prefixes are editable (defaults
`.search` and `?`); a space is required after the prefix. Type
`.search <text>` or `? <text>` in Buddybar and press Enter: the selected search
engine opens in the default browser and Buddybar closes according to **Close
after execution**. Queries are URL-encoded, limited to 2000 characters, and the
app does not save or log them. Prefixes are unique across Shell, Script, AI and
Web search; if saved values collide, loading falls back to defaults. If the
browser cannot be opened, Buddybar stays open and shows an error. Type
`.search @google <text>` or `.search @duckduckgo <text>` (alias `@ddg`) to use a
different engine for that search without changing the default. `.search ` or
`.search @` lists the engines with ghost autocomplete: typing filters the list,
Tab completes `@name `, and Enter on a list row inserts the reference without
searching. Unknown engine references show an error. `@` is only treated as a
reference as the first token after the prefix.

**File search:** In Settings → Buddybar → Available actions, **File search**
is enabled by default and uses the internal engine (`.find` prefix, editable).
Expand its row to choose the engine, change the prefix and manage the folders
to search. Default folders are Desktop, Documents and Downloads; use **Add
folder…** to pick one with the native Windows picker. A folder already in the
list, or inside one already listed, is rejected; adding a parent folder replaces
the listed children. Type `.find <name>` in Buddybar and press Enter on a
result to open the file with its default application or the folder in Explorer;
Buddybar closes according to **Close after execution**. Every whitespace-separated
token must appear in the name or path (case-insensitive); results whose name
matches come first, then shorter paths, up to 50 rows. Typing again cancels the
previous search after a short debounce; the internal engine walks the listed
folders live, stores nothing and skips symlinks and unreadable folders. The
selects a running Voidtools Everything through its IPC window message protocol
(no SDK DLL needed) and limits each configured folder to a `path:` query; if
Everything is missing or not running, Buddybar shows an error and nothing is
launched. Prefixes
are unique across Shell, Script, AI, Web search, File search and Kill processes.

**Kill processes:** In Settings → Buddybar → Available actions, enable **Kill
processes** (off by default, `.kill` prefix editable) under File search. Type
`.kill ` (the space is required) to list the running processes with their PID.
Continue typing to filter by process name; ghost autocomplete and Tab complete
the name. Press Enter on a row to terminate that exact process. Protected
Windows processes, ShortcutBuddy itself and processes that require higher
privileges are refused with a clear message; the process identity is checked
again before termination. After a successful kill the result stays visible and
the list updates.

**Home Assistant:** In Settings → Buddybar → Available actions, enable **Home
Assistant** (off by default, `.ha` prefix editable), set one or both base URLs
(internal and external) and save a long-lived access token. URLs must be
`http://` or `https://`; trailing slashes are removed. The token is stored
encrypted in the database and never shown or logged; over `http://` it travels
unencrypted on the local network. **Test connection** runs
in the background and reports the URL used plus the Home Assistant version
when `/api/config` is accessible, or a clear error for invalid tokens, HTTP
403 denials (for example an IP ban or an authenticating proxy), missing
endpoints and network failures. When both URLs are set, requests try the
internal URL first with a short timeout and fall back to the external one only
on network or timeout errors; an HTTP auth error does not fall back. The
working URL is remembered for five minutes. A failed authentication response
is not retried automatically while Buddybar stays open, to avoid triggering a
Home Assistant IP ban; reopen Buddybar to try again.

Type `.ha` to list recently used entities (only entity IDs are stored), or
`.ha <text>` to search entities by display name and `entity_id`: each row
shows the current state and available action hints, and Enter completes the
selected entity and moves the cursor to the end of the query. Rows use
state-aware icons and tones (for example a bright or dim bulb for lights,
filled or hollow switches, play/pause for media players), and typing offers
ghost autocomplete for entity names and action verbs; Tab completes the
suggestion. Type `.ha lume_soggiorno on` to execute an action directly:
Enter runs it, closes Buddybar (unless **Keep Buddybar open after a command**
is enabled in the Home Assistant options) and calls the matching service in
the background; with keep-open enabled the query and action row stay visible,
a short “Comando inviato” message confirms the command, and the entity states
and icons refresh after the command completes. Errors and timeouts open the
notification viewer with a clear message. Actions: `on`, `off`, `toggle` for lights, switches, fans,
input_booleans, media players and humidifiers; `run` for scenes and scripts;
`trigger` (respecting conditions) plus `on`/`off` to enable or disable
automations; `press` for buttons. Sensors, zones, persons and other domains
are read-only and open a state viewer on Enter (locks and alarms are never
commanded). States are fetched on demand into memory (about 15 seconds fresh,
no polling, no disk persistence); stale results are discarded when Buddybar
closes, and the prefix shares the collision matrix with the other actions.

**Scripts:** In Settings → Buddybar → Available actions, enable **Script**
independently of Shell and expand its row to change the `.exec` prefix or manage
saved JavaScript and PowerShell 7 scripts. Type `.exec ` to list scripts, then
type a name to filter. The list keeps the normal Buddybar results height. Typing
a partial name shows the missing suffix of the selected matching script as a
ghost hint; the arrow keys move the selection and update the hint, and Tab
completes the selected name and starts the argument list.
Open the **ⓘ** beside the prefix for usage notes and synchronous and asynchronous
examples. Press Enter to run the selected script. For example,
`.exec sample first "two words"` passes `["first", "two words"]` to
`export function main(args)`. Return an integer exit code from 0 to 255; use
`console.log()` and `console.error()` for output. Execution runs in a separate
worker with a fifteen-second limit, so script code does not block Buddybar. The
database seeds `sample` once; source is encrypted at rest, and deleting the
sample does not recreate it on restart.
Each saved script also has an optional unique **Alias** (for example `.bw` for a
Bitwarden script), editable either in the script editor or directly from the
alias badge in the script list (click **Alias** on scripts without one). An
alias is another keyword for the same script: `.bw get
password "github"` passes `["get", "password", "github"]`, and a bare `.bw`
shows the script row; Enter runs it only while Script is enabled, like `.exec`.
Typing a partial alias lists the matching scripts and offers ghost completion
with Tab. Typing in Buddybar also offers ghost completion for the selected
plain result, such as actions and apps. Aliases are case-insensitive, cannot reuse a built-in prefix or another alias,
and are removed with the script. Editing only the alias keeps existing consent;
changing code or language still asks again. Changing a built-in prefix to an
existing alias is rejected.
New scripts request approval before their first run and again if their source
changes. Existing JavaScript scripts continue to run after migration without
new permissions; use **Revoca permessi** and approve again to grant them new
Buddybar APIs. An approved script can call `buddy.clipboard.readText()` and
`buddy.clipboard.writeText(text)`; these use the system text clipboard without
per-call prompts. The fifteen-second execution budget pauses while an API call
waits for Buddybar. `buddy.notify("message")` shows a temporary, non-activating
bubble in the lower-right corner of the foreground monitor for five seconds,
without adding it to the script output or Windows notification history. Click
the bubble to open its full text in a viewer with **Copia** and Esc/close; the
viewer appears without taking focus and clicking the bubble hides the toast.
During
approval, paste the paths of one or more existing folders and select **Aggiungi**
for each; they are optional. The displayed numbers identify folders in the
script's file APIs: `buddy.files.readText(0, "notes.txt")`,
`buddy.files.writeText(0, "notes.txt", "hello")`,
`buddy.files.list(0, "subfolder")` (or `buddy.files.list(0)` for the root),
`buddy.files.createDir(0, "subfolder")`, `buddy.files.removeFile(0, "notes.txt")`,
`buddy.files.removeDir(0, "subfolder")`, and
`buddy.files.rename(0, "old.txt", "new.txt")`. Binary files use
`buddy.files.readBase64(0, "image.png")` and
`buddy.files.writeBase64(0, "copy.png", base64Text)` (PowerShell helpers
`Buddy-ReadFileBase64` and `Buddy-WriteFileBase64`). Paths are relative to the
selected folder; attempts to escape it, including through links, are rejected.
Text and binary files and writes are limited to 256 KiB. **Revoca permessi** in script settings
removes the approved folders and prompts again on the next run.
`buddy.snippets.pick()` opens a searchable picker over saved snippets and returns
only the chosen snippet's content as a string. An optional string argument sets
the initial search (200 characters maximum); typing filters by title, content
and tags. Enter or a click selects; Esc or **Annulla esecuzione** stops the
script immediately. Script dialogs use the same waiting and cancellation rules:
`buddy.dialogs.message(text)` waits for **Continua** and returns `null`;
`buddy.dialogs.confirm(text)` returns `true` for **Sì** or `false` for **No**,
which lets the script continue; `buddy.dialogs.text(text, initial?)` returns the
entered text; `buddy.dialogs.password(text)` masks the input and returns it
without logging or storing it; `buddy.dialogs.choice(text, options)` returns the
chosen option. Prompts allow up to 500 characters, choices 2–20 options, and
text or password answers up to 4096 characters.
A script can detach itself into the background by calling
`buddy.background(label?)` (JavaScript) or `Buddy-Background label` (PowerShell)
before doing long work. Buddybar closes automatically and a notification shows
that the script is running in the background; the execution limit becomes ten
minutes instead of fifteen seconds. Up to three background scripts
can run at once. While a background script runs, a notification is available;
click it to open the viewer and press **Annulla** to stop the job, which then
shows no completion notification. When a background script finishes, fails or
reaches the time limit, a notification appears; click it to see the full
output and exit status in the viewer. Interactive dialogs and the snippet picker are unavailable in
background mode and return an error, while clipboard, file, notification and
snippet APIs keep working. Exiting ShortcutBuddy stops all background scripts.
An approved script can also keep small persistent values across runs with
`buddy.storage.get(key)`, `buddy.storage.set(key, value)` and
`buddy.storage.remove(key)` (PowerShell helpers `Buddy-StorageGet key`,
`Buddy-StorageSet key value` and `Buddy-StorageRemove key`). Keys are 1-64
ASCII letters, digits, `.`, `_` or `-`; values are UTF-8 strings up to 64 KiB;
each script can store at most 50 keys and 256 KiB in total. Values are
encrypted at rest, survive restarts and alias-only edits, and are deleted with
the script. Editing the source or language asks for approval again but keeps
stored values; after **Revoca permessi**, storage access stays blocked until
the script is approved again. Values are never written to logs; the script
decides whether to include them in its output.
PowerShell scripts require PowerShell 7 (`pwsh`) and run separately from the
JavaScript engine. The script editor switches between JavaScript and PowerShell
7, updates the starter template and shows the trusted-code warning. PowerShell
scripts accept arguments through `param([string[]]$Arguments)` and use helper
functions `Buddy-ReadClipboard`, `Buddy-WriteClipboard`, `Buddy-Notify`,
`Buddy-PickSnippet`, `Buddy-ReadFile`, `Buddy-WriteFile`, `Buddy-ListFiles`,
`Buddy-RemoveFile`, `Buddy-CreateFolder`, `Buddy-RemoveFolder`,
`Buddy-RenameFile`, `Buddy-ReadFileBase64`, `Buddy-WriteFileBase64`,
`Buddy-ShowMessage`, `Buddy-Confirm`, `Buddy-ReadInput`,
`Buddy-ReadPassword`, `Buddy-Choose`, `Buddy-StorageGet`, `Buddy-StorageSet`
and `Buddy-StorageRemove`. If `pwsh` is missing, Buddybar reports
that PowerShell 7 is unavailable while JavaScript scripts continue to work.
PowerShell is trusted code: it can access files and the system outside the
authorized folders, which limit only the Buddybar API helpers. The saved script
list marks each entry with a colored **JS** or **PS** badge, and **Guida agli
script** includes a PowerShell example plus **Apri sample-script.md** to open
the full example guide (with an embedded fallback if the file is missing).
The script editor shows line numbers (up to 10,000 lines) and supports
Tab/Shift+Tab indentation, automatic indentation after Enter and undo for the
last 16 assisted edits. Syntax coloring and full assisted-edit redo are not
available in Slint's plain-text input.

**AI:** In Settings → Buddybar → Available actions, enable **AI**, expand its
row and choose the **Provider** from the dropdown: **OpenAI**, **OpenCode Go**,
**Claude** or **Gemini**. Each provider keeps its own encrypted API key and
model (defaults `gpt-4o-mini`, `deepseek-v4.1-flash`, `claude-sonnet-5-6` and
`gemini-3.8-flash`), so switching does not lose them. For OpenCode Go create a
personal API key in OpenCode Console for the workspace with the Go
subscription; the app sends a stable `x-opencode-session` header automatically.
For Claude use an Anthropic API key from Claude Console. For Gemini use a
Gemini API key from Google AI Studio (OpenAI-compatible endpoint). The prefix
can be changed from `.ask`. Type `.ask <question>`
and press Enter: Buddybar closes, a notification says the model is being asked,
and when the answer arrives it opens in the viewer with title, full answer and
**Copia**. Questions and answers are sent to the selected provider and are not
saved or logged. A second `.ask` cancels the previous request; errors appear in
the same viewer. Type `.ask @chatgpt <question>` (aliases `@openai`,
`@opencode`/`@go`, `@claude`, `@gemini`) to use that provider for one request
without changing the default; unknown references and providers without a saved
key show an error. `.ask ` or `.ask @` lists the configured providers (those
with a saved key) with ghost autocomplete for the `@name` reference: typing
filters the list, Tab completes `@name `, and Enter on a list row inserts the
reference without sending a request. `@` is only a reference as the first token
after the prefix.

**Status:** The Buddybar and script feature set is complete. The simulated debug
smoke suite covers search,
selection, clipboard-only restore, snippet and text expansion delivery and
cancellation after a focus change, and Shell, Script and AI routing and settings.
On 2026-12-25 the user confirmed on Windows that a new JavaScript script
requested consent, refusal prevented execution, clipboard text read/write
worked after approval, and changing its source requested consent again.
The user approved the separate, smaller, rounded notification bubble on the
Windows desktop. On 2026-12-26 the user also confirmed folder selection, file
management, the searchable snippet picker and all script dialogs on the Windows
desktop; the debug driver simulates script execution and does not open script
dialogs or the picker or touch files. On 2026-12-26 the user confirmed the
script editor language selector, PowerShell consent warning and missing-`pwsh`
error on the Windows desktop. On the same day the user confirmed running
PowerShell 7 scripts from the full UI on the Windows desktop; the worker path
with installed `pwsh` is also covered by an integration test. The user also
confirmed the colored JS/PS script badges, aligned script action buttons, the
PowerShell example in the guide and opening `sample-script.md` from the guide.
Before the Windows release, verify that Shell opens a visible terminal and
leaves it open after execution.
On a Windows system with WSL, also verify the default distribution, inline
output and exit codes, quoted commands, cancellation, and the interactive
prompt after a visible command. Check the error on a system without WSL.
Also verify the physical hotkey with
IT/US layouts, focus and placement across monitors and mixed DPI, installed
app discovery/launch and icon fallbacks with real apps, and visual rendering
on a Windows desktop. Also test text expansion and clipboard paste with
third-party apps, including multiline text, changed focus and a closed
destination. The clickable notification viewer, the AI settings panel including
the provider dropdown, real OpenAI, OpenCode Go, Claude and Gemini requests,
and opening DuckDuckGo and Google searches in the real default browser still
need manual verification on a Windows desktop; the debug driver simulates
script execution, AI responses and URI opening.

Clipboard capture is off on first launch. Press **Ctrl+Shift+F11**, use the
tray menu or toggle it in Settings to enable or disable it; that choice
persists across restarts. ShortcutBuddy stores text history locally in
`%LOCALAPPDATA%\ShortcutBuddy\history.sqlite`, with
default limits of 1 MiB per text entry, 500 entries, 10 MiB total and 30 days of
retention. The text entry size and the per-image limits (8 MiB, 16384 px per
side, 16 megapixels) are fixed; the entry count (50–2000), total size
(1–50 MiB) and retention (1–365 days for unpinned entries) can be changed in
Settings. Copying the same text again refreshes its age and moves it to the
top. Text that differs only in line endings or trailing whitespace counts as
the same entry and keeps the latest version. When the clipboard has no text,
ShortcutBuddy captures an image snapshot instead: it prefers the registered
`PNG` format and converts `CF_DIB`/`CF_DIBV5` bitmaps to PNG. Image capture is
on by default and can be turned off independently in Settings; text capture
still works while it is off, and existing image entries remain usable.
Oversized, over-dimension or invalid images stay on the clipboard but are not
captured; image bytes count toward the total history size. File copies
(`CF_HDROP`) are not captured.
Clipboard text, image snapshots, snippet titles, contents and tags are
encrypted at rest with
AES-256-GCM. The random data key is stored in `history.key` beside the
database, protected for the current Windows user with Windows DPAPI. This
protects database copies, backups and other Windows users, but programs running
as the same Windows user can still decrypt the data while the app is running.
Timestamps, pin state, content kind, image dimensions, entry count and byte
sizes remain in plaintext. For responsiveness, ShortcutBuddy keeps the decrypted
text lists in memory while the app runs and updates them in place after
changes; image bytes are decrypted only to render the selected preview or to
restore the entry; no clipboard or snippet content is written to logs. Database
writes run
on a background writer thread, and SQLite uses WAL mode with
`synchronous=NORMAL`: a sudden power loss may lose the most recent changes,
while the database stays consistent, and pending writes are flushed on normal
exit. Do not delete `history.key`: losing it or the Windows user profile makes
the encrypted data unrecoverable, and startup stops with an error instead of
overwriting the database. Copies or backups made before the upgrade may still
contain plaintext.

Open history with **Ctrl+Shift+V**. This global shortcut is reserved by
ShortcutBuddy instead of being passed through as “paste as plain text.” In the
history window, use the arrows to select, **F2** to edit the
selected text entry in a modal editor, **F3** to pin or unpin it, Enter to
paste into the app that opened the history, Delete to remove an entry, and Esc
to close. **Ctrl+T** cycles the history filter between all entries, text only
and images only (the footer shows the shortcut); the active filter appears as a
status message. **Ctrl+C** copies the selected entry or snippet content to the
clipboard without closing the manager. **Ctrl+Shift+Delete** opens a
confirmation dialog and then clears the clipboard history while keeping pinned
entries. Image entries
show their dimensions and size in the list, render in
the preview panel, and cannot be edited with F2 or used with quick actions;
Enter copies the PNG snapshot and a 24-bit `CF_DIB` fallback back to the
clipboard before the same paste-or-keep-copied flow. In the editor, **Ctrl+S** or **Salva modifiche** saves and **Esc** or
**Annulla** discards. Editing updates the stored text, content kind and size in
place while keeping the entry's position, pin, capture date and expiry; it does
not write to the clipboard or paste anything. Empty text, text over 1 MiB, a
duplicate of another entry (line endings and trailing whitespace ignored), and
edits that would push the history over 10 MiB are rejected with an inline error
and leave all entries unchanged. Type in the history window to search it; ghost completion shows the rest of
the selected entry or snippet title and Tab accepts it.
Pinned entries do not expire and are protected from automatic eviction, but
still count toward the history limits. If pinned entries leave no room, new
captures are ignored. If ShortcutBuddy cannot safely restore that app's focus,
the text stays in the clipboard for a manual paste.
Press **Ctrl+Space** or **Arrow Up** from the first result to focus the search
bar. Holding Ctrl while the clipboard or snippet manager is open does not open
the shortcut overlay. Both views show the selected item's full text in a
preview panel that slides in on the right. The preview uses the content kind
saved with each entry and snippet: JSON, XML/HTML and code appear in a
monospace font with a type badge, while links, emails and plain text keep the
interface font; the stored text is never reformatted.

The preview panel offers a quick action based on the selected item's kind:
open an `http`/`https` link in the browser, compose an email, format JSON,
format XML/HTML conservatively, or tidy code by normalizing line endings and
trimming trailing spaces and tabs. Press **Ctrl+Enter** to run the action or
**Ctrl+K** to open the action menu; use the arrow keys, Enter and Esc in the
menu. Formatting copies the result to the clipboard, keeps the manager open
and leaves the stored entry or snippet unchanged; pressing Enter then pastes
the formatted result. Opening a link or email closes the manager. Invalid
content shows an error without changing the clipboard, and plain text has no
quick action. JSON keeps key order, string tokens and number text exactly;
XML/HTML preserves text nodes, CDATA and `pre`/`textarea`/`script`/`style`
blocks and only indents structural tags.

The clipboard and snippet lists render only a window of rows around the current
selection, so long histories stay responsive; the section header shows the total
number of matching rows.

Press **Tab** in the history window to switch between Clipboard and Snippet.
Snippets are stored in the same local encrypted database, but do not expire
and are not affected by clipboard capture being off. Search matches the title,
text and tags. Select a snippet with the arrows and press **Enter** to paste it
to the app that opened the manager. Use **Insert** or **+ Nuovo snippet** to add
one, **F2** or **Modifica** to edit it, and **Delete** or **Elimina** to request
deletion; press Enter to confirm or Esc to cancel. Press **Ctrl+S** in the
snippet editor to save a new or edited snippet. A snippet requires a title
and text. Text is limited to 1 MiB. Add comma-separated hashtags, up to 32 tags
of 64 bytes each.

The shortcut overlay header and the catalog editor show the application's
icon when available; otherwise they keep the generic glyph or the profile's
initial. Icons are stored as normalized PNG images (up to 128 px, maximum
1 MiB input) in the local database, separate from shortcut data. ShortcutBuddy
extracts the foreground executable's icon in the background and caches it per
profile; the first overlay may show the fallback until extraction finishes.
In a profile dialog, **Carica icona…** imports a PNG or ICO file, **Da
eseguibile…** extracts the icon from a chosen `.exe`, and **Ripristina**
returns to the automatic icon or fallback. Changes stay in the dialog draft
until **Salva profilo**, manual icons take precedence over automatic ones, and
deleting a profile deletes its icon.

Choose **Modifica catalogo** from the tray menu to edit application profiles
and shortcuts. The window shows a searchable profile rail, a searchable
shortcut list for the selected profile, and an editor panel for the selected
shortcut. A profile is matched by a unique executable file name (for example,
`myapp.exe`); create or edit profiles in their dialog. Shortcut rows show their
key combination, description, usage count and favorite star; **F2** toggles the
favorite, **Tab** switches the active list, the arrow keys navigate, **Enter**
edits, and `/` focuses search. Use **Press keys…** in the editor panel to
record a combination; Esc cancels recording. **Ctrl+S** saves the shortcut.
**Ripristina predefiniti** loads the default keys into the draft and requires
saving. Default profiles and shortcuts cannot be deleted; deleting a custom
profile or shortcut opens a confirmation dialog. Unsaved shortcut changes block
switching to another profile, shortcut or filter until they are saved; closing
the catalog window discards them. The shortcut reminder pauses while the
editor is open and resumes on close if it was active before.

Choose **Impostazioni…** from the tray menu to open the Settings window. It
has six sections: **Generale** (Ctrl hold delay 200–1000 ms, overlay scale
75–125%, animations: **Attive**, **Disattive** or **Segui Windows**, the
default, the interface **Tema**: **Segui Windows** (default), **Chiaro** or
**Scuro** with the Windows accent color, and the interface **Lingua**:
**Segui Windows** (default), **Italiano** or **Inglese**) , **Buddyclip** (capture switch, image capture switch, retention days,
maximum entries and total size, with the current history summary), **Snippet**
(backup and archive export, described below), **Esclusioni** (two independent
lists, described below), **Tasti globali** (the three global shortcuts,
recorded like catalog shortcuts) and **Informazioni** (version, data folder and
encryption note, plus update checks). Automatic update checks are off by
default; when enabled, they run at startup and every six hours. Manual checks
are always available. ShortcutBuddy only opens the portable release page and
never downloads or installs an update. Changes are validated, applied and
saved immediately; there is no Save button. A failed save keeps the previous
value and shows an inline error. The language choice (**Segui Windows** default,
**Italiano**, **Inglese**) is stored immediately and re-translates every open
window on the spot. The theme choice is stored immediately and applied to every
open window without a restart. Settings, Catalog, and the Clipboard/Snippet
manager show minimize, maximize/restore and close buttons; double-clicking a
custom title bar toggles maximize. All main windows use rounded corners with a
subtle border and the same full-width footer bar. Settings and Catalog behave like normal
windows instead of staying always on top; the Clipboard/Snippet manager keeps
its previous always-on-top behavior. Lowering retention or a limit asks for
confirmation and reports how many unpinned entries will be removed; pinned
entries are never removed and still count toward limits, so they can exceed a
lowered limit and block new captures until unpinned. Global shortcuts require
Ctrl, Alt or Shift plus a supported key, must be unique among the three
actions, and the old chord stops being intercepted immediately. Conflicts with
other programs cannot be detected because the shortcuts are read with a global
hook. While Settings is open the reminder is suspended and resumes on close
only if it was active before; the clipboard manager stays available. The
Settings window is a single instance. The saved values live in the existing
`preferences` table, with defaults matching the previous fixed behavior.

The **Snippet** section exports and imports the whole snippet collection. All
actions use native file dialogs; cancelling changes nothing. **Esporta backup…**
writes a versioned JSON file with each snippet's title, tags and exact content
(text and Unicode are preserved). **Importa backup…** accepts only that format,
validates the entire file before writing — rejecting malformed data, unknown
versions, invalid snippets, more than 100,000 entries or files over 256 MiB —
and inserts the new snippets in one transaction. Snippets with the same title,
content and tags as an existing one, or repeated in the backup, are skipped;
existing snippets are never overwritten. The result reports how many snippets
were added and skipped. **Esporta ZIP…** creates one UTF-8 `.txt` file per
snippet with its exact content and a filename derived from the title; invalid
Windows characters are replaced, reserved names are prefixed with `_` and
duplicate titles receive ` (2)`, ` (3)` and so on. Tags are not included in the
ZIP, which is export-only. Exported backups and ZIP files are not encrypted and
contain snippet text in clear. These actions are available only from the
Settings window, not the keyboard-first manager.

The **Esclusioni** section in Settings holds two independent lists:
**Scorciatoie escluse** and **Esclusi da Buddyclip**. Each accepts a manual
`name.exe` entry, an executable chosen with a file dialog, or **Scegli
finestra…**. The window picker minimizes Settings and shows an instruction
prompt; clicking an app window consumes that click, reads the window's
executable name and adds it to the chosen list. Esc or right-click cancels,
clicks on ShortcutBuddy itself, the desktop or the taskbar are ignored, and an
unreadable executable reports an inline error. UWP windows hosted by
`ApplicationFrameHost.exe` and higher-privilege windows can resolve to the host
or fail to expose their executable, so manual entry and the file dialog remain
available. Names are case-insensitive, stored without paths and duplicate or
invalid entries are rejected inline. In the shortcut list, holding Ctrl in an
excluded application does not start the reminder overlay. In the clipboard list, text copied from an
excluded application is not saved and does not refresh duplicates; existing
history entries remain, and pasting into an excluded app still works. The
clipboard source is detected from the clipboard owner window executable, with
the current foreground window as fallback, so programs that copy through a
service process without a recognizable window may not be excluded. Both lists
apply immediately and persist across restarts.

The Java catalog is seeded automatically in ShortcutBuddy's database from the
pinned Java project defaults (17 applications and 526 shortcuts). Personal
Java database changes are not imported.

ShortcutBuddy shows the original Java splash image while it starts. The
original logo is used for the Windows executable, tray and application
windows. Both assets are bundled under `resources/assets`.

Interface transitions use short, low-motion fades and slides that never delay
keyboard actions. In **Generale** they can be forced **Attive** or **Disattive**,
or left on **Segui Windows** (the default), which disables them when Windows
“Show animations” is turned off so views change immediately.

## Build on Windows

Install [stable Rust](https://rustup.rs/) with the MSVC toolchain and the Visual Studio C++ Build Tools, including a Windows SDK. From the repository root, run:

```powershell
cargo run --locked
```

Debug builds keep the console for diagnostics. To create a Windows executable
without a console window, run `cargo build --release --locked` and launch
`target\release\shortcutbuddy-r.exe`.

Pushing the `v1.1.0` version tag starts the Windows release workflow. It builds
and publishes a portable Windows x64 ZIP on GitHub Releases. The ZIP contains
the release executable, this README and `sample-script.md` with JavaScript and
PowerShell examples. It does not install the app or remove
user data. Application data remains in `%LOCALAPPDATA%\ShortcutBuddy`.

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

## Debug driver (debug builds only)

Debug builds expose a local HTTP/JSON driver with `cargo run -- --debug` (or
`shortcutbuddy-r.exe --debug`). It opens, navigates and commands the
application through the same key-handling code as the keyboard hook. The
driver is compiled only with `debug_assertions`; release builds do not contain
it. Debug mode is headless: it installs no keyboard or clipboard hooks, shows
no tray icon and never displays or focuses Slint windows.
Script invocations are recorded with their parsed arguments; the driver does
not start the Boa worker.

- `--debug` enables the driver. Its SQLite database defaults to
  `%TEMP%\ShortcutBuddyDebug`, or the directory given with `--data-dir <path>`;
  the personal `%LOCALAPPDATA%\ShortcutBuddy` database is never touched. The
  listening port is written to `<data-dir>\debug-port.txt`.
- `--real-io` keeps the same commands but uses the real foreground window,
  `SendInput` and the Windows clipboard through a small visible target window
  that briefly takes focus. Use it deliberately: it overwrites the clipboard
  and needs an interactive desktop.
- `--lang it|en|auto` overrides the UI language for the session. `auto` (or no
  flag) resolves the saved language preference against the Windows display
  language, exactly like a normal start.

`GET http://127.0.0.1:<port>/state` returns a JSON snapshot of the internal
state and the Slint view models (`runtime`, `overlay`, `history`,
`catalog_editor`, `settings`, `debug`). `POST /command` accepts a JSON object
with `cmd`:

| cmd | fields | effect |
| --- | --- | --- |
| `state` | — | returns the snapshot |
| `key` | `key`, `action` = `down`/`up`/`tap` | injects a key (`Ctrl`, `Shift`, `Tab`, `Enter`, `Esc`, `F2`, `F3`, `F11`, `F12`, arrows, letters, digits, symbols) into the hook and UI path |
| `type` | `text`, optional `field` | types literal text into the active search or focused Slint field |
| `focus` | `field` | focuses an editor field (`snippet-title`, `snippet-content`, `snippet-tags`, `clipboard-content`, `app-name`, `display-name`, `filter`/`shortcut-filter`, `profile-filter`, `description`) |
| `foreground` | `exe` or `id` | creates or switches to a simulated destination (or the real target with `--real-io`) |
| `close-window` | optional `id` | destroys the destination, as when the user closes it |
| `clipboard-set` | `text`, or `image` (`width`, `height`, optional `seed`, `header_only`, `dib_only`) | simulates an external copy through the normal capture rules; `image` stages a synthetic PNG, `header_only` skips encoding for size-cap checks and `dib_only` writes only `CF_DIB` in `--real-io` |
| `clipboard-get` | — | reads the simulated (or real) clipboard and reports `text`, `kind` (`text`/`image`/`empty`) and image metadata (`width`, `height`, `bytes`) |
| `action` | `name`, optional `index`/`text`/`text2` | triggers tray or editor actions such as `toggle-capture`, `capture-pause`, `open-history`, `open-buddybar`, `open-catalog-editor`, `open-settings`, `settings-set-delay`, `settings-set-scale`, `settings-set-animations` (`index` 0 on, 1 off, 2 Windows), `settings-set-theme` (`index` 0 Windows, 1 light, 2 dark), `settings-set-language` (`index` 0 auto, 1 Italian, 2 English), `settings-tab`, `settings-toggle-capture`, `settings-toggle-images`, `settings-toggle-auto-update`, `settings-toggle-buddybar`, `settings-toggle-buddybar-mode` (`index` 0 compact, 1 expanded), `settings-toggle-buddybar-content`, `settings-toggle-buddybar-apps`, `settings-toggle-buddybar-close`, `settings-check-updates`, `settings-open-releases`, `settings-pick-shortcut-window`, `settings-pick-clipboard-window`, `settings-finish-window-pick` (with `index` as a simulated window id), `settings-cancel-window-pick`, `settings-retention-step`, `settings-max-entries-step`, `settings-max-history-step`, `settings-start-record`, `settings-record-key` (with `text` as the key token and `text2` = `down`/`up`), `settings-confirm-limit`, `settings-cancel-limit`, `settings-open-folder`, `settings-close`, `snippet-save`, `clipboard-edit`, `clipboard-save`, `clipboard-cancel`, `history-pin`, `editor-save-profile`, `editor-upload-icon`, `editor-extract-icon`, `editor-reset-icon`, `quick-primary`, `quick-menu-toggle`, `quick-menu-execute`. The icon actions stage synthetic PNGs in simulated mode and never read personal files. Update checks use a synthetic newer release in simulated mode. |
| `open-buddybar` | none | opens the command bar using synthetic app entries in simulated mode |
| `buddybar-query` | `text` | updates Buddybar's clipboard, snippet, app, catalog, Shell, Script, and `:` text expansion results |
| `buddybar-select` | `index` | executes the selected simulated result |
| `buddybar-close` | none | closes Buddybar |
| `action` (Shell settings) | `name` = `settings-toggle-buddybar-shell` or `settings-set-buddybar-shell-terminal` (`index` 0 PowerShell, 1 CMD, 2 WSL) | changes the Buddybar Shell preferences |
| `action` (simulate Shell launch failure) | `name` = `buddybar-shell-unavailable`, `index` = 1 to fail or 0 to restore | simulates a missing shell executable for both routes |
| `action` (Shell prefixes) | `name` = `settings-set-buddybar-shell-prefix`, `index` (0 inline, 1 terminal), `text` | saves the prefix if it is valid |
| `action` (Kill processes settings) | `name` = `settings-toggle-buddybar-kill`, `settings-set-kill-prefix` (`text`) | toggles the simulated Kill processes action or changes its prefix; `.kill ` lists the simulated processes and Enter records the killed PID in `runtime.buddybar_killed_processes` without touching real processes |
| `action` (Home Assistant settings) | `name` = `settings-toggle-buddybar-ha`, `settings-set-ha-prefix` (`text`), `settings-set-ha-url-internal` (`text`), `settings-set-ha-url-external` (`text`), `settings-set-ha-token` (`text`), `settings-remove-ha-token`, `settings-toggle-buddybar-ha-keep-open`, `settings-test-ha-connection`, or `buddybar-ha-network-fail` (`index` 1 to fail, 0 to restore) | changes the simulated Home Assistant preferences, saves the encrypted token, toggles keep-open, simulates a connection test and entity states, or forces network failures; simulated `.ha` actions are recorded in `debug.ha_actions` |
| `action` (Script settings) | `name` = `settings-toggle-buddybar-scripts`, `settings-set-buddybar-script-prefix` (`text`), `settings-new-script`, `settings-edit-script` (`index`), `settings-save-script` (`text` name, `text2` source, `text3` alias), `settings-cancel-script`, `settings-delete-script` (`index`), `settings-confirm-script-delete`, `settings-cancel-script-delete`, `settings-edit-script-alias` (`index`), `settings-save-script-alias` (`text` alias), or `settings-cancel-script-alias` | toggles script routing, saves a non-colliding prefix, or edits, saves and deletes a synthetic script draft including its optional alias |
| `action` (Script consent) | `name` = `buddybar-script-add-folder` (`text` path), `buddybar-script-remove-folder` (`index`), `buddybar-script-approve` (optional `text` path), `buddybar-script-refuse`, or `settings-revoke-script-permissions` (`index`) | changes pending folder permissions or revokes consent; debug mode records execution without accessing files |
| `action` (text expansion) | `name` = `settings-toggle-expansion`, `settings-set-expansion-date-format` (`index` 0 short, 1 ISO, 2 long), `settings-set-expansion-time-format` (`index` 0 24-hour, 1 12-hour), `settings-new-expansion`, `settings-edit-expansion` (`index`), `settings-save-expansion` (`text` name, `text2` content), `settings-cancel-expansion`, `settings-delete-expansion` (`index`), `settings-confirm-expansion-delete`, or `settings-cancel-expansion-delete` | enables/disables expansions and configures formats and CRUD in the synthetic settings flow; content is not returned in `/state` |
| `focus` (Script editor) | `field` = `script-source` | focuses the editor so `key` exercises Tab, Shift+Tab, Enter and Undo without running a worker |
| `wait` | `ms` | lets real timers (configured preview delay, 10 ms delivery) run |
| `target-reset` | — | clears the `--real-io` target log |
| `quit` | — | exits the app cleanly |

Each `/command` waits for queued database writes and applies their results
before responding, so state and snapshots stay deterministic despite the
background writer thread.

In simulated mode the shortcuts and pastes that would be sent to the
destination are recorded in `debug.delivered` instead of reaching the desktop;
foreground windows are virtual and the clipboard lives in memory. Quick
actions that open links or compose email are recorded in `debug.opened` and
never launch external applications in debug mode. Buddybar Shell records
terminal launches in `debug.shell_launches` and simulates inline results in
`debug.inline_shell_runs`. It does not start commands, even in `--real-io`.

Run the automated acceptance script after building:

```powershell
cargo build --locked
powershell -ExecutionPolicy Bypass -File scripts\debug-smoke.ps1
```

It drives simulated mode end to end (overlay, search, catalog favorites and
default restore, clipboard text and image capture, editing and paste, snippets,
catalog editor, settings and persistence, hotkeys, pause/resume and persistence
across restart) and then the opt-in `--real-io` checks (real foreground
activation, `SendInput`, system clipboard and paste into the debug target
window). Pass `-SkipRealIo` to avoid the temporary focus change, or
`-SkipSimulated` to run only the real-IO checks.

The debug driver verifies application logic and the view models. It does not
replace manual checks of the physical keyboard hook, real foreground-app
detection for arbitrary applications, tray interaction, DPI, visual rendering
or copying images between third-party applications with real clipboard formats.

## Project scope

Windows is the first target. The design reserves platform-specific code for native desktop integration. macOS and Linux support are planned after the Windows release.

See [AGENTS.md](AGENTS.md) for the architecture, roadmap and milestone acceptance criteria. The project uses the [MIT license](LICENSE).
