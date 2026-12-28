# ShortcutBuddy script examples

Open **Settings → Buddybar → Available actions**, enable **Script**, then select
**+ Nuovo** in the script list. Choose **JavaScript** or **PowerShell 7**, enter
a name, optional description and code, and select **Salva script**.

Run a saved script from Buddybar with `.exec <name> [arguments…]`. Quoted or
escaped arguments arrive as separate strings. The first run asks for
authorization; changing the code or language asks again. Scripts have a
15-second active execution limit. Waiting for a Buddybar dialog, snippet picker
or other API does not consume that budget. Press Esc or **Annulla esecuzione**
during an interactive prompt to stop the script.

Assign an optional **Alias** in the script editor or directly from the alias
badge in the saved script list (select **Alias** on a script without one), for
example `.bw`, to call the same script with `.bw [arguments.]` instead of
`.exec bw [arguments.]`. Aliases are unique across built-in prefixes and other
aliases; a bare alias shows the script row and Enter runs it without arguments.

Personal script source is encrypted at rest. Never print passwords or private
data unless you intend to place it in the script output.

## JavaScript

JavaScript scripts export `main(args)` or `async main(args)` and return an
integer exit code from 0 to 255. Use `console.log()` and `console.error()` for
output.

### Arguments and notification

```js
export function main(args) {
  const who = args.length ? args.join(", ") : "mondo";
  console.log(`Ciao, ${who}!`);
  buddy.notify("Script completato");
  return 0;
}
```

Run `.exec saluta "due parole"` to receive `["due parole"]`.

### Clipboard and dialogs

```js
export async function main() {
  const copied = buddy.clipboard.readText();
  console.log(`Appunti: ${copied.length} caratteri`);

  buddy.dialogs.message("Messaggio informativo");
  if (!buddy.dialogs.confirm("Aggiornare il testo negli appunti?")) {
    return 0;
  }

  const name = buddy.dialogs.text("Nome", "Mario");
  const color = buddy.dialogs.choice("Colore", ["Rosso", "Blu", "Verde"]);
  const pin = buddy.dialogs.password("PIN");
  console.log(`Ciao ${name}, colore ${color}, PIN ricevuto: ${pin.length > 0}`);

  buddy.clipboard.writeText(`Ciao ${name}`);
  return 0;
}
```

### Searchable snippets

```js
export function main() {
  const content = buddy.snippets.pick("firma");
  console.log(content);
  return 0;
}
```

The picker filters saved snippets by title, content and tags. The script
receives only the content of the selected snippet. The optional query argument
sets the initial search (maximum 200 characters).

### Authorized folders and files

During approval, paste one or more existing folder paths and select **Aggiungi**.
The displayed numbers identify the folders in the API calls below. Paths are
relative to the selected folder; `..`, absolute paths and links that escape the
folder are rejected. Text reads and writes are limited to 256 KiB.

```js
export function main() {
  buddy.files.writeText(0, "note.txt", "Testo di esempio");
  console.log(buddy.files.readText(0, "note.txt"));
  console.log(buddy.files.list(0).join("\n"));

  buddy.files.createDir(0, "archivio");
  buddy.files.rename(0, "note.txt", "archivio/nota.txt");
  buddy.files.writeText(0, "archivio/nota.txt", "Aggiornato");

  if (buddy.dialogs.confirm("Eliminare la nota di prova?")) {
    buddy.files.removeFile(0, "archivio/nota.txt");
    buddy.files.removeDir(0, "archivio");
  }
  return 0;
}
```

Folder authorization limits only the Buddybar `buddy.files` APIs.

## PowerShell 7

PowerShell scripts require **PowerShell 7** (`pwsh`) in `PATH`. Windows
PowerShell (`powershell.exe`) is not used. If `pwsh` is missing, Buddybar shows
a clear message and JavaScript scripts remain available.

PowerShell scripts receive arguments through `param([string[]]$Arguments)`.
Use normal PowerShell output (`Write-Output`) and `exit` for a non-zero exit
code when needed.

### Arguments and notification

```powershell
param([string[]]$Arguments)
if ($Arguments.Count -eq 0) {
  Write-Output "Nessun argomento"
} else {
  Write-Output ($Arguments -join " | ")
}
Buddy-Notify "Script PowerShell completato"
```

Run `.exec saluta "due parole"` to receive `["due parole"]`.

### Clipboard and dialogs

```powershell
param([string[]]$Arguments)
$copied = Buddy-ReadClipboard
Write-Output "Appunti: $($copied.Length) caratteri"

Buddy-ShowMessage "Messaggio informativo"
if (Buddy-Confirm "Aggiornare il testo negli appunti?") {
  $name = Buddy-ReadInput "Nome" "Mario"
  $color = Buddy-Choose "Colore" @("Rosso", "Blu", "Verde")
  $pin = Buddy-ReadPassword "PIN"
  Write-Output "Ciao $name, colore $color, PIN ricevuto: $($pin.Length -gt 0)"
  Buddy-WriteClipboard "Ciao $name"
}
```

