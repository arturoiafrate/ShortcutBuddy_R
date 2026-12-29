use super::*;

pub(super) struct ScriptNotification {
    hwnd: Option<HWND>,
    text: String,
    detail: Option<(String, String)>,
    cancel_job: Option<Arc<AtomicBool>>,
    dpi: u32,
}

pub(super) struct NotificationViewerState {
    #[cfg(debug_assertions)]
    heading: String,
    body: String,
    cancel_job: Option<Arc<AtomicBool>>,
}
thread_local! {
    pub(super) static SCRIPT_NOTIFICATION: RefCell<Option<ScriptNotification>> = const { RefCell::new(None) };
    pub(super) static SCRIPT_NOTIFICATION_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    pub(super) static NOTIFICATION_PRESSED: Cell<bool> = const { Cell::new(false) };
    pub(super) static NOTIFICATION_VIEWER_STATE: RefCell<Option<NotificationViewerState>> =
        const { RefCell::new(None) };
}

pub(super) fn notification_origin(work: RECT, width: i32, height: i32) -> POINT {
    POINT {
        x: work
            .right
            .saturating_sub(width)
            .saturating_sub(16)
            .max(work.left),
        y: work
            .bottom
            .saturating_sub(height)
            .saturating_sub(16)
            .max(work.top),
    }
}

pub(super) const SCRIPT_NOTIFICATION_WIDTH: i32 = 340;
pub(super) const SCRIPT_NOTIFICATION_HEIGHT: i32 = 112;

pub(super) fn notification_pixels(value: i32, dpi: u32) -> i32 {
    ((i64::from(value) * i64::from(dpi)) / 96).clamp(1, i64::from(i32::MAX)) as i32
}

pub(super) fn theme_colorref(rgb: [u8; 3]) -> COLORREF {
    COLORREF(u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16))
}

pub(super) fn mix_theme_color(base: [u8; 3], other: [u8; 3], factor: f32) -> [u8; 3] {
    let factor = factor.clamp(0.0, 1.0);
    let mix = |left: u8, right: u8| {
        (f32::from(left) * factor + f32::from(right) * (1.0 - factor)).round() as u8
    };
    [
        mix(base[0], other[0]),
        mix(base[1], other[1]),
        mix(base[2], other[2]),
    ]
}

pub(super) fn validate_notification_text(text: &str) -> Result<(), ()> {
    if text.trim().is_empty() || text.chars().count() > 250 || text.chars().any(char::is_control) {
        return Err(());
    }
    Ok(())
}

pub(super) fn refresh_script_notification_theme() {
    SCRIPT_NOTIFICATION.with(|slot| {
        if let Some(notification) = slot.borrow().as_ref()
            && !notification.text.is_empty()
            && let Some(hwnd) = notification.hwnd
            && unsafe { IsWindow(Some(hwnd)) }.as_bool()
        {
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, true);
            }
        }
    });
}

