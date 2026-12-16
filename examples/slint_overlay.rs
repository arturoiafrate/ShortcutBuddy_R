//! M1 spike: is Slint fit for the ShortcutBuddy overlay on Windows?
//! Run: `cargo run --example slint_overlay`. Results go into docs/m1-ui-evaluation.md.
//!
//! Checks (see AGENTS.md M1): (1) WH_KEYBOARD_LL hook coexists with the Slint event
//! loop; (2) borderless always-on-top overlay, near the cursor, hidden from Alt+Tab;
//! (3) keyboard navigation reaches the UI; (4) vk/scan codes on IT/US layouts;
//! (5) DPI of overlay vs foreground window (mixed scaling); (6) idle CPU/RAM (Task Mgr).
//!
//! Behaviour: start hidden; hold Ctrl anywhere -> overlay appears with focus.
//! Arrows move the selection, Enter "delivers", Esc hides, Ctrl+Alt+Q quits.
//! Nothing is ever swallowed: Ctrl+C must keep working in every other app.

use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel, Weak};
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LCONTROL, VK_MENU, VK_Q, VK_RCONTROL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, HC_ACTION,
    HHOOK, HWND_TOPMOST, KBDLLHOOKSTRUCT, KBDLLHOOKSTRUCT_FLAGS, SWP_NOMOVE, SWP_NOSIZE,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

thread_local! {
    static UI: RefCell<Option<Weak<Overlay>>> = const { RefCell::new(None) };
    static HOOK: RefCell<Option<HHOOK>> = const { RefCell::new(None) };
    static CTRL_DOWN: RefCell<bool> = const { RefCell::new(false) };
}

fn overlay() -> Option<Overlay> {
    UI.with(|u| u.borrow().as_ref().and_then(|w| w.upgrade()))
}

