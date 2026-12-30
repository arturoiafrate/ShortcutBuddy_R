param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\debug\shortcutbuddy-r.exe'),
    [switch]$SkipSimulated,
    [switch]$SkipRealIo,
    [switch]$KeepData
)

$ErrorActionPreference = 'Stop'

$exePath = (Resolve-Path $Exe).Path
$script:Failures = 0

function Assert-True($condition, [string]$message) {
    if ($condition) {
        Write-Host "  ok: $message"
    } else {
        Write-Host "  FAIL: $message" -ForegroundColor Red
        $script:Failures++
    }
}

function New-DebugDataDir([string]$label) {
    $dir = Join-Path $env:TEMP ("ShortcutBuddyDebugSmoke-{0}-{1}" -f $label, [guid]::NewGuid().ToString('N').Substring(0, 8))
    New-Item -ItemType Directory -Path $dir | Out-Null
    return $dir
}

function Start-DebugApp([string]$dataDir, [string[]]$extraArgs = @()) {
    $errorLog = Join-Path $env:TEMP ("ShortcutBuddyDebugSmoke-{0}.log" -f [guid]::NewGuid().ToString('N'))
    $portFile = Join-Path $dataDir 'debug-port.txt'
    if (Test-Path $portFile) { Remove-Item $portFile -Force }
    $arguments = @("--debug", "--data-dir", ('"{0}"' -f $dataDir), '--lang=it') + $extraArgs
    $process = Start-Process -FilePath $exePath -ArgumentList $arguments -PassThru -RedirectStandardError $errorLog -RedirectStandardOutput ($errorLog + '.stdout')
    for ($i = 0; $i -lt 200 -and -not (Test-Path $portFile); $i++) {
        if ($process.HasExited) { break }
        Start-Sleep -Milliseconds 50
    }
    if (-not (Test-Path $portFile)) {
        $log = if (Test-Path $errorLog) { Get-Content $errorLog -Raw } else { '' }
        if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force }
        throw "debug app did not announce a port. Log: $log"
    }
    $port = (Get-Content $portFile -Raw).Trim()
    $baseUrl = "http://127.0.0.1:$port"
    for ($i = 0; $i -lt 100; $i++) {
        try {
            Invoke-RestMethod -Uri "$baseUrl/state" -TimeoutSec 2 | Out-Null
            break
        } catch {
            if ($process.HasExited) { break }
            Start-Sleep -Milliseconds 50
        }
    }
    return [pscustomobject]@{
        Process = $process
        BaseUrl = $baseUrl
        ErrorLog = $errorLog
        DataDir = $dataDir
    }
}

function Stop-DebugApp($app) {
    if ($null -eq $app -or $null -eq $app.Process) { return }
    if (-not $app.Process.HasExited) {
        try { Invoke-RestMethod -Uri "$($app.BaseUrl)/command" -Method Post -ContentType 'application/json' -Body '{"cmd":"quit"}' -TimeoutSec 5 | Out-Null } catch {}
        if (-not $app.Process.WaitForExit(5000)) {
            Stop-Process -Id $app.Process.Id -Force
        }
    }
}

function Get-State($app) {
    return Invoke-RestMethod -Uri "$($app.BaseUrl)/state" -TimeoutSec 10
}

function Invoke-Command($app, [string]$command, [hashtable]$parameters = @{}) {
    $request = @{ cmd = $command }
    foreach ($key in $parameters.Keys) { $request[$key] = $parameters[$key] }
    $body = $request | ConvertTo-Json -Compress -Depth 8
    return Invoke-RestMethod -Uri "$($app.BaseUrl)/command" -Method Post -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes($body)) -TimeoutSec 10
}

function Send-Key($app, [string]$key, [string]$action = 'tap') {
    $response = Invoke-Command $app 'key' @{ key = $key; action = $action }
    if (-not $response.ok) { throw "key $key failed: $($response.error)" }
    return $response
}

function Tap-Key($app, [string]$key) {
    Send-Key $app $key 'down' | Out-Null
    Send-Key $app $key 'up' | Out-Null
}

function Send-Text($app, [string]$text, [string]$field = '') {
    $parameters = @{ text = $text }
    if ($field) { $parameters.field = $field }
    $response = Invoke-Command $app 'type' $parameters
    if (-not $response.ok) { throw "type failed: $($response.error)" }
    return $response
}

function Invoke-Action($app, [string]$name, [hashtable]$parameters = @{}) {
    $request = @{ name = $name }
    foreach ($key in $parameters.Keys) { $request[$key] = $parameters[$key] }
    $response = Invoke-Command $app 'action' $request
    if (-not $response.ok) { throw "action $name failed: $($response.error)" }
    return $response
}

function Wait-Ms([int]$milliseconds) {
    Start-Sleep -Milliseconds $milliseconds
}

