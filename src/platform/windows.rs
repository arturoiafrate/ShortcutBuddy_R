use crate::{
    app::{self, Action, Key, Session, WindowId},
    shortcuts::{self, Key as ShortcutKey, KeyEvent},
    ui::{self, Overlay},
};
use std::{
    cell::RefCell,
    sync::{Mutex, OnceLock},
    time::Instant,
};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, HWND, LPARAM, LRESULT, POINT, SetLastError, WIN32_ERROR, WPARAM,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_F12, VK_LCONTROL, VK_RCONTROL, VK_RETURN,
    VK_RMENU, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, EVENT_OBJECT_DESTROY, EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GetCursorPos,
    GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, HC_ACTION, HHOOK,
    HWND_TOPMOST, IsWindow, KBDLLHOOKSTRUCT, OBJID_WINDOW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos,
    SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx, WH_KEYBOARD_LL, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

const PREVIEW_DELAY_MS: u32 = 300;

struct Runtime {
    session: Session,
    started: Instant,
    timer_active: bool,
    overlay_hwnd: isize,
    pending_delivery: Option<(WindowId, shortcuts::ProfileId, usize)>,
}

static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();

struct Hooks {
    keyboard: HHOOK,
    foreground: HWINEVENTHOOK,
    destroyed: HWINEVENTHOOK,
}

thread_local! {
    static PREVIEW_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static BOOT_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static DELIVERY_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static HOOKS: RefCell<Option<Hooks>> = const { RefCell::new(None) };
    static BOOT_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub(crate) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let overlay = Overlay::new()?;
    overlay
        .show_to_create_hwnd()
        .map_err(|error| format!("showing Slint window failed: {error:?}"))?;
    RUNTIME.get_or_init(|| {
        Mutex::new(Runtime {
            session: Session::default(),
            started: Instant::now(),
            timer_active: false,
            overlay_hwnd: 0,
            pending_delivery: None,
        })
    });

    BOOT_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(1),
            initialize,
        );
    });
    let event_loop = slint::run_event_loop_until_quit();
    PREVIEW_TIMER.with(|timer| timer.borrow().stop());
    BOOT_TIMER.with(|timer| timer.borrow().stop());
    DELIVERY_TIMER.with(|timer| timer.borrow().stop());
    unhook();
    eprintln!("ShortcutBuddy input monitor stopped.");
    if let Some(error) = BOOT_ERROR.with(|error| error.borrow_mut().take()) {
        return Err(error.into());
    }
    event_loop.map_err(Into::into)
}

fn initialize() {
    if let Err(error) = initialize_native_and_hooks() {
        eprintln!("[startup] {error}");
        BOOT_ERROR.with(|slot| *slot.borrow_mut() = Some(error));
        let _ = slint::quit_event_loop();
    }
}

fn initialize_native_and_hooks() -> Result<(), String> {
    let hwnd = ui::hwnd().ok_or("Slint did not expose a Win32 window handle")?;
    let native = HWND(hwnd as *mut _);
    unsafe {
        let ex = GetWindowLongPtrW(native, GWL_EXSTYLE);
        let new_ex = (ex & !(WS_EX_APPWINDOW.0 as isize))
            | (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0) as isize;
        SetLastError(WIN32_ERROR(0));
        let previous = SetWindowLongPtrW(native, GWL_EXSTYLE, new_ex);
        if previous == 0 && GetLastError() != WIN32_ERROR(0) {
            return Err(windows::core::Error::from_thread().to_string());
        }
        SetWindowPos(
            native,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .map_err(|error| error.to_string())?;
        let _ = ShowWindow(native, SW_HIDE);
    }
    with_runtime(|runtime| runtime.overlay_hwnd = hwnd);

    let keyboard = unsafe {
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0)
            .map_err(|error| error.to_string())?
    };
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
        return Err(windows::core::Error::from_thread().to_string());
    }
    HOOKS.with(|hooks| {
        *hooks.borrow_mut() = Some(Hooks {
            keyboard,
            foreground,
            destroyed,
        });
    });
    eprintln!("ShortcutBuddy input monitor ready; Ctrl+Shift+F12 exits.");
    eprintln!("Hold Ctrl for 300 ms; arrows select, Enter selects, Esc cancels.");
    Ok(())
}

