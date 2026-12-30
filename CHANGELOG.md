# Changelog

All notable changes to ShortcutBuddy_R are listed here. Versions follow Semantic Versioning and dates use ISO format (YYYY-MM-DD).

## 1.3.0 - 2026-12-30

### Added

- Script code field: the icon in its bottom-right corner opens an expanded
  editor popup, with line numbers and the same Tab, Enter and Ctrl+Z behavior.
- Settings > Generale: accent color with six presets (blue, indigo, violet,
  green, orange, pink) or Follow Windows. The choice applies immediately to
  every window and to notifications.
- Script editors color JavaScript and PowerShell 7 keywords, strings, comments
  and numbers, and use Cascadia Mono when installed (Consolas otherwise).
- Automatic database backup before schema migrations, keeping the latest five
  encrypted backups in `history.backups`.
- First-run tutorial with four steps (shortcut reminder, Buddyclip, Buddybar
  and a summary), shown automatically only on a new database and reopenable
  from Settings > Informazioni > Rivedi il tutorial. Screenshots follow the
  selected light or dark theme.
- Full JSON backup in Settings > Generale: exports and imports catalog profiles,
  shortcuts, scripts, snippets and portable settings. API keys, tokens and
  script storage are excluded; import is additive and applies after a restart.

### Changed

- Updated the Linux-only transitive dependencies `zbus` to 5.19.2 and
  `zvariant` to 5.15.2 to address RUSTSEC-2026-0740 and RUSTSEC-2026-0741.

### Fixed

- Line numbers are visible again in the script code editor with both light and
  dark themes, stay aligned while scrolling and scroll smoothly.
- Settings > Generale scrolls so the accent color row stays reachable.
- Starting ShortcutBuddy while it is already running opens Settings in the
  existing process instead of starting a second instance.

## 1.2.1 - 2026-12-29

### Added

- Quick Home Assistant guide in Settings, opened from the ⓘ button beside the
  start prefix.

### Fixed

- Removed the redundant "Attiva"/"Disattivata" labels beside the Buddyclip
  capture switches.
- Settings no longer shows the native title bar after losing and regaining
  focus.
- Use the ShortcutBuddy logo instead of the generic Windows icon for the tray
  and windows, and keep Buddybar and the splash screen out of the taskbar.
- Report "ShortcutBuddy è aggiornato." when GitHub has no published latest
  release, instead of claiming no release is available yet.

### Changed

- Updated the transitive Linux-only dependency `zbus` to 5.19.1 to address
  RUSTSEC-2026-0724.

## 1.2.0 - 2026-12-29

### Added

- Persistent, encrypted per-script storage with `buddy.storage.get(key)`,
  `buddy.storage.set(key, value)` and `buddy.storage.remove(key)` in
  JavaScript, plus `Buddy-StorageGet`, `Buddy-StorageSet` and
  `Buddy-StorageRemove` in PowerShell. Keys are 1-64 ASCII letters, digits,
  `.`, `_` or `-`; values are UTF-8 strings up to 64 KiB; each script stores at
  most 50 keys and 256 KiB in total. Values survive restarts and alias-only
  edits, are deleted with the script, require API approval, and are never
  written to logs.
- Background script mode: `buddy.background(label?)` (JavaScript) or
  `Buddy-Background label` (PowerShell) detaches a script from Buddybar.
  Buddybar closes automatically, the execution limit becomes ten minutes, and
  up to three scripts can run at once. Notifications open a viewer with the
  full output and exit status, or **Annulla** to stop a running job. Interactive
  dialogs and the snippet picker are unavailable in background mode, and
  exiting ShortcutBuddy stops all background scripts.
- Binary file access for authorized script folders with
  `buddy.files.readBase64(folder, path)` and
  `buddy.files.writeBase64(folder, path, base64Text)`, plus the PowerShell
  helpers `Buddy-ReadFileBase64` and `Buddy-WriteFileBase64`. The 256 KiB
  limit applies to decoded bytes.
- Clipboard history tools in the manager: **Ctrl+T** cycles the filter between
  all entries, text only and images only, and **Ctrl+Shift+Delete** asks for
  confirmation before clearing unpinned entries while keeping pinned ones.
