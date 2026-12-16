# M1 UI evaluation — Slint on Windows

Decision record for adopting (or not) Slint as the ShortcutBuddy overlay UI in
milestone M1. Spike lives in `examples/slint_overlay.rs` on branch
`spike/slint-overlay`. Run it with:

```powershell
cargo run --example slint_overlay
```

While it runs, a low-level keyboard hook is installed: **hold Ctrl anywhere**
to bring up the overlay, **↑/↓** to move, **Enter** to "deliver", **Esc** to hide,
**Ctrl+Alt+Q** to quit. The hook never swallows a key, so Ctrl+C must keep
working in every other app.

## Environment

Record the machine used for the checks:

| Field | Value |
| --- | --- |
| OS build | _fill in_ |
| Monitors / scaling | _fill in (mixed DPI is the point)_ |
| Keyboard layout(s) tested | _IT, US_ |
| Slint version | 1.19.1 (software renderer, winit backend) |
| Rust toolchain | _fill in_ |

## Checks and results

Fill `esito` with GO / NO-GO / NOTE and paste the console output.

| # | Check | Pass condition | Esito | Note / console output |
| --- | --- | --- | --- | --- |
| 1 | Global Ctrl hook coexists with the Slint event loop | Overlay shows from the hook via `invoke_from_event_loop`; no deadlock or stall; `[spike] hook installed` and `[hook] ctrl down/up` appear | | |
| 2 | Ordinary Ctrl+C still works | Copy/paste in Notepad while the hook is up is unaffected | | |
| 3 | Borderless always-on-top overlay | Window has no title bar (`no-frame`), stays above others, positioned near the cursor | | |
| 4 | Keyboard navigation reaches the UI | ↑/↓ change the highlight, Enter logs the item, Esc hides | | |
| 5 | IT/US layout | `vk`/`scan` for left and right Ctrl are logged correctly on both layouts; special keys match `Key.*` | | |
| 6 | Mixed DPI | `dpi_overlay` vs `dpi_foreground` and `scale` are sane on a 100%+150% setup; overlay is not blurry/clipped | | |
| 7 | Idle CPU / resident RAM | Compare with the Java baseline; no busy-loop while hidden | | |

## Auto-captured output

Startup smoke run (hook install, HWND, DPI, scale) — paste here:

```
(pending — run cargo run --example slint_overlay)
```

## Decision

- [ ] **GO** — adopt Slint for M1 editors/overlay.
- [ ] **NO-GO** — use a native Win32 overlay instead; record which check failed.

Rationale:

_free text_

## Known spike limitations (not shipped code)

- Global `WH_KEYBOARD_LL` hook is intentionally permissive: it only reacts to the
  Ctrl edge and Ctrl+Alt+Q, never returns non-`CallNextHookEx`. Real delivery and
  suppression are M1 work, not this spike.
- `Overlay` is held in a thread-local `Weak` because Slint 1.19 component handles
  are neither `Send` nor `Clone`; that constraint carries into M1 design.