fn unhook() {
    HOOKS.with(|hooks| {
        if let Some(hooks) = hooks.borrow_mut().take() {
            unsafe {
                let _ = UnhookWindowsHookEx(hooks.keyboard);
                let _ = UnhookWinEvent(hooks.foreground);
                let _ = UnhookWinEvent(hooks.destroyed);
            }
        }
    });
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
                let _ = slint::quit_event_loop();
                return CallNextHookEx(None, code, wparam, lparam);
            }

            if down {
                let handled = if vk == VK_UP.0 as u32 || vk == VK_DOWN.0 as u32 {
                    with_runtime(|runtime| {
                        if !runtime.session.is_visible() {
                            return false;
                        }
                        let delta = if vk == VK_UP.0 as u32 { -1 } else { 1 };
                        let item_count = runtime
                            .session
                            .profile()
                            .map(|profile| shortcuts::profile(profile).shortcuts.len())
                            .unwrap_or(0);
                        if let Some(index) = runtime.session.navigate(delta, item_count) {
                            ui::set_current(index);
                            eprintln!("[input] selected catalog entry {index}");
                        }
                        true
                    })
                } else if vk == VK_RETURN.0 as u32 {
                    let (action, hwnd) = with_runtime(|runtime| {
                        if !runtime.session.is_visible() {
                            return (None, runtime.overlay_hwnd);
                        }
                        let target_exists = runtime.session.destination().is_some_and(|target| {
                            IsWindow(Some(HWND(target.0 as *mut _))).as_bool()
                        });
                        (
                            runtime
                                .session
                                .confirm(window_id(GetForegroundWindow()), target_exists),
                            runtime.overlay_hwnd,
                        )
                    });
                    dispatch(action, hwnd);
                    action.is_some()
                } else if vk == VK_ESCAPE.0 as u32 {
                    let (action, hwnd) = with_runtime(|runtime| {
                        if runtime.session.is_visible() {
                            (runtime.session.cancel(), runtime.overlay_hwnd)
                        } else {
                            (None, runtime.overlay_hwnd)
                        }
                    });
                    dispatch(action, hwnd);
                    action.is_some()
                } else {
                    false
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
                    let (action, start_timer, stop_timer, hwnd) = with_runtime(|runtime| {
                        let action =
                            runtime
                                .session
                                .key_down(mapped, runtime.started.elapsed(), foreground);
                        let start_timer = runtime.session.has_pending() && !runtime.timer_active;
                        let stop_timer = !runtime.session.has_pending() && runtime.timer_active;
                        if start_timer {
                            runtime.timer_active = true;
                        } else if stop_timer {
                            runtime.timer_active = false;
                        }
                        (action, start_timer, stop_timer, runtime.overlay_hwnd)
                    });
                    if start_timer {
                        start_preview_timer();
                    } else if stop_timer {
                        stop_preview_timer();
                    }
                    dispatch(action, hwnd);
                } else {
                    if matches!(mapped, Key::LeftControl | Key::RightControl) {
                        eprintln!("[input] Ctrl up");
                    }
                    let (action, stop_timer, hwnd) = with_runtime(|runtime| {
                        let action = runtime.session.key_up(mapped);
                        let stop_timer = !runtime.session.has_pending() && runtime.timer_active;
                        if stop_timer {
                            runtime.timer_active = false;
                        }
                        (action, stop_timer, runtime.overlay_hwnd)
                    });
                    if stop_timer {
                        stop_preview_timer();
                    }
                    dispatch(action, hwnd);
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
    let (action, stop_timer, overlay_hwnd) = with_runtime(|runtime| {
        let target = runtime.session.destination();
        if let Some(target) = target {
            let exists = unsafe { IsWindow(Some(HWND(target.0 as *mut _))).as_bool() };
            let action = runtime.session.foreground_changed(foreground, exists);
            let stop_timer = !runtime.session.has_pending() && runtime.timer_active;
            if stop_timer {
                runtime.timer_active = false;
            }
            (action, stop_timer, runtime.overlay_hwnd)
        } else {
            (None, false, runtime.overlay_hwnd)
        }
    });
    if stop_timer {
        stop_preview_timer();
    }
    dispatch(action, overlay_hwnd);
}

fn timer_fired() {
    let destination = with_runtime(|runtime| runtime.session.destination());
    let profile = destination
        .map(|destination| profile_for_window(HWND(destination.0 as *mut _)))
        .unwrap_or(shortcuts::ProfileId::Generic);
    let (action, hwnd) = with_runtime(|runtime| {
        runtime.timer_active = false;
        let foreground = unsafe { GetForegroundWindow() };
        let target_exists = runtime
            .session
            .destination()
            .is_some_and(|target| unsafe { IsWindow(Some(HWND(target.0 as *mut _))).as_bool() });
        (
            runtime.session.timer(
                runtime.started.elapsed(),
                window_id(foreground),
                target_exists,
                profile,
            ),
            runtime.overlay_hwnd,
        )
    });
    if action.is_none() {
        eprintln!(
            "[timer] preview suppressed (Ctrl released, focus changed, or destination unavailable)"
        );
    }
    dispatch(action, hwnd);
}

fn start_preview_timer() {
    PREVIEW_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(PREVIEW_DELAY_MS as u64),
            timer_fired,
        );
    });
}