- Ghost completion across Buddybar and search fields:
  - Buddybar completes enabled module prefixes when you type `.` (`.exec`,
    `.search`, `.find` and the other enabled actions), saved script aliases,
    text expansions, and the first result whose title starts with the typed
    query, even when the selected row matched only in its detail.
  - The arrow keys move the selection and update the ghost hint; Tab completes
    it.
  - Clipboard history and shortcut overlay search fields also show ghost
    completion and accept it with Tab.

### Changed

- Split the large storage and Windows platform modules into focused files
  (`storage/migrations.rs`, `storage/catalog.rs`, `storage/scripts.rs`,
  `storage/snippets.rs`, `storage/clipboard.rs`, `storage/preferences.rs`,
  and separate Windows modules for Buddybar, clipboard history, settings,
  catalog, notifications, scripts and debug). This is an internal refactor
  with no intended behavior changes.
- Improve responsiveness: script, alias, expansion and AI metadata stay in
  memory; application icons load in the background; the clipboard history
  cache loads on the writer thread; image previews decrypt and decode on a
  worker thread; AI, Home Assistant and update requests reuse HTTP agents;
  foreground profile lookups are cached; and live file search caches directory
  listings between keystrokes.
- Rename the Settings **Appunti** section and its related labels and hotkey
  descriptions to **Buddyclip** in Italian and English.
- Remove the **CTRL F** hint chip from the clipboard search field; search
  fields no longer show key hints.
- Reorder the tray menu action handling so the menu closes before a window
  opens, and activate Settings through the shared window activation helper.

### Fixed

- Keep Buddybar result rows aligned to the top while inline shell and scripts
  run; the Output panel stays below the list with an 8 px gap instead of
  overlapping or shifting the rows.
- Script ghost completion now follows the selected script while navigating
  results with the arrow keys.
- Fix the tray menu's **Impostazioni** and **Modifica catalogo** actions after
  the clipboard manager was opened and closed without selecting anything: the
  new window now receives foreground focus reliably.
- Fix clipboard manager keyboard handling when focused: **Ctrl+T**, **Ctrl+C**
  and **Ctrl+Shift+Delete** work through both the Slint key handler and the
  global hook, and the manager no longer consumes other apps' keys when out of
  focus.
- Improve the clipboard manager window: clear-history uses a centered
  confirmation dialog instead of a truncated status message; the modal title
  bar and foreground focus are restored reliably; and the previous translation
  placeholder bug (`%1` shown literally) is fixed.
- Hide the script worker console window in debug builds as well as release
  builds by spawning it with `CREATE_NO_WINDOW`.
- When a script detaches into the background, Buddybar closes instead of
  leaving a stale "Tempo limite raggiunto" output panel.

## 1.1.0 - 2026-12-27

- Add the optional Kill processes module to Buddybar under File search in
  Settings → Buddybar → Available actions (disabled by default, `.kill` prefix
  editable). `.kill ` lists every running process with its PID, filtering as
  you type; ghost autocomplete and Tab complete the name, and Enter terminates
  the selected process. The PID and creation time are checked again before
  termination; ShortcutBuddy itself, protected system processes and processes
  requiring higher privileges are refused with a clear message. The success
  feedback stays visible and the list updates after a kill.

- Fix the Buddybar compact mode not resizing the window, the text expansion
  settings layout overflowing its card and leaving empty space when open, and
  the available-actions order (Kill processes after File search, Home Assistant
  last). Remove the redundant shortcut pill from Clipboard, widen that window
  so the single-row footer fits, and remove the Esc hint from the shortcut
  search field. Dispatch tray menu actions before hiding the popup and ignore
  transient foreground changes while it activates, so clicks on Settings or
  Exit are no longer lost.

- Add the optional Home Assistant module to Buddybar in Settings → Buddybar →
  Available actions. Configure internal and external URLs plus an encrypted
  long-lived token, test the connection in the background, and use `.ha` to
  list recent entities, search states by name or `entity_id`, and run actions
  with the `.ha <entity> <action>` syntax (`on`/`off`/`toggle`, `run` for
  scenes and scripts, `trigger`/`on`/`off` for automations, `press` for
  buttons). Executing an action closes Buddybar and reports failures in the
  notification viewer; read-only entities open a state viewer. `.ha` rows show
  state-aware icons and colors, typing offers ghost autocomplete for entity
  names and action verbs (Tab completes), and selecting an entity moves the
  cursor to the end of the query. An optional Home Assistant-only setting
  keeps Buddybar open after a command, preserving the query, showing a short
  “Comando inviato” confirmation and refreshing entity states and icons after
  the command completes. The settings note warns that `http://` sends the
  token unencrypted on the local network. Requests fall
  back from the internal to the external URL only on network or timeout
  errors, HTTP 403 responses are reported as access denials (IP ban or proxy),
  failed authentication is not retried while Buddybar stays open, states are
  kept in memory only, and the token never appears in logs or plaintext
  storage.

