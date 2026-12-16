# M1 UI evaluation — Slint on Windows

Decision record for adopting (or not) Slint as the ShortcutBuddy overlay UI in
milestone M1. Spike lives in `examples/slint_overlay.rs` on branch
`spike/slint-overlay`. Run it with:

```powershell
cargo run --example slint_overlay
```

## Environment

| Field | Value |
| --- | --- |
| OS build | Windows 11, 10.0.26300 |
| Monitors / scaling | 1 monitor @ 100% (96 dpi) — mixed DPI NOT yet retested |
| Keyboard layout(s) tested | IT (US not retested) |
| Slint version | 1.19.1 (software renderer, winit backend, `compat-1-18`) |
| windows crate | 0.101 |
| Rust toolchain | 1.100.1, edition 2024 |

## Architecture finding (the important one)

The overlay works best as a **no-focus window driven entirely by the
`WH_KEYBOARD_LL` hook**:

- Window styles after the first native show: `WS_EX_TOOLWINDOW | WS_EX_TOPMOST |
  WS_EX_NOACTIVATE`, with **`WS_EX_APPWINDOW` cleared** (winit sets it, which is
  what made the window appear in Alt+Tab and the taskbar).
- The overlay never takes foreground. The destination app keeps focus, which is
  exactly the AGENTS.md rule ("capture the destination before showing the
  overlay") and makes delivery via `SendInput` land in the right window.
- All keys (Ctrl hold, arrows, Enter, Esc) are handled in the hook and routed
  into Slint through `slint::invoke_from_event_loop`; Slint is only the painter.
  Navigation keys are swallowed **only while the overlay is visible**; Ctrl is
  never swallowed.
- The hook sees its own `SendInput` injections (`LLMHF_INJECTED`) — filter them,
  or a delivered Ctrl+C re-arms the preview timer.

The earlier approach (activate the window + Slint `FocusScope` key handlers)
failed on Windows: `SetForegroundWindow` is blocked by the foreground lock
(`SFW=false`), keys never reached the UI, and Alt+Tab listed the overlay.

## Checks and results

| # | Check | Esito | Evidence |
| --- | --- | --- | --- |
| 1 | Ctrl hook coexists with the Slint event loop | GO | `[spike] hook installed`, continuous `[hook] ctrl down/up` while loop ran; `run_event_loop_until_quit` keeps the background app alive |
| 2 | Ordinary Ctrl+C/Ctrl+V still works | GO | user confirmed; hook always calls `CallNextHookEx`, never swallows Ctrl |
| 3 | Borderless always-on-top overlay, hidden from Alt+Tab | GO | user confirmed after `APPWINDOW` clear; `foreground_is_ours=false` in log |
| 4 | Keyboard navigation | GO | `[spike] engaged: arrows pin the overlay open`, `[spike] ENTER -> delivering combo [17, 0, 67]`, `[spike] SendInput injected 4/4 events` |
| 5 | IT/US layout | PARTIAL | IT verified (`ctrl down vk=162 scan=29`); US layout not retested — rerun before F2 relies on it |
| 6 | Mixed DPI | OPEN | single 96-dpi monitor tested; two-monitor (100%+150%) check still to do |
| 7 | Idle CPU / RAM | GO | ~0.3 s total CPU, 25 MB resident while hidden (Java/Swing baseline: typically 80–150 MB) |

## Decision

**GO — adopt Slint for the M1 overlay**, with two residual manual checks that
move into F1/F2 acceptance (they do not change the decision): US-layout key
logging and the mixed-DPI positioning. Slint 1.19 + LL hook + no-activate window
reproduces every M1 overlay behaviour the Java app has, at ~4× lower RAM.

## Slint API constraints recorded by the spike

- Generated components are **not `Clone`**: pass `Weak<Overlay>` + `upgrade()`.
- No `Window::on_key_input` / `set_always_on_top` / `set_decorations` in 1.19:
  window flags are `.slint` properties (`no-frame`, `always-on-top`) and native
  ex-styles are touched through `raw-window-handle 0.6` -> HWND.
- Key handling in `.slint` exists (`FocusScope` + `key-pressed`, `Key.*` names)
  but is unusable for a no-focus overlay; keep it for F2's search text field
  only if the window ever takes input properly.
- `default-features = false` requires an explicit `compat-1-18` feature.
- The native window exists only after the first `show()`; create-hidden is not
  possible — the spike shows once at boot, styles the HWND, then hides.
- `cargo audit`: no vulnerabilities; 7 *unmaintained* warnings (zbus/zvariant,
  bincode, chrono, pin-utils, ttf-parser) — all transitive via slint, most in
  the Linux/accessibility path, not present in the Windows binary.