function Test-SimulatedMode {
    Write-Host "== Simulated debug mode =="
    $dataDir = New-DebugDataDir 'sim'
    $app = Start-DebugApp $dataDir
    try {
        $s = Get-State $app
        Assert-True ($s.ok -eq $true) 'state responds'
        Assert-True ($s.debug.mode -eq 'simulated') 'mode is simulated'
        Assert-True ($s.runtime.monitor -eq 'running') 'monitor starts running'
        Assert-True ($s.runtime.capture_enabled -eq $false) 'capture starts disabled'
        Assert-True ($s.overlay.open -eq $false) 'overlay starts hidden'
        Assert-True ($s.overlay.entries -contains 'Copia') 'generic catalog is displayed in the overlay model'
        Assert-True ($s.runtime.monitor -eq 'running') 'fresh debug database is seeded'
        $wait = Invoke-Command $app 'wait' @{ ms = 20 }
        Assert-True ($wait.ok -eq $true -and $wait.waited_ms -eq 20) 'wait command sleeps on the debug server'

        # --- Overlay: preview, navigation, cancellation and delivery ---
        $fg = Invoke-Command $app 'foreground' @{ exe = 'unknown-app.exe' }
        Assert-True ($fg.ok -eq $true -and $fg.result.id -eq 1) 'foreground creates a virtual window'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $true) 'holding Ctrl opens the overlay after the preview delay'
        Assert-True ($s.runtime.session.visible -eq $true) 'session visible while Ctrl is held'
        Assert-True ($s.runtime.session.profile -eq 'Scorciatoie comuni') 'unknown executable falls back to the generic profile'
        Assert-True ($s.runtime.session.selected -eq 0) 'first shortcut is initially selected'
        Tap-Key $app 'Right'
        $s = Get-State $app
        Assert-True ($s.runtime.session.selected -eq 1 -and $s.overlay.current -eq 1) 'Right arrow moves the selection'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $true) 'navigation pins the preview after Ctrl release'
        Tap-Key $app 'Enter'
        Wait-Ms 40
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $false) 'Enter closes the overlay'
        Assert-True ($s.runtime.pending.shortcut_delivery -eq $false) 'delivery completes once Ctrl is released'
        $delivery = $s.debug.delivered[-1]
        Assert-True ($delivery.label -like 'Ctrl+X*Taglia') 'selected generic shortcut is delivered'
        Assert-True ($delivery.destination -eq 1) 'shortcut is delivered to the original window'
        Assert-True (($delivery.events -join ',') -eq 'Ctrl down,X down,X up,Ctrl up') 'delivered key events match the shortcut'

        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 360
        Assert-True ((Get-State $app).overlay.open -eq $true) 'Ctrl hold opens the preview again'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Assert-True ((Get-State $app).overlay.open -eq $false) 'releasing Ctrl without engaging dismisses the preview'

        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Wait-Ms 360
        Assert-True ((Get-State $app).overlay.open -eq $false) 'a quick Ctrl tap never opens the overlay'

        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 360
        Assert-True ((Get-State $app).overlay.open -eq $true) 'preview open before switching apps'
        $other = Invoke-Command $app 'foreground' @{ exe = 'other.exe' }
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $false) 'switching foreground apps cancels the preview'
        Assert-True ($s.runtime.session.visible -eq $false) 'cancelled session is cleared'
        Send-Key $app 'Ctrl' 'up' | Out-Null

        $closing = Invoke-Command $app 'foreground' @{ exe = 'closing.exe' }
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 360
        Assert-True ((Get-State $app).overlay.open -eq $true) 'preview open before closing the destination'
        $closed = Invoke-Command $app 'close-window' @{ id = $closing.result.id }
        Assert-True ($closed.ok -eq $true) 'close-window closes a virtual window'
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $false) 'destroying the destination cancels the preview'
        Send-Key $app 'Ctrl' 'up' | Out-Null

        # --- Overlay search ---
        Invoke-Command $app 'foreground' @{ exe = 'unknown-app.exe' } | Out-Null
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 360
        Tap-Key $app 'Space'
        $s = Get-State $app
        Assert-True ($s.overlay.searching -eq $true -and $s.overlay.open -eq $true) 'Space opens search inside the overlay'
        Send-Text $app 'co' | Out-Null
        $s = Get-State $app
        Assert-True ($s.overlay.query -eq 'co') 'typing filters the overlay'
        Assert-True ($s.overlay.entry_count -ge 1 -and $s.overlay.entries[0] -eq 'Copia') 'search keeps the matching shortcut'
        Assert-True ($s.overlay.completion -eq 'pia') 'shortcut search offers description ghost completion'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.overlay.query -eq 'copia' -and $s.overlay.entry_count -eq 1 -and $s.overlay.entries[0] -eq 'Copia') 'Tab completes the shortcut description and keeps the match'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.overlay.searching -eq $false -and $s.overlay.query -eq '') 'Esc closes search and clears its filter'
        Assert-True ($s.overlay.open -eq $true -and $s.overlay.entry_count -eq 5) 'first Esc keeps the overlay open'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $false) 'second Esc cancels the overlay'
        Send-Key $app 'Ctrl' 'up' | Out-Null

        # --- Catalog overlay: favorites, restore prompt and catalog delivery ---
        $chrome = Invoke-Command $app 'foreground' @{ exe = 'chrome.exe' }
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        $s = Get-State $app
        Assert-True ($s.runtime.session.profile -eq 'Google Chrome') 'chrome.exe selects the seeded Chrome profile'
        Assert-True ($s.overlay.entries -contains 'Open a new tab and switch to it') 'catalog descriptions are rendered'
        $favoritesBefore = $s.overlay.favorite_count
        Tap-Key $app 'F2'
        $s = Get-State $app
        Assert-True ($s.overlay.favorite_count -eq ($favoritesBefore + 1)) 'F2 adds the selected catalog shortcut to favorites'
        Assert-True ($s.overlay.favorites -contains 'Open a new tab and switch to it') 'favorite row shows the catalog description'
        Tap-Key $app 'F2'
        $s = Get-State $app
        Assert-True ($s.overlay.favorite_count -eq $favoritesBefore) 'F2 again removes the favorite'
        Tap-Key $app 'F3'
        $s = Get-State $app
        Assert-True ($s.runtime.pending.'shortcut_delivery' -eq $false) 'sanity check of pending fields'
        Assert-True ($s.overlay.status -like 'Ripristinare i tasti predefiniti?*') 'F3 asks to confirm restoring default keys'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $true -and $s.overlay.status -notlike 'Ripristinare i tasti predefiniti?*') 'Esc cancels the restore prompt without closing the overlay'
        Tap-Key $app 'F3'
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $true) 'Enter confirms the restore and keeps the catalog open'
        Assert-True ($s.overlay.status -like 'La scorciatoia usa già i tasti predefiniti*') 'restore reports the default keys'
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $false) 'Enter on the catalog closes the overlay'
        Assert-True ($s.runtime.pending.catalog_delivery -eq $true) 'catalog delivery waits for Ctrl to be released'
        Assert-True ($s.debug.delivered[-1].label -notlike 'Ctrl+T*Open a new tab and switch to it') 'delivery has not completed before Ctrl release'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Wait-Ms 60
        $s = Get-State $app
        Assert-True ($s.runtime.pending.catalog_delivery -eq $false) 'catalog delivery completes after releasing Ctrl'
        $delivery = $s.debug.delivered[-1]
        Assert-True ($delivery.label -like 'Ctrl+T*Open a new tab and switch to it') 'catalog delivery reports its label'
        Assert-True (($delivery.events -join ',') -eq 'Ctrl down,T down,T up,Ctrl up') 'catalog shortcut key events are delivered'
        Assert-True ($delivery.destination -eq $chrome.result.id) 'catalog shortcut targets the original window'

        # --- Clipboard capture hotkey and manager navigation ---
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Shift' 'down' | Out-Null
        Tap-Key $app 'F11'
        Send-Key $app 'Shift' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.capture_enabled -eq $true) 'Ctrl+Shift+F11 enables clipboard capture'
        Invoke-Command $app 'clipboard-set' @{ text = 'alpha clipboard' } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'beta clipboard' } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = "beta clipboard`r`n" } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'beta clipboard' } | Out-Null

        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Shift' 'down' | Out-Null
        Tap-Key $app 'V'
        Send-Key $app 'Shift' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $true) 'Ctrl+Shift+V opens the manager'
        Assert-True ($s.history.entries.Count -eq 2) 'duplicate clipboard text is deduplicated'
        Assert-True ($s.history.entries[0].label -eq 'beta clipboard') 'newest clipboard entry is listed first'
        Assert-True ($s.history.entries[1].label -eq 'alpha clipboard') 'older clipboard entry follows'
        Assert-True ($s.history.preview_content -eq 'beta clipboard') 'selected clipboard entry is previewed'
        Assert-True ($s.history.preview_kind -eq 'Testo' -and $s.history.preview_monospace -eq $false) 'plain text preview uses the UI font'
        Assert-True ($s.history.preview_title -eq 'Anteprima') 'clipboard preview shows the generic preview title'
        Assert-True ($s.history.search_open -eq $false) 'manager search starts closed'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $false -and $s.runtime.session.visible -eq $false) 'holding Ctrl inside the manager does not open the shortcut overlay'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Assert-True ((Get-State $app).overlay.open -eq $false) 'releasing Ctrl after the manager ignores it keeps the overlay closed'

        Tap-Key $app 'Down'
        $s = Get-State $app
        Assert-True ($s.history.current -eq 1 -and $s.history.preview_content -eq 'alpha clipboard') 'Down selects the next clipboard entry and updates the preview'
        Tap-Key $app 'Up'
        $s = Get-State $app
        Assert-True ($s.history.current -eq 0) 'Up returns to the previous entry'

        Tap-Key $app 'Down'
        Tap-Key $app 'F3'
        $s = Get-State $app
        Assert-True ($s.history.pinned_entries.Count -eq 1 -and $s.history.pinned_entries[0] -eq 'alpha clipboard') 'F3 pins the selected history entry'
        Assert-True ($s.history.current -eq 0 -and $s.history.preview_content -eq 'alpha clipboard') 'pinning keeps the same entry selected'
        Tap-Key $app 'F3'
        $s = Get-State $app
        Assert-True ($s.history.pinned_entries.Count -eq 0) 'F3 unpins the entry'

        Tap-Key $app 'Space'
        $s = Get-State $app
        Assert-True ($s.history.search_open -eq $true -and $s.runtime.history_search_open -eq $true) 'Space opens manager search'
        Send-Text $app 'alpha' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.query -eq 'alpha' -and $s.history.entries.Count -eq 1) 'typing filters clipboard history'
        Assert-True ($s.history.preview_content -eq 'alpha clipboard') 'filtered selection updates the preview'
        Assert-True ($s.history.completion -eq ' clipboard') 'clipboard search offers the missing ghost suffix'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.history.query -eq 'alpha clipboard' -and $s.history.completion -eq '') 'Tab completes the clipboard search'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.history.search_open -eq $false -and $s.history.query -eq '' -and $s.runtime.history_visible -eq $true) 'Esc closes manager search and keeps the manager open'
        Assert-True ($s.history.entries.Count -eq 2) 'closing search restores all entries'

        Tap-Key $app 'Enter'
        Wait-Ms 80
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false) 'Enter pastes the selected entry and closes the manager'
        Assert-True ($s.debug.clipboard -eq 'beta clipboard') 'paste places the selected text in the clipboard'
        $delivery = $s.debug.delivered[-1]
        Assert-True ($delivery.label -eq 'paste') 'paste uses the history paste delivery'
        Assert-True (($delivery.events -join ',') -eq 'Ctrl down,V down,V up,Ctrl up') 'paste sends Ctrl+V'
        Assert-True ($delivery.destination -eq $chrome.result.id) 'paste targets the original window'

        Tap-Key $app 'Delete'
        Assert-True ((Get-State $app).runtime.history_visible -eq $false) 'Delete without an open manager does nothing'

        # reopen manager, delete the selected entry
        Invoke-Command $app 'foreground' @{ exe = 'chrome.exe' } | Out-Null
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Shift' 'down' | Out-Null
        Tap-Key $app 'V'
        Send-Key $app 'Shift' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Tap-Key $app 'Delete'
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $true) 'Delete removes the selected entry without closing the manager'
        Assert-True ($s.history.entries.Count -eq 1 -and $s.history.entries[0].label -eq 'alpha clipboard') 'only the selected history entry is removed'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false) 'Esc closes the manager'

        # Reopen after a paste: every manager shortcut must still respond.
        Invoke-Action $app 'open-history' | Out-Null
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $true -and $s.history.snippet_mode -eq $true) 'reopened manager switches to snippets with Tab'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.history.snippet_mode -eq $false) 'reopened manager switches back to clipboard with Tab'
        Tap-Key $app 'Space'
        $s = Get-State $app
        Assert-True ($s.history.search_open -eq $true) 'reopened manager opens search with Space'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.history.search_open -eq $false -and $s.runtime.history_visible -eq $true) 'reopened manager closes only search with Esc'
        Tap-Key $app 'F3'
        $s = Get-State $app
        Assert-True ($s.history.pinned_entries.Count -eq 1) 'reopened manager pins with F3'
        Tap-Key $app 'F3'
        $s = Get-State $app
        Assert-True ($s.history.pinned_entries.Count -eq 0) 'reopened manager unpins with F3'
        Tap-Key $app 'Enter'
        Wait-Ms 80
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false -and $s.debug.clipboard -eq 'alpha clipboard') 'reopened manager pastes with Enter'
        Invoke-Action $app 'open-history' | Out-Null
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false) 'manager closes again with Esc after repeated reopen'

        # --- Clipboard editor ---
        Invoke-Action $app 'open-history' | Out-Null
        Tap-Key $app 'F2'
        $s = Get-State $app
        Assert-True ($s.runtime.clipboard_editor_visible -eq $true -and $s.history.clipboard_editor_open -eq $true) 'F2 opens the clipboard editor'
        Assert-True ($s.history.snippet_editor_open -eq $true -and $s.history.snippet_editor_new -eq $false) 'clipboard editor reuses the text modal'
        Assert-True ($s.history.clipboard_content -eq 'alpha clipboard') 'clipboard editor is prefilled with the selected text'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.history.clipboard_editor_open -eq $false -and $s.runtime.history_visible -eq $true) 'Esc closes the clipboard editor and keeps the manager open'
        Assert-True ($s.history.entries.Count -eq 1 -and $s.history.preview_content -eq 'alpha clipboard') 'cancelling the clipboard editor leaves the entry unchanged'

        Tap-Key $app 'F2'
        Wait-Ms 120
        Send-Text $app ' updated' 'clipboard-content' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.clipboard_content -eq 'alpha clipboard updated') 'typing modifies the clipboard editor text'
        Invoke-Action $app 'clipboard-save' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.clipboard_editor_open -eq $false -and $s.runtime.snippet_editor_visible -eq $false) 'saving closes the clipboard editor'
        Assert-True ($s.history.entries.Count -eq 1 -and $s.history.entries[0].label -eq 'alpha clipboard updated') 'saving updates the entry in place without creating another row'
        Assert-True ($s.history.current -eq 0 -and $s.history.preview_content -eq 'alpha clipboard updated') 'edited clipboard entry stays selected and previewed'
        Tap-Key $app 'Esc'

        Invoke-Command $app 'clipboard-set' @{ text = 'alpha clipboard updatedx' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        Tap-Key $app 'Down'
        $s = Get-State $app
        Assert-True ($s.history.preview_content -eq 'alpha clipboard updated') 'older edited entry is selected for duplicate validation'
        Tap-Key $app 'F2'
        Wait-Ms 120
        Send-Text $app 'x' 'clipboard-content' | Out-Null
        Invoke-Action $app 'clipboard-save' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.clipboard_editor_open -eq $true) 'duplicate clipboard edit keeps the editor open'
        Assert-True ($s.history.clipboard_editor_error -eq 'Esiste già un elemento con questo testo.') 'duplicate clipboard edit shows an inline error'
        Assert-True ($s.history.entries.Count -eq 2) 'duplicate rejection keeps both clipboard entries'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.history.clipboard_editor_open -eq $false -and $s.history.preview_content -eq 'alpha clipboard updated') 'cancelling after duplicate validation keeps the original text'
        Tap-Key $app 'F3'
        $s = Get-State $app
        Assert-True ($s.history.pinned_entries.Count -eq 1 -and $s.history.pinned_entries[0] -eq 'alpha clipboard updated') 'F3 pins the clipboard entry'
        Tap-Key $app 'F3'
        $s = Get-State $app
        Assert-True ($s.history.pinned_entries.Count -eq 0) 'F3 unpins the clipboard entry again'
        Tap-Key $app 'Esc'

        # capture off ignores clipboard changes, no captures while paused
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Shift' 'down' | Out-Null
        Tap-Key $app 'F11'
        Send-Key $app 'Shift' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Assert-True ((Get-State $app).runtime.capture_enabled -eq $false) 'Ctrl+Shift+F11 disables clipboard capture'
        Invoke-Command $app 'clipboard-set' @{ text = 'ignored while disabled' } | Out-Null
        Invoke-Action $app 'toggle-capture' | Out-Null
        Invoke-Action $app 'capture-pause' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.capture_enabled -eq $true -and $s.runtime.capture_paused -eq $true) 'capture pause is independent of capture enabled'
        Invoke-Command $app 'clipboard-set' @{ text = 'ignored while paused' } | Out-Null
        Invoke-Action $app 'capture-resume' | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'captured after resume' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $labels = @($s.history.entries | ForEach-Object { $_.label })
        Assert-True ($labels -contains 'captured after resume') 'clipboard capture resumes after pause'
        Assert-True ($labels -notcontains 'ignored while paused') 'no capture happens while paused'
        Assert-True ($labels -notcontains 'ignored while disabled') 'no capture happens while disabled'
        Assert-True ($labels -contains 'alpha clipboard updated') 'edited history persisted in the debug database'

        # --- Snippet manager ---
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.history.snippet_mode -eq $true -and $s.runtime.history_visible -eq $true) 'Tab switches the manager to snippets'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $false -and $s.runtime.session.visible -eq $false) 'holding Ctrl inside the snippet manager does not open the shortcut overlay'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.history.snippet_mode -eq $false) 'Tab toggles back to clipboard mode'
        Tap-Key $app 'Tab'
        Tap-Key $app 'Insert'
        $s = Get-State $app
        Assert-True ($s.runtime.snippet_editor_visible -eq $true -and $s.history.snippet_editor_open -eq $true) 'Insert opens the new snippet editor'
        Assert-True ($s.history.snippet_editor_new -eq $true) 'new snippet editor is marked as new'
        Wait-Ms 120
        Send-Text $app 'Email reply' 'snippet-title' | Out-Null
        Send-Text $app 'Hello team' 'snippet-content' | Out-Null
        Send-Text $app '#work, #email' 'snippet-tags' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.snippet_title -eq 'Email reply') 'typing fills the snippet title'
        Assert-True ($s.history.snippet_content -eq 'Hello team') 'typing fills the snippet content'
        Assert-True ($s.history.snippet_tags -eq '#work, #email') 'typing fills the snippet tags'
        Invoke-Action $app 'snippet-save' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.snippet_editor_visible -eq $false -and $s.history.snippet_editor_open -eq $false) 'saving closes the editor'
        Assert-True ($s.history.entries.Count -eq 1 -and $s.history.entries[0].label -eq 'Email reply') 'new snippet appears in the list'
        Assert-True ($s.history.entries[0].detail -eq 'Hello team') 'snippet preview shows the content'
        Assert-True ((($s.history.entries[0].tags | Sort-Object) -join ',') -eq '#email,#work') 'snippet tags are rendered'
        Assert-True ($s.history.preview_content -eq 'Hello team') 'saved snippet is selected and previewed'
        Assert-True ($s.history.preview_kind -eq 'Testo' -and $s.history.preview_monospace -eq $false) 'plain snippet preview uses the UI font'
        Assert-True ($s.history.preview_title -eq 'Email reply') 'snippet preview keeps the snippet title'

        # edit via F2, modify content and title, save
        Tap-Key $app 'F2'
        $s = Get-State $app
        Assert-True ($s.runtime.snippet_editor_visible -eq $true -and $s.history.snippet_editor_new -eq $false) 'F2 edits the selected snippet'
        Assert-True ($s.history.snippet_title -eq 'Email reply' -and $s.history.snippet_content -eq 'Hello team') 'editor is prefilled with snippet data'
        Wait-Ms 120
        Send-Text $app 'X' 'snippet-title' | Out-Null
        Send-Text $app ' updated' 'snippet-content' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.snippet_title -like '*Email reply*' -and $s.history.snippet_content -like '*updated*') 'typing modifies prefilled snippet fields'
        Invoke-Action $app 'snippet-save' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.snippet_editor_open -eq $false) 'saving edits closes the editor'
        Assert-True ($s.history.entries.Count -eq 1) 'editing does not create a duplicate snippet'

        # delete confirmation: Esc cancels, Delete then Enter confirms
        Tap-Key $app 'Delete'
        $s = Get-State $app
        Assert-True ($s.history.delete_confirmation -eq $true -and $s.history.delete_title -like '*Email reply*') 'Delete asks for confirmation'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.history.delete_confirmation -eq $false -and $s.history.entries.Count -eq 1) 'Esc cancels snippet deletion'
        Tap-Key $app 'Delete'
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.history.delete_confirmation -eq $false -and $s.history.entries.Count -eq 0) 'Delete then Enter removes the snippet'

        # create a persisted snippet
        Tap-Key $app 'Insert'
        Wait-Ms 120
        Send-Text $app 'Persisted snippet' 'snippet-title' | Out-Null
        Send-Text $app 'Persisted content' 'snippet-content' | Out-Null
        Send-Text $app '#keep' 'snippet-tags' | Out-Null
        Invoke-Action $app 'snippet-save' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 1 -and $s.history.entries[0].label -eq 'Persisted snippet') 'second snippet is saved'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.history.snippet_mode -eq $false) 'Tab returns to clipboard mode'
        Tap-Key $app 'Esc'
        Assert-True ((Get-State $app).runtime.history_visible -eq $false) 'Esc closes the snippet manager'

        # --- Clipboard content recognition ---
        Invoke-Command $app 'clipboard-set' @{ text = '{"captured": true}' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries[0].label -eq '{"captured": true}' -and $s.history.entries[0].detail -eq 'JSON') 'JSON clipboard entries are labeled as JSON'
        Assert-True ($s.history.preview_kind -eq 'JSON' -and $s.history.preview_monospace -eq $true) 'JSON preview uses the monospace kind'
        Assert-True ($s.history.preview_title -eq 'Anteprima') 'clipboard preview keeps the generic title for JSON'
        Tap-Key $app 'Esc'
        Assert-True ((Get-State $app).runtime.history_visible -eq $false) 'content recognition check closes the manager'

        # --- Quick actions for clipboard and snippets ---
        Invoke-Command $app 'clipboard-set' @{ text = 'https://example.com/docs' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_primary_label -eq 'Apri nel browser' -and ($s.history.quick_actions -join ',') -eq 'Apri nel browser') 'link offers the open-in-browser quick action'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Tap-Key $app 'K'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_menu_open -eq $true -and $s.history.quick_menu_selected -eq 0) 'Ctrl+K opens the quick action menu'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.history.quick_menu_open -eq $false -and $s.runtime.history_visible -eq $true) 'Esc closes only the quick action menu'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Tap-Key $app 'Enter'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false) 'opening a link closes the manager'
        Assert-True ($s.debug.opened[-1] -eq 'https://example.com/docs') 'link quick action records the opened http address in simulated mode'

        Invoke-Command $app 'clipboard-set' @{ text = 'quick.actions+tag@example.com' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_primary_label -eq 'Scrivi email') 'email offers the compose quick action'
        Invoke-Action $app 'quick-primary' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false) 'composing an email closes the manager'
        Assert-True ($s.debug.opened[-1] -eq 'mailto:quick.actions%2Btag@example.com') 'email quick action encodes a mailto address'

        $jsonSource = '{"b":1,"a":[true,null]}'
        $expectedJson = "{`n  `"b`": 1,`n  `"a`": [`n    true,`n    null`n  ]`n}"
        Invoke-Command $app 'clipboard-set' @{ text = $jsonSource } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_primary_label -eq 'Formatta JSON') 'JSON offers the format quick action'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Tap-Key $app 'Enter'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $true) 'formatting keeps the manager open'
        Assert-True ($s.runtime.quick_pending -eq $true) 'formatting keeps a pending formatted paste'
        Assert-True ($s.debug.clipboard -eq $expectedJson) 'JSON quick action copies whitespace-only formatted JSON'
        Assert-True ($s.history.preview_content -eq $jsonSource) 'formatting does not change the stored clipboard preview'
        Assert-True ($s.history.quick_status -like '*copiato negli appunti*') 'formatting reports the copied status'
        Tap-Key $app 'Down'
        $s = Get-State $app
        Assert-True ($s.runtime.quick_pending -eq $false -and $s.history.quick_status -eq '') 'changing selection clears the pending formatted result and status'
        Tap-Key $app 'Up'
        Invoke-Action $app 'quick-primary' | Out-Null
        Tap-Key $app 'Enter'
        Wait-Ms 80
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false -and $s.debug.clipboard -eq $expectedJson) 'Enter pastes the pending formatted JSON result'
        Assert-True ($s.debug.delivered[-1].label -eq 'paste') 'formatted paste uses the history paste delivery'

        $xmlSource = '<root><item>Testo</item><empty/></root>'
        $expectedXml = "<root>`n  <item>Testo</item>`n  <empty/>`n</root>"
        Invoke-Command $app 'clipboard-set' @{ text = $xmlSource } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_primary_label -eq 'Formatta XML/HTML') 'XML offers the format quick action'
        Invoke-Action $app 'quick-primary' | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.clipboard -eq $expectedXml) 'XML quick action indents minified tags conservatively'
        Assert-True ($s.history.preview_content -eq $xmlSource) 'XML formatting leaves the stored entry unchanged'
        Tap-Key $app 'Esc'
        Assert-True ((Get-State $app).runtime.history_visible -eq $false) 'Esc closes the manager after XML formatting'

        $codeSource = "fn main() {  `r`n`tlet x = 1; `t`r`n}"
        $expectedCode = "fn main() {`n`tlet x = 1;`n}"
        Invoke-Command $app 'clipboard-set' @{ text = $codeSource } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_primary_label -eq 'Pulisci codice') 'code offers the tidy quick action'
        Invoke-Action $app 'quick-primary' | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.clipboard -eq $expectedCode) 'code quick action normalizes line endings and trailing whitespace'
        Assert-True ($s.history.preview_content -eq $codeSource) 'code cleanup leaves the stored entry unchanged'
        Tap-Key $app 'Esc'
        Assert-True ((Get-State $app).runtime.history_visible -eq $false) 'Esc closes the manager after code cleanup'

        Invoke-Command $app 'clipboard-set' @{ text = 'plain quick action' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_primary_label -eq '' -and $s.history.quick_actions.Count -eq 0) 'plain text offers no quick action'
        Invoke-Action $app 'quick-primary' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_status -eq 'Nessuna azione rapida disponibile per questo testo.' -and $s.runtime.history_visible -eq $true) 'primary shortcut explains that plain text has no quick action'
        Assert-True ($s.debug.clipboard -eq 'plain quick action') 'unavailable quick action leaves the clipboard unchanged'
        Tap-Key $app 'Esc'

        Invoke-Action $app 'open-history' | Out-Null
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.history.quick_primary_label -eq '' -and $s.history.quick_actions.Count -eq 0) 'plain snippets offer no quick action'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Tap-Key $app 'K'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_status -eq 'Nessuna azione rapida disponibile per questo snippet.' -and $s.history.quick_menu_open -eq $false) 'Ctrl+K reports unavailable quick action for snippets'
        Tap-Key $app 'Insert'
        Wait-Ms 120
        Send-Text $app 'JSON snippet' 'snippet-title' | Out-Null
        Send-Text $app '{"x":1}' 'snippet-content' | Out-Null
        Invoke-Action $app 'snippet-save' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_primary_label -eq 'Formatta JSON' -and $s.history.preview_content -eq '{"x":1}') 'snippets expose the quick action matching their content kind'
        Invoke-Action $app 'quick-menu-toggle' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_menu_open -eq $true) 'quick menu opens for snippets'
        Invoke-Action $app 'quick-menu-execute' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.quick_menu_open -eq $false -and $s.runtime.quick_pending -eq $true) 'quick menu executes the selected action'
        Assert-True ($s.debug.clipboard -eq "{`n  `"x`": 1`n}") 'snippet quick action copies formatted content'
        Assert-True ($s.history.preview_content -eq '{"x":1}') 'formatting does not overwrite the saved snippet'
        Tap-Key $app 'Enter'
        Wait-Ms 80
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false -and $s.debug.clipboard -eq "{`n  `"x`": 1`n}") 'Enter pastes the formatted snippet result'

        # --- Catalog editor ---
        Invoke-Action $app 'open-catalog-editor' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.catalog_editor_visible -eq $true) 'catalog editor opens'
        Assert-True ($s.runtime.monitor -eq 'paused') 'shortcut monitor pauses while editing the catalog'
        Assert-True ($s.catalog_editor.profiles.Count -eq 17) 'seeded catalog contains 17 profiles'
        Assert-True ($s.catalog_editor.profile_deletable -eq $false) 'default profile is not deletable'
        Assert-True ($s.catalog_editor.has_editor -eq $true) 'first shortcut opens in the editor panel'
        Assert-True ($s.catalog_editor.capture_active -eq $false) 'capture is idle on open'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.catalog_editor.status -eq 'Elenco attivo: profili') 'Tab activates the profile list'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.catalog_editor.status -eq 'Elenco attivo: scorciatoie') 'Tab switches back to the shortcut list'

        Invoke-Action $app 'editor-new-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_dialog_open -eq $true) 'new profile opens the profile dialog'
        Assert-True ($s.catalog_editor.profile_dialog_title -eq 'Nuovo profilo') 'new profile dialog title'
        Send-Text $app 'debugapp.exe' 'app-name' | Out-Null
        Send-Text $app 'Debug App' 'display-name' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.app_name -eq 'debugapp.exe' -and $s.catalog_editor.display_name -eq 'Debug App') 'typing fills profile fields'
        Assert-True ($s.runtime.editor.profile_dirty -eq $true) 'profile draft is dirty'
        Invoke-Action $app 'editor-save-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_dialog_open -eq $false) 'saving closes the profile dialog'
        Assert-True ($s.catalog_editor.profiles -contains 'Debug App (debugapp.exe)') 'saved profile appears in the list'
        Assert-True ($s.catalog_editor.profile_deletable -eq $true) 'custom profile is deletable'
        Assert-True ($s.catalog_editor.status -eq 'Profilo salvato · aggiungi la prima scorciatoia') 'profile save reports success'
        $debugProfileIndex = [Array]::IndexOf($s.catalog_editor.profiles, 'Debug App (debugapp.exe)')
        Assert-True ($s.catalog_editor.current_profile -eq $debugProfileIndex) 'saved profile is selected'
        Assert-True ($s.catalog_editor.has_editor -eq $false) 'new profile starts with the editor panel closed'

        # profile dialog validation and cancel
        Invoke-Action $app 'editor-edit-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_dialog_open -eq $true -and $s.catalog_editor.profile_dialog_title -eq 'Modifica profilo') 'edit profile opens the prefilled dialog'
        Invoke-Action $app 'editor-set-app-name' @{ text = 'cartella/debug.exe' } | Out-Null
        Invoke-Action $app 'editor-save-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_app_error -like '*senza cartelle*') 'profile validation rejects path separators'
        Assert-True ($s.catalog_editor.profile_dialog_open -eq $true) 'invalid profile keeps the dialog open'
        Invoke-Action $app 'editor-cancel-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_dialog_open -eq $false) 'profile dialog cancels'
        Assert-True ($s.catalog_editor.profile_exe -eq 'debugapp.exe') 'cancel keeps the original executable name'

        # profile icon draft, reset and save
        Invoke-Action $app 'editor-edit-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_icon_draft_has -eq $false -and $s.catalog_editor.profile_icon_reset_enabled -eq $false) 'profile without icon shows the fallback and disables reset'
        Invoke-Action $app 'editor-upload-icon' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_icon_draft_has -eq $true -and $s.catalog_editor.profile_icon_status -eq 'Icona caricata (PNG/ICO)' -and $s.catalog_editor.profile_icon_reset_enabled -eq $true) 'uploading an icon stages a preview and enables reset'
        Assert-True ($s.catalog_editor.profile_has_icon -eq $false) 'icon change stays in the draft until save'
        Invoke-Action $app 'editor-cancel-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_has_icon -eq $false) 'cancelling the dialog discards the icon draft'
        Invoke-Action $app 'editor-edit-profile' | Out-Null
        Invoke-Action $app 'editor-extract-icon' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_icon_draft_has -eq $true -and $s.catalog_editor.profile_icon_status -eq "Icona estratta dall'eseguibile" -and $s.catalog_editor.profile_icon_reset_enabled -eq $true) 'extracting from an executable stages an icon'
        Invoke-Action $app 'editor-reset-icon' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_icon_draft_has -eq $false -and $s.catalog_editor.profile_icon_reset_enabled -eq $false) 'reset returns to the fallback when no automatic icon exists'
        Invoke-Action $app 'editor-upload-icon' | Out-Null
        Invoke-Action $app 'editor-save-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_dialog_open -eq $false -and $s.catalog_editor.profile_has_icon -eq $true) 'saving persists the uploaded icon'

        Invoke-Action $app 'editor-new-shortcut' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.has_editor -eq $true -and $s.catalog_editor.editor_existing -eq $false) 'new shortcut opens a draft panel'
        Assert-True ($s.catalog_editor.editor_title -eq 'Nuova scorciatoia') 'new shortcut panel title'
        Assert-True ($s.catalog_editor.status -like 'Nuova scorciatoia*') 'new shortcut asks for description and keys'
        Invoke-Action $app 'editor-save-shortcut' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.description_error -ne '' -and $s.catalog_editor.keys_error -ne '') 'saving an empty draft shows inline errors'
        Assert-True ($s.catalog_editor.status -eq 'Correggi i campi evidenziati') 'validation reports status'
        Invoke-Action $app 'editor-start-capture' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.editor.key_capture -eq $true -and $s.catalog_editor.capture_active -eq $true) 'key capture starts'
        Assert-True ($s.catalog_editor.capture_hint -like 'Premi la combinazione*') 'capture shows its hint'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Shift' 'down' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.capture_hint -eq 'Registrazione: Ctrl + Shift') 'recording shows held modifiers'
        Assert-True (($s.catalog_editor.capture_tokens -join ',') -eq 'Ctrl,Shift') 'recording exposes live tokens'
        Send-Key $app 'K' 'down' | Out-Null
        Send-Key $app 'K' 'up' | Out-Null
        Send-Key $app 'Shift' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.editor.key_capture -eq $false) 'releasing all keys completes capture'
        Assert-True ($s.catalog_editor.keys -eq 'Ctrl+Shift+K') 'captured combination is displayed'
        Assert-True (($s.catalog_editor.key_tokens -join ',') -eq 'Ctrl,Shift,K') 'captured keycaps are exposed'
        Assert-True ($s.catalog_editor.status -eq 'Combinazione registrata') 'capture reports the recorded keys'
        Assert-True ($s.catalog_editor.dirty -eq $true) 'captured keys mark the draft dirty'
        Send-Text $app 'Debug shortcut' 'description' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.description -eq 'Debug shortcut') 'typing fills the shortcut description'
        Invoke-Action $app 'editor-save-shortcut' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.status -eq 'Scorciatoia salvata') 'shortcut save reports success'
        Assert-True ($s.catalog_editor.shortcuts.Count -eq 1) 'new shortcut is listed'
        Assert-True ($s.catalog_editor.shortcuts[0] -like '*Debug shortcut*') 'shortcut label includes its description'
        Assert-True ($s.catalog_editor.shortcut_deletable -eq $true) 'custom shortcut is deletable'
        Assert-True ($s.catalog_editor.dirty -eq $false -and $s.catalog_editor.restore_enabled -eq $false) 'saved shortcut matches its default keys'

        # restore keys loads a draft until saved
        Invoke-Action $app 'editor-start-capture' | Out-Null
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Alt' 'down' | Out-Null
        Send-Key $app 'J' 'down' | Out-Null
        Send-Key $app 'J' 'up' | Out-Null
        Send-Key $app 'Alt' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.keys -eq 'Ctrl+Alt+J' -and $s.catalog_editor.dirty -eq $true) 'second capture changes the draft'
        Assert-True ($s.catalog_editor.restore_enabled -eq $true) 'restore default keys becomes available'
        Invoke-Action $app 'editor-restore-keys' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.keys -eq 'Ctrl+Shift+K') 'restore loads default keys into the draft'
        Assert-True ($s.catalog_editor.dirty -eq $false -and $s.catalog_editor.restore_enabled -eq $false) 'restoring the stored default clears the draft'

        # dirty guard blocks switching shortcuts, profiles and filters
        Invoke-Action $app 'editor-set-description' @{ text = 'Debug shortcut changed' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.dirty -eq $true) 'description edits mark the draft dirty'
        Invoke-Action $app 'editor-set-description' @{ text = 'Debug shortcut' } | Out-Null
        Invoke-Action $app 'editor-set-description' @{ text = 'Bozza' } | Out-Null
        Invoke-Action $app 'editor-filter' @{ text = 'zzz' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.status -like 'Salva la scorciatoia*') 'dirty draft blocks shortcut filter changes'
        Assert-True ($s.catalog_editor.filter -eq '') 'rejected filter keeps its old value'
        Invoke-Action $app 'editor-set-description' @{ text = 'Debug shortcut' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.dirty -eq $false) 'restoring the original description clears dirty'

        # default protection checks and favorites
        $chromeProfileIndex = 0
        for ($i = 0; $i -lt $s.catalog_editor.profiles.Count; $i++) {
            if ($s.catalog_editor.profiles[$i] -like '*chrome.exe*') { $chromeProfileIndex = $i; break }
        }
        Invoke-Action $app 'editor-select-profile' @{ index = $chromeProfileIndex } | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_deletable -eq $false) 'default profile is protected'
        $chromeShortcutCount = $s.catalog_editor.shortcuts.Count
        Invoke-Action $app 'editor-select-shortcut' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.shortcut_selected -eq $true -and $s.catalog_editor.shortcut_deletable -eq $false) 'default shortcut is protected'
        $starredBefore = $s.catalog_editor.editor_starred
        Invoke-Action $app 'editor-toggle-favorite-selected' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.editor_starred -ne $starredBefore) 'catalog editor toggles favorites'
        Assert-True ($s.catalog_editor.status -like '*preferita*') 'favorite toggle reports status'
        Invoke-Action $app 'editor-toggle-favorite-selected' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.editor_starred -eq $starredBefore) 'favorites can be toggled back'
        Invoke-Action $app 'editor-delete-shortcut' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.delete_shortcut_open -eq $false) 'default shortcut never opens the delete dialog'
        Assert-True ($s.catalog_editor.shortcuts.Count -eq $chromeShortcutCount) 'default shortcut cannot be deleted'
        Assert-True ($s.catalog_editor.status -eq 'Le scorciatoie predefinite non possono essere eliminate') 'deleting a default shortcut explains the protection'
        Invoke-Action $app 'editor-select-profile' @{ index = $debugProfileIndex } | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_deletable -eq $true) 'custom profile selected again'

        Invoke-Action $app 'editor-close' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.catalog_editor_visible -eq $false) 'catalog editor closes'
        Assert-True ($s.runtime.monitor -eq 'running') 'monitor resumes after closing the editor'

        # use the new catalog entry in the overlay
        $debugFg = Invoke-Command $app 'foreground' @{ exe = 'debugapp.exe' }
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        $s = Get-State $app
        Assert-True ($s.runtime.session.active_catalog -eq 'Debug App') 'custom profile is selected by executable'
        Assert-True ($s.overlay.entries -contains 'Debug shortcut') 'custom catalog shortcut is rendered in the overlay'
        Assert-True ($s.overlay.has_app_icon -eq $true) 'custom profile icon is exposed in the overlay model'
        $deliveredBefore = $s.debug.delivered.Count
        Tap-Key $app 'Enter'
        Wait-Ms 30
        $s = Get-State $app
        Assert-True ($s.runtime.pending.catalog_delivery -eq $true) 'custom catalog delivery waits for Ctrl release'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Wait-Ms 60
        $s = Get-State $app
        $delivery = $s.debug.delivered[-1]
        Assert-True ($s.debug.delivered.Count -eq ($deliveredBefore + 1)) 'custom catalog shortcut is delivered'
        Assert-True ($delivery.label -like 'Ctrl+Shift+K*Debug shortcut') 'custom catalog delivery label matches'
        Assert-True (($delivery.events -join ',') -eq 'Ctrl down,Shift down,K down,K up,Shift up,Ctrl up') 'custom catalog key events match'
        Assert-True ($delivery.destination -eq $debugFg.result.id) 'custom catalog delivery targets the right window'

        # delete the custom shortcut and profile through confirmed dialogs
        Invoke-Action $app 'open-catalog-editor' | Out-Null
        $s = Get-State $app
        $debugProfileIndex = [Array]::IndexOf($s.catalog_editor.profiles, 'Debug App (debugapp.exe)')
        Invoke-Action $app 'editor-select-profile' @{ index = $debugProfileIndex } | Out-Null
        Invoke-Action $app 'editor-select-shortcut' @{ index = 0 } | Out-Null
        Invoke-Action $app 'editor-delete-shortcut' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.delete_shortcut_open -eq $true) 'deleting a custom shortcut opens the confirmation dialog'
        Assert-True ($s.catalog_editor.delete_shortcut_name -eq 'Debug shortcut') 'delete shortcut dialog names the shortcut'
        Assert-True ($s.catalog_editor.shortcuts.Count -eq 1) 'shortcut still exists before confirmation'
        Invoke-Action $app 'editor-cancel-delete-shortcut' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.delete_shortcut_open -eq $false -and $s.catalog_editor.shortcuts.Count -eq 1) 'cancelling shortcut deletion keeps it'
        Invoke-Action $app 'editor-delete-shortcut' | Out-Null
        Invoke-Action $app 'editor-confirm-delete-shortcut' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.shortcuts.Count -eq 0 -and $s.catalog_editor.status -eq 'Scorciatoia eliminata') 'confirming delete removes the custom shortcut'
        Assert-True ($s.catalog_editor.delete_shortcut_open -eq $false -and $s.catalog_editor.has_editor -eq $false) 'deletion closes dialog and editor panel'
        Invoke-Action $app 'editor-delete-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.delete_profile_open -eq $true) 'deleting a custom profile opens the confirmation dialog'
        Assert-True ($s.catalog_editor.delete_profile_detail -eq 'Il profilo non contiene scorciatoie.') 'delete profile dialog explains what is removed'
        Assert-True ($s.catalog_editor.profiles -contains 'Debug App (debugapp.exe)') 'profile still exists before confirmation'
        Invoke-Action $app 'editor-cancel-delete-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.delete_profile_open -eq $false) 'cancelling profile deletion closes the dialog'
        Invoke-Action $app 'editor-delete-profile' | Out-Null
        Invoke-Action $app 'editor-confirm-delete-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profiles -notcontains 'Debug App (debugapp.exe)' -and $s.catalog_editor.status -eq 'Profilo eliminato') 'confirming delete removes the custom profile'
        Assert-True ($s.catalog_editor.profiles.Count -eq 17) 'seeded profiles remain after custom deletion'
        Invoke-Action $app 'editor-new-profile' | Out-Null
        Send-Text $app 'iconapp.exe' 'app-name' | Out-Null
        Send-Text $app 'Icon App' 'display-name' | Out-Null
        Invoke-Action $app 'editor-upload-icon' | Out-Null
        Invoke-Action $app 'editor-save-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_has_icon -eq $true) 'new profile saves with an uploaded icon'
        Invoke-Action $app 'editor-close' | Out-Null

        # --- Pause hotkey and monitor lifecycle ---
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Shift' 'down' | Out-Null
        Tap-Key $app 'F12'
        Send-Key $app 'Shift' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.monitor -eq 'paused') 'Ctrl+Shift+F12 pauses the monitor'
        Invoke-Command $app 'foreground' @{ exe = 'unknown-app.exe' } | Out-Null
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        Assert-True ((Get-State $app).overlay.open -eq $false) 'paused monitor ignores Ctrl holds'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Invoke-Action $app 'resume-monitor' | Out-Null
        Assert-True ((Get-State $app).runtime.monitor -eq 'running') 'resume-monitor restores listening'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 360
        Assert-True ((Get-State $app).overlay.open -eq $true) 'overlay works again after resume'
        Send-Key $app 'Esc' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null

        # --- Persistence across restart ---
        $quit = Invoke-Command $app 'quit'
        Assert-True ($quit.ok -eq $true) 'quit command responds'
        Assert-True ($app.Process.WaitForExit(5000)) 'debug app exits after quit'
        $app = $null

        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True ($s.runtime.capture_enabled -eq $true) 'capture preference persists across restart'
        $fg = Invoke-Command $app 'foreground' @{ exe = 'chrome.exe' }
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $labels = @($s.history.entries | ForEach-Object { $_.label })
        Assert-True ($labels -contains 'alpha clipboard updated') 'edited clipboard history persists across restart'
        Assert-True ($labels -contains 'alpha clipboard updatedx') 'other clipboard entries persist across restart after an edit'
        Assert-True ($labels -contains 'captured after resume') 'new captures persist across restart'
        $jsonRows = @($s.history.entries | Where-Object { $_.label -eq '{"captured": true}' })
        Assert-True ($jsonRows.Count -eq 1 -and $jsonRows[0].detail -eq 'JSON') 'persisted clipboard entry keeps its JSON kind'
        Tap-Key $app 'Space'
        Send-Text $app '{"captured": true}' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.preview_kind -eq 'JSON' -and $s.history.preview_monospace -eq $true) 'persisted clipboard preview keeps the stored kind'
        Tap-Key $app 'Esc'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        $snippetRows = @($s.history.entries | Where-Object { $_.label -eq 'Persisted snippet' })
        Assert-True ($snippetRows.Count -eq 1) 'snippet persists across restart'
        Assert-True ($snippetRows[0].detail -eq 'Persisted content') 'persisted snippet content matches'
        Assert-True (($snippetRows[0].tags -join ',') -eq '#keep') 'persisted snippet tags match'
        Tap-Key $app 'Esc'

        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $totalHistory = $s.history.entries.Count
        for ($i = 0; $i -lt $totalHistory; $i++) {
            $label = $s.history.entries[$s.history.current].label
            if ($s.history.pinned_entries -notcontains $label) {
                Tap-Key $app 'F3'
                break
            }
            Tap-Key $app 'Down'
            $s = Get-State $app
        }
        $s = Get-State $app
        $pinnedHistory = $s.history.pinned_entries.Count
        Assert-True ($pinnedHistory -ge 1 -and $pinnedHistory -lt $totalHistory) 'history has pinned and unpinned entries before clearing'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Shift' 'down' | Out-Null
        Tap-Key $app 'Delete'
        Send-Key $app 'Shift' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -and $s.history.pinned_entries.Count -eq $pinnedHistory -and $s.history.clear_confirmation -eq $true) 'Ctrl+Shift+Delete asks before clearing history'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq ($totalHistory - $pinnedHistory) -and $s.history.clear_confirmation -eq $false) 'Esc cancels clearing history'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Shift' 'down' | Out-Null
        Tap-Key $app 'Delete'
        Send-Key $app 'Shift' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 0 -and $s.history.pinned_entries.Count -eq $pinnedHistory) 'clearing history keeps only pinned entries'
        Tap-Key $app 'Esc'

        Invoke-Action $app 'open-catalog-editor' | Out-Null
        $s = Get-State $app
        $iconProfileIndex = [Array]::IndexOf($s.catalog_editor.profiles, 'Icon App (iconapp.exe)')
        Invoke-Action $app 'editor-select-profile' @{ index = $iconProfileIndex } | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_has_icon -eq $true) 'uploaded icon persists across restart'
        Invoke-Action $app 'editor-edit-profile' | Out-Null
        $s = Get-State $app
        Assert-True ($s.catalog_editor.profile_icon_status -eq 'Icona caricata (PNG/ICO)' -and $s.catalog_editor.profile_icon_reset_enabled -eq $true) 'persisted uploaded icon loads as an editable draft'
        Invoke-Action $app 'editor-cancel-profile' | Out-Null
        Invoke-Action $app 'editor-close' | Out-Null
    } finally {
        Stop-DebugApp $app
        if (-not $KeepData) {
            try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
            try { Remove-Item -Force $app.ErrorLog, ($app.ErrorLog + '.stdout') -ErrorAction SilentlyContinue } catch {}
        } else {
            Write-Host "  data kept at $dataDir"
        }
    }
}