- Replace the native tray context menu with a Slint popup in the app style
  that follows the selected light/dark theme and Windows accent color. It
  supports mouse hover, Up/Down, Enter/Space and Escape, closes on outside
  clicks or focus loss, and keeps the same actions (catalog editor, capture
  toggle, settings and exit).

- Add an optional unique alias to saved Buddybar scripts. Type `.bw args` to
  run a script whose alias is `.bw` with the same argument parsing, consent,
  worker limit and output handling as `.exec`. Aliases are case-insensitive,
  reject collisions with built-in prefixes and other aliases (including
  collisions introduced by editing a built-in prefix), are removed with the
  script and do not revoke consent when only the alias changes. The script
  editor and list show the alias, and it can be changed directly from the list
  without opening the editor; existing databases migrate without changing
  saved scripts. Prefix validation and documentation are updated.

- Add the optional File search module to Buddybar in Settings → Buddybar →
  Available actions. It is enabled by default with the `.find` prefix and
  searches the configured folders (Desktop, Documents and Downloads by default;
  add or remove folders with the native picker) using a debounced live walk of
  the internal engine, or the optional Voidtools Everything backend when
  selected (over the running app's IPC protocol, no extra DLL). Enter opens the
  selected file or folder in its default application;
  missing or unavailable Everything shows a message. Prefixes share the same
  registry as the other actions.

- Add per-command provider selection to `.ask` and `.search`: use
  `.ask @chatgpt <question>` (aliases `@openai`, `@opencode`/`@go`, `@claude`,
  `@gemini`) or `.search @google <text>` (alias `@duckduckgo`/`@ddg`) for one
  request without changing the configured default. Typing `.ask ` or
  `.search `, or a partial `@` reference, lists the configured AI providers
  (only those with a saved key) or search engines with ghost completion; Tab
  completes `@name ` and Enter on a list row inserts the reference without
  sending. Unknown references and unconfigured providers show a clear message.
  Documentation is updated in the README and the IT/EN strings.

- Add the optional Web search module to Buddybar in Settings → Buddybar →
  Available actions (after Shell). Choose DuckDuckGo (default) or Google from a
  dropdown and optionally change the `.search` and `?` prefixes. A space is
  required after the prefix; `.search <text>` or `? <text>` opens the encoded
  query in the default browser and closes Buddybar according to the close
  setting. Prefixes are validated in one shared registry across Shell, Script,
  AI and Web search, both on save and when loading saved settings.

- Use the Windows certificate store for HTTPS requests (AI and update
  checks), fixing TLS failures with the native provider. AI requests now allow
  responses up to 1 MiB and a 90-second timeout, show a short transport detail
  on network failures, and read Gemini's array-wrapped provider error messages.

- Add the optional AI module to Buddybar: enable it in Settings → Buddybar →
  Available actions, choose the provider from a dropdown (OpenAI, OpenCode Go,
  Claude or Gemini), save an encrypted API key per provider, choose the model
  and optionally change the `.ask` prefix. `.ask <question>` closes Buddybar, shows a
  notification while the model is asked, and opens the answer in the viewer
  when it arrives; errors open the same viewer and a new question cancels the
  previous request. Questions and answers are not saved or logged.

- Script notifications are now clickable: clicking a notification bubble hides
  it and opens the full message in a viewer with a copy button, Esc and close.
  The viewer opens without stealing focus, adapts to the current theme and DPI,
  and the existing `buddy.notify(text)` / `Buddy-Notify` API is unchanged.

- Add an interface theme choice in Settings → Generale: **Segui Windows**
  (default), **Chiaro** or **Scuro**, using the Windows accent color. Theme
  changes apply immediately to every window, the shortcut overlay, Buddybar
  and the clipboard manager without a restart. Settings, Catalog and the
  Clipboard/Snippet manager now have minimize, maximize/restore and close
  buttons, and double-clicking a custom title bar toggles maximize. Settings and
  Catalog no longer stay always on top; the clipboard/snippet manager keeps its
  previous always-on-top behavior. The `.exec` script list now keeps the normal
  Buddybar results height instead of shrinking like an inline Shell, arrow keys
  move the selected script, shows the missing suffix of the best matching script
  as a ghost hint, and Tab completes that script name (moving the caret to the
  end and starting the argument list). The Buddybar footer keeps its divider
  above the key legend. All main windows now share rounded corners, a subtle
  border, and the same full-width footer bar style; Buddybar, Settings,
  Catalog, Clipboard/Snippet manager, the shortcut overlay and the window
  picker use consistent rounded window frames. Personal text-expansion row
  actions align with their text, the shortcut overlay no longer shows the
  "LIVE" badge, and the search hint badge is vertically centred. The script
  notification bubbles now follow the selected light or dark theme; clicking
  outside Buddybar closes it like Esc; the activation-delay slider snaps to its
  50 ms steps so clicks and drags register every time; the date-format buttons
  fit their labels; and the Settings footer only shows its Esc shortcut.

- Require approval for new or changed Buddybar scripts. Existing JavaScript
  scripts retain execution access without automatically receiving new API
  permissions. Approved JavaScript scripts can read and write clipboard text
  and show five-second, non-activating notification bubbles outside Buddybar;
  the worker's execution budget pauses while it waits for an API response.
  Scripts run with a fifteen-second limit (dialog waits excluded).
  Scripts can also authorize folders and manage text files and directories only
  inside those folders. `buddy.snippets.pick()` shows a searchable snippet
  picker, returns only the selected content, pauses the timeout while waiting
  and stops execution on cancel. Script dialogs provide message, text,
  masked password, Yes/No confirmation and multi-choice prompts; passwords stay
  in memory, waits pause the timeout and cancellation stops execution. Add
  PowerShell 7 scripts in the editor with trusted-code warning, `pwsh` execution,
  the same Buddybar API helpers, and a clear localized error when `pwsh` is
  missing. The script execution timeout is now fifteen seconds. Add
  `sample-script.md` with JavaScript and PowerShell examples to the portable ZIP,
  colored JS/PS badges in the saved script list, and an **Apri sample-script.md**
  button with a PowerShell example in the script guide dialog.

- Add `:` text expansions to Buddybar with four built-in local date/time
  commands and encrypted, editable personal entries. Live filtering and Enter
  paste to the captured original window; missing or changed destinations
  cancel delivery. Date and time formats are configurable in Buddybar settings.
  The HTML prototype was approved before implementation.
  Keep the Buddybar result window at its normal height for `:` queries and
  provide a default-on enable switch aligned with the other Buddybar actions.
  Recognize the default Ctrl+\ shortcut on Italian keyboards, where its key
  reports a different Windows virtual-key code than on US keyboards. Activate
  Buddybar before focusing its search field so typed keys stay in the command
  bar.

- Add an optional Script action to Buddybar. Type `.exec ` to list saved scripts
  and filter by name, then press Enter to run a selection. Quoted and escaped
  command-line arguments are passed as separate strings to `main(args)`. Each
  script runs in a Boa worker process with bounded output and a fifteen-second
  timeout. Script settings, the `.exec` prefix and the encrypted local script
  catalog can be managed independently from Shell; the `sample` seed is added
  only once. Script settings include an Italian/English usage popup with
  synchronous and asynchronous examples. The script editor shows line numbers
  and supports Tab/Shift+Tab and automatic newline indentation.

- Add an optional Shell action to Buddybar. Run `> command` to see output and
  the exit code in Buddybar. Run `.shell command` to open a terminal and keep it
  open after execution. Enable Shell and choose PowerShell, CMD, or WSL in
  Buddybar settings. WSL uses the default Linux distribution. Expand the Shell
  row to set a prefix for each action.

- Add a configurable Buddybar command window with compact and expanded modes,
  clipboard and snippet search, installed-app search from Start Menu shortcuts
  and registered Windows apps, plus actions for the clipboard manager, snippets,
  shortcut catalog and Settings. Clipboard results
  restore only to the clipboard; snippet delivery uses the captured original
  window and is cancelled after a focus change. The Buddybar hotkey defaults to
  `Ctrl+\`, and its enabled state, search sources and close-after-execution
  behavior are configurable in Settings. The Buddybar layout follows the
  command-bar mock; the feature remains in progress on its dedicated branch.

## 1.0.0 - 2026-12-23

- Add an optional automatic update check in Settings → Informazioni. It is off
  by default; when enabled, it checks at startup and every six hours. Manual
  checks remain available. Requests run in the background with Windows native
  TLS, an eight-second timeout and a bounded response; the app reports the
  latest version and opens the portable release page without downloading or
  installing anything. A UI watchdog also clears a stuck check and allows a
  retry. If GitHub has no latest release yet, the app reports that instead of
  a failed check.
- Mark the Windows US keyboard-layout and mixed-DPI checks as complete, and
  correct the README milestone status. Add a tag-triggered GitHub Actions
  workflow that provides a portable Windows x64 ZIP as a downloadable artifact
  on pushes to `main` (with the executable and README uploaded directly, so
  GitHub's artifact ZIP is not nested) and publishes the portable ZIP as a
  GitHub Release for `v*` tags. It uses artifact actions on Node 24. It does
  not install or uninstall the app and does not include or delete user data.
- Make the whole user interface bilingual (Italian and English). Slint markup
  now compiles from `ui/main.slint` through `slint-build` so its strings use
  `@tr`, and the English catalog (`translations/en/LC_MESSAGES/shortcutbuddy-r.po`)
  is bundled into the executable; Italian is the source language, so no Italian
  catalog is needed. Rust-managed texts (tray, dialogs, status and error
  messages) translate through a new `lang` module that maps the fixed Italian
  strings and falls back to Italian for unknown ones. Settings → Generale gains
  the **Lingua** choice (**Segui Windows** default, **Italiano**, **Inglese**)
  stored in the existing `preferences` table; the language is resolved before
  the first window renders and `select_bundled_translation` runs right after it
  exists, so choosing another language in Settings re-translates all open
  windows immediately. Existing
  installs keep Italian on Italian Windows; on English Windows the interface
  switches to English after the upgrade. The shortcut overlay's leftover English
  labels and status lines were normalized to Italian first, and the built-in
  fallback profile ("Scorciatoie comuni" and its labels) now translates too;
  the 526 seeded Java catalog rows remain original user-editable data. Debug builds accept
  `--lang it|en|auto`, the snapshot reports `language`, `language_mode` and the
  translated preview badge, `settings-set-language` exercises the choice and
  `scripts/debug-smoke.ps1` gained an English section checking translated rows,
  badges, quick actions and preference persistence across restart. Actual
  `@tr` rendering still needs a visual check on a real desktop (with the
  physical hook, tray and DPI checks already listed for M1).
- Add a **Snippet** section to Settings with three native file-dialog actions:
  export the whole snippet collection to a versioned JSON backup preserving
  title, tags and exact content, import that backup while adding missing
  snippets and skipping existing or repeated ones, or export a ZIP with one
  UTF-8 `.txt` per snippet named from its title with tags omitted. Imports
  validate the entire file and write in one transaction; duplicate titles in
  the ZIP get numbered suffixes and invalid Windows names are sanitized.
  Exported files are not encrypted and contain snippet text in clear.
- Rename the first Settings section from **Promemoria** to **Generale** and
  remove its temporary-suspension note. Add an **Animazioni** choice
  (**Attive**, **Disattive**, **Segui Windows**); the default follows Windows
  and every mode applies immediately and persists in the existing preferences.
- Add a **Cattura immagini** switch under **Appunti** (on by default). Turning
  it off ignores image-only clipboard copies while keeping text capture,
  existing image entries, restore and exclusions unchanged.
- Add **Scegli finestra…** to both exclusion lists: Settings minimizes, a
  topmost non-activating prompt asks for the app window, and the consumed click
  adds that window's executable using the existing validation and duplicate
  errors. Esc/right-click cancels; unreadable executables, UWP hosts and
  higher-privilege windows keep the manual and file-dialog fallbacks. The debug
  driver simulates the picker and the smoke script covers both lists.
- Capture clipboard images in the history manager. When the clipboard has no
  text, ShortcutBuddy stores an encrypted PNG snapshot (preferring the
  registered `PNG` format and converting `CF_DIB`/`CF_DIBV5` bitmaps) in schema
  v11, which migrates existing text databases without touching their entries.
  Images are limited to 8 MiB, 16384 px per side and 16 MP and share entry,
  byte, retention, dedupe, pin and exclusion rules with text. History rows show
  dimensions and size, the preview panel renders the selected image, and
  editing (F2) and quick actions are unavailable for images; text search only
  returns images with an empty query. Restoring writes the PNG plus a 24-bit
  `CF_DIB` fallback and uses the existing synthetic paste or keep-copied flow.
  The debug driver stages synthetic images in simulated and `--real-io` modes
  (including DIB-only input), and the acceptance script covers image capture,
  preview, dedupe, limits, pause, persistence and real clipboard formats.
- Add an **Esclusioni** section to Settings with two independent lists:
  **Scorciatoie escluse** and **Appunti esclusi**. Entries accept a manual
  `.exe` name or a file-dialog selection, are stored normalized without paths
  and reject duplicates or invalid names inline; the HTML prototype mirrors
  the unified page. Holding Ctrl in a shortcut-excluded app does not start the
  reminder overlay. Clipboard capture skips copies whose source app executable
  (clipboard owner window, falling back to foreground) is excluded, without
  touching existing history, dedup entries or pasting into excluded apps.
  Lists persist in the existing `preferences` table (no schema migration), and
  the debug driver exposes commands, snapshots and a simulated exclusions
  acceptance section.
- Simplify the tray menu to **Modifica catalogo**, **Abilita/Disabilita
  cattura**, **Impostazioni…** and **Esci**. The history, temporary capture
  pause/resume and monitor pause/resume entries are removed; Ctrl+Shift+F12 now
  toggles pause and resume of the shortcut reminder.
- Add a Settings window reachable from the tray menu with four sections:
  Promemoria (Ctrl hold delay 200–1000 ms, overlay scale 75–125%), Appunti
  (capture switch synced with the tray and Ctrl+Shift+F11, retention 1–365
  days, maximum entries 50–2000, maximum history size 1–50 MiB), Tasti globali
  (recordable pause/open-manager/toggle-capture shortcuts with duplicate
  rejection) and Informazioni (version, data folder, encryption note). Changes
  apply and save immediately; failed saves keep the previous value with an
  inline error. Lowering retention or a limit asks for confirmation, reports
  the unpinned entries it will remove and prunes atomically with the saved
  preference; pinned entries are never removed and can exceed the new limit.
  The reminder pauses while Settings is open and resumes on close only if it
  was active before. Existing installs keep the previous fixed defaults; all
  values live in the existing `preferences` table without a schema migration,
  and the debug driver exposes settings state and actions plus a new simulated
  settings acceptance section. The HTML prototype also includes the settings
  screen.
- Add application icons for catalog profiles: the shortcut overlay header and
  the catalog editor show the active app's icon, falling back to the existing
  glyph or initial. The foreground executable's icon is extracted in the
  background and cached in a new `application_icons` SQLite table (schema v10,
  migrates existing databases without touching catalog data). In the profile
  dialog, **Carica icona…** imports a PNG/ICO (maximum 1 MiB, normalized to a
  128 px PNG with alpha), **Da eseguibile…** extracts from a chosen `.exe`, and
  **Ripristina** returns to the automatic icon or fallback. Dialog changes stay
  in a draft until **Salva profilo**; manual icons are never overwritten by
  automatic extraction, and deleting a profile removes its icon.
- Add a clipboard-entry editor: in the history window **F2** opens a text-only
  modal prefilled with the selected entry, **Ctrl+S** saves and **Esc** cancels;
  the entry text, detected content kind and size update in place while its
  position, pin and capture timestamp stay unchanged. Empty text, entries over
  1 MiB, duplicates of another entry and edits that exceed the 10 MiB history
  limit are rejected with an inline error and change nothing. The pin shortcut
  moves to **F3** for clipboard entries, and the HTML prototype demonstrates the
  same flow.
- Offload clipboard captures, pin toggles, history and snippet deletions,
  snippet saves and catalog usage counters to a single FIFO database writer
  thread with a bounded queue. Clipboard captures are dropped only when the
  queue is full; pins and deletions update the in-memory snapshot immediately
  and reload it if the write fails; snippet saves keep the editor open until
  the writer acknowledges them; pending writes are drained on normal exit.
  Enable SQLite WAL with `synchronous=NORMAL` and make the debug driver flush
  the writer before returning each command.
- Render only a window of 40 snippet or recent clipboard rows around the
  selection and at most 12 pinned rows, shifting in pages only when the
  selection leaves the current window. The section header shows the total
  matching row count, snippet edit/delete buttons map to the global row after
  the window offset, and navigation inside a window updates only selection and
  preview.
- Keep an in-memory snapshot of decrypted clipboard history and snippets for
  the lifetime of the process: load it once on the first manager open, update
  it in place after captures, pins, deletions and snippet saves, precompute
  case-folded search text, and update only selection and preview while
  navigating instead of rebuilding the list on every arrow key. Pin reordering
  keeps the selected entry and expired entries are pruned when the manager
  opens.
- Add content-aware quick actions to the clipboard and snippet manager:
  Ctrl+Enter opens http/https links in the browser, composes percent-encoded
  `mailto:` emails, formats JSON with whitespace-only indentation that preserves
  key order and number text, indents XML/HTML conservatively while preserving
  text, CDATA and `pre`/`textarea`/`script`/`style` blocks, or tidies code by
  normalizing line endings and trimming trailing spaces and tabs. Formatting
  copies the result to the clipboard without changing the stored entry or
  snippet, and Enter then pastes that result; Ctrl+K opens the action menu,
  invalid content reports an error without touching the clipboard, and quick
  state resets on selection, query, tab, edit or delete changes. Record opened
  link/email URIs in the debug driver instead of launching external apps.
- Extend the HTML prototype with the quick action bar, Ctrl+Enter/Ctrl+K action
  menu, kind-specific simulated actions and a compact demo clipboard result,
  and show Ctrl+K in the manager footer.
- Keep the shortcut overlay closed when Ctrl is held while the clipboard or
  snippet manager is open, and show Ctrl+K in the manager footer.
- Encrypt clipboard text, snippet titles, contents and tags at rest with
  AES-256-GCM in schema version 9; wrap the random data key with Windows DPAPI
  in `history.key` beside the database, migrate existing plaintext rows in one
  transaction, vacuum the database to scrub old plaintext, fail cleanly when
  the key is missing or invalid, and clear loaded entries when the manager
  closes.
- Deduplicate clipboard history entries that differ only in line endings or
  trailing whitespace, keeping the latest text at the top and preserving pins;
  merge existing duplicate rows when opening the database.
- Recognize clipboard and snippet text kinds (JSON, XML/HTML, code, link,
  email, plain text) at capture and save time, store the kind in schema
  version 8 with a backfill for existing rows, label list rows, show a type
  badge in the preview, render structured and code previews in Consolas while
  keeping the stored text unchanged, and use a generic preview title in
  clipboard mode.
- Add clipboard content-type recognition to the HTML prototype: JSON, XML/HTML
  and code use a monospace preview and type badge, while links, emails and
  plain text keep the UI font; the same recognition applies to snippets.
- Add consistent low-motion interface transitions based on Motion's tween and
  stagger model: overlay entry and search reveal, synchronized clipboard search
  and preview resizing, slide-in snippet and catalog editors, animated dialogs,
  stacked status bar, error fades, favorite pop feedback and button press
  states; honor the Windows “Show animations” setting by disabling transitions.
- Redesign the catalog editor to match the prototype and other manager windows:
  searchable profile rail, searchable shortcut list with favorites and usage
  counts, slide-in shortcut editor with live key recording, default-key draft
  restoration, inline validation, profile dialog and confirmed delete dialogs;
  save shortcuts with Ctrl+S, toggle favorites with F2, and guard unsaved drafts.
- Add a catalog editor page to the HTML prototype with a profile rail, searchable
  shortcut list, favorite toggles, live key recording, default-key restore,
  validation and confirmed delete dialogs.
- Fix clipboard manager keyboard shortcuts when its window has focus and after
  reopening: route all manager keys through the Slint view, keep window
  visibility and focus in sync, ignore foreground events during activation, and
  reset the clipboard hotkey so Ctrl+Shift+V reopens with one press.
- Add Ctrl+S to save the current catalog shortcut and the snippet editor.
- Unify the clipboard and snippet manager with the shortcut overlay and UI
  prototype: shared window header, search field, section labels, list cards,
  fixed keyboard footer, compact snippet actions, centered modal editor and
  delete dialogs with a dimmed backdrop, and tag borders.
- Add a debug-build-only headless driver (`--debug`) with a loopback JSON
  endpoint to simulate keyboard input, foreground windows, clipboard and
  deliveries for every feature, an isolated `--data-dir` database, and an
  opt-in `--real-io` mode using the real foreground window, `SendInput` and
  system clipboard with a debug target window; add `scripts/debug-smoke.ps1`.
- Show the selected clipboard entry or snippet in an animated side preview panel
  with its full text, and widen the manager window to fit it.
- Restyle the snippet manager with shortcut-matched controls, compact actions
  and transitions; fix editor focus, Escape navigation, list clipping and
  right-aligned snippet actions; prevent held or repeated Tab key events from
  toggling modes twice.
- Always create a separate snippet from the new-snippet form, expand the manager
  window and animate row selection and editor entry.
- Add a persistent, searchable snippet manager with hashtags, create/edit/delete
  controls and safe paste to the original foreground application.
- Add a searchable snippet manager to the HTML prototype, with tagged snippet
  creation, editing and deletion, simulated paste, and Tab switching.
- Show up to four shortcut rows with favorites or five without, keeping rows
  top-aligned and scrolling the remaining results.
- Give shortcut keycaps a subtle raised appearance and harmonize typography,
  translucency and selection transitions across the shortcut and clipboard views.
- Use the native Acrylic backdrop for clipboard history when Windows supports it.
- Keep the shortcut overlay's keyboard-navigation hints visible in a fixed
  footer below the shortcut list.
- Avoid underflow when pressing Left at the first item of a shortcut-grid row.
- Restyle the clipboard history window to match the prototype, including
  separate scrollable pinned/recent sections, content-type labels, Space-to-open
  search, Escape-to-close search and subtle list transitions.
- Animate shortcut-overlay entry and selected-item scrolling with short,
  low-motion transitions.
- Keep horizontal navigation on its current grid row and make favorite stars
  visible on shortcut cards.
- Render shortcut labels in semibold and left-align search text.
- Polish the shortcut overlay with subtle translucency, soft card shadows and a
  brighter selected-state glow.
- Add the Windows Acrylic backdrop, with blur fallback, and collapse the
  favorites section completely when there are no favorites.
- Use Slint's OpenGL renderer so the transparent window can reveal the native
  backdrop.
- Expand the shortcut overlay to the target monitor's usable area, show up to
  five favorites before a three-column shortcut grid, and navigate spatially
  with all arrow keys. Space opens search; Esc closes search before cancelling.
- Center the shortcut suggestion overlay on the work area of the original
  destination window's monitor.
- Hide the console window in Windows release builds while keeping it available
  for debug diagnostics.
- Show the original Java splash image during startup, and use its logo for the
  Windows executable, tray and application windows.
- Seed the Java default catalog (17 applications, 526 shortcuts) and use its
  app-specific shortcuts in the overlay.
- Filter catalog entries while searching, and keep long shortcut lists in a
  bounded, keyboard-following scroll area.
- Toggle catalog favorites with F2 and restore default shortcut keys with an
  F3 prompt that requires Enter confirmation and supports Esc cancellation.
- Expire clipboard history entries 30 days after their last copy while keeping
  existing entries through the database upgrade.
- Pin clipboard history entries with F2 to protect them from expiration and
  automatic eviction while keeping the existing history limits.
- Add a keyboard-accessible catalog editor for application profiles and
  shortcuts, including key recording, default-key restoration and confirmed
  deletion of custom entries.
- Add opt-in Windows clipboard text history with persistent enable/disable,
  temporary pause, SQLite storage, deduplication, search, automatic paste and
  deletion.
- Reserve Ctrl+Shift+V globally to open clipboard history and Ctrl+Shift+F11
  to toggle capture; the tray also provides history and capture controls.
- Limit clipboard history to 1 MiB per entry, 500 entries and 10 MiB total.
- Add a Windows global-input monitor with a 300 ms Ctrl hold threshold,
  foreground-window capture, and cancellation on focus changes.
- Add a Windows Slint overlay with arrow-key navigation, Enter selection, and
  Esc cancellation.
- Send the selected shortcut after the overlay closes and Ctrl is released,
  only while the original window remains foreground.
- Show static Chrome and Notepad shortcut profiles based on the foreground
  executable, with a generic profile for unsupported or unrecognized apps.
- Add a Windows tray menu to pause, resume, or exit the input monitor.
  Ctrl+Shift+F12 pauses the monitor without closing the app.
- Add profile-scoped, case-insensitive overlay search, activated with Space.
