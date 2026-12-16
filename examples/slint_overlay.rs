//! M1 spike: is Slint fit for the ShortcutBuddy overlay on Windows?
//! Run: `cargo run --example slint_overlay`. Results go into docs/m1-ui-evaluation.md.
//!
//! Architecture (mirrors real launchers, and the AGENTS.md rule that the original
//! destination keeps focus): the overlay is a WS_EX_NOACTIVATE + WS_EX_TOOLWINDOW
//! topmost window that NEVER takes foreground. Slint only paints; all interaction
//! (Ctrl hold, arrows, Enter, Esc) comes from the WH_KEYBOARD_LL hook. The hook
//! swallows navigation keys ONLY while the overlay is visible; Ctrl itself is
//! never swallowed, so Ctrl+C/V keep working everywhere.
//!
//! Behaviour: Ctrl held >= 300ms -> overlay appears near the cursor. Quick tap:
//! nothing. Release without arrows -> hides. Arrows pin it open (engaged).
//! Enter "delivers" (F3 will SendInput into the still-focused original window),
//! Esc hides, Ctrl+Alt+Q quits.
//!
//! Checks (AGENTS.md M1): (1) hook + Slint loop coexist; (2) borderless topmost,
//! near cursor, absent from Alt+Tab; (3) navigation works; (4) vk/scan on IT/US;
//! (5) DPI overlay vs foreground; (6) idle CPU/RAM.

use slint::{ComponentHandle, LogicalPosition, ModelRc, Timer, VecModel, Weak};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC,
    MapVirtualKeyW, SendInput, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LCONTROL, VK_MENU, VK_Q,
    VK_RCONTROL, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, HC_ACTION,
    HHOOK, HWND_TOPMOST, KBDLLHOOKSTRUCT, KBDLLHOOKSTRUCT_FLAGS, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

/// How long Ctrl must be held before the overlay interrupts the user.
const PREVIEW_DELAY_MS: u64 = 300;
const ENTRY_COUNT: i32 = 5;
/// One vk sequence per catalog entry: modifiers then final key.
/// (demo of F3 delivery; the real catalog data comes in M3)
const COMBOS: [[u16; 3]; 5] = [
    [0x11, 0, 0x43],    // Ctrl+C
    [0x11, 0x10, 0x1B], // Ctrl+Shift+Esc
    [0x5B, 0, 0x56],    // Win+V
    [0x11, 0x12, 0x54], // Ctrl+Alt+T
    [0x7A, 0, 0],       // F11
];

thread_local! {
    static UI: RefCell<Option<Weak<Overlay>>> = const { RefCell::new(None) };
    static HOOK: RefCell<Option<HHOOK>> = const { RefCell::new(None) };
    static PENDING: RefCell<Timer> = RefCell::new(Timer::default());
    static CTRL_DOWN: Cell<bool> = const { Cell::new(false) };
    static VISIBLE: Cell<bool> = const { Cell::new(false) };
    static ENGAGED: Cell<bool> = const { Cell::new(false) };
    static HWND_REF: Cell<Option<HWND>> = const { Cell::new(None) };
}

fn overlay() -> Option<Overlay> {
    UI.with(|u| u.borrow().as_ref().and_then(|w| w.upgrade()))
}