function Test-ImageClipboardMode {
    Write-Host "== Image clipboard (simulated) =="
    $dataDir = New-DebugDataDir 'img'
    $app = Start-DebugApp $dataDir
    try {
        Invoke-Action $app 'toggle-capture' | Out-Null
        $fg = Invoke-Command $app 'foreground' @{ exe = 'chrome.exe' }
        Assert-True ($fg.ok -eq $true) 'image test foreground is ready'
        Invoke-Command $app 'clipboard-set' @{ text = 'before image' } | Out-Null
        $set = Invoke-Command $app 'clipboard-set' @{ image = @{ width = 320; height = 200 } }
        Assert-True ($set.ok -eq $true) 'clipboard-set accepts a synthetic image'
        $s = Get-State $app
        Assert-True ($s.debug.clipboard_kind -eq 'image' -and $s.debug.clipboard_image.width -eq 320 -and $s.debug.clipboard_image.height -eq 200 -and $s.debug.clipboard_image.bytes -gt 0) 'simulated clipboard now holds the PNG snapshot'
        Assert-True ($null -eq $s.debug.clipboard) 'image clipboard has no text fallback'
        $clip = Invoke-Command $app 'clipboard-get'
        Assert-True ($clip.result.kind -eq 'image' -and $clip.result.image.width -eq 320 -and $null -eq $clip.result.text) 'clipboard-get reports image metadata without content'

        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $true) 'manager opens with the captured image'
        Assert-True ($s.history.entries.Count -eq 2) 'image is captured alongside the text entry'
        Assert-True ($s.history.entries[0].label -eq 'Immagine 320×200') 'image row shows its dimensions'
        Assert-True ($s.history.entries[0].detail -match '^(\d+ B|\d+,\d+ KiB|\d+,\d+ MiB)$') 'image row shows a human readable byte size'
        Assert-True ($s.history.preview_title -eq 'Anteprima' -and $s.history.preview_kind -eq 'Immagine') 'image preview uses the image badge'
        Assert-True ($s.history.has_preview_image -eq $true -and (($s.history.preview_image_size -join ',') -eq '320,200')) 'selected image is decoded for preview'
        Assert-True ($s.history.preview_content -like '320×200 · *') 'image preview caption shows dimensions and size'
        Assert-True ($s.history.quick_primary_label -eq '') 'images offer no quick actions'

        Send-Key $app 'Ctrl' 'down' | Out-Null
        Tap-Key $app 'T'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 1 -and $s.history.entries[0].label -eq 'before image' -and $s.history.quick_status -eq 'Filtro: testo') 'Ctrl+T filters history to text entries'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Tap-Key $app 'T'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 1 -and $s.history.entries[0].label -eq 'Immagine 320×200' -and $s.history.quick_status -eq 'Filtro: immagini') 'Ctrl+T filters history to image entries'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Tap-Key $app 'T'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 2 -and $s.history.quick_status -eq 'Filtro: tutte') 'Ctrl+T cycles back to all entries'

        Tap-Key $app 'Down'
        $s = Get-State $app
        Assert-True ($s.history.entries[$s.history.current].label -eq 'before image') 'Down selects the older text entry'
        Assert-True ($s.history.has_preview_image -eq $false -and $s.history.preview_content -eq 'before image' -and $s.history.preview_kind -eq 'Testo') 'text entry previews as text after an image'
        Tap-Key $app 'Up'
        $s = Get-State $app
        Assert-True ($s.history.has_preview_image -eq $true -and (($s.history.preview_image_size -join ',') -eq '320,200')) 'moving back re-decodes the image preview'

        Tap-Key $app 'F2'
        $s = Get-State $app
        Assert-True ($s.runtime.clipboard_editor_visible -eq $false -and $s.history.clipboard_editor_open -eq $false) 'F2 does not open the text editor for images'
        Tap-Key $app 'F3'
        $s = Get-State $app
        Assert-True ($s.history.pinned_entries.Count -eq 1 -and $s.history.pinned_entries[0] -eq 'Immagine 320×200') 'F3 pins an image entry'
        Tap-Key $app 'F3'
        $s = Get-State $app
        Assert-True ($s.history.pinned_entries.Count -eq 0) 'F3 unpins the image entry'
        Tap-Key $app 'Esc'

        Invoke-Command $app 'clipboard-set' @{ image = @{ width = 320; height = 200 } } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 2) 'recopying the same PNG deduplicates the image'
        Assert-True ($s.history.current -eq 0 -and $s.history.entries[0].label -eq 'Immagine 320×200') 'recopied image stays selected at the top'
        Tap-Key $app 'Esc'

        Invoke-Command $app 'clipboard-set' @{ image = @{ width = 64; height = 48; seed = 1 } } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 3 -and $s.history.entries[0].label -eq 'Immagine 64×48') 'different image bytes create a new entry'
        Assert-True ($s.history.has_preview_image -eq $true -and (($s.history.preview_image_size -join ',') -eq '64,48')) 'second image previews with its own dimensions'
        Tap-Key $app 'Space'
        Send-Text $app 'before' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.query -eq 'before' -and $s.history.entries.Count -eq 1 -and $s.history.entries[0].label -eq 'before image') 'text search excludes image entries'
        Tap-Key $app 'Esc'
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 3 -and $s.history.current -eq 0 -and $s.history.entries[0].label -eq 'Immagine 64×48') 'clearing search restores image rows with newest selected'
        Tap-Key $app 'F2'
        $s = Get-State $app
        Assert-True ($s.runtime.clipboard_editor_visible -eq $false) 'F2 is ignored while an image is selected'

        Tap-Key $app 'Enter'
        Wait-Ms 80
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false) 'Enter restores the image and closes the manager'
        Assert-True ($s.debug.clipboard_kind -eq 'image' -and $s.debug.clipboard_image.width -eq 64 -and $s.debug.clipboard_image.height -eq 48) 'restore writes the PNG snapshot to the clipboard'
        $delivery = $s.debug.delivered[-1]
        Assert-True ($delivery.label -eq 'paste' -and (($delivery.events -join ',') -eq 'Ctrl down,V down,V up,Ctrl up')) 'image restore triggers the synthetic paste'
        Assert-True ($delivery.destination -eq $fg.result.id) 'image paste targets the original window'
        $clip = Invoke-Command $app 'clipboard-get'
        Assert-True ($clip.result.image.width -eq 64 -and $clip.result.image.height -eq 48) 'clipboard-get reflects the restored image'

        $reject = Invoke-Command $app 'clipboard-set' @{ image = @{ width = 20000; height = 100; header_only = $true } }
        Assert-True ($reject.ok -eq $true) 'oversized-dimension synthetic image reaches the mock clipboard'
        Invoke-Command $app 'clipboard-set' @{ image = @{ width = 5000; height = 5000; header_only = $true } } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ image = @{ width = 0; height = 10; header_only = $true } } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 3) 'images over dimension, pixel or validity caps are not captured'
        Tap-Key $app 'Esc'

        Invoke-Action $app 'toggle-capture' | Out-Null
        Invoke-Command $app 'clipboard-set' @{ image = @{ width = 32; height = 32; seed = 3 } } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 3) 'capture disabled ignores image copies'
        Tap-Key $app 'Esc'
        Invoke-Action $app 'toggle-capture' | Out-Null

        Invoke-Action $app 'capture-pause' | Out-Null
        Invoke-Command $app 'clipboard-set' @{ image = @{ width = 32; height = 32; seed = 4 } } | Out-Null
        Invoke-Action $app 'capture-resume' | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 3) 'capture pause ignores image copies'
        Tap-Key $app 'Esc'

        Stop-DebugApp $app
        $app = Start-DebugApp $dataDir
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 3 -and $s.history.entries[0].label -eq 'Immagine 64×48') 'image entries persist across restart'
        Assert-True ($s.history.has_preview_image -eq $true -and (($s.history.preview_image_size -join ',') -eq '64,48')) 'persisted image decrypts and previews after restart'
        Tap-Key $app 'Enter'
        Wait-Ms 80
        $s = Get-State $app
        Assert-True ($s.debug.clipboard_kind -eq 'image' -and $s.debug.clipboard_image.width -eq 64 -and $s.debug.clipboard_image.height -eq 48) 'persisted image restores to the clipboard after restart'

        Invoke-Action $app 'open-settings' | Out-Null
        Invoke-Action $app 'settings-tab' @{ index = 1 } | Out-Null
        Invoke-Action $app 'settings-toggle-images' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.capture_images -eq $false -and $s.settings.capture_images -eq $false) 'settings switch turns image capture off'
        Invoke-Action $app 'settings-close' | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'text with images off' } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ image = @{ width = 48; height = 32; seed = 5 } } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $labels = @($s.history.entries | ForEach-Object { $_.label })
        Assert-True ($s.history.entries.Count -eq 4 -and $labels -contains 'text with images off') 'text capture still works while image capture is off'
        Assert-True ($labels -notcontains 'Immagine 48×32') 'image copies are ignored while image capture is off'
        Tap-Key $app 'Esc' | Out-Null
        Invoke-Action $app 'open-settings' | Out-Null
        Invoke-Action $app 'settings-toggle-images' | Out-Null
        Invoke-Action $app 'settings-close' | Out-Null
        Invoke-Command $app 'clipboard-set' @{ image = @{ width = 48; height = 32; seed = 5 } } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.history.entries.Count -eq 5 -and $s.history.entries[0].label -eq 'Immagine 48×32') 're-enabling image capture stores later image copies'
        Tap-Key $app 'Esc' | Out-Null

        $quit = Invoke-Command $app 'quit'
        Assert-True ($quit.ok -eq $true) 'image test app quits'
        Assert-True ($app.Process.WaitForExit(5000)) 'image test app exits'
        $app = $null
    } finally {
        Stop-DebugApp $app
        if (-not $KeepData) {
            try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
            if ($app) { try { Remove-Item -Force $app.ErrorLog, ($app.ErrorLog + '.stdout') -ErrorAction SilentlyContinue } catch {} }
        } else {
            Write-Host "  data kept at $dataDir"
        }
    }
}