fn stop_preview_timer() {
    PREVIEW_TIMER.with(|timer| timer.borrow().stop());
}

fn dispatch(action: Option<Action>, hwnd: isize) {
    let Some(action) = action else { return };
    match action {
        Action::Show {
            destination,
            profile,
        } => {
            let selected_profile = shortcuts::profile(profile);
            ui::set_entries(selected_profile);
            ui::set_current(0);
            ui::set_status(&format!(
                "{} · release Ctrl to cancel · arrows to browse",
                selected_profile.name
            ));
            show_overlay(hwnd);
            eprintln!(
                "[session] preview ready; destination HWND={:#x}",
                destination.0
            );
        }
        Action::Hide => {
            hide_overlay(hwnd);
            eprintln!("[session] cancelled");
        }
        Action::Confirm {
            destination,
            profile,
            selected,
        } => {
            hide_overlay(hwnd);
            with_runtime(|runtime| {
                runtime.pending_delivery = Some((destination, profile, selected))
            });
            attempt_delivery();
        }
    }
}

fn attempt_delivery() {
    let delivery = with_runtime(|runtime| runtime.pending_delivery);
    let Some((destination, profile, selected)) = delivery else {
        return;
    };
    let control_down = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000 != 0 };
    if window_id(unsafe { GetForegroundWindow() }) != Some(destination)
        || !unsafe { IsWindow(Some(HWND(destination.0 as *mut _))).as_bool() }
    {
        with_runtime(|runtime| runtime.pending_delivery = None);
        eprintln!("[delivery] cancelled; original window is no longer foreground");
        return;
    }
    if !app::delivery_is_ready(
        destination,
        window_id(unsafe { GetForegroundWindow() }),
        unsafe { IsWindow(Some(HWND(destination.0 as *mut _))).as_bool() },
        control_down,
    ) {
        DELIVERY_TIMER.with(|timer| {
            timer.borrow_mut().start(
                slint::TimerMode::SingleShot,
                std::time::Duration::from_millis(10),
                attempt_delivery,
            );
        });
        return;
    }

    with_runtime(|runtime| runtime.pending_delivery = None);
    let events = shortcuts::profile(profile).shortcuts[selected].events();
    match send_shortcut(&events) {
        Ok(()) => eprintln!(
            "[delivery] sent {:?} to foreground HWND={:#x}",
            ui::selected_entry(profile, selected),
            destination.0
        ),
        Err(error) => eprintln!("[delivery] failed: {error}"),
    }
}