unsafe extern "system" fn script_notification_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            NOTIFICATION_PRESSED.set(true);
            unsafe {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if NOTIFICATION_PRESSED.replace(false) {
                unsafe {
                    let _ = ReleaseCapture();
                }
                let _ = slint::invoke_from_event_loop(activate_script_notification);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            NOTIFICATION_PRESSED.set(false);
            SCRIPT_NOTIFICATION.with(|slot| {
                let same_window = slot
                    .borrow()
                    .as_ref()
                    .is_some_and(|notification| notification.hwnd == Some(hwnd));
                if same_window {
                    slot.borrow_mut().take();
                }
            });
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        WM_PAINT => {
            let content = SCRIPT_NOTIFICATION.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .filter(|notification| notification.hwnd == Some(hwnd))
                    .map(|notification| (notification.text.clone(), notification.dpi))
            });
            let mut paint = PAINTSTRUCT::default();
            let dc = unsafe { BeginPaint(hwnd, &mut paint) };
            if dc.0.is_null() {
                return LRESULT(0);
            }
            let mut area = RECT::default();
            if unsafe { GetClientRect(hwnd, &mut area) }.is_ok() {
                let (dark, accent) = ui::current_theme_palette();
                let background_rgb = if dark {
                    [0x11, 0x14, 0x1d]
                } else {
                    [0xf1, 0xf4, 0xfa]
                };
                let body_rgb = if dark {
                    [0xf0, 0xf2, 0xf8]
                } else {
                    [0x1e, 0x29, 0x3b]
                };
                let accent_text = if dark {
                    mix_theme_color(accent, [0xff, 0xff, 0xff], 0.66)
                } else {
                    mix_theme_color(accent, [0x00, 0x00, 0x00], 0.72)
                };
                let background = unsafe { CreateSolidBrush(theme_colorref(background_rgb)) };
                let accent_brush = unsafe { CreateSolidBrush(theme_colorref(accent_text)) };
                if !background.0.is_null() {
                    unsafe {
                        FillRect(dc, &area, background);
                        let _ = DeleteObject(HGDIOBJ(background.0));
                    }
                }
                if !accent_brush.0.is_null() {
                    let stripe = RECT {
                        right: notification_pixels(3, content.as_ref().map_or(96, |(_, dpi)| *dpi)),
                        ..area
                    };
                    unsafe {
                        FillRect(dc, &stripe, accent_brush);
                        let _ = DeleteObject(HGDIOBJ(accent_brush.0));
                    }
                }
                if let Some((text, dpi)) = content {
                    let font = unsafe {
                        CreateFontW(
                            -notification_pixels(16, dpi),
                            0,
                            0,
                            0,
                            400,
                            0,
                            0,
                            0,
                            DEFAULT_CHARSET,
                            OUT_DEFAULT_PRECIS,
                            CLIP_DEFAULT_PRECIS,
                            CLEARTYPE_QUALITY,
                            DEFAULT_PITCH.0 as u32,
                            windows::core::w!("Segoe UI"),
                        )
                    };
                    let previous_font = if font.0.is_null() {
                        None
                    } else {
                        Some(unsafe { SelectObject(dc, HGDIOBJ(font.0)) })
                    };
                    unsafe {
                        SetBkMode(dc, TRANSPARENT);
                        SetTextColor(dc, theme_colorref(accent_text));
                    }
                    let left = notification_pixels(16, dpi);
                    let mut title_area = RECT {
                        left,
                        top: notification_pixels(10, dpi),
                        right: area.right - left,
                        bottom: notification_pixels(36, dpi),
                    };
                    let mut title: Vec<u16> =
                        crate::lang::t("Notifica script").encode_utf16().collect();
                    unsafe {
                        DrawTextW(dc, &mut title, &mut title_area, DT_NOPREFIX | DT_SINGLELINE);
                        SetTextColor(dc, theme_colorref(body_rgb));
                    }
                    let mut message_area = RECT {
                        left,
                        top: notification_pixels(38, dpi),
                        right: area.right - left,
                        bottom: area.bottom - notification_pixels(28, dpi),
                    };
                    let mut body: Vec<u16> = text.encode_utf16().collect();
                    unsafe {
                        DrawTextW(
                            dc,
                            &mut body,
                            &mut message_area,
                            DT_NOPREFIX | DT_WORDBREAK | DT_END_ELLIPSIS,
                        );
                        if let Some(previous_font) = previous_font {
                            SelectObject(dc, previous_font);
                            let _ = DeleteObject(HGDIOBJ(font.0));
                        }
                    }
                    let hint_font = unsafe {
                        CreateFontW(
                            -notification_pixels(11, dpi),
                            0,
                            0,
                            0,
                            400,
                            0,
                            0,
                            0,
                            DEFAULT_CHARSET,
                            OUT_DEFAULT_PRECIS,
                            CLIP_DEFAULT_PRECIS,
                            CLEARTYPE_QUALITY,
                            DEFAULT_PITCH.0 as u32,
                            windows::core::w!("Segoe UI"),
                        )
                    };
                    let previous_hint_font = if hint_font.0.is_null() {
                        None
                    } else {
                        Some(unsafe { SelectObject(dc, HGDIOBJ(hint_font.0)) })
                    };
                    unsafe {
                        SetTextColor(dc, theme_colorref(accent_text));
                    }
                    let mut hint_area = RECT {
                        left,
                        top: area.bottom - notification_pixels(24, dpi),
                        right: area.right - left,
                        bottom: area.bottom - notification_pixels(8, dpi),
                    };
                    let mut hint: Vec<u16> =
                        crate::lang::t("Clic per aprire").encode_utf16().collect();
                    unsafe {
                        DrawTextW(
                            dc,
                            &mut hint,
                            &mut hint_area,
                            DT_NOPREFIX | DT_SINGLELINE | DT_RIGHT,
                        );
                        if let Some(previous_hint_font) = previous_hint_font {
                            SelectObject(dc, previous_hint_font);
                            let _ = DeleteObject(HGDIOBJ(hint_font.0));
                        }
                    }
                }
            }
            unsafe {
                let _ = EndPaint(hwnd, &paint);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

pub(super) fn hide_script_notification() {
    SCRIPT_NOTIFICATION_TIMER.with(|timer| timer.borrow().stop());
    SCRIPT_NOTIFICATION.with(|slot| {
        if let Some(notification) = slot.borrow_mut().as_mut() {
            notification.text.clear();
            if let Some(hwnd) = notification.hwnd {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
        }
    });
}

pub(super) fn hide_script_notification_if_text(expected: &str) {
    let matches = SCRIPT_NOTIFICATION.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|notification| notification.text == expected)
    });
    if matches {
        hide_script_notification();
    }
}