function Test-SettingsMode {
    Write-Host "== Settings debug mode =="
    $dataDir = New-DebugDataDir 'settings'
    $app = $null
    try {
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True ($s.runtime.monitor -eq 'running') 'settings test starts with monitor running'
        Assert-True ($s.runtime.hold_delay_ms -eq 300 -and $s.runtime.overlay_scale_percent -eq 100) 'default reminder settings active'
        Assert-True ($s.runtime.retention_days -eq 30 -and $s.runtime.max_entries -eq 500 -and $s.runtime.max_history_mib -eq 10) 'default clipboard settings active'
        Assert-True ($s.runtime.animations -eq 'system' -and $s.runtime.capture_images -eq $true) 'animations follow Windows and image capture defaults on'
        Assert-True ($s.runtime.auto_update_check -eq $false) 'automatic update checks are off by default'
        Assert-True (($s.runtime.hotkeys.pause -join '+') -eq 'Ctrl+Shift+F12') 'default pause hotkey active'
        Assert-True (($s.runtime.hotkeys.buddybar -join '+') -eq 'Ctrl+\') 'default Buddybar hotkey active'

        Invoke-Action $app 'open-buddybar' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_visible -eq $true -and $s.runtime.buddybar_result_count -ge 4) 'expanded Buddybar shows actions and synthetic app results'
        Invoke-Action $app 'buddybar-query' @{ text = 'Blocco' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_visible -eq $false -and $s.debug.opened -contains 'debug-app:notepad') 'selecting an installed app launches it and closes Buddybar'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = 'Cerca snippet' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'Buddybar finds the snippet action'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).runtime.history_visible -eq $true) 'snippet action opens the manager'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-close' | Out-Null
        Invoke-Action $app 'settings-toggle-buddybar-mode' @{ index = 0 } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_mode -eq 'compact' -and $s.runtime.buddybar_result_count -eq 0) 'compact Buddybar hides results before typing'
        Invoke-Action $app 'buddybar-query' @{ text = 'catalogo' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) 'compact Buddybar reveals matching results while typing'
        Invoke-Action $app 'buddybar-close' | Out-Null
        Invoke-Action $app 'settings-toggle-buddybar-mode' @{ index = 1 } | Out-Null
        Invoke-Action $app 'open-settings' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.settings_visible -eq $true -and $s.runtime.monitor -eq 'paused') 'settings opens from the tray action and pauses the reminder'
        Assert-True ($s.settings.hold_delay_text -eq '300 ms' -and $s.settings.overlay_scale_text -eq '100%') 'settings view exposes initial values'
        Assert-True ($s.settings.animations_mode -eq 2 -and $s.settings.capture_images -eq $true) 'settings view exposes animation and image capture defaults'
        Assert-True ($s.settings.auto_update_check -eq $false) 'settings exposes automatic update checks as off'
        Assert-True ($s.settings.history_summary -like 'Cronologia: 0 voci*') 'settings view summarizes empty history'
        Invoke-Action $app 'settings-new-script' | Out-Null
        $before = (Get-State $app).settings.script_source_draft
        Invoke-Command $app 'focus' @{ field = 'script-source' } | Out-Null
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.settings.script_editor_open -and $s.settings.script_source_draft.Length -eq $before.Length + 4) 'script editor Tab inserts indentation'
        Invoke-Command $app 'key' @{ key = 'Ctrl'; action = 'down' } | Out-Null
        Tap-Key $app 'Z'
        Invoke-Command $app 'key' @{ key = 'Ctrl'; action = 'up' } | Out-Null
        Assert-True ((Get-State $app).settings.script_source_draft -eq $before) 'script editor Undo reverses indentation'
        Tap-Key $app 'Tab'
        Invoke-Command $app 'key' @{ key = 'Shift'; action = 'down' } | Out-Null
        Tap-Key $app 'Tab'
        Invoke-Command $app 'key' @{ key = 'Shift'; action = 'up' } | Out-Null
        Assert-True ((Get-State $app).settings.script_source_draft -eq $before) 'script editor Shift+Tab removes indentation'
        Tap-Key $app 'Tab'
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.settings.script_source_draft.Length -gt $before.Length + 4 -and $s.settings.script_source_draft.Contains("`n")) 'script editor Enter keeps indentation'
        Invoke-Action $app 'settings-cancel-script' | Out-Null
        Assert-True (!(Get-State $app).settings.script_editor_open) 'cancelling script editor keeps settings open'
        Invoke-Action $app 'settings-edit-script-alias' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.script_alias_editor_open -and $s.settings.script_alias_editor_name -eq 'sample' -and $s.settings.script_alias_dialog_draft -eq '') 'alias dialog opens from the script list'
        Invoke-Action $app 'settings-save-script-alias' @{ text = '.test' } | Out-Null
        Assert-True (!(Get-State $app).settings.script_alias_editor_open) 'saving an alias closes the dialog'
        Invoke-Action $app 'settings-edit-script-alias' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).settings.script_alias_dialog_draft -eq '.test') 'alias dialog prefills the saved alias'
        $aliasAttempt = Invoke-Command $app 'action' @{ name = 'settings-save-script-alias'; text = '.exec' }
        Assert-True (!$aliasAttempt.ok -and (Get-State $app).settings.script_alias_editor_open) 'alias dialog rejects a built-in prefix collision'
        Invoke-Action $app 'settings-cancel-script-alias' | Out-Null
        Assert-True (!(Get-State $app).settings.script_alias_editor_open) 'cancel closes the alias dialog'
        Invoke-Action $app 'settings-edit-script-alias' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-save-script-alias' @{ text = '' } | Out-Null
        Invoke-Action $app 'settings-edit-script-alias' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).settings.script_alias_dialog_draft -eq '') 'empty alias removes it from the list'
        Invoke-Action $app 'settings-cancel-script-alias' | Out-Null
        Invoke-Action $app 'settings-tab' @{ index = 3 } | Out-Null
        Invoke-Action $app 'settings-check-updates' | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.update_available -eq $true -and $s.settings.update_status -eq 'È disponibile la versione v999.0.0.') 'manual update check reports a newer version without network access'
        Invoke-Action $app 'settings-open-releases' | Out-Null
        Assert-True ((Get-State $app).debug.opened -contains 'https://github.com/arturoiafrate/ShortcutBuddy_R/releases/latest') 'update action opens the portable release page'
        Invoke-Action $app 'settings-toggle-auto-update' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.auto_update_check -eq $true -and $s.settings.auto_update_check -eq $true) 'automatic update checks can be enabled and start a check'
        Assert-True ($s.settings.update_available -eq $true -and $s.runtime.update_checking -eq $false) 'automatic update check completes in the background'

        Invoke-Action $app 'settings-set-delay' @{ index = 650 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.hold_delay_ms -eq 650 -and $s.settings.hold_delay_text -eq '650 ms') 'delay slider updates and persists'
        Invoke-Action $app 'settings-set-delay' @{ index = 625 } | Out-Null
        Assert-True ((Get-State $app).runtime.hold_delay_ms -eq 650) 'off-step delay is ignored'
        Invoke-Action $app 'settings-set-scale' @{ index = 120 } | Out-Null
        Assert-True ((Get-State $app).runtime.overlay_scale_percent -eq 120) 'overlay scale updates'
        Invoke-Action $app 'settings-set-scale' @{ index = 123 } | Out-Null
        Assert-True ((Get-State $app).runtime.overlay_scale_percent -eq 120) 'off-step overlay scale is ignored'

        Invoke-Action $app 'settings-set-animations' @{ index = 1 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.animations -eq 'off' -and $s.settings.animations_mode -eq 1 -and $s.runtime.animations_enabled -eq $false) 'animations-off disables motion immediately'
        Invoke-Action $app 'settings-set-animations' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.animations -eq 'on' -and $s.settings.animations_mode -eq 0 -and $s.runtime.animations_enabled -eq $true) 'animations-on enables motion immediately'
        Invoke-Action $app 'settings-set-animations' @{ index = 2 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.animations -eq 'system' -and $s.settings.animations_mode -eq 2) 'animations-system follows Windows again'

        Invoke-Action $app 'settings-tab' @{ index = 1 } | Out-Null
        Invoke-Action $app 'settings-toggle-capture' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.capture_enabled -eq $true -and $s.settings.capture_enabled -eq $true) 'settings capture switch enables capture'
        Invoke-Action $app 'toggle-capture' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.capture_enabled -eq $false -and $s.settings.capture_enabled -eq $false) 'tray capture action syncs the settings view'
        Invoke-Action $app 'settings-toggle-images' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.capture_images -eq $false -and $s.settings.capture_images -eq $false) 'settings image switch can turn image capture off'
        Invoke-Action $app 'settings-toggle-images' | Out-Null
        Assert-True ((Get-State $app).runtime.capture_images -eq $true) 'settings image switch turns image capture back on'

        Invoke-Action $app 'settings-tab' @{ index = 2 } | Out-Null
        Invoke-Action $app 'settings-start-record' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.settings_recording -eq 0 -and $s.settings.recording -eq 0) 'hotkey recording starts'
        Invoke-Action $app 'settings-record-key' @{ index = 0; text = 'Ctrl'; text2 = 'down' } | Out-Null
        Invoke-Action $app 'settings-record-key' @{ index = 0; text = 'Shift'; text2 = 'down' } | Out-Null
        Invoke-Action $app 'settings-record-key' @{ index = 0; text = 'V'; text2 = 'down' } | Out-Null
        $s = Get-State $app
        Assert-True (($s.settings.capture_tokens -join ',') -eq 'Ctrl,Shift,V') 'recording shows live key tokens'
        Invoke-Action $app 'settings-record-key' @{ index = 0; text = 'V'; text2 = 'up' } | Out-Null
        Invoke-Action $app 'settings-record-key' @{ index = 0; text = 'Shift'; text2 = 'up' } | Out-Null
        Invoke-Action $app 'settings-record-key' @{ index = 0; text = 'Ctrl'; text2 = 'up' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.feedback_error -eq $true -and $s.settings.feedback_text -like '*Apri Buddyclip*') 'duplicate hotkey names the conflicting action'
        Assert-True ($s.runtime.settings_recording -eq 0 -and (($s.settings.pause_keys -join '+') -eq 'Ctrl+Shift+F12')) 'duplicate keeps recording and the previous chord'
        Invoke-Action $app 'settings-record-key' @{ index = 0; text = 'Escape'; text2 = 'down' } | Out-Null
        Assert-True ((Get-State $app).runtime.settings_recording -eq -1) 'Escape cancels hotkey recording'

        Invoke-Action $app 'settings-start-record' @{ index = 0 } | Out-Null
        foreach ($keyEvent in @(
            @('Ctrl', 'down'), @('Alt', 'down'), @('P', 'down'),
            @('P', 'up'), @('Alt', 'up'), @('Ctrl', 'up')
        )) {
            Invoke-Action $app 'settings-record-key' @{ index = 0; text = $keyEvent[0]; text2 = $keyEvent[1] } | Out-Null
        }
        $s = Get-State $app
        Assert-True (($s.settings.pause_keys -join '+') -eq 'Ctrl+Alt+P' -and $s.settings.feedback_error -eq $false) 'valid chord replaces the pause hotkey'
        Assert-True (($s.runtime.hotkeys.pause -join '+') -eq 'Ctrl+Alt+P' -and $s.runtime.settings_recording -eq -1) 'new hotkey is active and recording stops'

        Invoke-Action $app 'settings-open-folder' | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.opened -contains $dataDir) 'open folder action uses the data directory'
        Invoke-Action $app 'settings-open-github' | Out-Null
        Assert-True ((Get-State $app).debug.opened -contains 'https://github.com/arturoiafrate/ShortcutBuddy_R') 'GitHub link opens the repository page'
        Invoke-Action $app 'settings-open-linkedin' | Out-Null
        Assert-True ((Get-State $app).debug.opened -contains 'https://www.linkedin.com/in/arturoiafrate') 'author link opens LinkedIn'
        Invoke-Action $app 'open-settings' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.settings_tab -eq 2 -and $s.runtime.settings_visible -eq $true) 'second open reuses the settings window'
        Invoke-Action $app 'settings-close' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.settings_visible -eq $false -and $s.runtime.monitor -eq 'running') 'closing settings resumes the previously running reminder'

        Invoke-Command $app 'foreground' @{ exe = 'unknown-app.exe' } | Out-Null
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 300
        Assert-True ((Get-State $app).overlay.open -eq $false) 'custom delay keeps the overlay closed before 650 ms'
        Wait-Ms 380
        Assert-True ((Get-State $app).overlay.open -eq $true) 'custom delay opens the overlay after 650 ms'
        Send-Key $app 'Ctrl' 'up' | Out-Null

        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Shift' 'down' | Out-Null
        Tap-Key $app 'F12'
        Send-Key $app 'Shift' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Assert-True ((Get-State $app).runtime.monitor -eq 'running') 'old pause chord no longer pauses the monitor'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Alt' 'down' | Out-Null
        Tap-Key $app 'P'
        Send-Key $app 'Alt' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Assert-True ((Get-State $app).runtime.monitor -eq 'paused') 'new pause chord pauses the monitor'
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Send-Key $app 'Alt' 'down' | Out-Null
        Tap-Key $app 'P'
        Send-Key $app 'Alt' 'up' | Out-Null
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Assert-True ((Get-State $app).runtime.monitor -eq 'running') 'same chord resumes the monitor when pressed again'
        Invoke-Action $app 'resume-monitor' | Out-Null

        Invoke-Action $app 'pause-monitor' | Out-Null
        Invoke-Action $app 'open-settings' | Out-Null
        Invoke-Action $app 'settings-close' | Out-Null
        Assert-True ((Get-State $app).runtime.monitor -eq 'paused') 'closing settings keeps a pre-paused monitor paused'
        Invoke-Action $app 'resume-monitor' | Out-Null

        Invoke-Action $app 'toggle-capture' | Out-Null
        for ($i = 1; $i -le 55; $i++) {
            Invoke-Command $app 'clipboard-set' @{ text = "entry-$i" } | Out-Null
        }
        Invoke-Action $app 'open-settings' | Out-Null
        Invoke-Action $app 'settings-tab' @{ index = 1 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.history_summary -like 'Cronologia: 55 voci*') 'history summary reflects captured entries'
        for ($i = 0; $i -lt 8; $i++) {
            Invoke-Action $app 'settings-max-entries-step' @{ index = -1 } | Out-Null
        }
        $s = Get-State $app
        Assert-True ($s.runtime.max_entries -eq 100 -and $s.settings.limit_open -eq $false) 'non-destructive lowerings apply immediately'
        Invoke-Action $app 'settings-max-entries-step' @{ index = -1 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.limit_open -eq $true -and $s.settings.limit_removed -eq '5 voci' -and $s.runtime.max_entries -eq 100) 'destructive lowering waits for confirmation'
        Assert-True ($s.settings.limit_summary -like '*da 100 voci a 50 voci*5 voci*') 'confirmation reports the entries to remove'
        Invoke-Action $app 'settings-cancel-limit' | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.limit_open -eq $false -and $s.runtime.max_entries -eq 100 -and $s.settings.history_summary -like 'Cronologia: 55 voci*') 'cancel keeps limit and entries unchanged'
        Invoke-Action $app 'settings-max-entries-step' @{ index = -1 } | Out-Null
        Invoke-Action $app 'settings-confirm-limit' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.max_entries -eq 50 -and $s.settings.max_entries_text -eq '50 voci' -and $s.settings.history_summary -like 'Cronologia: 50 voci*') 'confirm prunes entries and saves the limit'
        Invoke-Action $app 'settings-set-animations' @{ index = 1 } | Out-Null
        Invoke-Action $app 'settings-toggle-images' | Out-Null

        Stop-DebugApp $app
        $app = $null
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True ($s.runtime.hold_delay_ms -eq 650 -and $s.runtime.overlay_scale_percent -eq 120) 'reminder settings persist across restart'
        Assert-True (($s.runtime.hotkeys.pause -join '+') -eq 'Ctrl+Alt+P') 'custom hotkey persists across restart'
        Assert-True ($s.runtime.max_entries -eq 50 -and $s.runtime.retention_days -eq 30 -and $s.runtime.max_history_mib -eq 10) 'clipboard limit persists across restart'
        Assert-True ($s.runtime.animations -eq 'off' -and $s.runtime.animations_enabled -eq $false -and $s.runtime.capture_images -eq $false) 'animation and image preferences persist across restart'
        Assert-True ($s.runtime.auto_update_check -eq $true) 'automatic update preference persists across restart'
        Invoke-Action $app 'open-settings' | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.max_entries_text -eq '50 voci' -and $s.settings.history_summary -like 'Cronologia: 50 voci*') 'reopened settings shows persisted values'
        Assert-True ($s.settings.animations_mode -eq 1 -and $s.settings.capture_images -eq $false) 'reopened settings shows persisted animation and image choices'
        Assert-True ($s.settings.auto_update_check -eq $true) 'reopened settings shows persisted automatic update choice'
    } finally {
        Stop-DebugApp $app
        if (-not $KeepData) {
            try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
            if ($app) { try { Remove-Item -Force $app.ErrorLog, ($app.ErrorLog + '.stdout') -ErrorAction SilentlyContinue } catch {} }
        } else {
            Write-Host "  data kept at $dataDir"
        }
    }
}