fn send_shortcut(events: &[KeyEvent]) -> Result<(), String> {
    let inputs: Vec<_> = events
        .iter()
        .copied()
        .map(keyboard_input)
        .collect::<Result<_, _>>()?;
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) } as usize;
    if sent == inputs.len() {
        return Ok(());
    }

    let releases = shortcuts::release_unbalanced(events, sent);
    if !releases.is_empty() {
        let cleanup: Vec<_> = releases
            .iter()
            .copied()
            .map(keyboard_input)
            .collect::<Result<_, _>>()?;
        let released = unsafe { SendInput(&cleanup, std::mem::size_of::<INPUT>() as i32) } as usize;
        if released != cleanup.len() {
            return Err(format!(
                "SendInput accepted {sent}/{} events; cleanup accepted {released}/{}",
                inputs.len(),
                cleanup.len()
            ));
        }
    }
    Err(format!("SendInput accepted {sent}/{} events", inputs.len()))
}

fn keyboard_input(event: KeyEvent) -> Result<INPUT, String> {
    let vk = virtual_key(event.key)?;
    Ok(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: if event.pressed {
                    Default::default()
                } else {
                    KEYEVENTF_KEYUP
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    })
}

fn virtual_key(key: ShortcutKey) -> Result<u16, String> {
    let vk = match key {
        ShortcutKey::Control => 0x11,
        ShortcutKey::Shift => 0x10,
        ShortcutKey::Letter(letter @ b'A'..=b'Z') => u16::from(letter),
        ShortcutKey::Function(number @ 1..=12) => 0x70 + u16::from(number - 1),
        key => return Err(format!("unsupported key in catalog: {key:?}")),
    };
    Ok(vk)
}

fn profile_for_window(hwnd: HWND) -> shortcuts::ProfileId {
    let mut process_id = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut process_id));
    }
    if process_id == 0 {
        return shortcuts::ProfileId::Generic;
    }
    let Ok(process) =
        (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) })
    else {
        return shortcuts::ProfileId::Generic;
    };

    let mut image_path = vec![0u16; 32_768];
    let mut length = image_path.len() as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_FORMAT(0),
            windows::core::PWSTR(image_path.as_mut_ptr()),
            &mut length,
        )
    };
    let _ = unsafe { CloseHandle(process) };
    if result.is_err() {
        return shortcuts::ProfileId::Generic;
    }
    let image_path = String::from_utf16_lossy(&image_path[..length as usize]);
    shortcuts::profile_for_executable(Some(&image_path)).id
}

fn show_overlay(hwnd: isize) {
    let mut cursor = POINT::default();
    if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
        let scale = ui::scale_factor().unwrap_or(1.0);
        ui::set_position(cursor.x as f32 / scale, cursor.y as f32 / scale);
    }
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

fn hide_overlay(hwnd: isize) {
    unsafe {
        let _ = ShowWindow(HWND(hwnd as *mut _), SW_HIDE);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_key_translation_matches_profile_keys() {
        assert_eq!(virtual_key(ShortcutKey::Control), Ok(0x11));
        assert_eq!(virtual_key(ShortcutKey::Shift), Ok(0x10));
        assert_eq!(virtual_key(ShortcutKey::Letter(b'F')), Ok(0x46));
        assert_eq!(virtual_key(ShortcutKey::Function(5)), Ok(0x74));
        assert!(virtual_key(ShortcutKey::Letter(b'f')).is_err());
        assert!(virtual_key(ShortcutKey::Function(0)).is_err());
    }
}