pub(super) fn show_script_notification(text: &str) -> Result<(), ()> {
    show_script_notification_with_detail(text, None, None)
}

pub(super) fn show_detailed_script_notification(
    summary: &str,
    heading: &str,
    body: &str,
) -> Result<(), ()> {
    show_script_notification_with_detail(summary, Some((heading.to_owned(), body.to_owned())), None)
}

pub(super) fn show_background_progress_notification(
    summary: &str,
    heading: &str,
    body: &str,
    cancel_job: Arc<AtomicBool>,
) -> Result<(), ()> {
    show_script_notification_with_detail(
        summary,
        Some((heading.to_owned(), body.to_owned())),
        Some(cancel_job),
    )
}

pub(super) fn show_script_notification_with_detail(
    text: &str,
    detail: Option<(String, String)>,
    cancel_job: Option<Arc<AtomicBool>>,
) -> Result<(), ()> {
    if ui::is_headless() {
        SCRIPT_NOTIFICATION.with(|slot| {
            *slot.borrow_mut() = Some(ScriptNotification {
                hwnd: None,
                text: text.to_owned(),
                detail,
                cancel_job,
                dpi: 96,
            });
        });
        return Ok(());
    }
    let result = (|| {
        let foreground = unsafe { GetForegroundWindow() };
        let monitor = unsafe { MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if monitor.0.is_null() || !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return Err(());
        }
        let mut dpi_x = 96;
        let mut dpi_y = 96;
        let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let dpi = dpi_x.max(96);
        let width = notification_pixels(SCRIPT_NOTIFICATION_WIDTH, dpi).min(
            (info.rcWork.right - info.rcWork.left)
                .saturating_sub(32)
                .max(1),
        );
        let height = notification_pixels(SCRIPT_NOTIFICATION_HEIGHT, dpi).min(
            (info.rcWork.bottom - info.rcWork.top)
                .saturating_sub(32)
                .max(1),
        );
        let position = notification_origin(info.rcWork, width, height);
        let hwnd = SCRIPT_NOTIFICATION.with(|slot| {
            let mut slot = slot.borrow_mut();
            if let Some(notification) = slot.as_mut()
                && let Some(existing) = notification.hwnd
                && unsafe { IsWindow(Some(existing)) }.as_bool()
            {
                notification.text = text.to_owned();
                notification.detail = detail;
                notification.cancel_job = cancel_job;
                notification.dpi = dpi;
                return Ok(existing);
            }
            slot.take();
            let instance = unsafe { GetModuleHandleW(None) }.map_err(|_| ())?;
            let class_name = windows::core::w!("ShortcutBuddyScriptNotification");
            let class = WNDCLASSW {
                lpfnWndProc: Some(script_notification_window_proc),
                hInstance: HINSTANCE(instance.0),
                lpszClassName: class_name,
                ..Default::default()
            };
            if unsafe { windows::Win32::UI::WindowsAndMessaging::RegisterClassW(&class) } == 0
                && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
            {
                return Err(());
            }
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                    class_name,
                    windows::core::w!("ShortcutBuddy"),
                    WS_POPUP,
                    position.x,
                    position.y,
                    width,
                    height,
                    None,
                    None,
                    Some(HINSTANCE(instance.0)),
                    None,
                )
            }
            .map_err(|_| ())?;
            *slot = Some(ScriptNotification {
                hwnd: Some(hwnd),
                text: text.to_owned(),
                detail: detail.clone(),
                cancel_job: cancel_job.clone(),
                dpi,
            });
            Ok::<HWND, ()>(hwnd)
        })?;
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                position.x,
                position.y,
                width,
                height,
                SWP_NOACTIVATE,
            )
            .map_err(|_| ())?;
            let corner = notification_pixels(18, dpi).min(width).min(height);
            let region = CreateRoundRectRgn(0, 0, width, height, corner, corner);
            if region.0.is_null() {
                return Err(());
            }
            if SetWindowRgn(hwnd, Some(region), true) == 0 {
                let _ = DeleteObject(HGDIOBJ(region.0));
                return Err(());
            }
            let _ = InvalidateRect(Some(hwnd), None, true);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            if GetForegroundWindow() == hwnd {
                if !foreground.0.is_null() {
                    let _ = SetForegroundWindow(foreground);
                }
                return Err(());
            }
        }
        SCRIPT_NOTIFICATION_TIMER.with(|timer| {
            timer.borrow().start(
                slint::TimerMode::SingleShot,
                Duration::from_secs(5),
                hide_script_notification,
            );
        });
        Ok(())
    })();
    if result.is_err() {
        hide_script_notification();
    }
    result
}