function Test-ExclusionsMode {
    Write-Host "== Exclusions debug mode =="
    $dataDir = New-DebugDataDir 'exclusions'
    $app = $null
    try {
        $app = Start-DebugApp $dataDir
        Invoke-Action $app 'open-settings' | Out-Null
        Invoke-Action $app 'settings-tab' @{ index = 4 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.settings_tab -eq 4 -and $s.settings.tab -eq 4) 'settings exposes the unified exclusions tab'
        Assert-True (@($s.settings.shortcut_exclusions).Count -eq 0 -and @($s.settings.clipboard_exclusions).Count -eq 0) 'exclusion lists start empty'

        $pickerWindow = Invoke-Command $app 'foreground' @{ exe = 'C:\Apps\Picker-Demo.EXE' }
        Invoke-Action $app 'settings-pick-shortcut-window' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.settings_picker -eq 'shortcut') 'shortcut window picker starts'
        Invoke-Action $app 'settings-finish-window-pick' @{ index = $pickerWindow.result.id } | Out-Null
        $s = Get-State $app
        Assert-True ($null -eq $s.runtime.settings_picker -and (($s.runtime.shortcut_exclusions -join ',') -eq 'picker-demo.exe') -and @($s.runtime.clipboard_exclusions).Count -eq 0) 'window picker adds the detected executable only to the shortcut list'
        Assert-True ($s.settings.shortcut_exclusion_error -eq '') 'successful window pick clears the shortcut error'
        Invoke-Action $app 'settings-remove-shortcut-exclusion' @{ index = 0 } | Out-Null
        Assert-True (@((Get-State $app).runtime.shortcut_exclusions).Count -eq 0) 'window-picked exclusion can be removed'

        Invoke-Action $app 'settings-pick-clipboard-window' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.settings_picker -eq 'clipboard') 'clipboard window picker starts'
        Tap-Key $app 'Escape' | Out-Null
        $s = Get-State $app
        Assert-True ($null -eq $s.runtime.settings_picker -and @($s.runtime.shortcut_exclusions).Count -eq 0 -and @($s.runtime.clipboard_exclusions).Count -eq 0 -and $s.settings.clipboard_exclusion_error -eq '') 'Escape cancels the window picker without changes'
        Invoke-Action $app 'settings-pick-clipboard-window' | Out-Null
        Invoke-Action $app 'settings-cancel-window-pick' | Out-Null
        $s = Get-State $app
        Assert-True ($null -eq $s.runtime.settings_picker -and @($s.runtime.clipboard_exclusions).Count -eq 0) 'picker cancellation leaves both lists unchanged'
        Invoke-Action $app 'settings-pick-shortcut-window' | Out-Null
        Invoke-Action $app 'settings-finish-window-pick' @{ index = 987654321 } | Out-Null
        $s = Get-State $app
        Assert-True ($null -eq $s.runtime.settings_picker -and $s.settings.shortcut_exclusion_error -eq "Impossibile rilevare l’eseguibile della finestra selezionata.") 'unreadable picker target reports an inline error'
        Assert-True (@($s.runtime.shortcut_exclusions).Count -eq 0) 'unreadable picker target adds no exclusion'

        Invoke-Action $app 'settings-add-shortcut-exclusion' @{ text = 'Registrazione-Demo.EXE' } | Out-Null
        $s = Get-State $app
        Assert-True (($s.runtime.shortcut_exclusions -join ',') -eq 'registrazione-demo.exe') 'shortcut exclusion is normalized and stored'
        Assert-True (($s.settings.shortcut_exclusions -join ',') -eq 'registrazione-demo.exe' -and @($s.settings.clipboard_exclusions).Count -eq 0) 'shortcut exclusion appears only in its list'
        Assert-True ($s.settings.shortcut_exclusion_draft -eq '' -and $s.settings.shortcut_exclusion_error -eq '') 'successful add clears shortcut draft and error'

        Invoke-Action $app 'settings-add-shortcut-exclusion' @{ text = 'REGISTRAZIONE-demo.exe' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.shortcut_exclusion_error -eq "Applicazione già presente nell’elenco." -and @($s.runtime.shortcut_exclusions).Count -eq 1) 'duplicate shortcut exclusion is rejected case-insensitively'
        Invoke-Action $app 'settings-add-shortcut-exclusion' @{ text = 'C:\Apps\app.exe' } | Out-Null
        Assert-True ((Get-State $app).settings.shortcut_exclusion_error -eq 'Inserisci solo il nome del file, senza percorso.') 'path input is rejected with an inline error'
        Invoke-Action $app 'settings-add-shortcut-exclusion' @{ text = 'app' } | Out-Null
        Assert-True ((Get-State $app).settings.shortcut_exclusion_error -eq 'Il nome deve terminare con .exe.') 'non-exe input is rejected with an inline error'
        Invoke-Action $app 'settings-add-shortcut-exclusion' @{ text = 'esclusa.exe' } | Out-Null
        Invoke-Action $app 'settings-add-clipboard-exclusion' @{ text = 'segreta.exe' } | Out-Null
        $s = Get-State $app
        Assert-True (($s.runtime.shortcut_exclusions -join ',') -eq 'registrazione-demo.exe,esclusa.exe') 'multiple shortcut exclusions preserve order'
        Assert-True (($s.runtime.clipboard_exclusions -join ',') -eq 'segreta.exe') 'clipboard exclusions stay independent'
        $duplicateWindow = Invoke-Command $app 'foreground' @{ exe = 'C:\Windows\SEGRETA.EXE' }
        Invoke-Action $app 'settings-pick-clipboard-window' | Out-Null
        Invoke-Action $app 'settings-finish-window-pick' @{ index = $duplicateWindow.result.id } | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.clipboard_exclusion_error -eq "Applicazione già presente nell’elenco." -and @($s.runtime.clipboard_exclusions).Count -eq 1) 'window picker rejects duplicates with the existing inline error'
        Invoke-Action $app 'settings-remove-shortcut-exclusion' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True (($s.runtime.shortcut_exclusions -join ',') -eq 'esclusa.exe' -and ($s.runtime.clipboard_exclusions -join ',') -eq 'segreta.exe') 'removing one shortcut exclusion keeps the other list'
        Invoke-Action $app 'settings-close' | Out-Null

        Invoke-Command $app 'foreground' @{ exe = 'esclusa.exe' } | Out-Null
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        Assert-True ((Get-State $app).overlay.open -eq $false) 'holding Ctrl in a shortcut-excluded app does not show the overlay'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Invoke-Command $app 'foreground' @{ exe = 'ammessa.exe' } | Out-Null
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        Assert-True ((Get-State $app).overlay.open -eq $true) 'other apps still show the overlay'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Tap-Key $app 'Esc' | Out-Null

        Invoke-Action $app 'toggle-capture' | Out-Null
        Invoke-Command $app 'foreground' @{ exe = 'segreta.exe' } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'secret clipboard text' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $labels = @($s.history.entries | ForEach-Object { $_.label })
        Assert-True ($labels -notcontains 'secret clipboard text') 'clipboard copy from an excluded app is not stored'
        Tap-Key $app 'Esc' | Out-Null
        Invoke-Command $app 'foreground' @{ exe = 'ammessa.exe' } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'public clipboard text' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $labels = @($s.history.entries | ForEach-Object { $_.label })
        Assert-True ($labels -contains 'public clipboard text') 'clipboard copy from another app is stored'
        Tap-Key $app 'Esc' | Out-Null

        Invoke-Command $app 'foreground' @{ exe = 'segreta.exe' } | Out-Null
        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        Assert-True ((Get-State $app).overlay.open -eq $true) 'clipboard exclusion does not hide the shortcut overlay'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        Tap-Key $app 'Esc' | Out-Null
        Invoke-Command $app 'foreground' @{ exe = 'esclusa.exe' } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'captured from shortcut-excluded app' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $labels = @($s.history.entries | ForEach-Object { $_.label })
        Assert-True ($labels -contains 'captured from shortcut-excluded app') 'shortcut exclusion does not block clipboard capture'
        Tap-Key $app 'Esc' | Out-Null

        Stop-DebugApp $app
        $app = $null
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True (($s.runtime.shortcut_exclusions -join ',') -eq 'esclusa.exe' -and ($s.runtime.clipboard_exclusions -join ',') -eq 'segreta.exe') 'exclusion lists persist across restart'
        Invoke-Action $app 'open-settings' | Out-Null
        Invoke-Action $app 'settings-tab' @{ index = 4 } | Out-Null
        $s = Get-State $app
        Assert-True (($s.settings.shortcut_exclusions -join ',') -eq 'esclusa.exe' -and ($s.settings.clipboard_exclusions -join ',') -eq 'segreta.exe') 'reopened settings shows persisted exclusions'
        Invoke-Action $app 'settings-remove-clipboard-exclusion' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-close' | Out-Null
        Invoke-Command $app 'foreground' @{ exe = 'segreta.exe' } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'captured after removing exclusion' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $labels = @($s.history.entries | ForEach-Object { $_.label })
        Assert-True ($labels -contains 'captured after removing exclusion') 'removing a clipboard exclusion captures subsequent copies'
    } finally {
        Stop-DebugApp $app
        if (-not $KeepData) {
            try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
            if ($app) { try { Remove-Item -Force $app.ErrorLog, ($app.ErrorLog + '.stdout') -ErrorAction SilentlyContinue } catch {} }
        } else {
            Write-Host "  data kept at $dataDir"
        }
    }
}

function Test-RealIoMode {
    Write-Host "== Real-IO debug mode =="
    $dataDir = New-DebugDataDir 'real'
    $app = Start-DebugApp $dataDir @('--real-io')
    try {
        $s = Get-State $app
        Assert-True ($s.debug.mode -eq 'real-io') 'mode is real-io'
        Invoke-Action $app 'toggle-capture' | Out-Null
        $fg = Invoke-Command $app 'foreground' @{ exe = 'chrome.exe' }
        Assert-True ($fg.ok -eq $true) 'real target window is created and activated'
        if (-not $fg.ok) { Write-Host "    foreground error: $($fg.error)"; return }
        $targetId = $fg.result.id
        $s = Get-State $app
        Assert-True ($s.foreground -eq $targetId) 'real target is the foreground window'
        Assert-True (@($s.debug.windows | Where-Object { $_.id -eq $targetId -and $_.exe -eq 'chrome.exe' }).Count -eq 1) 'real target maps to the requested executable'

        Send-Key $app 'Ctrl' 'down' | Out-Null
        Wait-Ms 380
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $true -and $s.runtime.session.profile -eq 'Google Chrome') 'overlay opens for the real target with its catalog'
        Tap-Key $app 'Right'
        Send-Key $app 'Ctrl' 'up' | Out-Null
        $s = Get-State $app
        Assert-True ($s.overlay.open -eq $true) 'navigation pins the real-io preview'
        Tap-Key $app 'Enter'
        Wait-Ms 120
        $s = Get-State $app
        Assert-True ($s.runtime.pending.catalog_delivery -eq $false) 'real catalog delivery completes'
        Assert-True ($s.real_target.keys.Count -ge 2) 'real target window receives the injected shortcut keys'
        Assert-True (@($s.real_target.keys) -contains '0x11') 'real target receives Ctrl'
        Assert-True ($s.debug.delivered[-1].label -like '*Open a new window*') 'selected real-io catalog shortcut matches'

        Invoke-Command $app 'clipboard-set' @{ text = 'real clipboard text' } | Out-Null
        $clip = Invoke-Command $app 'clipboard-get'
        Assert-True ($clip.result.text -eq 'real clipboard text') 'real clipboard get returns what was set'
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $true) 'real-io manager opens'
        $labels = @($s.history.entries | ForEach-Object { $_.label })
        Assert-True ($labels -contains 'real clipboard text') 'real clipboard capture reaches history'
        Tap-Key $app 'Enter'
        Wait-Ms 200
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false) 'real-io paste closes the manager'
        Assert-True ($s.debug.delivered[-1].label -eq 'paste') 'real-io paste delivery is recorded'
        Assert-True ($s.real_target.text -eq 'real clipboard text') 'real target receives the pasted text via SendInput'
        Invoke-Command $app 'target-reset' | Out-Null
        $s = Get-State $app
        Assert-True ($s.real_target.text -eq '' -and $s.real_target.keys.Count -eq 0) 'target log resets'

        $imgSet = Invoke-Command $app 'clipboard-set' @{ image = @{ width = 48; height = 32; seed = 7; dib_only = $true } }
        Assert-True ($imgSet.ok -eq $true) 'real-io clipboard-set writes a synthetic CF_DIB image'
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $labels = @($s.history.entries | ForEach-Object { $_.label })
        Assert-True ($s.runtime.history_visible -eq $true -and ($labels -contains 'Immagine 48×32')) 'real CF_DIB capture reaches history'
        Assert-True ($s.history.preview_kind -eq 'Immagine' -and $s.history.has_preview_image -eq $true -and (($s.history.preview_image_size -join ',') -eq '48,32')) 'real DIB-captured image previews in the manager'
        Tap-Key $app 'Enter'
        Wait-Ms 300
        $s = Get-State $app
        Assert-True ($s.runtime.history_visible -eq $false) 'real-io image paste closes the manager'
        Assert-True ($s.debug.delivered[-1].label -eq 'paste') 'real-io image paste delivery is recorded'
        Assert-True ($null -ne $s.real_target.image -and $s.real_target.image.width -eq 48 -and $s.real_target.image.height -eq 32) 'real target reads the written PNG image from the system clipboard'
        Assert-True ($s.real_target.clipboard_formats.png -eq $true -and $s.real_target.clipboard_formats.dib -eq $true) 'restored image offers both PNG and CF_DIB formats'
        Assert-True ($s.real_target.text -eq '') 'image paste leaves the target text log empty'
        Invoke-Command $app 'target-reset' | Out-Null

        $closed = Invoke-Command $app 'close-window' @{ id = $targetId }
        Assert-True ($closed.ok -eq $true) 'real target window closes'
        $quit = Invoke-Command $app 'quit'
        Assert-True ($quit.ok -eq $true) 'real-io quit responds'
        Assert-True ($app.Process.WaitForExit(5000)) 'real-io app exits'
        $app = $null
    } finally {
        Stop-DebugApp $app
        if (-not $KeepData) {
            try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
            if ($app) { try { Remove-Item -Force $app.ErrorLog, ($app.ErrorLog + '.stdout') -ErrorAction SilentlyContinue } catch {} }
        } else {
            Write-Host "  data kept at $dataDir"
        }
    }
}

