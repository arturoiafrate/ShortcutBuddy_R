use crate::{
    app::{self, Action, Key, MonitorState, Session, WindowId},
    shortcuts::{self, Key as ShortcutKey, KeyEvent},
    ui::{self, Overlay},
};
use std::{
    cell::RefCell,
    sync::{Mutex, OnceLock},
    time::Instant,
};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SetLastError, WIN32_ERROR,
    WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, GetKeyboardState, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, ToUnicodeEx, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DOWN,
    VK_ESCAPE, VK_F12, VK_LCONTROL, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_SHIFT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, EVENT_OBJECT_DESTROY, EVENT_SYSTEM_FOREGROUND, EnableMenuItem, GWL_EXSTYLE,
    GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, HC_ACTION,
    HHOOK, HICON, HWND_TOPMOST, IDI_APPLICATION, IsWindow, KBDLLHOOKSTRUCT, LoadIconW,
    MF_BYCOMMAND, MF_ENABLED, MF_GRAYED, MF_STRING, OBJID_WINDOW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow, TPM_RETURNCMD, TrackPopupMenu,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WINDOW_EX_STYLE, WINDOW_STYLE, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_NULL, WM_RBUTTONUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

const PREVIEW_DELAY_MS: u32 = 300;
const TO_UNICODE_NO_STATE_CHANGE: u32 = 4;

struct Runtime {
    session: Session,
    started: Instant,
    timer_active: bool,
    overlay_hwnd: isize,
    pending_delivery: Option<(WindowId, shortcuts::ProfileId, usize)>,
    monitor: MonitorState,
    search_query: String,
    visible_indices: Vec<usize>,
}

static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();

struct Hooks {
    keyboard: HHOOK,
    foreground: HWINEVENTHOOK,
    destroyed: HWINEVENTHOOK,
}

struct Tray {
    hwnd: HWND,
    icon: HICON,
}

thread_local! {
    static PREVIEW_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static BOOT_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static DELIVERY_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static HOOKS: RefCell<Option<Hooks>> = const { RefCell::new(None) };
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    static BOOT_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

const TRAY_CALLBACK: u32 = WM_APP + 1;
const MENU_PAUSE: usize = 1;
const MENU_RESUME: usize = 2;
const MENU_EXIT: usize = 3;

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
            monitor: MonitorState::default(),
            search_query: String::new(),
            visible_indices: Vec::new(),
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
    remove_tray();
    eprintln!("ShortcutBuddy input monitor stopped.");
    if let Some(error) = BOOT_ERROR.with(|error| error.borrow_mut().take()) {
        return Err(error.into());
    }
    event_loop.map_err(Into::into)
}

fn initialize() {
    let result = create_tray().and_then(|()| initialize_native_and_hooks());
    if let Err(error) = result {
        if let Some(hwnd) = ui::hwnd() {
            hide_overlay(hwnd);
        }
        remove_tray();
        eprintln!("[startup] {error}");
        BOOT_ERROR.with(|slot| *slot.borrow_mut() = Some(error));
        let _ = slint::quit_event_loop();
    } else {
        with_runtime(|runtime| {
            let _ = runtime.monitor.resume();
        });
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
    eprintln!("ShortcutBuddy input monitor ready; Ctrl+Shift+F12 pauses it.");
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

fn create_tray() -> Result<(), String> {
    if TRAY.with(|tray| tray.borrow().is_some()) {
        return Ok(());
    }
    let class_name: Vec<u16> = "ShortcutBuddyTray\0".encode_utf16().collect();
    let title: Vec<u16> = "ShortcutBuddy\0".encode_utf16().collect();
    let instance = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(tray_window_proc),
        hInstance: HINSTANCE(instance.0),
        lpszClassName: windows::core::PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    if unsafe { windows::Win32::UI::WindowsAndMessaging::RegisterClassW(&class) } == 0 {
        return Err(windows::core::Error::from_thread().to_string());
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            windows::core::PCWSTR(class_name.as_ptr()),
            windows::core::PCWSTR(title.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        )
    }
    .map_err(|error| error.to_string())?;
    let icon = match unsafe { LoadIconW(None, IDI_APPLICATION) } {
        Ok(icon) => icon,
        Err(error) => {
            let _ = unsafe { DestroyWindow(hwnd) };
            return Err(error.to_string());
        }
    };
    let data = tray_data(hwnd, icon, "ShortcutBuddy · active");
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
        let _ = unsafe { DestroyWindow(hwnd) };
        return Err("Windows could not add the ShortcutBuddy tray icon".into());
    }
    TRAY.with(|tray| *tray.borrow_mut() = Some(Tray { hwnd, icon }));
    Ok(())
}

fn tray_data(hwnd: HWND, icon: HICON, tip: &str) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: TRAY_CALLBACK,
        hIcon: icon,
        ..Default::default()
    };
    let encoded = tip.encode_utf16().take(data.szTip.len() - 1);
    for (slot, unit) in data.szTip.iter_mut().zip(encoded) {
        *slot = unit;
    }
    data
}