pub(super) fn activate_script_notification() {
    SCRIPT_NOTIFICATION_TIMER.with(|timer| timer.borrow().stop());
    let detail = SCRIPT_NOTIFICATION.with(|slot| {
        let mut slot = slot.borrow_mut();
        let notification = slot.as_mut()?;
        if notification.text.trim().is_empty() {
            return None;
        }
        let text = std::mem::take(&mut notification.text);
        if let Some(hwnd) = notification.hwnd {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        let detail = notification
            .detail
            .take()
            .unwrap_or_else(|| (crate::lang::t("Notifica").to_owned(), text));
        Some((detail, notification.cancel_job.take()))
    });
    let Some(((heading, body), cancel_job)) = detail else {
        return;
    };
    open_notification_viewer_with_cancel(&heading, &body, cancel_job);
}

pub(super) fn open_notification_viewer(heading: &str, body: &str) {
    open_notification_viewer_with_cancel(heading, body, None);
}

pub(super) fn open_notification_viewer_with_cancel(
    heading: &str,
    body: &str,
    cancel_job: Option<Arc<AtomicBool>>,
) {
    let can_cancel = cancel_job.is_some();
    NOTIFICATION_VIEWER_STATE.with(|slot| {
        *slot.borrow_mut() = Some(NotificationViewerState {
            #[cfg(debug_assertions)]
            heading: heading.to_owned(),
            body: body.to_owned(),
            cancel_job,
        });
    });
    if ui::is_headless() {
        return;
    }
    let previous = unsafe { GetForegroundWindow() };
    if ui::show_notification_viewer(heading, body, can_cancel) {
        present_notification_viewer(previous);
    } else {
        close_notification_viewer();
    }
}

pub(super) fn present_notification_viewer(previous: HWND) {
    let Some(raw) = ui::notification_viewer_hwnd() else {
        return;
    };
    let hwnd = HWND(raw as *mut _);
    let monitor = unsafe { MonitorFromWindow(previous, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if monitor.0.is_null() || !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return;
    }
    let mut dpi_x = 96;
    let mut dpi_y = 96;
    let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    let dpi = dpi_x.max(96);
    let work = info.rcWork;
    let width =
        notification_pixels(560, dpi).min((work.right - work.left).saturating_sub(32).max(1));
    let height =
        notification_pixels(380, dpi).min((work.bottom - work.top).saturating_sub(32).max(1));
    let x = work.left + ((work.right - work.left) - width) / 2;
    let y = work.top + ((work.bottom - work.top) - height) / 2;
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_ex =
            (ex & !(WS_EX_APPWINDOW.0 as isize)) | (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
        if GetForegroundWindow() == hwnd && !previous.0.is_null() {
            let _ = SetForegroundWindow(previous);
        }
    }
}

pub(super) fn copy_notification_viewer() {
    let body = NOTIFICATION_VIEWER_STATE
        .with(|slot| slot.borrow().as_ref().map(|state| state.body.clone()));
    if let Some(body) = body {
        let _ = app_clipboard_write(&body);
    }
}

pub(super) fn close_notification_viewer() {
    NOTIFICATION_VIEWER_STATE.with(|slot| {
        slot.borrow_mut().take();
    });
    ui::hide_notification_viewer();
}

pub(super) fn cancel_notification_viewer_job() {
    let cancel_job = NOTIFICATION_VIEWER_STATE
        .with(|slot| slot.borrow_mut().take().and_then(|state| state.cancel_job));
    let Some(token) = cancel_job else {
        close_notification_viewer();
        return;
    };
    with_runtime(|runtime| {
        runtime
            .background_jobs
            .retain(|job| !Arc::ptr_eq(&job.cancel, &token));
    });
    token.store(true, Ordering::Relaxed);
    ui::hide_notification_viewer();
    let _ = show_script_notification(crate::lang::t("Script in background annullato."));
}

#[cfg(debug_assertions)]
pub(super) fn current_notification_viewer_can_cancel() -> bool {
    NOTIFICATION_VIEWER_STATE.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|state| state.cancel_job.is_some())
    })
}