function Test-BuddybarMode {
    Write-Host "== Buddybar debug mode =="
    $dataDir = New-DebugDataDir 'buddybar'
    $app = Start-DebugApp $dataDir
    try {
        Invoke-Command $app 'foreground' @{ exe = 'notepad.exe' } | Out-Null
        Invoke-Action $app 'settings-toggle-buddybar' | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_visible -eq $false) 'disabled Buddybar ignores its open request'
        Invoke-Action $app 'settings-toggle-buddybar' | Out-Null
        Invoke-Action $app 'toggle-capture' | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'Buddybar clipboard sample' } | Out-Null
        Wait-Ms 100

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = 'Apri Clip' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_completion -eq 'board' -and $s.runtime.buddybar_result_count -eq 1) 'plain Buddybar search offers ghost completion for the selected row'
        Invoke-Action $app 'buddybar-query' @{ text = 'blocco note' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -gt 0) 'Buddybar app search returns the simulated installed app'
        Invoke-Action $app 'buddybar-query' @{ text = 'Buddybar clipboard sample' } | Out-Null
        $before = (Get-State $app).debug.delivered.Count
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.clipboard -eq 'Buddybar clipboard sample') 'Buddybar restores a clipboard item'
        Assert-True ($s.debug.delivered.Count -eq $before) 'Buddybar clipboard restore does not auto-paste'

        Invoke-Action $app 'open-history' | Out-Null
        Invoke-Action $app 'history-mode-snippet' @{ index = 1 } | Out-Null
        Invoke-Action $app 'snippet-new' | Out-Null
        Send-Text $app 'Buddybar snippet' 'snippet-title' | Out-Null
        Send-Text $app 'Snippet body' 'snippet-content' | Out-Null
        Invoke-Action $app 'snippet-save' @{ text = 'Buddybar snippet'; text2 = 'Snippet body' } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = 'Buddybar snippet' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Wait-Ms 100
        $s = Get-State $app
        Assert-True ($s.debug.delivered.Count -eq ($before + 1)) 'Buddybar delivers a selected snippet once'
        Assert-True ($s.debug.delivered[-1].destination -eq $s.debug.foreground) 'Buddybar snippet delivery targets the original window'
        Assert-True ($s.debug.clipboard -eq 'Snippet body') 'Buddybar snippet delivery writes the snippet content'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = 'Buddybar snippet' } | Out-Null
        Invoke-Command $app 'foreground' @{ exe = 'other.exe' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.delivered.Count -eq ($before + 1) -and $s.runtime.buddybar_visible -eq $false) 'Buddybar cancels snippet delivery after a focus change'

        Assert-True (!$s.runtime.buddybar_shell_enabled -and $s.runtime.buddybar_shell_terminal -eq 'powershell') 'Shell starts disabled with PowerShell selected'
        Assert-True (!$s.runtime.buddybar_scripts_enabled -and $s.runtime.buddybar_script_prefix -eq '.exec') 'Script starts disabled with .exec prefix'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.exec sample' } | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_scripts_enabled -and $s.runtime.buddybar_result_count -eq 0 -and $s.debug.script_runs.Count -eq 0) 'disabled Script cannot run'
        Invoke-Action $app 'settings-toggle-buddybar-scripts' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 2 -and $s.runtime.buddybar_completion -eq 'exec') 'bare dot lists enabled module prefixes and offers the first ghost suffix'
        Invoke-Action $app 'buddybar-query' @{ text = '.f' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1 -and $s.runtime.buddybar_completion -eq 'ind') 'typing a module prefix filters actions and offers ghost completion'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.find ' -and $s.runtime.buddybar_completion -eq '') 'Tab completes the module prefix'
        Invoke-Action $app 'buddybar-query' @{ text = '.exec sam' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) '.exec filters saved script names while typing'
        Assert-True ($s.runtime.buddybar_completion -eq 'ple') '.exec offers the missing suffix of the best matching script'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.exec sample ' -and $s.runtime.buddybar_completion -eq '') 'Tab completes the script name and starts arguments'
        Invoke-Action $app 'buddybar-query' @{ text = '.exec sample arg1 "due parole"' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.script_runs.Count -eq 1 -and $s.debug.script_runs[0][0] -eq 'sample' -and ($s.debug.script_runs[0][1] -join '|') -eq 'arg1|due parole') '.exec passes quoted arguments as separate strings'
        Assert-True ($s.runtime.buddybar_shell_output -eq "arg1`ndue parole" -and $s.runtime.buddybar_shell_status -match ': 0$') 'script output and exit code appear in Buddybar'
        Invoke-Action $app 'buddybar-query' @{ text = '.exec sample "unfinished' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.script_runs.Count -eq 1 -and $s.runtime.buddybar_result_count -eq 0) 'incomplete script arguments do not execute'
        Invoke-Action $app 'settings-set-buddybar-script-prefix' @{ text = '.run' } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.exec sample' } | Out-Null
        Tap-Key $app 'Enter'
        Assert-True ((Get-State $app).debug.script_runs.Count -eq 1) 'former script prefix is no longer routed'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.RUN sample' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) 'custom script prefix matches case insensitively'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null

        Invoke-Action $app 'settings-new-script' | Out-Null
        Invoke-Action $app 'settings-save-script' @{ text = 'demo'; text2 = 'export function main() { return 0; }' } | Out-Null
        $runsBeforeConsent = (Get-State $app).debug.script_runs.Count
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.run ' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -ge 2 -and $s.runtime.buddybar_selected -eq 0) '.run lists scripts with the first selected'
        Tap-Key $app 'Down'
        Assert-True ((Get-State $app).runtime.buddybar_selected -eq 1) 'Down moves the script selection'
        Tap-Key $app 'Up'
        Assert-True ((Get-State $app).runtime.buddybar_selected -eq 0) 'Up restores the script selection'
        Invoke-Action $app 'buddybar-query' @{ text = '.run demo' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_script_consent -eq 'demo' -and $s.debug.script_runs.Count -eq $runsBeforeConsent) 'new script needs consent before execution'
        $folder = Join-Path $app.DataDir 'script-authorized'
        New-Item -ItemType Directory -Path $folder | Out-Null
        Invoke-Action $app 'buddybar-script-add-folder' @{ text = (Join-Path $app.DataDir 'missing') } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_script_folders.Count -eq 0) 'missing script folder is rejected'
        Invoke-Action $app 'buddybar-script-add-folder' @{ text = $folder } | Out-Null
        Invoke-Action $app 'buddybar-script-add-folder' @{ text = $folder } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_script_folders.Count -eq 1) 'script folder is authorized only once'
        Invoke-Action $app 'buddybar-script-remove-folder' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_script_folders.Count -eq 0) 'script folder can be removed before approval'
        Invoke-Action $app 'buddybar-script-approve' @{ text = (Join-Path $app.DataDir 'missing') } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_script_consent -eq 'demo') 'invalid pending folder cannot be silently approved'
        Invoke-Action $app 'buddybar-script-refuse' | Out-Null
        Assert-True ((Get-State $app).debug.script_runs.Count -eq $runsBeforeConsent) 'refusing consent does not run script'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-edit-script' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-save-script' @{ text = 'demo'; text2 = 'export function main() { return 1; }' } | Out-Null
        Invoke-Action $app 'buddybar-script-approve' | Out-Null
        Assert-True ((Get-State $app).debug.script_runs.Count -eq $runsBeforeConsent) 'consent for stale code cannot authorize a changed script'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Invoke-Action $app 'buddybar-script-add-folder' @{ text = $folder } | Out-Null
        Invoke-Action $app 'buddybar-script-approve' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_script_consent -eq $null -and $s.debug.script_runs.Count -eq ($runsBeforeConsent + 1)) 'approved script runs once'
        Invoke-Action $app 'settings-revoke-script-permissions' @{ index = 0 } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.run demo' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_script_consent -eq 'demo') 'revoking file permissions requires new consent'
        Invoke-Action $app 'buddybar-script-approve' @{ text = $folder } | Out-Null
        Invoke-Action $app 'settings-edit-script' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-save-script' @{ text = 'demo'; text2 = 'export function main() { console.log("changed"); return 0; }' } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.run demo' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_script_consent -eq 'demo') 'editing script code revokes consent'
        Invoke-Action $app 'buddybar-script-refuse' | Out-Null
        Invoke-Action $app 'settings-open-script-examples' | Out-Null
        Assert-True (((Get-State $app).debug.opened -join '|') -like '*sample-script.md*') 'script guide opens sample-script.md'

        Invoke-Action $app 'buddybar-close' | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'settings-edit-script' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-save-script' @{ text = 'demo'; text2 = 'export function main() { console.log("changed"); return 0; }'; text3 = '.bw' } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.b' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1 -and $s.runtime.buddybar_completion -eq 'w') 'partial alias lists the script and offers a ghost suffix'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.bw ' -and $s.runtime.buddybar_completion -eq '') 'Tab completes the alias'
        Invoke-Action $app 'buddybar-query' @{ text = '.bw arg1 "due parole"' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) 'script alias produces one script row'
        $aliasRuns = $s.debug.script_runs.Count
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_script_consent -eq 'demo') 'alias still requires consent for changed script'
        Invoke-Action $app 'buddybar-script-approve' | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.script_runs.Count -eq ($aliasRuns + 1) -and $s.debug.script_runs[-1][0] -eq 'demo' -and ($s.debug.script_runs[-1][1] -join '|') -eq 'arg1|due parole') 'alias passes quoted arguments to the script'
        Invoke-Action $app 'buddybar-query' @{ text = '.BW' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'alias matches case insensitively'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.script_runs.Count -eq ($aliasRuns + 2) -and $s.debug.script_runs[-1][0] -eq 'demo' -and $s.debug.script_runs[-1][1].Count -eq 0) 'bare alias runs the script without arguments'
        Invoke-Action $app 'buddybar-query' @{ text = '.bwmore' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).debug.script_runs.Count -eq ($aliasRuns + 2)) 'alias does not match longer prefixes'
        Invoke-Action $app 'buddybar-query' @{ text = '.bw "unfinished' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 0 -and $s.debug.script_runs.Count -eq ($aliasRuns + 2)) 'incomplete alias arguments do not execute'
        foreach ($case in @(
            @{ name = 'foo'; alias = '.run'; message = 'alias cannot reuse a built-in prefix' },
            @{ name = 'bar'; alias = '.bw'; message = 'alias cannot be duplicated' },
            @{ name = 'baz'; alias = 'due parole'; message = 'alias cannot contain spaces' },
            @{ name = 'qux'; alias = ':bw'; message = 'alias cannot reuse the text expansion marker' }
        )) {
            $attempt = Invoke-Command $app 'action' @{ name = 'settings-save-script'; text = $case.name; text2 = 'export function main() { return 0; }'; text3 = $case.alias }
            Assert-True (!$attempt.ok) $case.message
        }
        $attempt = Invoke-Command $app 'action' @{ name = 'settings-set-buddybar-script-prefix'; text = '.bw' }
        Assert-True (!$attempt.ok -and (Get-State $app).runtime.buddybar_script_prefix -eq '.run') 'built-in script prefix cannot collide with an alias'
        Invoke-Action $app 'settings-toggle-buddybar-scripts' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.bw arg' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 0) 'disabled Script blocks aliases'
        Invoke-Action $app 'settings-toggle-buddybar-scripts' | Out-Null
        Invoke-Action $app 'settings-edit-script' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-save-script' @{ text = 'demo'; text2 = 'export function main() { console.log("again"); return 0; }'; text3 = '.bw' } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.bw arg' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_script_consent -eq 'demo') 'editing script code revokes consent for the alias too'
        Invoke-Action $app 'buddybar-script-refuse' | Out-Null
        Invoke-Action $app 'settings-delete-script' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-confirm-script-delete' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.bw arg' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 0 -and $s.debug.script_runs.Count -eq ($aliasRuns + 2)) 'deleting a script removes its alias'

        Invoke-Action $app 'settings-new-script' | Out-Null
        Invoke-Action $app 'settings-save-script' @{ text = 'bg'; text2 = "export function main() { buddy.background('debug job'); return 0; }" } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.run bg' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Invoke-Action $app 'buddybar-script-approve' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.background_jobs -contains 'debug job' -and $s.runtime.buddybar_visible -eq $false) 'background API detaches the script and closes Buddybar'
        Assert-True ($s.runtime.notification_visible -and $s.runtime.notification_text -eq 'Script debug job in esecuzione in background.') 'background start shows a notification'
        Invoke-Action $app 'buddybar-close' | Out-Null
        Assert-True ((Get-State $app).runtime.background_jobs -contains 'debug job') 'closing Buddybar keeps the background job running'
        Invoke-Command $app 'notification-click' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_can_cancel -eq $true) 'background start notification opens the viewer with Cancel'
        Invoke-Command $app 'notification-viewer-cancel' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.background_jobs.Count -eq 0 -and !$s.runtime.notification_viewer_open -and $s.runtime.notification_text -eq 'Script in background annullato.') 'Cancel removes the background job'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.run bg' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).runtime.background_jobs -contains 'debug job') 'approved background script runs again from the list'
        Invoke-Action $app 'buddybar-close' | Out-Null
        Invoke-Command $app 'background-complete' @{ exit_code = 0; text = 'lavoro finito' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.background_jobs.Count -eq 0) 'completed background job leaves the registry'
        Assert-True ($s.runtime.notification_visible -and $s.runtime.notification_text -eq 'Script debug job completato.') 'background completion shows a notification'
        Invoke-Command $app 'notification-click' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_can_cancel -eq $false -and $s.runtime.notification_viewer_body -like "*lavoro finito*Completato.*") 'clicking the notification opens the full result'
        Invoke-Command $app 'notification-viewer-close' | Out-Null
        Invoke-Action $app 'buddybar-close' | Out-Null

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '> echo hello' } | Out-Null
        Invoke-Command $app 'key' @{ key = 'Enter' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.shell_launches.Count -eq 0 -and $s.debug.inline_shell_runs.Count -eq 0) 'disabled Shell cannot launch a command'

        Invoke-Action $app 'settings-toggle-buddybar-shell' | Out-Null
        foreach ($query in @('>echo hello', '.shellecho hello', '> ', '.shell ', '> echo cancelled')) {
            Invoke-Action $app 'buddybar-query' @{ text = $query } | Out-Null
            $key = if ($query -eq '> echo cancelled') { 'Esc' } else { 'Enter' }
            Invoke-Command $app 'key' @{ key = $key } | Out-Null
        }
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_visible -and $s.debug.shell_launches.Count -eq 0 -and $s.debug.inline_shell_runs.Count -eq 0) 'missing space, empty command and Escape do not launch Shell'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '> echo hello' } | Out-Null
        Assert-True ((Get-State $app).debug.inline_shell_runs.Count -eq 0) 'typing an inline command does not run it'
        Invoke-Command $app 'key' @{ key = 'Enter' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_visible -and $s.debug.shell_launches.Count -eq 0) 'inline execution keeps Buddybar open without a terminal'
        Assert-True ($s.debug.inline_shell_runs[0][0] -eq 'powershell' -and $s.runtime.buddybar_shell_output -eq 'hello' -and $s.runtime.buddybar_shell_status -match ': 0$') 'PowerShell output and exit code appear in Buddybar'

        Invoke-Action $app 'settings-set-buddybar-shell-terminal' @{ index = 1 } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '> comando-inesistente' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_shell_output -eq '') 'editing the query clears the previous output'
        Invoke-Command $app 'key' @{ key = 'Enter' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.inline_shell_runs[1][0] -eq 'cmd' -and $s.runtime.buddybar_shell_status -match ': 1$' -and $s.runtime.buddybar_shell_output -eq 'simulated error') 'CMD errors appear with a nonzero exit code'

        Invoke-Action $app 'buddybar-query' @{ text = '.shell echo hello' } | Out-Null
        Invoke-Command $app 'key' @{ key = 'Enter' } | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_visible -and $s.debug.shell_launches.Count -eq 1) '.shell launches the terminal and closes Buddybar'
        Assert-True ($s.debug.shell_launches[0][0] -eq 'cmd' -and $s.debug.shell_launches[0][1] -eq 'echo hello') 'visible terminal receives the exact command without the prefix'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.shell' } | Out-Null
        Invoke-Command $app 'key' @{ key = 'Enter' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.shell_launches.Count -eq 2 -and $s.debug.shell_launches[1][0] -eq 'cmd' -and $null -eq $s.debug.shell_launches[1][1]) 'bare .shell opens CMD without a command'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '> echo hello' } | Out-Null
        Invoke-Action $app 'settings-set-buddybar-shell-prefix' @{ index = 0; text = '!' } | Out-Null
        Invoke-Action $app 'settings-set-buddybar-shell-prefix' @{ index = 1; text = '.term' } | Out-Null
        foreach ($invalid in @('', 'due parole', '.TERM')) {
            $attempt = Invoke-Command $app 'action' @{ name = 'settings-set-buddybar-shell-prefix'; index = 0; text = $invalid }
            Assert-True (!$attempt.ok) 'rejects an empty, spaced or duplicate Shell prefix'
        }
        foreach ($query in @('> echo hello', '.shell echo hello', '!echo hello', '.termecho hello')) {
            Invoke-Action $app 'buddybar-query' @{ text = $query } | Out-Null
            Tap-Key $app 'Enter'
        }
        $s = Get-State $app
        Assert-True ($s.debug.inline_shell_runs.Count -eq 2 -and $s.debug.shell_launches.Count -eq 2) 'former prefixes and prefixes without spaces do not run Shell commands'
        Invoke-Action $app 'settings-set-buddybar-shell-terminal' @{ index = 2 } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '! echo nuovo' } | Out-Null
        Invoke-Action $app 'buddybar-shell-unavailable' @{ index = 1 } | Out-Null
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_visible -and $s.runtime.buddybar_shell_status -match 'WSL' -and $s.runtime.buddybar_query -eq '! echo nuovo') 'WSL inline launch failure shows an error and preserves the command'
        Invoke-Action $app 'buddybar-shell-unavailable' @{ index = 0 } | Out-Null
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.debug.inline_shell_runs[2][0] -eq 'wsl' -and $s.runtime.buddybar_shell_output -eq 'nuovo') 'custom inline prefix runs WSL and shows output'
        Invoke-Action $app 'buddybar-query' @{ text = '.TERM echo terminale' } | Out-Null
        Invoke-Action $app 'buddybar-shell-unavailable' @{ index = 1 } | Out-Null
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_visible -and $s.runtime.buddybar_shell_message -match 'WSL' -and $s.runtime.buddybar_query -eq '.TERM echo terminale') 'WSL terminal launch failure shows an error and preserves the command'
        Invoke-Action $app 'buddybar-shell-unavailable' @{ index = 0 } | Out-Null
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_visible -and $s.debug.shell_launches.Count -eq 3 -and $s.debug.shell_launches[2][0] -eq 'wsl' -and $s.debug.shell_launches[2][1] -eq 'echo terminale') 'custom terminal prefix is case insensitive and opens WSL'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.term' } | Out-Null
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.debug.shell_launches.Count -eq 4 -and $s.debug.shell_launches[3][0] -eq 'wsl' -and $null -eq $s.debug.shell_launches[3][1]) 'bare terminal prefix opens WSL without a command'

        $quit = Invoke-Command $app 'quit'
        Assert-True ($quit.ok -eq $true) 'Buddybar app quits'
        Assert-True ($app.Process.WaitForExit(5000)) 'Buddybar app exits'
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_shell_enabled -and $s.runtime.buddybar_shell_terminal -eq 'wsl') 'WSL selection survives restart'
        Assert-True ($s.runtime.buddybar_scripts_enabled -and $s.runtime.buddybar_script_prefix -eq '.run') 'Script settings survive restart'
        Assert-True ($s.runtime.buddybar_shell_inline_prefix -eq '!' -and $s.runtime.buddybar_shell_terminal_prefix -eq '.term') 'both Shell prefixes survive restart'
        Invoke-Command $app 'quit' | Out-Null
        Assert-True ($app.Process.WaitForExit(5000)) 'restarted Buddybar app exits'
        $app = $null
    } finally {
        Stop-DebugApp $app
        try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
        if ($app) {
            try { Remove-Item -Force $app.ErrorLog, ($app.ErrorLog + '.stdout') -ErrorAction SilentlyContinue } catch {}
        }
    }
}

function Test-NotificationMode {
    Write-Host "== Notification viewer (simulated) =="
    $dataDir = New-DebugDataDir 'notification'
    $app = Start-DebugApp $dataDir
    try {
        $s = Get-State $app
        Assert-True (!$s.runtime.notification_visible -and !$s.runtime.notification_viewer_open) 'notifications start hidden'
        $text = 'Prima notifica con tutte le parole necessarie per il contenuto completo'
        Invoke-Command $app 'notification-show' @{ text = $text } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_visible -and $s.runtime.notification_text -eq $text) 'notification shows its text'
        $replacement = 'Seconda notifica sostituisce la prima'
        Invoke-Command $app 'notification-show' @{ text = $replacement } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_visible -and $s.runtime.notification_text -eq $replacement -and !$s.runtime.notification_viewer_open) 'a new notification replaces the visible one'
        $invalid = Invoke-Command $app 'notification-show' @{ text = ('x' * 251) }
        Assert-True ($invalid.ok -eq $false -and (Get-State $app).runtime.notification_text -eq $replacement) 'notifications over 250 characters are rejected'
        $control = Invoke-Command $app 'notification-show' @{ text = "linea`nnuova" }
        Assert-True ($control.ok -eq $false) 'notification control characters are rejected'
        Invoke-Command $app 'notification-click' | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.notification_visible -and $s.runtime.notification_viewer_open) 'clicking the notification opens the viewer and hides the toast'
        Assert-True ($s.runtime.notification_viewer_heading -eq 'Notifica' -and $s.runtime.notification_viewer_body -eq $replacement) 'viewer uses the generic title and the full notification text'
        Invoke-Command $app 'notification-viewer-copy' | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.clipboard -eq $replacement) 'viewer copy writes the full notification text to the clipboard'
        Assert-True ($s.runtime.notification_viewer_open) 'copying keeps the viewer open'
        Invoke-Command $app 'notification-viewer-close' | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_body -eq '') 'closing the viewer clears its content'
        Invoke-Command $app 'notification-click' | Out-Null
        Assert-True (!(Get-State $app).runtime.notification_viewer_open) 'clicking without a visible notification does nothing'
        Invoke-Command $app 'notification-show' @{ text = 'senza click' } | Out-Null
        Invoke-Command $app 'notification-viewer-copy' | Out-Null
        Assert-True ((Get-State $app).debug.clipboard -eq $replacement) 'copy without an open viewer keeps the clipboard unchanged'
        Invoke-Command $app 'notification-click' | Out-Null
        Invoke-Command $app 'notification-show' @{ text = 'nuova mentre il viewer e aperto' } | Out-Null
        Invoke-Command $app 'notification-click' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_body -eq 'nuova mentre il viewer e aperto') 'clicking another notification replaces the viewer content'
        Invoke-Command $app 'notification-viewer-close' | Out-Null
    } finally {
        Stop-DebugApp $app
        try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
    }
}

