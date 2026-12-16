//! M1 spike: is Slint fit for the ShortcutBuddy overlay on Windows?
//! Run: `cargo run --example slint_overlay`. Results go into docs/m1-ui-evaluation.md.
//!
//! Checks (see AGENTS.md M1): (1) WH_KEYBOARD_LL hook coexists with the Slint event
//! loop; (2) borderless always-on-top overlay, near the cursor, hidden from Alt+Tab;
//! (3) keyboard navigation reaches the UI; (4) vk/scan codes on IT/US layouts;
//! (5) DPI of overlay vs foreground window (mixed scaling); (6) idle CPU/RAM (Task Mgr).
//!
//! Behaviour: hold Ctrl anywhere -> overlay appears. Arrows move the selection,
//! Enter "delivers", Esc hides, Ctrl+Alt+Q quits. Nothing is ever swallowed:
//! Ctrl+C must keep working in every other app.

use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel, Weak};
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LCONTROL, VK_MENU, VK_Q, VK_RCONTROL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, HC_ACTION,
    HHOOK, KBDLLHOOKSTRUCT, KBDLLHOOKSTRUCT_FLAGS, SetWindowLongPtrW, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WS_EX_TOOLWINDOW,
};

thread_local! {
    static UI: RefCell<Option<Weak<Overlay>>> = const { RefCell::new(None) };
    static HOOK: RefCell<Option<HHOOK>> = const { RefCell::new(None) };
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
            let released = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            let is_ctrl = kb.vkCode == VK_LCONTROL.0 as u32 || kb.vkCode == VK_RCONTROL.0 as u32;

            // Checks (1) + (4): log every Ctrl edge with vk/scan to compare IT vs US
            // and left vs right; show the overlay through the event loop, never
            // directly inside the hook callback.
            if is_ctrl {
                println!(
                    "[hook] ctrl {} vk={} scan={} extended={}",
                    if pressed {
                        "down"
                    } else if released {
                        "up"
                    } else {
                        "other"
                    },
                    kb.vkCode,
                    kb.scanCode,
                    kb.flags.contains(KBDLLHOOKSTRUCT_FLAGS(1)) // LLKHF_EXTENDED
                );
                if pressed {
                    let _ = slint::invoke_from_event_loop(|| {
                        if let Some(ui) = overlay()
                            && !ui.window().is_visible()
                        {
                            let _ = ui.window().show();
                            ui.set_status("overlay shown by global hook".into());
                            println!(
                                "[spike] overlay shown; foreground = {:?}",
                                GetForegroundWindow()
                            );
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
            println!("[spike] Esc -> overlay hidden; focus returns to the previous app");
        }
    });

    // The loop needs one visible window to run; the hook shows it again on Ctrl.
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
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_TOOLWINDOW.0 as isize);
                let fg = GetForegroundWindow();
                let scale = overlay().map(|u| u.window().scale_factor()).unwrap_or(1.0);
                println!(
                    "[spike] hwnd={hwnd:?} dpi_overlay={} dpi_foreground={} scale={scale}",
                    GetDpiForWindow(hwnd),
                    GetDpiForWindow(fg)
                );
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok()
                    && let Some(ui) = overlay()
                {
                    ui.window().set_position(LogicalPosition::new(
                        pt.x as f32 / scale,
                        pt.y as f32 / scale,
                    ));
                }
            } else {
                println!("[spike] WARNING: could not resolve HWND");
            }
            println!("[spike] ready — hold Ctrl in ANY app; Ctrl+C elsewhere must still work");
        },
    );

    slint::run_event_loop()?;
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

fn overlay_hwnd() -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::HasWindowHandle;
    UI.with(|u| {
        u.borrow().as_ref().and_then(|weak| {
            weak.upgrade().and_then(|ui| {
                let handle = ui.window().window_handle();
                match handle.window_handle().ok()?.as_raw() {
                    raw_window_handle::RawWindowHandle::Win32(w) => Some(
                        windows::Win32::Foundation::HWND(w.hwnd.get() as *mut core::ffi::c_void),
                    ),
                    _ => None,
                }
            })
        })
    })
}