fn update_tray() {
    let active = with_runtime(|runtime| runtime.monitor == MonitorState::Running);
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow().as_ref() {
            let tip = if active {
                "ShortcutBuddy · active"
            } else {
                "ShortcutBuddy · paused"
            };
            let data = tray_data(tray.hwnd, tray.icon, tip);
            let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
        }
    });
}

fn remove_tray() {
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow_mut().take() {
            let data = tray_data(tray.hwnd, tray.icon, "");
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
            let _ = unsafe { DestroyWindow(tray.hwnd) };
        }
    });
}

unsafe extern "system" fn tray_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == TRAY_CALLBACK && lparam.0 as u32 == WM_RBUTTONUP {
        show_tray_menu(hwnd);
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn show_tray_menu(hwnd: HWND) {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    let active = with_runtime(|runtime| runtime.monitor == MonitorState::Running);
    let pause: Vec<u16> = "Pausa\0".encode_utf16().collect();
    let resume: Vec<u16> = "Riprendi\0".encode_utf16().collect();
    let exit: Vec<u16> = "Esci\0".encode_utf16().collect();
    unsafe {
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_PAUSE,
            windows::core::PCWSTR(pause.as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_RESUME,
            windows::core::PCWSTR(resume.as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_EXIT,
            windows::core::PCWSTR(exit.as_ptr()),
        );
        let disabled = if active { MENU_RESUME } else { MENU_PAUSE };
        let _ = EnableMenuItem(menu, disabled as u32, MF_BYCOMMAND | MF_GRAYED);
        let enabled = if active { MENU_PAUSE } else { MENU_RESUME };
        let _ = EnableMenuItem(menu, enabled as u32, MF_BYCOMMAND | MF_ENABLED);
    }
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_ok() {
        let _ = unsafe { SetForegroundWindow(hwnd) };
        let selected =
            unsafe { TrackPopupMenu(menu, TPM_RETURNCMD, point.x, point.y, None, hwnd, None) };
        let _ = unsafe {
            windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                Some(hwnd),
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
            )
        };
        match selected.0 as usize {
            MENU_PAUSE => pause_monitor(),
            MENU_RESUME => resume_monitor(),
            MENU_EXIT => exit_application(),
            _ => {}
        }
    }
    let _ = unsafe { DestroyMenu(menu) };
}

fn pause_monitor() {
    let (active, hwnd) = with_runtime(|runtime| {
        let active = runtime.monitor.pause();
        if active {
            runtime.pending_delivery = None;
            let _ = runtime.session.cancel();
        }
        (active, runtime.overlay_hwnd)
    });
    if !active {
        return;
    }
    PREVIEW_TIMER.with(|timer| timer.borrow().stop());
    DELIVERY_TIMER.with(|timer| timer.borrow().stop());
    with_runtime(|runtime| runtime.timer_active = false);
    unhook();
    hide_overlay(hwnd);
    update_tray();
}

fn resume_monitor() {
    if with_runtime(|runtime| runtime.monitor != MonitorState::Paused) {
        return;
    }
    match initialize_native_and_hooks() {
        Ok(()) => {
            with_runtime(|runtime| {
                let _ = runtime.monitor.resume();
            });
            update_tray();
        }
        Err(error) => eprintln!("[resume] monitor remains paused: {error}"),
    }
}

fn exit_application() {
    pause_monitor();
    with_runtime(|runtime| runtime.monitor.exit());
    remove_tray();
    let _ = slint::quit_event_loop();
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
                let _ = slint::invoke_from_event_loop(pause_monitor);
                return CallNextHookEx(None, code, wparam, lparam);
            }

            if let Some(swallow) = handle_search_key(vk, key.scanCode, down) {
                return if swallow {
                    LRESULT(1)
                } else {
                    CallNextHookEx(None, code, wparam, lparam)
                };
            }
            if down && vk == VK_SPACE.0 as u32 && start_search() {
                return LRESULT(1);
            }

            if down {
                let handled = if vk == VK_UP.0 as u32 || vk == VK_DOWN.0 as u32 {
                    with_runtime(|runtime| {
                        if !runtime.session.is_visible() {
                            return false;
                        }
                        let delta = if vk == VK_UP.0 as u32 { -1 } else { 1 };
                        let item_count = runtime.visible_indices.len();
                        if let Some(index) = runtime.session.navigate(delta, item_count) {
                            ui::set_current(index);
                            eprintln!("[input] selected catalog entry {index}");
                        }
                        true
                    })
                } else if vk == VK_RETURN.0 as u32 {
                    confirm_selection(false)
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
            // Ctrl remains available to the app; search keystrokes are captured
            // only after Space explicitly activates search.
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

fn handle_search_key(vk: u32, scan_code: u32, down: bool) -> Option<bool> {
    if !with_runtime(|runtime| runtime.session.is_searching()) {
        return None;
    }

    if matches!(vk, 0x11 | 0xA2 | 0xA3) {
        return None;
    }
    if !down {
        return Some(true);
    }

    match vk {
        v if v == VK_UP.0 as u32 || v == VK_DOWN.0 as u32 => {
            with_runtime(|runtime| {
                let delta = if v == VK_UP.0 as u32 { -1 } else { 1 };
                if let Some(index) = runtime
                    .session
                    .navigate(delta, runtime.visible_indices.len())
                {
                    ui::set_current(index);
                }
            });
        }
        v if v == VK_RETURN.0 as u32 => {
            let _ = confirm_selection(true);
        }
        v if v == VK_ESCAPE.0 as u32 => clear_search_or_cancel(),
        v if v == VK_BACK.0 as u32 => change_search_query(|query| {
            query.pop();
        }),
        v if v == VK_SPACE.0 as u32 => change_search_query(|query| query.push(' ')),
        _ => {
            if let Some(text) = translate_search_key(vk, scan_code) {
                change_search_query(|query| query.push_str(&text));
            }
        }
    }
    Some(true)
}

fn start_search() -> bool {
    let started = with_runtime(|runtime| {
        if !runtime.session.start_search() {
            return None;
        }
        runtime.search_query.clear();
        let profile = runtime.session.profile()?;
        let indices = shortcuts::matching_indices(profile, "");
        runtime.visible_indices = indices.clone();
        Some((profile, indices))
    });
    let Some((profile, indices)) = started else {
        return false;
    };
    ui::set_entries(shortcuts::profile(profile), &indices);
    ui::set_search("", true);
    ui::set_current(0);
    ui::set_status(&format!(
        "{} · search · Enter selects · Esc clears/cancels",
        shortcuts::profile(profile).name
    ));
    true
}

fn change_search_query(change: impl FnOnce(&mut String)) {
    let updated = with_runtime(|runtime| {
        if !runtime.session.is_searching() {
            return None;
        }
        change(&mut runtime.search_query);
        runtime.session.reset_selection();
        let profile = runtime.session.profile()?;
        let query = runtime.search_query.clone();
        let indices = shortcuts::matching_indices(profile, &query);
        runtime.visible_indices = indices.clone();
        Some((profile, query, indices))
    });
    if let Some((profile, query, indices)) = updated {
        ui::set_entries(shortcuts::profile(profile), &indices);
        ui::set_search(&query, true);
        ui::set_current(0);
    }
}

fn clear_search_or_cancel() {
    if !with_runtime(|runtime| runtime.search_query.is_empty()) {
        change_search_query(String::clear);
        return;
    }
    let (action, hwnd) = with_runtime(|runtime| (runtime.session.cancel(), runtime.overlay_hwnd));
    dispatch(action, hwnd);
}

fn confirm_selection(search_only: bool) -> bool {
    let (action, hwnd) = with_runtime(|runtime| {
        if search_only && runtime.visible_indices.is_empty() {
            return (None, runtime.overlay_hwnd);
        }
        let target_exists = runtime
            .session
            .destination()
            .is_some_and(|target| unsafe { IsWindow(Some(HWND(target.0 as *mut _))).as_bool() });
        let action = runtime
            .session
            .confirm(window_id(unsafe { GetForegroundWindow() }), target_exists)
            .map(|action| match action {
                Action::Confirm {
                    destination,
                    profile,
                    selected,
                } => match catalog_index(&runtime.visible_indices, selected) {
                    Some(selected) => Action::Confirm {
                        destination,
                        profile,
                        selected,
                    },
                    None => Action::Hide,
                },
                action => action,
            });
        (action, runtime.overlay_hwnd)
    });
    dispatch(action, hwnd);
    action.is_some() || search_only
}

fn translate_search_key(vk: u32, scan_code: u32) -> Option<String> {
    let destination = with_runtime(|runtime| runtime.session.destination())?;
    let thread_id = unsafe { GetWindowThreadProcessId(HWND(destination.0 as *mut _), None) };
    let layout = unsafe { GetKeyboardLayout(thread_id) };
    let mut state = [0u8; 256];
    unsafe { GetKeyboardState(&mut state) }.ok()?;
    for modifier in [
        VK_CONTROL.0,
        VK_SHIFT.0,
        0x12, // VK_MENU
        0xA2, // VK_LCONTROL
        0xA3, // VK_RCONTROL
        0xA0, // VK_LSHIFT
        0xA1, // VK_RSHIFT
        0xA4, // VK_LMENU
        0xA5, // VK_RMENU
    ] {
        if unsafe { GetAsyncKeyState(modifier as i32) } as u16 & 0x8000 != 0 {
            state[modifier as usize] |= 0x80;
        } else {
            state[modifier as usize] &= 0x7f;
        }
    }
    let mut output = [0u16; 8];
    // Keep dead-key state from leaking into the foreground app after captured input.
    let count = unsafe {
        ToUnicodeEx(
            vk,
            scan_code,
            &state,
            &mut output,
            TO_UNICODE_NO_STATE_CHANGE,
            Some(layout),
        )
    };
    (count > 0).then(|| {
        String::from_utf16_lossy(&output[..(count as usize).min(output.len())])
            .chars()
            .filter(|character| !character.is_control())
            .collect::<String>()
            .to_lowercase()
    })
}

fn catalog_index(visible_indices: &[usize], selected: usize) -> Option<usize> {
    visible_indices.get(selected).copied()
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
            let indices: Vec<_> = (0..selected_profile.shortcuts.len()).collect();
            with_runtime(|runtime| {
                runtime.search_query.clear();
                runtime.visible_indices = indices.clone();
            });
            ui::set_entries(selected_profile, &indices);
            ui::set_search("", false);
            ui::set_current(0);
            ui::set_status(&format!(
                "{} · Space to search · release Ctrl to cancel",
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

    #[test]
    fn filtered_selection_maps_back_to_its_profile_index() {
        assert_eq!(catalog_index(&[0, 3, 4], 1), Some(3));
        assert_eq!(catalog_index(&[0, 3, 4], 3), None);
    }
}