function Test-AiMode {
    Write-Host "== AI ask (simulated) =="
    $dataDir = New-DebugDataDir 'ai'
    $app = Start-DebugApp $dataDir
    try {
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_ai_enabled -and $s.runtime.buddybar_ai_prefix -eq '.ask') 'AI starts disabled with .ask prefix'
        Assert-True ($s.runtime.buddybar_ai_model -eq 'gpt-4o-mini' -and !$s.runtime.ai_api_key_set) 'AI starts with the default model and no key'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask ciao' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 0) 'disabled AI shows no ask row'

        Invoke-Action $app 'settings-toggle-buddybar-ai' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask ciao' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ai_enabled -and $s.runtime.buddybar_result_count -eq 0) 'missing API key shows no ask row'

        $secret = 'sk-test-secret-key'
        Invoke-Action $app 'settings-set-ai-key' @{ text = $secret } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.ai_api_key_set) 'saving an API key marks it as configured'
        $serialized = $s | ConvertTo-Json -Depth 12 -Compress
        Assert-True ($serialized -notmatch [regex]::Escape($secret)) 'API key never appears in debug state'
        $dbStream = [IO.File]::Open((Join-Path $dataDir 'history.sqlite'), [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
        $dbBytes = New-Object byte[] $dbStream.Length
        $dbStream.Read($dbBytes, 0, $dbBytes.Length) | Out-Null
        $dbStream.Close()
        Assert-True (-not ([Text.Encoding]::UTF8.GetString($dbBytes).Contains($secret))) 'API key is not stored in plaintext in the database'
        Invoke-Action $app 'settings-set-ai-model' @{ text = 'gpt-test' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_ai_model -eq 'gpt-test') 'AI model can be changed'

        Invoke-Action $app 'buddybar-query' @{ text = '.ask' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'bare .ask lists configured providers'
        Invoke-Action $app 'buddybar-query' @{ text = '.ask   ' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'whitespace-only .ask lists configured providers'
        Invoke-Action $app 'buddybar-query' @{ text = '.ask @' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) '.ask @ lists configured providers'
        Invoke-Action $app 'buddybar-query' @{ text = '.ask @ch' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1 -and $s.runtime.buddybar_completion -eq 'atgpt') 'typing a provider prefix filters and offers ghost completion'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.ask @chatgpt ' -and $s.runtime.buddybar_result_count -eq 0) 'Tab completes the provider reference and asks for a question'
        Invoke-Action $app 'buddybar-query' @{ text = '.ask @' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.ask @chatgpt ' -and $s.runtime.buddybar_result_count -eq 0) 'Enter on a provider list row inserts the reference without sending'
        Invoke-Action $app 'buddybar-query' @{ text = '.ask @claude domanda' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'explicit reference to an unconfigured provider is rejected'
        Invoke-Action $app 'buddybar-query' @{ text = '.ask @sconosciuto domanda' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'unknown provider reference is rejected'
        Invoke-Action $app 'buddybar-query' @{ text = '.ask @zzz' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'unmatched provider prefix lists nothing'
        Invoke-Action $app 'buddybar-query' @{ text = '.askciao' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) '.ask without a space is not routed'
        Invoke-Action $app 'buddybar-query' @{ text = '.ask Cosa e 2+2?' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) 'a prefixed question shows one AI row'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_visible -and $s.runtime.notification_visible -and $s.runtime.notification_text -eq 'Sto interrogando il modello…') 'submitting closes Buddybar and shows the thinking notification'
        Assert-True ($s.runtime.ai_request_active -and $s.debug.ai_requests.Count -eq 1 -and $s.debug.ai_requests[0] -eq 'Cosa e 2+2?' -and !$s.runtime.notification_viewer_open) 'the question is pending until the response arrives'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask Seconda domanda' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.ai_request_active -and $s.debug.ai_requests.Count -eq 2) 'a second question starts a new request'
        Invoke-Command $app 'ai-respond' @{ index = 0; title = 'Vecchia'; answer = 'Risposta annullata' } | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.notification_viewer_open -and $s.runtime.ai_request_active) 'a late response from the cancelled request is ignored'
        Invoke-Command $app 'ai-respond' @{ index = 1; title = 'Titolo risposta'; answer = 'Risposta completa' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_heading -eq 'Titolo risposta' -and $s.runtime.notification_viewer_body -eq 'Risposta completa') 'the response opens the viewer with title and full answer'
        Assert-True (!$s.runtime.notification_visible -and !$s.runtime.ai_request_active) 'the thinking notification is hidden and the request completes'
        Invoke-Command $app 'notification-viewer-close' | Out-Null

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask errore di rete' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Invoke-Command $app 'ai-respond' @{ index = 2; error = 'Errore di prova' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_heading -eq 'Errore AI' -and $s.runtime.notification_viewer_body -eq 'Errore di prova') 'request errors open the viewer with the error title'
        Invoke-Command $app 'notification-viewer-close' | Out-Null

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask senza titolo' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Invoke-Command $app 'ai-respond' @{ index = 3; title = ''; answer = 'Risposta grezza' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_heading -eq 'Risposta AI' -and $s.runtime.notification_viewer_body -eq 'Risposta grezza') 'an empty title falls back to the generic answer title'
        Invoke-Command $app 'notification-viewer-close' | Out-Null

        Assert-True ($s.runtime.buddybar_ai_provider -eq 'openai') 'OpenAI is the default provider'
        Invoke-Action $app 'settings-set-ai-provider' @{ index = 1 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ai_provider -eq 'opencode_go' -and $s.runtime.buddybar_ai_model -eq 'deepseek-v4.1-flash' -and !$s.runtime.ai_api_key_set) 'OpenCode Go has its own default model and no saved key'
        Invoke-Action $app 'settings-set-ai-key' @{ text = 'oc-go-secret' } | Out-Null
        Invoke-Action $app 'settings-set-ai-model' @{ text = 'kimi-k3' } | Out-Null
        Assert-True ((Get-State $app).runtime.ai_api_key_set) 'OpenCode Go saves its own key'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask domanda per Go' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.ai_request_details[4].provider -eq 'opencode_go' -and $s.debug.ai_request_details[4].model -eq 'kimi-k3') 'the pending request records the selected provider and model'
        Invoke-Command $app 'ai-respond' @{ index = 4; title = 'Go'; answer = 'Risposta Go' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_body -eq 'Risposta Go') 'OpenCode Go responses use the same viewer'
        Invoke-Command $app 'notification-viewer-close' | Out-Null
        Invoke-Action $app 'settings-set-ai-provider' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ai_provider -eq 'openai' -and $s.runtime.buddybar_ai_model -eq 'gpt-test' -and $s.runtime.ai_api_key_set) 'switching providers keeps each provider model and key'
        Invoke-Action $app 'settings-set-ai-provider' @{ index = 1 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ai_model -eq 'kimi-k3' -and $s.runtime.ai_api_key_set) 'switching back restores the OpenCode Go model and key'

        Invoke-Action $app 'settings-set-ai-provider' @{ index = 2 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ai_provider -eq 'claude' -and $s.runtime.buddybar_ai_model -eq 'claude-sonnet-5-6' -and !$s.runtime.ai_api_key_set) 'Claude has its own default model and no saved key'
        Invoke-Action $app 'settings-set-ai-key' @{ text = 'sk-ant-test-claude' } | Out-Null
        Invoke-Action $app 'settings-set-ai-model' @{ text = 'claude-haiku-5-5' } | Out-Null
        Assert-True ((Get-State $app).runtime.ai_api_key_set) 'Claude saves its own key'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask domanda per Claude' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.ai_request_details[5].provider -eq 'claude' -and $s.debug.ai_request_details[5].model -eq 'claude-haiku-5-5') 'the Claude request records the selected provider and model'
        Invoke-Command $app 'ai-respond' @{ index = 5; title = 'Claude'; answer = 'Risposta Claude' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_body -eq 'Risposta Claude') 'Claude responses use the same viewer'
        Invoke-Command $app 'notification-viewer-close' | Out-Null

        Invoke-Action $app 'settings-set-ai-provider' @{ index = 3 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ai_provider -eq 'gemini' -and $s.runtime.buddybar_ai_model -eq 'gemini-3.8-flash' -and !$s.runtime.ai_api_key_set) 'Gemini has its own default model and no saved key'
        Invoke-Action $app 'settings-set-ai-key' @{ text = 'AIza-test-gemini' } | Out-Null
        Invoke-Action $app 'settings-set-ai-model' @{ text = 'gemini-3.6-flash' } | Out-Null
        Assert-True ((Get-State $app).runtime.ai_api_key_set) 'Gemini saves its own key'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask domanda per Gemini' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.ai_request_details[6].provider -eq 'gemini' -and $s.debug.ai_request_details[6].model -eq 'gemini-3.6-flash') 'the Gemini request records the selected provider and model'
        Invoke-Command $app 'ai-respond' @{ index = 6; title = 'Gemini'; answer = 'Risposta Gemini' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_body -eq 'Risposta Gemini') 'Gemini responses use the same viewer'
        Invoke-Command $app 'notification-viewer-close' | Out-Null

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask @' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 4) 'provider list includes every configured provider'
        Invoke-Action $app 'buddybar-query' @{ text = '.ask @CLAUDE domanda override' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'an explicit provider reference creates an execution row'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.ai_request_details[7].provider -eq 'claude' -and $s.debug.ai_request_details[7].model -eq 'claude-haiku-5-5') 'the explicit provider overrides the default for one request'
        Invoke-Command $app 'ai-respond' @{ index = 7; title = 'Override'; answer = 'Risposta override' } | Out-Null
        Invoke-Command $app 'notification-viewer-close' | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask @openai domanda alias' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.ai_request_details[8].provider -eq 'openai' -and $s.debug.ai_request_details[8].model -eq 'gpt-test') 'the openai alias resolves to OpenAI'
        Assert-True ($s.runtime.buddybar_ai_provider -eq 'gemini') 'explicit provider references leave the default provider unchanged'
        Invoke-Command $app 'ai-respond' @{ index = 8; title = 'Alias'; answer = 'Risposta alias' } | Out-Null
        Invoke-Command $app 'notification-viewer-close' | Out-Null

        Invoke-Action $app 'settings-set-ai-provider' @{ index = 1 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ai_provider -eq 'opencode_go' -and $s.runtime.buddybar_ai_model -eq 'kimi-k3' -and $s.runtime.ai_api_key_set) 'switching back to OpenCode Go keeps its model and key'

        $collision = Invoke-Command $app 'action' @{ name = 'settings-set-ai-prefix'; text = '.exec' }
        Assert-True (!$collision.ok) 'AI prefix cannot collide with the script prefix'
        $shellCollision = Invoke-Command $app 'action' @{ name = 'settings-set-buddybar-shell-prefix'; index = 0; text = '.ask' }
        Assert-True (!$shellCollision.ok) 'Shell prefix cannot collide with the AI prefix'
        $scriptCollision = Invoke-Command $app 'action' @{ name = 'settings-set-buddybar-script-prefix'; text = '.ask' }
        Assert-True (!$scriptCollision.ok) 'script prefix cannot collide with the AI prefix'
        Invoke-Action $app 'settings-set-ai-prefix' @{ text = '.chiedi' } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ask ancora' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'the old AI prefix no longer routes'
        Invoke-Action $app 'buddybar-query' @{ text = '.CHIEDI nuova domanda' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'the custom AI prefix routes case insensitively'

        Invoke-Command $app 'quit' | Out-Null
        Assert-True ($app.Process.WaitForExit(5000)) 'AI app exits before restart'
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ai_enabled -and $s.runtime.buddybar_ai_prefix -eq '.chiedi' -and $s.runtime.buddybar_ai_provider -eq 'opencode_go' -and $s.runtime.buddybar_ai_model -eq 'kimi-k3') 'AI settings and provider survive restart'
        Assert-True ($s.runtime.ai_api_key_set) 'the encrypted OpenCode Go key survives restart'
        Invoke-Action $app 'settings-remove-ai-key' | Out-Null
        Assert-True (!(Get-State $app).runtime.ai_api_key_set) 'removing the active provider key clears it'
        Invoke-Action $app 'settings-set-ai-provider' @{ index = 2 } | Out-Null
        Assert-True ((Get-State $app).runtime.ai_api_key_set) 'removing the OpenCode Go key keeps the Claude key'
        Invoke-Action $app 'settings-set-ai-provider' @{ index = 3 } | Out-Null
        Assert-True ((Get-State $app).runtime.ai_api_key_set) 'removing the OpenCode Go key keeps the Gemini key'
        Invoke-Action $app 'settings-set-ai-provider' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).runtime.ai_api_key_set) 'removing the OpenCode Go key keeps the OpenAI key'
        Invoke-Action $app 'settings-set-ai-provider' @{ index = 1 } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.chiedi domanda' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'removed key requires configuration again'
    } finally {
        Stop-DebugApp $app
        try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
    }
}

function Test-WebSearchMode {
    Write-Host "== Web search (simulated) =="
    $dataDir = New-DebugDataDir 'search'
    $app = Start-DebugApp $dataDir
    try {
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_web_search_enabled -and $s.runtime.buddybar_web_search_engine -eq 'duckduckgo' -and $s.runtime.buddybar_web_search_prefix -eq '.search' -and $s.runtime.buddybar_web_search_quick_prefix -eq '?') 'web search starts disabled with DuckDuckGo and default prefixes'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.search ciao' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'disabled web search shows no row'

        Invoke-Action $app 'settings-toggle-buddybar-web-search' | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_web_search_enabled) 'web search can be enabled'
        Invoke-Action $app 'buddybar-query' @{ text = '.search' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 2) 'bare .search lists search engines'
        Invoke-Action $app 'buddybar-query' @{ text = '?' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 2) 'bare ? lists search engines'
        Invoke-Action $app 'buddybar-query' @{ text = '.search @go' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1 -and $s.runtime.buddybar_completion -eq 'ogle') 'typing an engine prefix filters and offers ghost completion'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.search @google ' -and $s.runtime.buddybar_result_count -eq 0) 'Tab completes the engine reference and asks for text'
        Invoke-Action $app 'buddybar-query' @{ text = '.search @' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 2) '.search @ lists search engines'
        Invoke-Action $app 'buddybar-select' @{ index = 1 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.search @google ' -and $s.runtime.buddybar_result_count -eq 0) 'Enter on an engine list row inserts the reference without searching'
        Invoke-Action $app 'buddybar-query' @{ text = '.search @dd' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_completion -eq 'g') 'engine alias prefix completes with its suffix'
        Invoke-Action $app 'buddybar-query' @{ text = '? @sconosciuto prova' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'unknown engine reference is rejected'
        Invoke-Action $app 'buddybar-query' @{ text = '? @google prova override' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'an explicit engine reference creates an execution row'
        $before = (Get-State $app).debug.opened.Count
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.opened.Count -eq ($before + 1) -and $s.debug.opened[-1] -eq 'https://www.google.com/search?q=prova%20override') 'the explicit engine overrides the default for one search'
        Assert-True ($s.runtime.buddybar_web_search_engine -eq 'duckduckgo') 'explicit engine references leave the default engine unchanged'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.searchciao' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) '.search without a space is not routed'
        Invoke-Action $app 'buddybar-query' @{ text = '?ciao' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) '? without a space is not routed'
        Invoke-Action $app 'buddybar-query' @{ text = ('? ' + ('x' * 2001)) } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'overlong search text is rejected'

        Invoke-Action $app 'buddybar-query' @{ text = '.search ciao mondo' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) '.search with text shows one result row'
        $before = $s.debug.opened.Count
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.opened.Count -eq ($before + 1) -and $s.debug.opened[-1] -eq 'https://duckduckgo.com/?q=ciao%20mondo') 'DuckDuckGo search opens the encoded URL in the default browser'
        Assert-True (!$s.runtime.buddybar_visible) 'executing a web search closes Buddybar'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '? caffe & te #1' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) '? with text shows one result row'
        $before = $s.debug.opened.Count
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.opened.Count -eq ($before + 1) -and $s.debug.opened[-1] -eq 'https://duckduckgo.com/?q=caffe%20%26%20te%20%231') 'the quick prefix routes and encodes reserved characters'

        Invoke-Action $app 'settings-set-web-search-engine' @{ index = 1 } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_web_search_engine -eq 'google') 'web search engine can be changed to Google'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.search prova' } | Out-Null
        $before = (Get-State $app).debug.opened.Count
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.opened.Count -eq ($before + 1) -and $s.debug.opened[-1] -eq 'https://www.google.com/search?q=prova') 'Google search opens the Google URL'

        Invoke-Action $app 'settings-set-web-search-prefix' @{ index = 0; text = '.cerca' } | Out-Null
        Invoke-Action $app 'settings-set-web-search-prefix' @{ index = 1; text = '!c' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_web_search_prefix -eq '.cerca' -and $s.runtime.buddybar_web_search_quick_prefix -eq '!c') 'search prefixes can be customized'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.search prova' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'the old search prefix no longer routes'
        Invoke-Action $app 'buddybar-query' @{ text = '.CERCA prova' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'the custom search prefix routes case insensitively'
        Invoke-Action $app 'buddybar-query' @{ text = '!c prova' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'the custom quick prefix routes'

        foreach ($request in @(
            @{ name = 'settings-set-web-search-prefix'; index = 0; text = '.ask' },
            @{ name = 'settings-set-web-search-prefix'; index = 1; text = '.exec' },
            @{ name = 'settings-set-web-search-prefix'; index = 0; text = ':' },
            @{ name = 'settings-set-web-search-prefix'; index = 0; text = 'due parole' },
            @{ name = 'settings-set-buddybar-shell-prefix'; index = 0; text = '.cerca' },
            @{ name = 'settings-set-buddybar-script-prefix'; text = '!c' },
            @{ name = 'settings-set-ai-prefix'; text = '.cerca' }
        )) {
            $attempt = Invoke-Command $app 'action' $request
            Assert-True (!$attempt.ok) "shared prefix matrix rejects $($request.name) $($request.text)"
        }
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_web_search_prefix -eq '.cerca' -and $s.runtime.buddybar_web_search_quick_prefix -eq '!c' -and $s.runtime.buddybar_ai_prefix -eq '.ask' -and $s.runtime.buddybar_script_prefix -eq '.exec') 'rejected prefix changes leave every module unchanged'

        Invoke-Command $app 'quit' | Out-Null
        Assert-True ($app.Process.WaitForExit(5000)) 'web search app exits before restart'
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_web_search_enabled -and $s.runtime.buddybar_web_search_engine -eq 'google' -and $s.runtime.buddybar_web_search_prefix -eq '.cerca' -and $s.runtime.buddybar_web_search_quick_prefix -eq '!c') 'web search settings survive restart'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.cerca prova' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'restored search prefixes still route'
    } finally {
        Stop-DebugApp $app
        try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
    }
}

function Test-FileSearchMode {
    Write-Host "== File search (simulated) =="
    $dataDir = New-DebugDataDir 'files'
    $root = Join-Path $dataDir 'workspace'
    $nested = Join-Path $root 'project\src'
    New-Item -ItemType Directory -Force -Path $nested | Out-Null
    Set-Content -Path (Join-Path $nested 'main.rs') -Value 'fn main() {}'
    Set-Content -Path (Join-Path $root 'notes.txt') -Value 'notes'
    $app = Start-DebugApp $dataDir
    try {
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_file_search_enabled -and $s.runtime.buddybar_file_search_backend -eq 'live' -and $s.runtime.buddybar_file_search_prefix -eq '.find') 'file search starts enabled on the internal backend with the .find prefix'
        Assert-True (@($s.runtime.file_search_roots).Count -eq 3) 'file search defaults to three folders'

        for ($i = 0; $i -lt 3; $i++) { Invoke-Action $app 'settings-remove-file-search-root' @{ index = 0 } | Out-Null }
        Invoke-Action $app 'settings-add-file-search-root' @{ text = $root } | Out-Null
        $s = Get-State $app
        Assert-True (@($s.runtime.file_search_roots).Count -eq 1 -and $s.runtime.file_search_roots[0] -eq $root) 'roots can be removed and added'

        Invoke-Action $app 'settings-add-file-search-root' @{ text = $nested } | Out-Null
        $s = Get-State $app
        Assert-True (@($s.runtime.file_search_roots).Count -eq 1 -and $s.runtime.settings_error -ne '') 'a nested folder is rejected as already covered'
        Invoke-Action $app 'settings-add-file-search-root' @{ text = (Join-Path $dataDir 'missing') } | Out-Null
        Assert-True ((Get-State $app).runtime.settings_error -ne '') 'a missing folder is rejected'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.find' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'bare .find asks for a query'
        Invoke-Action $app 'buddybar-query' @{ text = '.findciao' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) '.find without a space is not routed'

        Invoke-Action $app 'buddybar-query' @{ text = '.find MAIN' } | Out-Null
        Wait-Ms 400
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) '.find returns the matching file from the configured root'
        $before = $s.debug.opened.Count
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.opened.Count -eq ($before + 1) -and $s.debug.opened[-1] -eq (Join-Path $nested 'main.rs')) 'executing a file result opens its full path'
        Assert-True (!$s.runtime.buddybar_visible) 'executing a file result closes Buddybar'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.find notes' } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.find project' } | Out-Null
        Wait-Ms 400
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -ge 1) 'a folder match is listed'
        $before = $s.debug.opened.Count
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.debug.opened.Count -eq ($before + 1) -and $s.debug.opened[-1] -eq (Join-Path $root 'project')) 'executing a folder result opens the folder path'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.find src main' } | Out-Null
        Wait-Ms 400
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'tokens can match the folder path and the file name'
        Invoke-Action $app 'buddybar-query' @{ text = '.find zzz' } | Out-Null
        Wait-Ms 400
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'a query without matches shows no rows'

        Invoke-Action $app 'settings-toggle-buddybar-file-search' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.find main' } | Out-Null
        Wait-Ms 400
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_file_search_enabled -and $s.runtime.buddybar_result_count -eq 0) 'disabled file search shows no results'
        Invoke-Action $app 'settings-toggle-buddybar-file-search' | Out-Null

        Invoke-Action $app 'settings-set-file-search-backend' @{ index = 1 } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_file_search_backend -eq 'everything') 'the Everything backend can be selected'
        Invoke-Action $app 'settings-set-file-search-backend' @{ index = 0 } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_file_search_backend -eq 'live') 'the internal backend can be selected again'

        Invoke-Action $app 'settings-set-file-search-prefix' @{ text = '.cerca' } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.find main' } | Out-Null
        Wait-Ms 400
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'the old file search prefix no longer routes'
        Invoke-Action $app 'buddybar-query' @{ text = '.CERCA main' } | Out-Null
        Wait-Ms 400
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'the custom file search prefix routes case insensitively'

        $attempt = Invoke-Command $app 'action' @{ name = 'settings-set-file-search-prefix'; text = '.ask' }
        Assert-True (!$attempt.ok) 'the shared prefix matrix rejects a colliding file search prefix'
        $attempt = Invoke-Command $app 'action' @{ name = 'settings-set-file-search-prefix'; text = 'due parole' }
        Assert-True (!$attempt.ok) 'the shared prefix matrix rejects an invalid file search prefix'

        Invoke-Command $app 'quit' | Out-Null
        Assert-True ($app.Process.WaitForExit(5000)) 'file search app exits before restart'
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_file_search_prefix -eq '.cerca' -and $s.runtime.buddybar_file_search_backend -eq 'live' -and @($s.runtime.file_search_roots).Count -eq 1) 'file search settings survive restart'
    } finally {
        Stop-DebugApp $app
        try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
    }
}

function Test-KillMode {
    Write-Host "== Kill processes (simulated) =="
    $dataDir = New-DebugDataDir 'kill'
    $app = Start-DebugApp $dataDir
    try {
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_kill_enabled -and $s.runtime.buddybar_kill_prefix -eq '.kill') 'kill starts disabled with the .kill prefix'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.kill' } | Out-Null
        Wait-Ms 250
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'bare .kill does not list processes'
        Invoke-Action $app 'buddybar-query' @{ text = '.kill ' } | Out-Null
        Wait-Ms 250
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'disabled kill lists no processes'

        Invoke-Action $app 'settings-toggle-buddybar-kill' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.kill ' } | Out-Null
        Wait-Ms 300
        $s = Get-State $app
        Assert-True (@($s.runtime.buddybar_kill_processes).Count -eq 6 -and $s.runtime.buddybar_result_count -eq 6) 'after the space kill lists every simulated process'

        Invoke-Action $app 'buddybar-query' @{ text = '.kill not' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_completion -eq 'epad.exe' -and $s.runtime.buddybar_result_count -eq 1) 'typing a process name filters and offers the ghost suffix'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.kill notepad.exe ' -and $s.runtime.buddybar_result_count -eq 1) 'Tab completes the process name with a trailing space'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True (@($s.runtime.buddybar_killed_processes).Count -eq 1 -and $s.runtime.buddybar_killed_processes[0].pid -eq 4100) 'Enter terminates the selected process'
        Assert-True ($s.runtime.buddybar_kill_feedback -match 'notepad\.exe' -and $s.runtime.buddybar_visible) 'the success feedback stays visible and Buddybar remains open'

        Invoke-Action $app 'buddybar-query' @{ text = '.kill chr' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 2 -and $s.runtime.buddybar_completion -eq 'ome.exe') 'duplicate process names stay listed separately'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1 -and @($s.runtime.buddybar_killed_processes).Count -eq 2) 'killing one duplicate leaves the other process alive'

        Invoke-Action $app 'buddybar-query' @{ text = '.kill System' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_kill_error -match 'protetto' -and $s.runtime.buddybar_result_count -eq 1) 'protected system processes are refused'
        Invoke-Action $app 'buddybar-query' @{ text = '.kill locked' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_kill_error -match 'Permesso negato' -and $s.runtime.buddybar_result_count -eq 1) 'access denied is reported without crashing'

        $attempt = Invoke-Command $app 'action' @{ name = 'settings-set-kill-prefix'; text = '.ask' }
        Assert-True (!$attempt.ok) 'the shared prefix matrix rejects a colliding kill prefix'
        Invoke-Action $app 'settings-set-kill-prefix' @{ text = '.term' } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.kill explorer' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'the old kill prefix no longer routes'
        Invoke-Action $app 'buddybar-query' @{ text = '.TERM explorer' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1 -and $s.runtime.buddybar_kill_prefix -eq '.term') 'the custom kill prefix routes case insensitively'

        Invoke-Action $app 'settings-toggle-buddybar-kill' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.term explorer' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'disabling kill hides its results'

        Invoke-Command $app 'quit' | Out-Null
        Assert-True ($app.Process.WaitForExit(5000)) 'kill app exits before restart'
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_kill_enabled -and $s.runtime.buddybar_kill_prefix -eq '.term') 'kill settings survive restart'
    } finally {
        Stop-DebugApp $app
        try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
    }
}