slint::slint! {
    #[edition = "1.19"]
    export component Overlay inherits Window {
        title: "ShortcutBuddy spike";
        no-frame: true;
        always-on-top: true;
        preferred-width: 460px;
        preferred-height: 260px;
        background: #202026;
        forward-focus: nav;

        in-out property<int> current;
        in-out property<string> status;
        in property<[string]> entries;
        callback activated();
        callback dismissed();

        VerticalLayout {
            padding: 12px;
            spacing: 6px;
            Text { text: "Slint spike — " + status; color: #8fb8ff; font-size: 12px; }
            for entry[idx] in entries: Rectangle {
                height: 34px;
                Rectangle { x: 0; y: 0; width: 100%; height: 100%;
                    background: idx == root.current ? #3d3d5c : transparent; }
                Text { text: entry; color: #e8e8ee; vertical-alignment: center; }
            }
            Rectangle { height: 100%; }
            Text { text: "↑/↓ select · Enter deliver · Esc hide · Ctrl+Alt+Q quit";
                   color: #777; font-size: 10px; }
        }

        nav := FocusScope {
            key-pressed(event) => {
                if (event.text == Key.UpArrow) { root.current = Math.max(0, root.current - 1); return accept; }
                if (event.text == Key.DownArrow) { root.current = Math.min(root.entries.length - 1, root.current + 1); return accept; }
                if (event.text == Key.Return) { root.activated(); return accept; }
                if (event.text == Key.Escape) { root.dismissed(); return accept; }
                reject
            }
        }
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let msg = wparam.0 as u32;
            let pressed = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_ctrl = kb.vkCode == VK_LCONTROL.0 as u32 || kb.vkCode == VK_RCONTROL.0 as u32;

            // Checks (1) + (4): log Ctrl edges with vk/scan (IT vs US, left vs right).
            // Ignore auto-repeat: show only on the press *edge*.
            if is_ctrl {
                let first = CTRL_DOWN.with(|c| {
                    let was = *c.borrow();
                    *c.borrow_mut() = pressed;
                    pressed && !was
                });
                if !pressed || first {
                    println!(
                        "[hook] ctrl {} vk={} scan={} extended={}",
                        if pressed { "down" } else { "up" },
                        kb.vkCode,
                        kb.scanCode,
                        kb.flags.contains(KBDLLHOOKSTRUCT_FLAGS(1)) // LLKHF_EXTENDED
                    );
                }
                if first {
                    let _ = slint::invoke_from_event_loop(|| {
                        if let Some(ui) = overlay() {
                            show_overlay(&ui);
                        }
                    });
                }
            }
            if pressed
                && kb.vkCode == VK_Q.0 as u32
                && GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000 != 0
                && GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000 != 0
            {
                println!("[spike] Ctrl+Alt+Q -> quit");
                let _ = slint::quit_event_loop();
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

/// Reposition near the cursor, force topmost + tool-window, show, take focus.
fn show_overlay(ui: &Overlay) {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            let sf = ui.window().scale_factor();
            ui.window()
                .set_position(LogicalPosition::new(pt.x as f32 / sf, pt.y as f32 / sf));
        }
        ui.set_status("overlay shown by global hook".into());
        let _ = ui.window().show();
        if let Some(hwnd) = overlay_hwnd() {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ex | (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize,
            );
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE,
            );
            println!(
                "[spike] shown; SetForegroundWindow={} (foreground now =? ours: {})",
                SetForegroundWindow(hwnd).as_bool(),
                GetForegroundWindow() == hwnd
            );
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = Overlay::new()?;
    ui.set_entries(ModelRc::from(Rc::new(VecModel::from(
        [
            "Ctrl+C — Copy",
            "Ctrl+Shift+Esc — Task Manager",
            "Win+V — Clipboard history",
            "Ctrl+Alt+T — custom preset",
            "F11 — Fullscreen",
        ]
        .iter()
        .map(|s| (*s).into())
        .collect::<Vec<_>>(),
    ))));
    ui.set_current(0);
    ui.set_status("waiting for Ctrl…".into());
    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));

    let w = ui.as_weak();
    ui.on_activated(move || {
        if let Some(ui) = w.upgrade() {
            println!(
                "[spike] ENTER -> deliver item {} (F3 injects it into the original window)",
                ui.get_current()
            );
        }
    });
    let w = ui.as_weak();
    ui.on_dismissed(move || {
        if let Some(ui) = w.upgrade() {
            let _ = ui.window().hide();
            println!(
                "[spike] Esc -> overlay hidden; loop stays alive (until_quit); focus left the app"
            );
        }
    });

    // The native window only exists after the first show: create it hidden.
    ui.window().show()?;

    let boot = slint::Timer::default();
    // delay so the winit backend has created the native window before we read its HWND/DPI
    boot.start(
        slint::TimerMode::SingleShot,
        std::time::Duration::from_millis(300),
        || unsafe {
            match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
                Ok(h) => {
                    HOOK.with(|s| *s.borrow_mut() = Some(h));
                    println!("[spike] hook installed");
                }
                Err(e) => {
                    println!("[spike] FATAL hook install: {e}");
                    let _ = slint::quit_event_loop();
                    return;
                }
            }
            if let Some(hwnd) = overlay_hwnd() {
                let fg = GetForegroundWindow();
                println!(
                    "[spike] hwnd={hwnd:?} dpi_overlay={} dpi_foreground={} scale={}",
                    GetDpiForWindow(hwnd),
                    GetDpiForWindow(fg),
                    overlay().map(|u| u.window().scale_factor()).unwrap_or(1.0)
                );
            } else {
                println!("[spike] WARNING: could not resolve HWND");
            }
            let _ = overlay().unwrap().window().hide();
            println!(
                "[spike] ready hidden — hold Ctrl in ANY app; Ctrl+C elsewhere must still work"
            );
        },
    );

    // until_quit: hiding the overlay must NOT end the loop (background app with tray).
    slint::run_event_loop_until_quit()?;
    unsafe {
        HOOK.with(|s| {
            if let Some(h) = *s.borrow() {
                let _ = UnhookWindowsHookEx(h);
                println!("[spike] hook removed");
            }
        });
    }
    Ok(())
}

fn overlay_hwnd() -> Option<HWND> {
    use raw_window_handle::HasWindowHandle;
    UI.with(|u| {
        u.borrow().as_ref().and_then(|weak| {
            weak.upgrade().and_then(|ui| {
                let handle = ui.window().window_handle();
                match handle.window_handle().ok()?.as_raw() {
                    raw_window_handle::RawWindowHandle::Win32(w) => {
                        Some(HWND(w.hwnd.get() as *mut core::ffi::c_void))
                    }
                    _ => None,
                }
            })
        })
    })
}
