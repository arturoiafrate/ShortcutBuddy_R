use crate::app::{Action, Key, Session, WindowId};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_F12, VK_LCONTROL, VK_RCONTROL, VK_RETURN,
    VK_RMENU, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, EVENT_OBJECT_DESTROY, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow,
    GetMessageW, HC_ACTION, IsWindow, KBDLLHOOKSTRUCT, KillTimer, MSG, OBJID_WINDOW, SetTimer,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
};

const PREVIEW_DELAY_MS: u32 = 300;

struct Runtime {
    session: Session,
    started: Instant,
    timer_id: usize,
}

static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();

pub(crate) fn run() -> windows::core::Result<()> {
    RUNTIME.get_or_init(|| {
        Mutex::new(Runtime {
            session: Session::default(),
            started: Instant::now(),
            timer_id: 0,
        })
    });

    let keyboard = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0)? };
    let foreground = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    let destroyed = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_DESTROY,
            None,
            Some(win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };

    if foreground.is_invalid() || destroyed.is_invalid() {
        unsafe {
            let _ = UnhookWindowsHookEx(keyboard);
            if !foreground.is_invalid() {
                let _ = UnhookWinEvent(foreground);
            }
            if !destroyed.is_invalid() {
                let _ = UnhookWinEvent(destroyed);
            }
        }
        return Err(windows::core::Error::from_thread());
    }

    eprintln!("ShortcutBuddy input monitor ready; Ctrl+Shift+F12 exits.");
    eprintln!("Hold Ctrl for 300 ms to preview; Ctrl+C/V and AltGr pass through.");
    let mut message = MSG::default();
    loop {
        let received = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if received.0 == -1 {
            unsafe {
                let _ = UnhookWindowsHookEx(keyboard);
                let _ = UnhookWinEvent(foreground);
                let _ = UnhookWinEvent(destroyed);
                let timer_id = with_runtime(|runtime| runtime.timer_id);
                if timer_id != 0 {
                    let _ = KillTimer(None, timer_id);
                }
            }
            return Err(windows::core::Error::from_thread());
        }
        if received.0 == 0 || message.message == WM_QUIT {
            break;
        }
        if message.message == WM_TIMER
            && message.wParam.0 != 0
            && with_runtime(|runtime| runtime.timer_id == message.wParam.0)
        {
            timer_fired();
        }
    }
    unsafe {
        let _ = UnhookWindowsHookEx(keyboard);
        let _ = UnhookWinEvent(foreground);
        let _ = UnhookWinEvent(destroyed);
        let timer_id = with_runtime(|runtime| runtime.timer_id);
        if timer_id != 0 {
            let _ = KillTimer(None, timer_id);
        }
    }
    eprintln!("ShortcutBuddy input monitor stopped.");
    Ok(())
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code != HC_ACTION as i32 {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        let key = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        // Do not react to our own injected input (F3 will use SendInput).
        if key
            .flags
            .contains(windows::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT_FLAGS(0x10))
        {
            return CallNextHookEx(None, code, wparam, lparam);
        }

        let message = wparam.0 as u32;
        let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
        let up = message == WM_KEYUP || message == WM_SYSKEYUP;
        if down || up {
            let vk = key.vkCode;
            if down
                && vk == VK_F12.0 as u32
                && GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000 != 0
                && GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000 != 0
            {
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
                return CallNextHookEx(None, code, wparam, lparam);
            }

            if down {
                let handled = match vk {
                    v if v == VK_UP.0 as u32 || v == VK_DOWN.0 as u32 => with_runtime(|runtime| {
                        if runtime.session.is_visible() {
                            runtime.session.navigate();
                            eprintln!("[input] navigation engaged");
                            true
                        } else {
                            false
                        }
                    }),
                    v if v == VK_RETURN.0 as u32 => with_runtime(|runtime| {
                        if runtime.session.is_visible() {
                            let target_exists =
                                runtime.session.destination().is_some_and(|target| {
                                    IsWindow(Some(HWND(target.0 as *mut _))).as_bool()
                                });
                            if let Some(action) = runtime
                                .session
                                .confirm(window_id(GetForegroundWindow()), target_exists)
                            {
                                report(action);
                            }
                            true
                        } else {
                            false
                        }
                    }),
                    v if v == VK_ESCAPE.0 as u32 => with_runtime(|runtime| {
                        if runtime.session.is_visible() {
                            let action = runtime.session.cancel();
                            if let Some(action) = action {
                                report(action);
                            }
                            true
                        } else {
                            false
                        }
                    }),
                    _ => false,
                };
                if handled {
                    return LRESULT(1);
                }
            }

            let mapped = match vk {
                v if v == VK_CONTROL.0 as u32 => {
                    if key
                        .flags
                        .contains(windows::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT_FLAGS(1))
                    {
                        Some(Key::RightControl)
                    } else {
                        Some(Key::LeftControl)
                    }
                }
                v if v == VK_LCONTROL.0 as u32 => Some(Key::LeftControl),
                v if v == VK_RCONTROL.0 as u32 => Some(Key::RightControl),
                v if v == VK_RMENU.0 as u32 => Some(Key::RightAlt),
                _ if down => Some(Key::Other),
                _ => None,
            };
            if let Some(mapped) = mapped {
                if down {
                    let foreground = window_id(GetForegroundWindow());
                    if matches!(mapped, Key::LeftControl | Key::RightControl) {
                        eprintln!(
                            "[input] Ctrl down; foreground HWND={}",
                            foreground
                                .map_or_else(|| "none".to_owned(), |id| format!("{:#x}", id.0))
                        );
                    }
                    with_runtime(|runtime| {
                        if let Some(action) =
                            runtime
                                .session
                                .key_down(mapped, runtime.started.elapsed(), foreground)
                        {
                            report(action);
                        }
                        if runtime.session.has_pending() && runtime.timer_id == 0 {
                            runtime.timer_id = SetTimer(None, 0, PREVIEW_DELAY_MS, None);
                            if runtime.timer_id != 0 {
                                eprintln!("[timer] scheduled for {PREVIEW_DELAY_MS} ms");
                            } else {
                                runtime.session.cancel();
                                eprintln!(
                                    "[input] could not start preview timer; session cancelled"
                                );
                            }
                        } else if !runtime.session.has_pending() && runtime.timer_id != 0 {
                            let _ = KillTimer(None, runtime.timer_id);
                            runtime.timer_id = 0;
                        }
                    });
                } else {
                    if matches!(mapped, Key::LeftControl | Key::RightControl) {
                        eprintln!("[input] Ctrl up");
                    }
                    with_runtime(|runtime| {
                        if let Some(action) = runtime.session.key_up(mapped) {
                            report(action);
                        }
                        if !runtime.session.has_pending() && runtime.timer_id != 0 {
                            let _ = KillTimer(None, runtime.timer_id);
                            runtime.timer_id = 0;
                        }
                    });
                }
            }
            // Ctrl itself is never swallowed; navigation keys are swallowed only
            // while a preview is active. Clipboard contents are never inspected.
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_OBJECT_DESTROY && (object != OBJID_WINDOW.0 || child != 0) {
        return;
    }
    let foreground = if event == EVENT_SYSTEM_FOREGROUND {
        window_id(hwnd)
    } else {
        window_id(unsafe { GetForegroundWindow() })
    };
    with_runtime(|runtime| {
        let target = runtime.session.destination();
        if let Some(target) = target {
            let exists = unsafe { IsWindow(Some(HWND(target.0 as *mut _))).as_bool() };
            if let Some(action) = runtime.session.foreground_changed(foreground, exists) {
                report(action);
            }
            if !runtime.session.has_pending() && runtime.timer_id != 0 {
                let _ = unsafe { KillTimer(None, runtime.timer_id) };
                runtime.timer_id = 0;
            }
        }
    });
}

fn timer_fired() {
    with_runtime(|runtime| {
        eprintln!("[timer] fired");
        if runtime.timer_id != 0 {
            unsafe {
                let _ = KillTimer(None, runtime.timer_id);
            }
        }
        runtime.timer_id = 0;
        let foreground = unsafe { GetForegroundWindow() };
        let target_exists = runtime
            .session
            .destination()
            .is_some_and(|target| unsafe { IsWindow(Some(HWND(target.0 as *mut _))).as_bool() });
        if let Some(action) = runtime.session.timer(
            runtime.started.elapsed(),
            window_id(foreground),
            target_exists,
        ) {
            report(action);
        } else {
            eprintln!(
                "[timer] preview suppressed (Ctrl released, focus changed, or destination unavailable)"
            );
        }
    });
}

fn report(action: Action) {
    match action {
        Action::Show(destination) => eprintln!(
            "[session] preview ready; destination HWND={:#x}; arrows engage, release Ctrl to cancel",
            destination.0
        ),
        Action::Hide => eprintln!("[session] cancelled"),
        Action::Confirm(destination) => eprintln!(
            "[session] confirmed for destination HWND={:#x}; delivery is F3",
            destination.0
        ),
    }
}

fn window_id(hwnd: HWND) -> Option<WindowId> {
    (!hwnd.0.is_null()).then_some(WindowId(hwnd.0 as isize))
}

fn with_runtime<T>(f: impl FnOnce(&mut Runtime) -> T) -> T {
    let runtime = RUNTIME.get().expect("runtime initialized");
    let mut runtime = runtime
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&mut runtime)
}