function Test-HaMode {
    Write-Host "== Home Assistant (simulated) =="
    $dataDir = New-DebugDataDir 'ha'
    $app = Start-DebugApp $dataDir
    try {
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_ha_enabled -and $s.runtime.buddybar_ha_prefix -eq '.ha') 'Home Assistant starts disabled with .ha prefix'
        Assert-True ($s.runtime.buddybar_ha_url_internal -eq '' -and $s.runtime.buddybar_ha_url_external -eq '' -and !$s.runtime.buddybar_ha_token_set) 'Home Assistant starts without URLs or token'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha lume' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'disabled Home Assistant shows no rows'
        Invoke-Action $app 'buddybar-close' | Out-Null

        Invoke-Action $app 'settings-toggle-buddybar-ha' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha ' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ha_enabled -and $s.runtime.buddybar_result_count -eq 0) 'missing URL and token show no rows'

        $badUrl = Invoke-Command $app 'action' @{ name = 'settings-set-ha-url-internal'; text = 'not a url' }
        Assert-True (!$badUrl.ok) 'invalid internal URL is rejected'
        Invoke-Action $app 'settings-set-ha-url-internal' @{ text = ' http://192.168.1.20:8123/ ' } | Out-Null
        Invoke-Action $app 'settings-set-ha-url-external' @{ text = 'https://casa.example.it/' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ha_url_internal -eq 'http://192.168.1.20:8123' -and $s.runtime.buddybar_ha_url_external -eq 'https://casa.example.it') 'URLs are normalized and trailing slashes removed'

        Invoke-Action $app 'buddybar-query' @{ text = '.ha ' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'missing token shows no rows'

        $secret = 'eyJhbGciOiJIUzI1NiJ9.ha-test-token-secret'
        Invoke-Action $app 'settings-set-ha-token' @{ text = $secret } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ha_token_set) 'saving the long-lived token marks it as configured'
        $serialized = $s | ConvertTo-Json -Depth 12 -Compress
        Assert-True ($serialized -notmatch [regex]::Escape($secret)) 'the token never appears in debug state'
        $dbStream = [IO.File]::Open((Join-Path $dataDir 'history.sqlite'), [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
        $dbBytes = New-Object byte[] $dbStream.Length
        $dbStream.Read($dbBytes, 0, $dbBytes.Length) | Out-Null
        $dbStream.Close()
        Assert-True (-not ([Text.Encoding]::UTF8.GetString($dbBytes).Contains($secret))) 'the token is not stored in plaintext in the database'

        Invoke-Action $app 'settings-test-ha-connection' | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_ha_test_error -and $s.runtime.buddybar_ha_test_status -match 'Connessione riuscita' -and $s.runtime.buddybar_ha_test_status -match '2026\.12\.0') 'test connection reports success and Home Assistant version'
        Invoke-Action $app 'buddybar-ha-network-fail' @{ index = 1 } | Out-Null
        Invoke-Action $app 'settings-test-ha-connection' | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ha_test_error -and $s.runtime.buddybar_ha_test_status -match 'contattare Home Assistant') 'test connection reports network failures'
        Invoke-Action $app 'buddybar-ha-network-fail' @{ index = 0 } | Out-Null

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha ' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ha_snapshot_count -eq 7 -and $s.runtime.buddybar_result_count -eq 0) 'bare .ha loads states and starts without recent entities'
        Invoke-Action $app 'buddybar-query' @{ text = '.ha lume' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) 'entity filter lists matching entities'
        Invoke-Action $app 'buddybar-query' @{ text = '.ha lume_sogg' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_completion -eq 'iorno') 'entity completion offers the missing suffix'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.ha lume_soggiorno ' -and $s.runtime.buddybar_result_count -eq 3 -and $s.runtime.buddybar_completion -eq 'on') 'Tab completes the entity and offers its first action'
        Invoke-Action $app 'buddybar-query' @{ text = '.ha lume' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.ha light.lume_soggiorno ' -and $s.runtime.buddybar_result_count -eq 3) 'Enter on an entity completes its id and lists available actions'

        Invoke-Action $app 'buddybar-query' @{ text = '.ha lume_soggiorno t' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_completion -eq 'oggle') 'action completion offers the missing verb suffix'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq '.ha lume_soggiorno toggle ' -and $s.runtime.buddybar_result_count -eq 1) 'Tab completes the action verb and selects one action row'
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_visible) 'executing a Home Assistant action closes Buddybar'
        $actions = @($s.debug.ha_actions)
        Assert-True ($actions.Count -eq 1 -and $actions[0].entity_id -eq 'light.lume_soggiorno' -and $actions[0].service -eq 'light/toggle') 'the action calls the domain service'
        Assert-True (@($s.runtime.buddybar_ha_recent) -contains 'light.lume_soggiorno' -and !$s.runtime.notification_viewer_open) 'success is silent and records the recent entity'

        Invoke-Action $app 'settings-toggle-buddybar-ha-keep-open' | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_ha_keep_open) 'the keep-open setting can be enabled'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha lume_soggiorno toggle' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_visible -and $s.runtime.buddybar_query -eq '.ha lume_soggiorno toggle' -and $s.runtime.buddybar_result_count -eq 1 -and @($s.debug.ha_actions).Count -eq 2) 'with keep-open enabled the action leaves Buddybar and its query open'
        Assert-True ($s.runtime.buddybar_ha_feedback -eq 'Comando inviato' -and $s.runtime.buddybar_feedback -eq 'Comando inviato') 'a successful command shows a short feedback message'
        Invoke-Action $app 'settings-toggle-buddybar-ha-keep-open' | Out-Null
        Assert-True (!(Get-State $app).runtime.buddybar_ha_keep_open) 'the keep-open setting can be disabled'
        Invoke-Action $app 'buddybar-close' | Out-Null

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha lume_soggiorno off' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha script.buonanotte run' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha automation.allarme trigger' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $actions = @((Get-State $app).debug.ha_actions)
        Assert-True ($actions.Count -eq 5 -and $actions[2].service -eq 'light/turn_off' -and $actions[3].service -eq 'script/turn_on' -and $actions[4].service -eq 'automation/trigger') 'on/off, script run and automation trigger map to their services'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha sensor.temperatura' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_heading -eq 'Temperatura' -and $s.runtime.notification_viewer_body -match '21\.5 °C') 'read-only entities open their state in the viewer'
        Invoke-Command $app 'notification-viewer-close' | Out-Null

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha porta toggle' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'lock entities expose no action rows'
        Invoke-Action $app 'buddybar-query' @{ text = '.ha porta' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_heading -eq 'Porta' -and @($s.debug.ha_actions).Count -eq 5) 'lock entities are read-only'
        Invoke-Command $app 'notification-viewer-close' | Out-Null

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha ' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 3) 'recent entities appear for bare .ha'

        Invoke-Action $app 'buddybar-ha-network-fail' @{ index = 1 } | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha lume_soggiorno on' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_visible -and $s.runtime.notification_viewer_open -and $s.runtime.notification_viewer_heading -eq 'Errore Home Assistant' -and $s.runtime.notification_viewer_body -match 'contattare Home Assistant') 'failed actions close Buddybar and open an error notification'
        Invoke-Command $app 'notification-viewer-close' | Out-Null
        Invoke-Action $app 'buddybar-ha-network-fail' @{ index = 0 } | Out-Null

        $collision = Invoke-Command $app 'action' @{ name = 'settings-set-ha-prefix'; text = '.exec' }
        Assert-True (!$collision.ok) 'Home Assistant prefix cannot collide with the script prefix'
        $aiCollision = Invoke-Command $app 'action' @{ name = 'settings-set-ai-prefix'; text = '.ha' }
        Assert-True (!$aiCollision.ok) 'AI prefix cannot collide with the Home Assistant prefix'
        Invoke-Action $app 'settings-set-ha-prefix' @{ text = '.casa' } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.ha lume' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'the old Home Assistant prefix no longer routes'
        Invoke-Action $app 'buddybar-query' @{ text = '.CASA lume' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 1) 'the custom Home Assistant prefix routes case insensitively'

        Invoke-Command $app 'quit' | Out-Null
        Assert-True ($app.Process.WaitForExit(5000)) 'Home Assistant app exits before restart'
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_ha_enabled -and $s.runtime.buddybar_ha_prefix -eq '.casa' -and $s.runtime.buddybar_ha_url_internal -eq 'http://192.168.1.20:8123' -and $s.runtime.buddybar_ha_url_external -eq 'https://casa.example.it' -and $s.runtime.buddybar_ha_token_set) 'Home Assistant settings and token survive restart'
        Assert-True (@($s.runtime.buddybar_ha_recent) -contains 'light.lume_soggiorno') 'recent Home Assistant entities survive restart'
        Invoke-Action $app 'settings-remove-ha-token' | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.buddybar_ha_token_set) 'the Home Assistant token can be removed'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = '.casa lume' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'removing the token requires configuration again'
    } finally {
        Stop-DebugApp $app
        try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
    }
}

function Test-EnglishUi {
    Write-Host "== English UI (simulated) =="
    $dataDir = New-DebugDataDir 'en'
    $app = Start-DebugApp $dataDir @('--lang=en')
    try {
        $s = Get-State $app
        Assert-True ($s.language -eq 'en') 'the lang flag selects English'
        Invoke-Action $app 'toggle-capture' | Out-Null
        Invoke-Command $app 'foreground' @{ exe = 'notepad.exe' } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = '{"captured": true}' } | Out-Null
        Invoke-Command $app 'clipboard-set' @{ text = 'plain english probe' } | Out-Null
        Invoke-Action $app 'open-history' | Out-Null
        $s = Get-State $app
        $jsonRow = @($s.history.entries | Where-Object { $_.label -eq '{"captured": true}' })
        Assert-True ($jsonRow.Count -eq 1 -and $jsonRow[0].detail -eq 'JSON') 'kind badges stay JSON'
        $textRow = @($s.history.entries | Where-Object { $_.label -eq 'plain english probe' })
        Assert-True ($textRow.Count -eq 1 -and $textRow[0].detail -eq 'Text') 'plain kind badge is translated'
        Assert-True ($s.history.preview_kind -eq 'Testo' -and $s.history.preview_kind_label -eq 'Text') 'preview keeps the raw kind and shows the translated badge'
        Tap-Key $app 'Down'
        $s = Get-State $app
        Assert-True ($s.history.preview_kind -eq 'JSON') 'the json entry is selected after Down'
        Assert-True ($s.history.quick_primary_label -eq 'Format JSON') 'quick action labels are translated'
        Tap-Key $app 'Esc'
        Invoke-Action $app 'open-settings' | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.language_mode -eq 0) 'the language setting starts at Follow Windows'
        Assert-True ($s.settings.theme_mode -eq 0 -and $s.runtime.theme_mode -eq 'system') 'the theme setting starts at Follow Windows'
        Assert-True ($s.settings.accent_mode -eq 0 -and $s.runtime.accent -eq 'system') 'the accent setting starts at Follow Windows'
        Assert-True ($s.settings.tutorial_open -eq $false) 'the tutorial does not auto-open in debug mode'
        Invoke-Action $app 'settings-open-tutorial' | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.tutorial_open -eq $true) 'the tutorial can be reopened from Information'
        Invoke-Action $app 'settings-close-tutorial' | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.tutorial_open -eq $false) 'closing the tutorial returns to Settings'
        Invoke-Action $app 'settings-set-accent' @{ index = 5 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.accent_mode -eq 5 -and $s.runtime.accent -eq 'orange') 'a preset accent applies immediately'
        Invoke-Action $app 'settings-set-accent' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-set-theme' @{ index = 1 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.theme_mode -eq 'light' -and $s.runtime.theme_dark -eq $false) 'light theme applies immediately'
        Invoke-Action $app 'settings-set-theme' @{ index = 2 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.theme_dark -eq $true) 'dark theme applies immediately'
        Invoke-Action $app 'settings-set-theme' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-set-language' @{ index = 2 } | Out-Null
        $s = Get-State $app
        Assert-True ($s.settings.language_mode -eq 2) 'English can be chosen in settings'
        Invoke-Action $app 'settings-close' | Out-Null
        $quit = Invoke-Command $app 'quit'
        Assert-True ($quit.ok -eq $true) 'english app quits'
        Assert-True ($app.Process.WaitForExit(5000)) 'english app exits'
        $app = $null

        $app = Start-DebugApp $dataDir @('--lang=auto')
        $s = Get-State $app
        Assert-True ($s.language -eq 'en') 'the saved English preference survives a restart without the flag'
        $errorLog = if (Test-Path $app.ErrorLog) { Get-Content $app.ErrorLog -Raw } else { '' }
        Assert-True ($errorLog -notlike '*bundled English translations are unavailable*') 'English translations are bundled in the binary'
    } finally {
        Stop-DebugApp $app
        try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
        if ($app) {
            try { Remove-Item -Force $app.ErrorLog, ($app.ErrorLog + '.stdout') -ErrorAction SilentlyContinue } catch {}
        }
    }
}

function Test-TextExpansionMode {
    Write-Host "== Text expansion debug mode =="
    $dataDir = New-DebugDataDir 'expansion'
    $app = Start-DebugApp $dataDir
    try {
        Invoke-Command $app 'foreground' @{ exe = 'notepad.exe' } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = ':' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.expansion_enabled -and $s.runtime.buddybar_result_count -eq 4) ': lists four built-in expansions by default'
        Invoke-Action $app 'settings-toggle-expansion' | Out-Null
        $s = Get-State $app
        Assert-True (!$s.runtime.expansion_enabled -and $s.runtime.buddybar_result_count -eq 0) 'disabled expansion clears visible results'
        Tap-Key $app 'Enter'
        Assert-True ((Get-State $app).debug.delivered.Count -eq 0) 'disabled expansion cannot paste'
        Invoke-Action $app 'settings-toggle-expansion' | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 4) 'enabling expansion restores visible results'
        Invoke-Action $app 'buddybar-query' @{ text = ':fi' } | Out-Null
        Assert-True ((Get-State $app).runtime.buddybar_result_count -eq 0) 'unmatched prefix has no results'
        Tap-Key $app 'Enter'
        Tap-Key $app 'Esc'
        Assert-True ((Get-State $app).debug.delivered.Count -eq 0) 'empty results and Escape do not paste'

        Invoke-Action $app 'settings-new-expansion' | Out-Null
        Assert-True ((Get-State $app).runtime.expansion_editor_open) 'new expansion opens an editor'
        Invoke-Action $app 'settings-cancel-expansion' | Out-Null
        Assert-True ((Get-State $app).runtime.expansion_names.Count -eq 0) 'cancel leaves saved entries unchanged'
        $duplicate = Invoke-Command $app 'action' @{ name = 'settings-save-expansion'; text = 'date'; text2 = 'collisione' }
        Assert-True (!$duplicate.ok) 'built-in name cannot be overwritten'
        $reservedShell = Invoke-Command $app 'action' @{ name = 'settings-set-buddybar-shell-prefix'; index = 0; text = ':shell' }
        $reservedScript = Invoke-Command $app 'action' @{ name = 'settings-set-buddybar-script-prefix'; text = ':exec' }
        Assert-True (!$reservedShell.ok -and !$reservedScript.ok) 'new Shell and Script prefixes cannot shadow : expansions'
        Invoke-Action $app 'settings-save-expansion' @{ text = 'firma'; text2 = "Saluti,`nArturo Iafrate" } | Out-Null
        $duplicate = Invoke-Command $app 'action' @{ name = 'settings-save-expansion'; text = 'FIRMA'; text2 = 'collisione' }
        Assert-True (!$duplicate.ok) 'custom names are unique without case'
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = ':fi' } | Out-Null
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_result_count -eq 1) 'typing :fi filters to :firma'
        Assert-True ($s.runtime.buddybar_completion -eq 'rma') 'typing :fi offers the missing ghost suffix'
        Tap-Key $app 'Tab'
        $s = Get-State $app
        Assert-True ($s.runtime.buddybar_query -eq ':firma ' -and $s.runtime.buddybar_result_count -eq 1) 'Tab completes the expansion name'
        Tap-Key $app 'Down'
        Tap-Key $app 'Up'
        Tap-Key $app 'Enter'
        Wait-Ms 100
        $s = Get-State $app
        Assert-True ($s.debug.clipboard -eq "Saluti,`nArturo Iafrate") 'expansion retains exact multiline text'
        Assert-True ($s.debug.delivered.Count -eq 1 -and $s.debug.delivered[0].destination -eq $s.debug.foreground) 'Enter pastes into the original window'

        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = ':firma' } | Out-Null
        Invoke-Command $app 'foreground' @{ exe = 'other.exe' } | Out-Null
        Tap-Key $app 'Enter'
        $s = Get-State $app
        Assert-True ($s.debug.delivered.Count -eq 1 -and !$s.runtime.buddybar_visible) 'focus switch cancels expansion'
        Assert-True ($s.debug.clipboard -eq "Saluti,`nArturo Iafrate") 'canceled expansion does not touch clipboard'

        Invoke-Action $app 'settings-set-expansion-date-format' @{ index = 1 } | Out-Null
        Invoke-Action $app 'settings-set-expansion-time-format' @{ index = 1 } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = ':datetime' } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        Wait-Ms 100
        Assert-True ((Get-State $app).debug.clipboard -match '^\d{4}-\d\d-\d\d \d\d:\d\d (AM|PM)$') ':datetime uses the selected date and time formats'
        Invoke-Command $app 'foreground' @{ exe = 'notepad.exe' } | Out-Null
        Invoke-Action $app 'open-buddybar' | Out-Null
        Invoke-Action $app 'buddybar-query' @{ text = ':firma' } | Out-Null
        $before = Get-State $app
        Invoke-Command $app 'close-window' @{ id = $before.runtime.history_destination } | Out-Null
        Invoke-Action $app 'buddybar-select' @{ index = 0 } | Out-Null
        $after = Get-State $app
        Assert-True ($after.debug.delivered.Count -eq $before.debug.delivered.Count -and $after.debug.clipboard -eq $before.debug.clipboard) 'closed destination cancels without replacing clipboard'
        Invoke-Action $app 'settings-edit-expansion' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-save-expansion' @{ text = 'firma2'; text2 = 'Testo modificato' } | Out-Null
        Invoke-Action $app 'settings-toggle-expansion' | Out-Null

        Invoke-Command $app 'quit' | Out-Null
        Assert-True ($app.Process.WaitForExit(5000)) 'expansion app exits before restart'
        Stop-DebugApp $app
        $app = Start-DebugApp $dataDir
        $s = Get-State $app
        Assert-True ($s.runtime.expansion_names -contains 'firma2' -and !$s.runtime.expansion_enabled -and $s.runtime.expansion_date_format -eq 'iso' -and $s.runtime.expansion_time_format -eq '12') 'edits, disabled state and formats survive restart'
        Invoke-Action $app 'settings-delete-expansion' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-cancel-expansion-delete' | Out-Null
        Assert-True ((Get-State $app).runtime.expansion_names -contains 'firma2') 'canceled deletion keeps the entry'
        Invoke-Action $app 'settings-delete-expansion' @{ index = 0 } | Out-Null
        Invoke-Action $app 'settings-confirm-expansion-delete' | Out-Null
        Assert-True ((Get-State $app).runtime.expansion_names.Count -eq 0) 'confirmed deletion removes the entry'
    } finally {
        Stop-DebugApp $app
        try { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue } catch {}
    }
}

if (-not $SkipSimulated) {
    Test-SimulatedMode
    Test-ImageClipboardMode
    Test-SettingsMode
    Test-BuddybarMode
    Test-NotificationMode
    Test-AiMode
    Test-WebSearchMode
    Test-FileSearchMode
    Test-KillMode
    Test-HaMode
    Test-TextExpansionMode
    Test-ExclusionsMode
    Test-EnglishUi
}
if (-not $SkipRealIo) { Test-RealIoMode }

if ($script:Failures -gt 0) {
    Write-Host ("FAILED: {0} assertion(s)" -f $script:Failures) -ForegroundColor Red
    exit 1
}
Write-Host "All debug smoke assertions passed."