#[cfg(debug_assertions)]
pub(super) fn current_script_notification() -> Option<String> {
    SCRIPT_NOTIFICATION.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|notification| !notification.text.is_empty())
            .map(|notification| notification.text.clone())
    })
}

#[cfg(debug_assertions)]
pub(super) fn current_notification_viewer() -> Option<(String, String)> {
    NOTIFICATION_VIEWER_STATE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|state| (state.heading.clone(), state.body.clone()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_theme_colors_mix_toward_white_or_black() {
        assert_eq!(
            mix_theme_color([0x00, 0x80, 0xff], [0xff, 0xff, 0xff], 0.5),
            [128, 192, 255]
        );
        assert_eq!(theme_colorref([0x11, 0x14, 0x1d]).0, 0x001d1411);
    }

    #[test]
    fn notification_origin_handles_negative_and_small_work_areas() {
        assert_eq!(notification_pixels(SCRIPT_NOTIFICATION_WIDTH, 144), 510);
        assert_eq!(notification_pixels(SCRIPT_NOTIFICATION_HEIGHT, 144), 168);
        let negative = RECT {
            left: -1920,
            top: 40,
            right: 0,
            bottom: 1040,
        };
        let position = notification_origin(negative, 410, 164);
        assert_eq!((position.x, position.y), (-426, 860));

        let small = RECT {
            left: 100,
            top: 200,
            right: 400,
            bottom: 300,
        };
        let position = notification_origin(small, 410, 164);
        assert_eq!((position.x, position.y), (100, 200));
    }

    #[test]
    fn script_notification_text_validation_keeps_legacy_limits() {
        assert!(validate_notification_text("hello").is_ok());
        assert!(validate_notification_text(&"a".repeat(250)).is_ok());
        assert!(validate_notification_text(&"a".repeat(251)).is_err());
        assert!(validate_notification_text("   ").is_err());
        assert!(validate_notification_text("line\nbreak").is_err());
    }
}