Passwords are masked and stay in memory; Buddybar does not write them to logs
or the database.

### Searchable snippets

```powershell
$content = Buddy-PickSnippet "firma"
Write-Output $content
```

`Buddy-PickSnippet` accepts an optional initial search query (maximum 200
characters) and returns only the selected snippet content.

### Authorized folders and files

During approval, paste one or more existing folder paths and select **Aggiungi**.
The displayed numbers identify the folders in the API calls below.

```powershell
Buddy-WriteFile 0 "note.txt" "Testo di esempio"
Write-Output (Buddy-ReadFile 0 "note.txt")
Write-Output ((Buddy-ListFiles 0) -join "`n")

Buddy-CreateFolder 0 "archivio"
Buddy-RenameFile 0 "note.txt" "archivio/nota.txt"
Buddy-WriteFile 0 "archivio/nota.txt" "Aggiornato"

if (Buddy-Confirm "Eliminare la nota di prova?") {
  Buddy-RemoveFile 0 "archivio/nota.txt"
  Buddy-RemoveFolder 0 "archivio"
}
```

PowerShell 7 is trusted code: it can access files and the system directly
outside the authorized folders with PowerShell or .NET. Authorization and
folder limits apply only to the Buddybar API helpers below. The editor shows
this warning when PowerShell 7 is selected.

## API reference

Limits: prompts 500 characters, choices 2–20 options of up to 120 characters,
text and password answers 4096 characters, notification text 1–250 characters,
file content 256 KiB (text or decoded binary), snippet initial query 200
characters, storage keys 1-64 ASCII characters (`A-Z`, `a-z`, `0-9`, `.`, `_`,
`-`), storage values 64 KiB, storage quota 50 keys and 256 KiB per script.
Clipboard and text file content is UTF-8; binary files are passed as base64
strings. Stored values are encrypted at rest, persist across restarts and
alias edits, are deleted with the script, and require API approval; editing the
script source asks for approval again but keeps the values.

| Capability | JavaScript | PowerShell 7 |
| --- | --- | --- |
| Read clipboard text | `buddy.clipboard.readText()` | `Buddy-ReadClipboard` |
| Write clipboard text | `buddy.clipboard.writeText(text)` | `Buddy-WriteClipboard text` |
| Notification bubble | `buddy.notify(text)` | `Buddy-Notify text` |
| Run in background | `buddy.background(label?)` | `Buddy-Background label` |
| Pick snippet content | `buddy.snippets.pick(query?)` | `Buddy-PickSnippet "query"` |
| Read text file | `buddy.files.readText(folder, path)` | `Buddy-ReadFile folder path` |
| Write text file | `buddy.files.writeText(folder, path, text)` | `Buddy-WriteFile folder path text` |
| List folder | `buddy.files.list(folder, path?)` | `Buddy-ListFiles folder path` |
| Create folder | `buddy.files.createDir(folder, path)` | `Buddy-CreateFolder folder path` |
| Remove file | `buddy.files.removeFile(folder, path)` | `Buddy-RemoveFile folder path` |
| Remove folder | `buddy.files.removeDir(folder, path)` | `Buddy-RemoveFolder folder path` |
| Rename file or folder | `buddy.files.rename(folder, path, newPath)` | `Buddy-RenameFile folder path newPath` |
| Read binary file as base64 | `buddy.files.readBase64(folder, path)` | `Buddy-ReadFileBase64 folder path` |
| Write base64 as binary file | `buddy.files.writeBase64(folder, path, base64)` | `Buddy-WriteFileBase64 folder path base64` |
| Message dialog | `buddy.dialogs.message(text)` | `Buddy-ShowMessage text` |
| Yes/No dialog | `buddy.dialogs.confirm(text)` → boolean | `Buddy-Confirm text` → boolean |
| Text input | `buddy.dialogs.text(text, initial?)` | `Buddy-ReadInput text initial` |
| Masked password | `buddy.dialogs.password(text)` | `Buddy-ReadPassword text` |
| Choice dialog | `buddy.dialogs.choice(text, options)` | `Buddy-Choose text @("A", "B")` |
| Read stored value | `buddy.storage.get(key)` | `Buddy-StorageGet key` |
| Write stored value | `buddy.storage.set(key, value)` | `Buddy-StorageSet key value` |
| Remove stored value | `buddy.storage.remove(key)` | `Buddy-StorageRemove key` |

Confirmed dialogs continue the script (`No` returns `false` and continues).
Esc or **Annulla esecuzione** stops the script. Revoke stored API permissions
from the script list in Settings with **Revoca permessi**.

## Background work

Call `buddy.background("label")` (or `Buddy-Background "label"` in PowerShell)
before long work to detach the script. Buddybar returns immediately, the script
keeps running when Buddybar closes, and the execution limit becomes ten
minutes. When it finishes, fails or times out, a notification opens the full
output and exit status in the viewer. Up to three background scripts run at
once; dialogs and the snippet picker are rejected in background mode, and
exiting ShortcutBuddy stops every background script.