/// F3 demo: synthesize the combo into the foreground window via SendInput.
/// Scancodes filled through MapVirtualKeyW for apps that read scans, not vks.
unsafe fn send_combo(vks: &[u16]) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{KEYBD_EVENT_FLAGS, VIRTUAL_KEY};
    let keys: Vec<u32> = vks
        .iter()
        .copied()
        .filter(|v| *v != 0)
        .map(|v| v as u32)
        .collect();
    let mut inputs: Vec<INPUT> = Vec::new();
    for &vk in &keys {
        inputs.push(kb_input(vk, false));
    }
    for &vk in keys.iter().rev() {
        inputs.push(kb_input(vk, true));
    }
    let n = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    println!("[spike] SendInput injected {n}/{} events", inputs.len());

    fn kb_input(vk: u32, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk as u16),
                    wScan: unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        KEYBD_EVENT_FLAGS::default()
                    },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }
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

        in-out property<int> current;
        in-out property<string> status;
        in property<[string]> entries;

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
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let msg = wparam.0 as u32;
            let pressed = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_ctrl = kb.vkCode == VK_LCONTROL.0 as u32 || kb.vkCode == VK_RCONTROL.0 as u32;
            // our own SendInput deliveries come back through this hook: never let
            // an injected Ctrl re-arm the preview
            let injected = kb.flags.contains(KBDLLHOOKSTRUCT_FLAGS(0x10)); // LLMHF_INJECTED

            if is_ctrl && !injected {
                let edge = CTRL_DOWN.with(|c| {
                    let was = c.get();
                    c.set(pressed);
                    pressed != was
                });
                if edge {
                    println!(
                        "[hook] ctrl {} vk={} scan={} extended={}",
                        if pressed { "down" } else { "up" },
                        kb.vkCode,
                        kb.scanCode,
                        kb.flags.contains(KBDLLHOOKSTRUCT_FLAGS(1)) // LLKHF_EXTENDED
                    );
                }
                if edge && pressed {
                    let _ = slint::invoke_from_event_loop(on_ctrl_press);
                } else if edge && !pressed {
                    let _ = slint::invoke_from_event_loop(on_ctrl_release);
                }
            }

            // Navigation is consumed ONLY while the overlay is up; the app behind
            // must not react to the arrows/Enter/Esc we are handling here.
            if VISIBLE.get() && pressed {
                match kb.vkCode {
                    c if c == VK_UP.0 as u32 || c == VK_DOWN.0 as u32 => {
                        let delta = if c == VK_UP.0 as u32 { -1 } else { 1 };
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = overlay() {
                                let n = (ui.get_current() + delta).clamp(0, ENTRY_COUNT - 1);
                                ui.set_current(n);
                            }
                            if !ENGAGED.get() {
                                ENGAGED.set(true);
                                println!("[spike] engaged: arrows pin the overlay open");
                            }
                        });
                        return LRESULT(1); // swallowed
                    }
                    c if c == VK_RETURN.0 as u32 => {
                        let _ = slint::invoke_from_event_loop(|| {
                            if let Some(ui) = overlay() {
                                let idx = ui.get_current().clamp(0, ENTRY_COUNT - 1) as usize;
                                println!(
                                    "[spike] ENTER -> delivering combo {:?} to the foreground window (which never lost focus)",
                                    COMBOS[idx]
                                );
                                hide_overlay("Enter delivered");
                                send_combo(&COMBOS[idx]);
                            }
                        });
                        return LRESULT(1);
                    }
                    c if c == VK_ESCAPE.0 as u32 => {
                        let _ = slint::invoke_from_event_loop(|| hide_overlay("Esc"));
                        return LRESULT(1);
                    }
                    _ => {}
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

/// Ctrl went down: arm the preview timer. Quick taps release before it fires.
fn on_ctrl_press() {
    PENDING.with(|p| {
        let t = p.borrow();
        t.stop();
        t.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(PREVIEW_DELAY_MS),
            show_overlay,
        );
    });
}

/// Ctrl released: cancel an unshown preview, or hide unless arrows pinned it.
fn on_ctrl_release() {
    PENDING.with(|p| p.borrow().stop());
    if VISIBLE.get() && !ENGAGED.get() {
        hide_overlay("ctrl released without navigation");
    }
}

fn show_overlay() {
    let Some(ui) = overlay() else { return };
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            let sf = ui.window().scale_factor();
            ui.window()
                .set_position(LogicalPosition::new(pt.x as f32 / sf, pt.y as f32 / sf));
        }
        ui.set_status("preview — release Ctrl to drop, arrows to keep".into());
        if VISIBLE.get() {
            return;
        }
        let hwnd = HWND_REF.get().expect("hwnd set at boot");
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE,
        );
        VISIBLE.set(true);
        let fg = GetForegroundWindow();
        println!(
            "[spike] shown (no-activate) hwnd={hwnd:?} foreground_is_ours={} dpi={}",
            fg == hwnd,
            GetDpiForWindow(hwnd)
        );
    }
}

fn hide_overlay(reason: &str) {
    VISIBLE.set(false);
    ENGAGED.set(false);
    if let Some(hwnd) = HWND_REF.get() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        };
    } else if let Some(ui) = overlay() {
        let _ = ui.window().hide();
    }
    println!("[spike] hidden ({reason})");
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

    // Create the native window once, set the overlay styles, hide again. until_quit
    // keeps the loop alive with no visible window (background app + tray pattern).
    ui.window().show()?;
    let boot = slint::Timer::default();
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
                HWND_REF.set(Some(hwnd));
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                // winit sets WS_EX_APPWINDOW -> Alt+Tab/taskbar entry: must clear it
                let new_ex = (ex
                    & !(windows::Win32::UI::WindowsAndMessaging::WS_EX_APPWINDOW.0 as isize))
                    | (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0) as isize;
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
                println!(
                    "[spike] hwnd={hwnd:?} ex_old={ex:#x} ex_new={new_ex:#x} dpi_overlay={} dpi_foreground={}",
                    GetDpiForWindow(hwnd),
                    GetDpiForWindow(GetForegroundWindow())
                );
            } else {
                println!("[spike] FATAL: no HWND after boot show");
                let _ = slint::quit_event_loop();
                return;
            }
            hide_overlay("boot: ready hidden");
            println!("[spike] ready hidden — hold Ctrl >=300ms; quick taps show nothing; Ctrl+C/V must still work");
        },
    );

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
