use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use raw_window_handle::HasWindowHandle;
use slint::{ComponentHandle, ModelRc, VecModel};

static HEADLESS: AtomicBool = AtomicBool::new(false);
static TUTORIAL_PREV_MAXIMIZED: AtomicBool = AtomicBool::new(false);
static TUTORIAL_MAXIMIZED_SAVED: AtomicBool = AtomicBool::new(false);

#[cfg(debug_assertions)]
pub(crate) fn set_headless(enabled: bool) {
    HEADLESS.store(enabled, Ordering::Relaxed);
}

pub(crate) fn is_headless() -> bool {
    HEADLESS.load(Ordering::Relaxed)
}

thread_local! {
    static OVERLAY: RefCell<Option<slint::Weak<ShortcutOverlay>>> =
        const { RefCell::new(None) };
    static SPLASH: RefCell<Option<SplashScreen>> = const { RefCell::new(None) };
    static HISTORY: RefCell<Option<ClipboardHistory>> =
        const { RefCell::new(None) };
    static SNIPPET_FOCUS_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static CATALOG_EDITOR: RefCell<Option<CatalogEditor>> =
        const { RefCell::new(None) };
    static SETTINGS: RefCell<Option<SettingsWindow>> =
        const { RefCell::new(None) };
    static BUDDYBAR: RefCell<Option<BuddybarWindow>> = const { RefCell::new(None) };
    static PICKER_PROMPT: RefCell<Option<WindowPickerPrompt>> =
        const { RefCell::new(None) };
    static NOTIFICATION_VIEWER: RefCell<Option<NotificationViewer>> =
        const { RefCell::new(None) };
    static TRAY_MENU: RefCell<Option<TrayMenu>> = const { RefCell::new(None) };
    static ICON_CACHE: RefCell<HashMap<(i64, i64), slint::Image>> =
        RefCell::new(HashMap::new());
    static DRAFT_ICON_CACHE: RefCell<Option<(u64, slint::Image)>> =
        const { RefCell::new(None) };
    static PREVIEW_IMAGE_CACHE: RefCell<Option<(i64, slint::Image)>> = const { RefCell::new(None) };
    static THEME_PALETTE: RefCell<(bool, [u8; 3])> =
        const { RefCell::new((true, [0x77, 0x8a, 0xfa])) };
}

#[cfg(debug_assertions)]
pub(crate) fn preview_image(
    entry_id: i64,
    load_png: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<slint::Image> {
    if let Some((cached_id, image)) = PREVIEW_IMAGE_CACHE.with(|cache| cache.borrow().clone())
        && cached_id == entry_id
    {
        return Some(image);
    }
    forget_preview_image();
    let png = load_png()?;
    let image = preview_image_from_png(&png)?;
    PREVIEW_IMAGE_CACHE.with(|cache| *cache.borrow_mut() = Some((entry_id, image.clone())));
    Some(image)
}

pub(crate) fn cached_preview_image(entry_id: i64) -> Option<slint::Image> {
    PREVIEW_IMAGE_CACHE.with(|cache| {
        cache
            .borrow()
            .as_ref()
            .filter(|(cached_id, _)| *cached_id == entry_id)
            .map(|(_, image)| image.clone())
    })
}

pub(crate) fn cache_preview_image(
    entry_id: i64,
    rgba: Vec<u8>,
    width: u32,
    height: u32,
) -> Option<slint::Image> {
    if rgba.len() != width as usize * height as usize * 4 {
        return None;
    }
    let buffer =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, width, height);
    let image = slint::Image::from_rgba8(buffer);
    PREVIEW_IMAGE_CACHE.with(|cache| *cache.borrow_mut() = Some((entry_id, image.clone())));
    Some(image)
}

pub(crate) fn forget_preview_image() {
    PREVIEW_IMAGE_CACHE.with(|cache| *cache.borrow_mut() = None);
}

fn slint_image_from_png(png: &[u8]) -> Option<slint::Image> {
    let (rgba, width, height) = crate::icons::decode_icon_png(png).ok()?;
    let buffer =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, width, height);
    Some(slint::Image::from_rgba8(buffer))
}

#[cfg(debug_assertions)]
pub(crate) fn preview_image_from_png(png: &[u8]) -> Option<slint::Image> {
    let rgba = crate::images::decode_png_rgba(png)?;
    let (width, height) = rgba.dimensions();
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        rgba.as_raw(),
        width,
        height,
    );
    Some(slint::Image::from_rgba8(buffer))
}

pub(crate) fn profile_icon_image(
    profile_id: i64,
    revision: i64,
    load_png: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<slint::Image> {
    if let Some(image) =
        ICON_CACHE.with(|cache| cache.borrow().get(&(profile_id, revision)).cloned())
    {
        return Some(image);
    }
    let png = load_png()?;
    let image = slint_image_from_png(&png)?;
    ICON_CACHE.with(|cache| {
        cache
            .borrow_mut()
            .insert((profile_id, revision), image.clone());
    });
    Some(image)
}

pub(crate) fn draft_icon_image(png: &[u8]) -> Option<slint::Image> {
    let mut hasher = DefaultHasher::new();
    png.hash(&mut hasher);
    let key = hasher.finish();
    if let Some((cached_key, image)) = DRAFT_ICON_CACHE.with(|cache| cache.borrow().clone())
        && cached_key == key
    {
        return Some(image);
    }
    let image = slint_image_from_png(png)?;
    DRAFT_ICON_CACHE.with(|cache| *cache.borrow_mut() = Some((key, image.clone())));
    Some(image)
}

pub(crate) fn forget_profile_icon(profile_id: i64) {
    ICON_CACHE.with(|cache| {
        cache
            .borrow_mut()
            .retain(|(cached_id, _), _| *cached_id != profile_id);
    });
}

slint::include_modules!();

pub(crate) struct SettingsView {
    pub(crate) tab: i32,
    pub(crate) error_text: String,
    pub(crate) hold_delay: u32,
    pub(crate) hold_delay_text: String,
    pub(crate) overlay_scale: u32,
    pub(crate) overlay_scale_text: String,
    pub(crate) animations_mode: i32,
    pub(crate) theme_mode: i32,
    pub(crate) accent_mode: i32,
    pub(crate) language_mode: i32,
    pub(crate) capture_enabled: bool,
    pub(crate) capture_images: bool,
    pub(crate) retention_days: u32,
    pub(crate) retention_text: String,
    pub(crate) max_entries: u32,
    pub(crate) max_entries_text: String,
    pub(crate) max_history_mib: u32,
    pub(crate) max_history_text: String,
    pub(crate) history_summary: String,
    pub(crate) pause_keys: Vec<String>,
    pub(crate) history_keys: Vec<String>,
    pub(crate) capture_keys: Vec<String>,
    pub(crate) buddybar_keys: Vec<String>,
    pub(crate) buddybar_enabled: bool,
    pub(crate) buddybar_mode: i32,
    pub(crate) buddybar_search_content: bool,
    pub(crate) buddybar_search_apps: bool,
    pub(crate) buddybar_close_after_execution: bool,
    pub(crate) buddybar_shell_enabled: bool,
    pub(crate) buddybar_shell_terminal: i32,
    pub(crate) buddybar_shell_inline_prefix: String,
    pub(crate) buddybar_shell_terminal_prefix: String,
    pub(crate) buddybar_scripts_enabled: bool,
    pub(crate) buddybar_script_prefix: String,
    pub(crate) buddybar_scripts: Vec<(String, String, i32, String)>,
    pub(crate) buddybar_ai_enabled: bool,
    pub(crate) buddybar_ai_prefix: String,
    pub(crate) buddybar_ai_providers: Vec<String>,
    pub(crate) buddybar_ai_provider: i32,
    pub(crate) buddybar_ai_model: String,
    pub(crate) ai_key_label: String,
    pub(crate) ai_api_key_set: bool,
    pub(crate) buddybar_web_search_enabled: bool,
    pub(crate) buddybar_web_search_engines: Vec<String>,
    pub(crate) buddybar_web_search_engine: i32,
    pub(crate) buddybar_web_search_prefix: String,
    pub(crate) buddybar_web_search_quick_prefix: String,
    pub(crate) buddybar_file_search_enabled: bool,
    pub(crate) buddybar_file_search_backends: Vec<String>,
    pub(crate) buddybar_file_search_backend: i32,
    pub(crate) buddybar_file_search_prefix: String,
    pub(crate) file_search_roots: Vec<String>,
    pub(crate) buddybar_kill_enabled: bool,
    pub(crate) buddybar_kill_prefix: String,
    pub(crate) buddybar_ha_enabled: bool,
    pub(crate) buddybar_ha_prefix: String,
    pub(crate) buddybar_ha_url_internal: String,
    pub(crate) buddybar_ha_url_external: String,
    pub(crate) buddybar_ha_token_set: bool,
    pub(crate) buddybar_ha_keep_open: bool,
    pub(crate) buddybar_ha_test_status: String,
    pub(crate) buddybar_ha_test_error: bool,
    pub(crate) expansion_date_format: String,
    pub(crate) expansion_time_format: String,
    pub(crate) expansion_enabled: bool,
    pub(crate) expansions: Vec<(String, String)>,
    pub(crate) expansion_editor_open: bool,
    pub(crate) expansion_editor_name: String,
    pub(crate) expansion_editor_content: String,
    pub(crate) expansion_delete_open: bool,
    pub(crate) script_editor_open: bool,
    pub(crate) script_editor_name: String,
    pub(crate) script_editor_description: String,
    pub(crate) script_editor_source: String,
    pub(crate) script_editor_language: i32,
    pub(crate) script_editor_alias: String,
    pub(crate) script_delete_open: bool,
    pub(crate) script_alias_editor_open: bool,
    pub(crate) script_alias_editor_name: String,
    pub(crate) script_alias_editor_value: String,
    pub(crate) script_alias_editor_error: String,
    pub(crate) shortcut_exclusions: Vec<String>,
    pub(crate) clipboard_exclusions: Vec<String>,
    pub(crate) shortcut_exclusion_draft: String,
    pub(crate) clipboard_exclusion_draft: String,
    pub(crate) shortcut_exclusion_error: String,
    pub(crate) clipboard_exclusion_error: String,
    pub(crate) recording: i32,
    pub(crate) capture_tokens: Vec<String>,
    pub(crate) feedback_action: i32,
    pub(crate) feedback_text: String,
    pub(crate) feedback_error: bool,
    pub(crate) limit_open: bool,
    pub(crate) limit_title: String,
    pub(crate) limit_summary: String,
    pub(crate) limit_value: String,
    pub(crate) limit_removed: String,
    pub(crate) limit_freed: String,
    pub(crate) limit_warning: String,
    pub(crate) limit_confirm_label: String,
    pub(crate) version: String,
    pub(crate) data_dir: String,
    pub(crate) auto_update_check: bool,
    pub(crate) update_status: String,
    pub(crate) update_available: bool,
    pub(crate) update_checking: bool,
    pub(crate) transfer_status: String,
    pub(crate) transfer_status_error: bool,
    pub(crate) tutorial_open: bool,
}

pub(crate) struct BuddybarRowView {
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) target: i32,
    pub(crate) kind: i32,
    pub(crate) section: String,
    pub(crate) section_start: bool,
    pub(crate) icon: Option<slint::Image>,
    pub(crate) glyph: String,
}

pub(crate) struct SnippetPickRowView {
    pub(crate) title: String,
    pub(crate) detail: String,
}

#[derive(Default)]
pub(crate) struct BuddybarShellView {
    pub(crate) request: bool,
    pub(crate) inline: bool,
    pub(crate) listing: bool,
    pub(crate) completion: String,
    pub(crate) running: bool,
    pub(crate) message: String,
    pub(crate) feedback: String,
    pub(crate) status: String,
    pub(crate) output: String,
    pub(crate) error: bool,
    pub(crate) consent_name: String,
    pub(crate) consent_folders: Vec<String>,
    pub(crate) consent_error: String,
    pub(crate) consent_powershell: bool,
    pub(crate) snippet_pick_open: bool,
    pub(crate) snippet_pick_query: String,
    pub(crate) snippet_pick_rows: Vec<SnippetPickRowView>,
    pub(crate) snippet_pick_selected: i32,
    pub(crate) dialog_open: bool,
    pub(crate) dialog_kind: i32,
    pub(crate) dialog_prompt: String,
    pub(crate) dialog_input: String,
    pub(crate) dialog_options: Vec<String>,
    pub(crate) dialog_selected: i32,
}

pub(crate) struct CatalogProfileRowView {
    pub(crate) name: String,
    pub(crate) exe: String,
    pub(crate) meta: String,
    pub(crate) initial: String,
    pub(crate) icon: Option<slint::Image>,
    pub(crate) custom: bool,
    pub(crate) selected: bool,
}

pub(crate) struct CatalogShortcutRowView {
    pub(crate) keys: Vec<String>,
    pub(crate) description: String,
    pub(crate) detail: String,
    pub(crate) starred: bool,
    pub(crate) selected: bool,
}

pub(crate) struct CatalogEditorView {
    pub(crate) subtitle: String,
    pub(crate) status: String,
    pub(crate) status_tone: i32,
    pub(crate) profiles: Vec<CatalogProfileRowView>,
    pub(crate) profile_count: String,
    pub(crate) profile_filter: String,
    pub(crate) current_profile: i32,
    pub(crate) profile_name: String,
    pub(crate) profile_exe: String,
    pub(crate) profile_icon: Option<slint::Image>,
    pub(crate) profile_initial: String,
    pub(crate) profile_kind: String,
    pub(crate) profile_custom: bool,
    pub(crate) profile_deletable: bool,
    pub(crate) has_profile: bool,
    pub(crate) shortcut_filter: String,
    pub(crate) shortcut_count: String,
    pub(crate) shortcuts: Vec<CatalogShortcutRowView>,
    pub(crate) has_shortcuts: bool,
    pub(crate) empty_title: String,
    pub(crate) empty_hint: String,
    pub(crate) current_shortcut: i32,
    pub(crate) has_editor: bool,
    pub(crate) editor_title: String,
    pub(crate) editor_save_label: String,
    pub(crate) editor_kind: String,
    pub(crate) editor_custom: bool,
    pub(crate) editor_existing: bool,
    pub(crate) editor_starred: bool,
    pub(crate) editor_uses: String,
    pub(crate) description: String,
    pub(crate) description_error: String,
    pub(crate) keys: String,
    pub(crate) key_tokens: Vec<String>,
    pub(crate) keys_error: String,
    pub(crate) capture_active: bool,
    pub(crate) capture_tokens: Vec<String>,
    pub(crate) capture_hint: String,
    pub(crate) capture_warn: bool,
    pub(crate) has_defaults: bool,
    pub(crate) default_key_tokens: Vec<String>,
    pub(crate) restore_enabled: bool,
    pub(crate) default_hint: String,
    pub(crate) shortcut_selected: bool,
    pub(crate) shortcut_deletable: bool,
    pub(crate) dirty: bool,
    pub(crate) editor_note: String,
    pub(crate) profile_dialog_open: bool,
    pub(crate) profile_dialog_edit: bool,
    pub(crate) profile_dialog_title: String,
    pub(crate) app_name: String,
    pub(crate) display_name: String,
    pub(crate) profile_name_error: String,
    pub(crate) profile_app_error: String,
    pub(crate) profile_icon_draft: Option<slint::Image>,
    pub(crate) profile_icon_initial: String,
    pub(crate) profile_icon_status: String,
    pub(crate) profile_icon_error: String,
    pub(crate) profile_icon_reset_enabled: bool,
    pub(crate) delete_profile_open: bool,
    pub(crate) delete_profile_name: String,
    pub(crate) delete_profile_detail: String,
    pub(crate) delete_shortcut_open: bool,
    pub(crate) delete_shortcut_name: String,
}

pub(crate) struct HistoryView<'a> {
    pub(crate) pinned_entries: &'a [(String, String)],
    pub(crate) entries: &'a [HistoryRow],
    pub(crate) entry_count: usize,
    pub(crate) entry_offset: usize,
    pub(crate) pinned_offset: usize,
    pub(crate) pinned_current: i32,
    pub(crate) entry_current: i32,
    pub(crate) query: &'a str,
    pub(crate) current: usize,
    pub(crate) preview_title: &'a str,
    pub(crate) preview_content: &'a str,
    pub(crate) preview_kind: &'static str,
    pub(crate) preview_monospace: bool,
    pub(crate) preview_image: Option<&'a slint::Image>,
    pub(crate) completion: &'a str,
    pub(crate) search_open: bool,
    pub(crate) search_focused: bool,
    pub(crate) snippet_mode: bool,
    pub(crate) delete_confirmation: bool,
    pub(crate) clear_confirmation: bool,
    pub(crate) delete_title: &'a str,
    pub(crate) quick_primary_label: &'a str,
    pub(crate) quick_status: &'a str,
    pub(crate) quick_status_error: bool,
    pub(crate) quick_menu_open: bool,
    pub(crate) quick_menu_selected: usize,
    pub(crate) quick_actions: &'a [String],
}

pub(crate) struct HistoryRow {
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) tags: Vec<crate::snippets::Tag>,
}

pub(crate) struct HistorySelectionView<'a> {
    pub(crate) clear_confirmation: bool,
    pub(crate) current: usize,
    pub(crate) pinned_current: i32,
    pub(crate) entry_current: i32,
    pub(crate) preview_title: &'a str,
    pub(crate) preview_content: &'a str,
    pub(crate) preview_kind: &'static str,
    pub(crate) preview_monospace: bool,
    pub(crate) preview_image: Option<&'a slint::Image>,
    pub(crate) completion: &'a str,
    pub(crate) search_focused: bool,
    pub(crate) quick_primary_label: &'a str,
    pub(crate) quick_status: &'a str,
    pub(crate) quick_status_error: bool,
    pub(crate) quick_menu_open: bool,
    pub(crate) quick_menu_selected: usize,
    pub(crate) quick_actions: &'a [String],
}

pub(crate) struct Overlay(ShortcutOverlay);

macro_rules! apply_motion_preferences {
    ($component:expr) => {
        $component
            .global::<Motion>()
            .set_enabled(crate::platform::windows::animations_enabled())
    };
}

macro_rules! apply_theme {
    ($component:expr) => {{
        let (dark, [red, green, blue]) = THEME_PALETTE.with(|theme| *theme.borrow());
        let theme = $component.global::<Theme>();
        theme.set_dark(dark);
        theme.set_accent(slint::Color::from_rgb_u8(red, green, blue));
    }};
}

pub(crate) fn theme_is_dark() -> bool {
    THEME_PALETTE.with(|theme| theme.borrow().0)
}

pub(crate) fn current_theme_palette() -> (bool, [u8; 3]) {
    THEME_PALETTE.with(|theme| *theme.borrow())
}

pub(crate) fn set_theme_palette(dark: bool, accent: [u8; 3]) {
    THEME_PALETTE.with(|theme| *theme.borrow_mut() = (dark, accent));
    refresh_theme();
}

fn refresh_theme() {
    OVERLAY.with(|slot| {
        if let Some(component) = slot.borrow().as_ref().and_then(slint::Weak::upgrade) {
            apply_theme!(component);
        }
    });
    SPLASH.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            apply_theme!(component);
        }
    });
    HISTORY.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            apply_theme!(component);
        }
    });
    CATALOG_EDITOR.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            apply_theme!(component);
        }
    });
    SETTINGS.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            apply_theme!(component);
        }
    });
    BUDDYBAR.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            apply_theme!(component);
        }
    });
    PICKER_PROMPT.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            apply_theme!(component);
        }
    });
    NOTIFICATION_VIEWER.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            apply_theme!(component);
        }
    });
    TRAY_MENU.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            apply_theme!(component);
        }
    });
}

pub(crate) fn refresh_motion_preferences() {
    let enabled = crate::platform::windows::animations_enabled();
    OVERLAY.with(|slot| {
        if let Some(component) = slot.borrow().as_ref().and_then(slint::Weak::upgrade) {
            component.global::<Motion>().set_enabled(enabled);
        }
    });
    HISTORY.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            component.global::<Motion>().set_enabled(enabled);
        }
    });
    CATALOG_EDITOR.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            component.global::<Motion>().set_enabled(enabled);
        }
    });
    SETTINGS.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            component.global::<Motion>().set_enabled(enabled);
        }
    });
    PICKER_PROMPT.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            component.global::<Motion>().set_enabled(enabled);
        }
    });
    NOTIFICATION_VIEWER.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            component.global::<Motion>().set_enabled(enabled);
        }
    });
    TRAY_MENU.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            component.global::<Motion>().set_enabled(enabled);
        }
    });
}

fn watch_rounded_window(window: &slint::Window) {
    let handle = window.window_handle();
    if let Ok(handle) = handle.window_handle()
        && let raw_window_handle::RawWindowHandle::Win32(handle) = handle.as_raw()
    {
        crate::platform::windows::apply_rounded_window(handle.hwnd.get());
    }
}

pub(crate) fn show_splash() -> Result<(), slint::PlatformError> {
    let component = SplashScreen::new()?;
    apply_theme!(component);
    component.window().show()?;
    watch_rounded_window(component.window());
    SPLASH.with(|splash| *splash.borrow_mut() = Some(component));
    Ok(())
}

pub(crate) fn hide_splash() {
    SPLASH.with(|splash| {
        if let Some(component) = splash.borrow_mut().take() {
            let _ = component.window().hide();
        }
    });
}

pub(crate) fn splash_hwnd() -> Option<isize> {
    SPLASH.with(|splash| splash.borrow().as_ref().and_then(hwnd_for_splash))
}

fn hwnd_for_splash(component: &SplashScreen) -> Option<isize> {
    let handle = component.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

impl Overlay {
    pub(crate) fn new() -> Result<Self, slint::PlatformError> {
        let component = ShortcutOverlay::new()?;
        apply_motion_preferences!(component);
        apply_theme!(component);
        let profile = crate::shortcuts::profile(crate::shortcuts::ProfileId::Generic);
        set_entries_on(
            &component,
            profile,
            &(0..profile.shortcuts.len()).collect::<Vec<_>>(),
        );
        component.set_current(0);
        component.set_status("waiting for Ctrl…".into());
        component.set_query("".into());
        component.set_searching(false);
        component.set_has_entries(true);
        OVERLAY.with(|overlay| *overlay.borrow_mut() = Some(component.as_weak()));
        Ok(Self(component))
    }

    pub(crate) fn show_to_create_hwnd(&self) -> Result<(), slint::PlatformError> {
        self.0.window().show()
    }
}

pub(crate) fn init_history(
    on_action: impl FnMut(i32, i32, slint::SharedString, slint::SharedString, slint::SharedString)
    + 'static,
    on_quick_action: impl FnMut(i32, i32) + 'static,
) -> Result<(), slint::PlatformError> {
    let component = ClipboardHistory::new()?;
    apply_motion_preferences!(component);
    apply_theme!(component);
    component.on_action(on_action);
    component.on_quick_action(on_quick_action);
    HISTORY.with(|history| *history.borrow_mut() = Some(component));
    Ok(())
}

pub(crate) fn init_catalog_editor(
    on_action: impl FnMut(i32, i32, slint::SharedString, slint::SharedString) + 'static,
    on_close: impl FnMut() -> slint::CloseRequestResponse + 'static,
) -> Result<(), slint::PlatformError> {
    let component = CatalogEditor::new()?;
    apply_motion_preferences!(component);
    apply_theme!(component);
    component.on_action(on_action);
    component.window().on_close_requested(on_close);
    CATALOG_EDITOR.with(|editor| *editor.borrow_mut() = Some(component));
    Ok(())
}

pub(crate) fn set_catalog_editor(view: CatalogEditorView) {
    CATALOG_EDITOR.with(|editor| {
        if let Some(editor) = editor.borrow().as_ref() {
            let string_model = |values: &[String]| {
                ModelRc::from(Rc::new(VecModel::from(
                    values
                        .iter()
                        .map(|value| value.as_str().into())
                        .collect::<Vec<slint::SharedString>>(),
                )))
            };
            editor.set_profiles(ModelRc::from(Rc::new(VecModel::from(
                view.profiles
                    .iter()
                    .map(|row| CatalogProfileRow {
                        name: row.name.as_str().into(),
                        exe: row.exe.as_str().into(),
                        meta: row.meta.as_str().into(),
                        initial: row.initial.as_str().into(),
                        icon: row.icon.clone().unwrap_or_default(),
                        has_icon: row.icon.is_some(),
                        custom: row.custom,
                        selected: row.selected,
                    })
                    .collect::<Vec<_>>(),
            ))));
            editor.set_shortcuts(ModelRc::from(Rc::new(VecModel::from(
                view.shortcuts
                    .iter()
                    .map(|row| CatalogShortcutRow {
                        keys: ModelRc::from(Rc::new(VecModel::from(
                            row.keys
                                .iter()
                                .map(|key| key.as_str().into())
                                .collect::<Vec<slint::SharedString>>(),
                        ))),
                        description: row.description.as_str().into(),
                        detail: row.detail.as_str().into(),
                        starred: row.starred,
                        selected: row.selected,
                    })
                    .collect::<Vec<_>>(),
            ))));
            editor.set_subtitle(view.subtitle.into());
            editor.set_status(view.status.into());
            editor.set_status_tone(view.status_tone);
            editor.set_profile_count(view.profile_count.into());
            editor.set_profile_filter(view.profile_filter.into());
            editor.set_current_profile(view.current_profile);
            editor.set_profile_name(view.profile_name.into());
            editor.set_profile_exe(view.profile_exe.into());
            editor.set_profile_icon(view.profile_icon.clone().unwrap_or_default());
            editor.set_profile_has_icon(view.profile_icon.is_some());
            editor.set_profile_initial(view.profile_initial.into());
            editor.set_profile_kind(view.profile_kind.into());
            editor.set_profile_custom(view.profile_custom);
            editor.set_profile_deletable(view.profile_deletable);
            editor.set_has_profile(view.has_profile);
            editor.set_filter(view.shortcut_filter.into());
            editor.set_shortcut_count(view.shortcut_count.into());
            editor.set_has_shortcuts(view.has_shortcuts);
            editor.set_empty_title(view.empty_title.into());
            editor.set_empty_hint(view.empty_hint.into());
            editor.set_current_shortcut(view.current_shortcut);
            editor.set_has_editor(view.has_editor);
            editor.set_editor_title(view.editor_title.into());
            editor.set_editor_save_label(view.editor_save_label.into());
            editor.set_editor_kind(view.editor_kind.into());
            editor.set_editor_custom(view.editor_custom);
            editor.set_editor_existing(view.editor_existing);
            editor.set_editor_starred(view.editor_starred);
            editor.set_editor_uses(view.editor_uses.into());
            editor.set_app_name(view.app_name.into());
            editor.set_display_name(view.display_name.into());
            editor.set_description(view.description.into());
            editor.set_description_error(view.description_error.into());
            editor.set_keys(view.keys.into());
            editor.set_key_tokens(string_model(&view.key_tokens));
            editor.set_keys_error(view.keys_error.into());
            editor.set_capture_active(view.capture_active);
            editor.set_capture_tokens(string_model(&view.capture_tokens));
            editor.set_capture_hint(view.capture_hint.into());
            editor.set_capture_warn(view.capture_warn);
            editor.set_has_defaults(view.has_defaults);
            editor.set_default_key_tokens(string_model(&view.default_key_tokens));
            editor.set_restore_enabled(view.restore_enabled);
            editor.set_default_hint(view.default_hint.into());
            editor.set_shortcut_selected(view.shortcut_selected);
            editor.set_shortcut_deletable(view.shortcut_deletable);
            editor.set_dirty(view.dirty);
            editor.set_editor_note(view.editor_note.into());
            editor.set_profile_dialog_open(view.profile_dialog_open);
            editor.set_profile_dialog_edit(view.profile_dialog_edit);
            editor.set_profile_dialog_title(view.profile_dialog_title.into());
            editor.set_profile_name_error(view.profile_name_error.into());
            editor.set_profile_app_error(view.profile_app_error.into());
            editor.set_profile_icon_draft(view.profile_icon_draft.clone().unwrap_or_default());
            editor.set_profile_icon_draft_has(view.profile_icon_draft.is_some());
            editor.set_profile_icon_initial(view.profile_icon_initial.into());
            editor.set_profile_icon_status(view.profile_icon_status.into());
            editor.set_profile_icon_error(view.profile_icon_error.into());
            editor.set_profile_icon_reset_enabled(view.profile_icon_reset_enabled);
            editor.set_delete_profile_open(view.delete_profile_open);
            editor.set_delete_profile_name(view.delete_profile_name.into());
            editor.set_delete_profile_detail(view.delete_profile_detail.into());
            editor.set_delete_shortcut_open(view.delete_shortcut_open);
            editor.set_delete_shortcut_name(view.delete_shortcut_name.into());
        }
    });
}

pub(crate) fn init_settings(
    mut on_action: impl FnMut(i32, i32, slint::SharedString, slint::SharedString) + 'static,
    on_save_shell_prefix: impl FnMut(i32, slint::SharedString) -> slint::SharedString + 'static,
    on_save_script_prefix: impl FnMut(slint::SharedString) -> slint::SharedString + 'static,
    on_text_action: impl FnMut(slint::SharedString, slint::SharedString) -> slint::SharedString
    + 'static,
    on_save_script: impl FnMut(
        slint::SharedString,
        slint::SharedString,
        slint::SharedString,
        i32,
        slint::SharedString,
    ) -> slint::SharedString
    + 'static,
    on_save_expansion: impl FnMut(slint::SharedString, slint::SharedString) -> slint::SharedString
    + 'static,
    on_close: impl FnMut() -> slint::CloseRequestResponse + 'static,
) -> Result<(), slint::PlatformError> {
    let component = SettingsWindow::new()?;
    apply_motion_preferences!(component);
    apply_theme!(component);
    component.set_code_font(crate::platform::windows::code_font_family().into());
    let history = Rc::new(RefCell::new(
        Vec::<(String, crate::script_editor::Edit)>::new(),
    ));
    let action_history = history.clone();
    component.on_action(move |action, index, first, second| {
        if matches!(action, 44..=46) {
            action_history.borrow_mut().clear();
        }
        on_action(action, index, first, second);
    });
    component.on_save_shell_prefix(on_save_shell_prefix);
    component.on_save_script_prefix(on_save_script_prefix);
    component.on_text_action(on_text_action);
    component.on_save_script(on_save_script);
    component.on_save_expansion(on_save_expansion);
    component.on_script_line_numbers(|source| crate::script_editor::line_numbers(&source).into());
    component.on_script_highlight(|source, language| {
        let layers = crate::script_highlight::highlight(&source, language);
        ScriptHighlight {
            keyword_layer: layers.keyword.into(),
            string_layer: layers.string.into(),
            comment_layer: layers.comment.into(),
            number_layer: layers.number.into(),
        }
    });
    component.on_script_caret(|source, offset| {
        let (line, column) = crate::script_highlight::caret_position(&source, offset);
        ScriptCaret { line, column }
    });
    let indent_history = history.clone();
    component.on_script_indent(move |source, anchor, cursor, shift, newline| {
        let edit = crate::script_editor::indent(&source, anchor, cursor, shift, newline);
        let mut history = indent_history.borrow_mut();
        // shortcut: retain 16 assisted edits, replace this with a native editor for full undo/redo.
        if history.len() == 16 {
            history.remove(0);
        }
        history.push((
            edit.text.clone(),
            crate::script_editor::Edit {
                text: source.to_string(),
                anchor,
                cursor,
            },
        ));
        ScriptEdit {
            text: edit.text.into(),
            anchor: edit.anchor,
            cursor: edit.cursor,
        }
    });
    component.on_script_undo(move |source| {
        let mut history = history.borrow_mut();
        if history
            .last()
            .is_some_and(|(after, _)| after == source.as_str())
        {
            let (_, before) = history.pop().expect("checked assisted edit");
            ScriptEdit {
                text: before.text.into(),
                anchor: before.anchor,
                cursor: before.cursor,
            }
        } else {
            ScriptEdit {
                text: source,
                anchor: 0,
                cursor: 0,
            }
        }
    });
    component.window().on_close_requested(on_close);
    SETTINGS.with(|settings| *settings.borrow_mut() = Some(component));
    Ok(())
}

pub(crate) fn move_buddybar_cursor_to_end() {
    BUDDYBAR.with(|buddybar| {
        if let Some(component) = buddybar.borrow().as_ref() {
            component.invoke_move_cursor_to_end();
        }
    });
}

pub(crate) fn init_buddybar(
    on_action: impl FnMut(i32, i32, slint::SharedString) + 'static,
) -> Result<(), slint::PlatformError> {
    let component = BuddybarWindow::new()?;
    apply_motion_preferences!(component);
    apply_theme!(component);
    component.on_action(on_action);
    BUDDYBAR.with(|buddybar| *buddybar.borrow_mut() = Some(component));
    Ok(())
}

fn buddybar_window_height(
    compact: bool,
    query_is_empty: bool,
    shell: &BuddybarShellView,
    rows_empty: bool,
    results_height: i32,
) -> f32 {
    let listing = shell.listing && shell.status.is_empty() && shell.output.is_empty();
    if !shell.consent_name.is_empty() {
        450.0
    } else if shell.snippet_pick_open || shell.dialog_open {
        430.0
    } else if shell.request && !listing {
        if !shell.output.is_empty() {
            (248.0 + results_height as f32).max(370.0)
        } else if !shell.status.is_empty() {
            (162.0 + results_height as f32).max(225.0)
        } else if rows_empty {
            150.0
        } else {
            190.0
        }
    } else if compact && query_is_empty {
        70.0
    } else {
        560.0
    }
}

pub(crate) fn set_buddybar(
    query: &str,
    rows: &[BuddybarRowView],
    selected: usize,
    compact: bool,
    shell: BuddybarShellView,
) {
    BUDDYBAR.with(|buddybar| {
        if let Some(component) = buddybar.borrow().as_ref() {
            let results_height = 10
                + rows
                    .iter()
                    .map(|row| 54 + if row.section_start { 14 } else { 0 })
                    .sum::<i32>();
            let selected_y = 10
                + rows
                    .iter()
                    .take(selected)
                    .map(|row| 54 + if row.section_start { 14 } else { 0 })
                    .sum::<i32>();
            component.set_query(query.into());
            component.set_query_length(query.len().min(i32::MAX as usize) as i32);
            component.set_results(ModelRc::from(Rc::new(VecModel::from(
                rows.iter()
                    .map(|row| BuddybarRow {
                        title: row.title.as_str().into(),
                        detail: row.detail.as_str().into(),
                        target: row.target,
                        kind: row.kind,
                        section: row.section.as_str().into(),
                        section_start: row.section_start,
                        icon: row.icon.clone().unwrap_or_default(),
                        has_icon: row.icon.is_some(),
                        glyph: row.glyph.as_str().into(),
                    })
                    .collect::<Vec<_>>(),
            ))));
            component.set_selected(selected as i32);
            component.set_results_height(results_height);
            component.set_selected_y(selected_y);
            component.set_compact(compact);
            let window_height = buddybar_window_height(
                compact,
                query.is_empty(),
                &shell,
                rows.is_empty(),
                results_height,
            );
            component.set_shell_mode(shell.request);
            component.set_shell_inline(shell.inline);
            component.set_completion(shell.completion.clone().into());
            component.set_shell_running(shell.running);
            component.set_message(shell.message.into());
            component.set_feedback(shell.feedback.into());
            component.set_shell_status(shell.status.into());
            component.set_shell_output(shell.output.into());
            component.set_shell_error(shell.error);
            let consent_open = !shell.consent_name.is_empty();
            component.set_script_consent_name(shell.consent_name.into());
            component.set_script_consent_folders(ModelRc::from(Rc::new(VecModel::from(
                shell
                    .consent_folders
                    .into_iter()
                    .map(Into::into)
                    .collect::<Vec<_>>(),
            ))));
            component.set_script_consent_error(shell.consent_error.into());
            component.set_script_consent_powershell(shell.consent_powershell);
            component.set_script_consent_open(consent_open);
            component.set_snippet_pick_open(shell.snippet_pick_open);
            component.set_snippet_pick_query(shell.snippet_pick_query.into());
            component.set_snippet_pick_selected(shell.snippet_pick_selected);
            component.set_snippet_pick_rows(ModelRc::from(Rc::new(VecModel::from(
                shell
                    .snippet_pick_rows
                    .into_iter()
                    .map(|row| SnippetPickRow {
                        title: row.title.into(),
                        detail: row.detail.into(),
                    })
                    .collect::<Vec<_>>(),
            ))));
            component.set_dialog_kind(shell.dialog_kind);
            component.set_dialog_prompt(shell.dialog_prompt.into());
            component.set_dialog_input(shell.dialog_input.into());
            component.set_dialog_options(ModelRc::from(Rc::new(VecModel::from(
                shell
                    .dialog_options
                    .into_iter()
                    .map(Into::into)
                    .collect::<Vec<_>>(),
            ))));
            component.set_dialog_selected(shell.dialog_selected);
            component.set_dialog_open(shell.dialog_open);
            if !is_headless() {
                let window = component.window();
                let size = window.size().to_logical(window.scale_factor());
                if (size.height - window_height).abs() >= 1.0 {
                    window.set_size(slint::LogicalSize::new(
                        size.width.max(480.0),
                        window_height,
                    ));
                }
            }
        }
    });
}

pub(crate) fn show_buddybar() -> bool {
    if is_headless() {
        return true;
    }
    crate::platform::windows::refresh_theme_if_possible();
    BUDDYBAR.with(|buddybar| {
        buddybar.borrow().as_ref().is_some_and(|component| {
            apply_motion_preferences!(component);
            let window = component.window();
            let shown = window.show().is_ok();
            if shown {
                watch_rounded_window(window);
            }
            shown
        })
    })
}

pub(crate) fn hide_buddybar() {
    if is_headless() {
        return;
    }
    BUDDYBAR.with(|buddybar| {
        if let Some(component) = buddybar.borrow().as_ref() {
            let _ = component.window().hide();
        }
    });
}

pub(crate) fn focus_buddybar_search() {
    BUDDYBAR.with(|buddybar| {
        if let Some(component) = buddybar.borrow().as_ref() {
            component.invoke_focus_search();
        }
    });
}

pub(crate) fn buddybar_hwnd() -> Option<isize> {
    BUDDYBAR.with(|buddybar| {
        buddybar.borrow().as_ref().and_then(|component| {
            let handle = component.window().window_handle();
            match handle.window_handle().ok()?.as_raw() {
                raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
                _ => None,
            }
        })
    })
}

pub(crate) fn set_settings(view: SettingsView) {
    SETTINGS.with(|settings| {
        if let Some(component) = settings.borrow().as_ref() {
            let string_model = |values: &[String]| {
                ModelRc::from(Rc::new(VecModel::from(
                    values
                        .iter()
                        .map(|value| value.as_str().into())
                        .collect::<Vec<slint::SharedString>>(),
                )))
            };
            component.set_tab(view.tab);
            component.set_error_text(view.error_text.into());
            component.set_hold_delay(view.hold_delay as i32);
            component.set_hold_delay_text(view.hold_delay_text.into());
            component.set_overlay_scale(view.overlay_scale as i32);
            component.set_overlay_scale_text(view.overlay_scale_text.into());
            component.set_animations_mode(view.animations_mode);
            component.set_theme_mode(view.theme_mode);
            component.set_accent_mode(view.accent_mode);
            component.set_language_mode(view.language_mode);
            component.set_capture_enabled(view.capture_enabled);
            component.set_capture_images(view.capture_images);
            component.set_retention_days(view.retention_days as i32);
            component.set_retention_text(view.retention_text.into());
            component.set_max_entries(view.max_entries as i32);
            component.set_max_entries_text(view.max_entries_text.into());
            component.set_max_history_mib(view.max_history_mib as i32);
            component.set_max_history_text(view.max_history_text.into());
            component.set_history_summary(view.history_summary.into());
            component.set_pause_keys(string_model(&view.pause_keys));
            component.set_history_keys(string_model(&view.history_keys));
            component.set_capture_keys(string_model(&view.capture_keys));
            component.set_buddybar_keys(string_model(&view.buddybar_keys));
            component.set_buddybar_enabled(view.buddybar_enabled);
            component.set_buddybar_mode(view.buddybar_mode);
            component.set_buddybar_search_content(view.buddybar_search_content);
            component.set_buddybar_search_apps(view.buddybar_search_apps);
            component.set_buddybar_close_after_execution(view.buddybar_close_after_execution);
            component.set_buddybar_shell_enabled(view.buddybar_shell_enabled);
            component.set_buddybar_shell_terminal(view.buddybar_shell_terminal);
            component.set_buddybar_shell_inline_prefix(view.buddybar_shell_inline_prefix.into());
            component
                .set_buddybar_shell_terminal_prefix(view.buddybar_shell_terminal_prefix.into());
            component.set_buddybar_scripts_enabled(view.buddybar_scripts_enabled);
            component.set_buddybar_script_prefix(view.buddybar_script_prefix.into());
            component.set_buddybar_ai_enabled(view.buddybar_ai_enabled);
            component.set_buddybar_ai_prefix(view.buddybar_ai_prefix.into());
            component.set_ai_providers(string_model(&view.buddybar_ai_providers));
            component.set_buddybar_ai_provider(view.buddybar_ai_provider);
            component.set_buddybar_ai_model(view.buddybar_ai_model.into());
            component.set_ai_key_label(view.ai_key_label.into());
            component.set_ai_api_key_set(view.ai_api_key_set);
            component.set_buddybar_web_search_enabled(view.buddybar_web_search_enabled);
            component.set_web_search_engines(string_model(&view.buddybar_web_search_engines));
            component.set_buddybar_web_search_engine(view.buddybar_web_search_engine);
            component.set_buddybar_web_search_prefix(view.buddybar_web_search_prefix.into());
            component
                .set_buddybar_web_search_quick_prefix(view.buddybar_web_search_quick_prefix.into());
            component.set_buddybar_file_search_enabled(view.buddybar_file_search_enabled);
            component.set_file_search_backends(string_model(&view.buddybar_file_search_backends));
            component.set_buddybar_file_search_backend(view.buddybar_file_search_backend);
            component.set_buddybar_file_search_prefix(view.buddybar_file_search_prefix.into());
            component.set_file_search_roots(string_model(&view.file_search_roots));
            component.set_buddybar_kill_enabled(view.buddybar_kill_enabled);
            component.set_buddybar_kill_prefix(view.buddybar_kill_prefix.into());
            component.set_buddybar_ha_enabled(view.buddybar_ha_enabled);
            component.set_buddybar_ha_prefix(view.buddybar_ha_prefix.into());
            component.set_buddybar_ha_url_internal(view.buddybar_ha_url_internal.into());
            component.set_buddybar_ha_url_external(view.buddybar_ha_url_external.into());
            component.set_buddybar_ha_token_set(view.buddybar_ha_token_set);
            component.set_buddybar_ha_keep_open(view.buddybar_ha_keep_open);
            component.set_buddybar_ha_test_status(view.buddybar_ha_test_status.into());
            component.set_buddybar_ha_test_error(view.buddybar_ha_test_error);
            component.set_buddybar_scripts(ModelRc::from(Rc::new(VecModel::from(
                view.buddybar_scripts
                    .into_iter()
                    .map(|(name, description, language, alias)| BuddyScriptRow {
                        name: name.into(),
                        description: description.into(),
                        language,
                        alias: alias.into(),
                    })
                    .collect::<Vec<_>>(),
            ))));
            component.set_expansion_date_format(view.expansion_date_format.into());
            component.set_expansion_time_format(view.expansion_time_format.into());
            component.set_expansion_enabled(view.expansion_enabled);
            component.set_expansions(ModelRc::from(Rc::new(VecModel::from(
                view.expansions
                    .into_iter()
                    .map(|(name, preview)| SettingsScriptRow {
                        name: name.into(),
                        description: preview.into(),
                    })
                    .collect::<Vec<_>>(),
            ))));
            component.set_expansion_editor_name(view.expansion_editor_name.into());
            component.set_expansion_editor_content(view.expansion_editor_content.into());
            component.set_expansion_editor_open(view.expansion_editor_open);
            component.set_expansion_delete_open(view.expansion_delete_open);
            component.set_script_editor_name(view.script_editor_name.into());
            component.set_script_editor_description(view.script_editor_description.into());
            component.set_script_editor_source(view.script_editor_source.into());
            component.set_script_editor_language(view.script_editor_language);
            component.set_script_editor_alias(view.script_editor_alias.into());
            component.set_script_editor_open(view.script_editor_open);
            component.set_script_delete_open(view.script_delete_open);
            component.set_script_alias_editor_open(view.script_alias_editor_open);
            component.set_script_alias_editor_name(view.script_alias_editor_name.into());
            component.set_script_alias_editor_value(view.script_alias_editor_value.into());
            component.set_script_alias_editor_error(view.script_alias_editor_error.into());
            component.set_shortcut_exclusions(string_model(&view.shortcut_exclusions));
            component.set_clipboard_exclusions(string_model(&view.clipboard_exclusions));
            component.set_shortcut_exclusion_draft(view.shortcut_exclusion_draft.into());
            component.set_clipboard_exclusion_draft(view.clipboard_exclusion_draft.into());
            component.set_shortcut_exclusion_error(view.shortcut_exclusion_error.into());
            component.set_clipboard_exclusion_error(view.clipboard_exclusion_error.into());
            component.set_recording(view.recording);
            component.set_capture_tokens(string_model(&view.capture_tokens));
            component.set_feedback_action(view.feedback_action);
            component.set_feedback_text(view.feedback_text.into());
            component.set_feedback_error(view.feedback_error);
            component.set_limit_open(view.limit_open);
            component.set_limit_title(view.limit_title.into());
            component.set_limit_summary(view.limit_summary.into());
            component.set_limit_value(view.limit_value.into());
            component.set_limit_removed(view.limit_removed.into());
            component.set_limit_freed(view.limit_freed.into());
            component.set_limit_warning(view.limit_warning.into());
            component.set_limit_confirm_label(view.limit_confirm_label.into());
            component.set_version(view.version.into());
            component.set_data_dir(view.data_dir.into());
            component.set_auto_update_check(view.auto_update_check);
            component.set_update_status(view.update_status.into());
            component.set_update_available(view.update_available);
            component.set_update_checking(view.update_checking);
            component.set_transfer_status(view.transfer_status.into());
            component.set_transfer_status_error(view.transfer_status_error);
            let tutorial_was_open = component.get_tutorial_open();
            component.set_tutorial_open(view.tutorial_open);
            if !is_headless() && tutorial_was_open != view.tutorial_open {
                if view.tutorial_open {
                    let was_maximized = component.window().is_maximized();
                    TUTORIAL_PREV_MAXIMIZED.store(was_maximized, Ordering::Relaxed);
                    TUTORIAL_MAXIMIZED_SAVED.store(true, Ordering::Relaxed);
                    if !was_maximized {
                        component.window().set_maximized(true);
                    }
                } else if TUTORIAL_MAXIMIZED_SAVED.swap(false, Ordering::Relaxed) {
                    let previous = TUTORIAL_PREV_MAXIMIZED.load(Ordering::Relaxed);
                    if component.window().is_maximized() != previous {
                        component.window().set_maximized(previous);
                    }
                }
            }
        }
    });
}

pub(crate) fn show_settings() -> bool {
    if is_headless() {
        return true;
    }
    crate::platform::windows::refresh_theme_if_possible();
    SETTINGS.with(|settings| {
        settings.borrow().as_ref().is_some_and(|component| {
            apply_motion_preferences!(component);
            let window = component.window();
            if window.is_minimized() {
                window.set_minimized(false);
            }
            let shown = window.show().is_ok();
            if shown {
                watch_rounded_window(window);
            }
            shown
        })
    })
}

pub(crate) fn focus_settings_scope() {
    SETTINGS.with(|settings| {
        if let Some(component) = settings.borrow().as_ref() {
            component.invoke_focus_settings_scope();
        }
    });
}

pub(crate) fn request_settings_close() -> bool {
    let weak = SETTINGS.with(|settings| {
        settings
            .borrow()
            .as_ref()
            .map(slint::ComponentHandle::as_weak)
    });
    weak.and_then(|weak| weak.upgrade())
        .is_none_or(|component| component.invoke_request_close())
}

pub(crate) fn hide_settings() {
    SETTINGS.with(|settings| {
        if let Some(component) = settings.borrow().as_ref() {
            let _ = component.window().hide();
        }
    });
}

pub(crate) fn settings_hwnd() -> Option<isize> {
    SETTINGS.with(|settings| {
        let settings = settings.borrow();
        let component = settings.as_ref()?;
        let handle = component.window().window_handle();
        match handle.window_handle().ok()?.as_raw() {
            raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    })
}

pub(crate) fn show_picker_prompt(destination: &str) -> bool {
    if is_headless() {
        return true;
    }
    PICKER_PROMPT.with(|slot| {
        if slot.borrow().is_none() {
            let Ok(component) = WindowPickerPrompt::new() else {
                return false;
            };
            *slot.borrow_mut() = Some(component);
        }
        let borrowed = slot.borrow();
        let Some(component) = borrowed.as_ref() else {
            return false;
        };
        component.set_destination(destination.into());
        apply_motion_preferences!(component);
        apply_theme!(component);
        let window = component.window();
        let shown = window.show().is_ok();
        if shown {
            watch_rounded_window(window);
        }
        shown
    })
}

pub(crate) fn hide_picker_prompt() {
    if is_headless() {
        return;
    }
    PICKER_PROMPT.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            let _ = component.window().hide();
        }
    });
}

pub(crate) fn picker_prompt_hwnd() -> Option<isize> {
    PICKER_PROMPT.with(|slot| {
        let borrowed = slot.borrow();
        let component = borrowed.as_ref()?;
        let handle = component.window().window_handle();
        match handle.window_handle().ok()?.as_raw() {
            raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    })
}

pub(crate) fn init_notification_viewer(
    on_copy: impl FnMut() + 'static,
    on_dismiss: impl FnMut() + 'static,
    on_cancel: impl FnMut() + 'static,
) -> Result<(), slint::PlatformError> {
    let component = NotificationViewer::new()?;
    apply_theme!(component);
    component.on_copy(on_copy);
    component.on_cancel(on_cancel);
    let dismiss = Rc::new(RefCell::new(on_dismiss));
    let dismiss_button = dismiss.clone();
    component.on_dismiss(move || {
        (dismiss_button.borrow_mut())();
    });
    component.window().on_close_requested(move || {
        (dismiss.borrow_mut())();
        slint::CloseRequestResponse::HideWindow
    });
    NOTIFICATION_VIEWER.with(|slot| *slot.borrow_mut() = Some(component));
    Ok(())
}

pub(crate) fn show_notification_viewer(heading: &str, body: &str, can_cancel: bool) -> bool {
    if is_headless() {
        return true;
    }
    crate::platform::windows::refresh_theme_if_possible();
    NOTIFICATION_VIEWER.with(|slot| {
        slot.borrow().as_ref().is_some_and(|component| {
            apply_motion_preferences!(component);
            apply_theme!(component);
            component.set_heading(heading.into());
            component.set_body(body.into());
            component.set_can_cancel(can_cancel);
            component.set_copied(false);
            let window = component.window();
            let shown = window.show().is_ok();
            if shown {
                watch_rounded_window(window);
                component.invoke_focus_content();
            }
            shown
        })
    })
}

pub(crate) fn hide_notification_viewer() {
    if is_headless() {
        return;
    }
    NOTIFICATION_VIEWER.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            let _ = component.window().hide();
        }
    });
}

pub(crate) fn notification_viewer_hwnd() -> Option<isize> {
    NOTIFICATION_VIEWER.with(|slot| {
        let borrowed = slot.borrow();
        let component = borrowed.as_ref()?;
        let handle = component.window().window_handle();
        match handle.window_handle().ok()?.as_raw() {
            raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    })
}

pub(crate) fn init_tray_menu(
    on_action: impl FnMut(i32) + 'static,
) -> Result<(), slint::PlatformError> {
    let component = TrayMenu::new()?;
    apply_theme!(component);
    let action = Rc::new(RefCell::new(on_action));
    let callback = action.clone();
    component.on_action(move |code| {
        (callback.borrow_mut())(code);
    });
    component.window().on_close_requested(move || {
        (action.borrow_mut())(4);
        slint::CloseRequestResponse::HideWindow
    });
    TRAY_MENU.with(|slot| *slot.borrow_mut() = Some(component));
    Ok(())
}

pub(crate) fn show_tray_menu(
    catalog_label: &str,
    capture_label: &str,
    settings_label: &str,
    exit_label: &str,
) -> bool {
    if is_headless() {
        return false;
    }
    crate::platform::windows::refresh_theme_if_possible();
    TRAY_MENU.with(|slot| {
        slot.borrow().as_ref().is_some_and(|component| {
            apply_motion_preferences!(component);
            apply_theme!(component);
            component.set_catalog_label(catalog_label.into());
            component.set_capture_label(capture_label.into());
            component.set_settings_label(settings_label.into());
            component.set_exit_label(exit_label.into());
            component.set_selected(0);
            let window = component.window();
            let shown = window.show().is_ok();
            if shown {
                watch_rounded_window(window);
                component.invoke_focus_menu();
            }
            shown
        })
    })
}

pub(crate) fn hide_tray_menu() {
    if is_headless() {
        return;
    }
    TRAY_MENU.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            let _ = component.window().hide();
        }
    });
}

pub(crate) fn focus_tray_menu() {
    TRAY_MENU.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            component.invoke_focus_menu();
        }
    });
}

pub(crate) fn tray_menu_hwnd() -> Option<isize> {
    TRAY_MENU.with(|slot| {
        let borrowed = slot.borrow();
        let component = borrowed.as_ref()?;
        let handle = component.window().window_handle();
        match handle.window_handle().ok()?.as_raw() {
            raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    })
}

pub(crate) fn show_catalog_editor() -> bool {
    if is_headless() {
        return true;
    }
    crate::platform::windows::refresh_theme_if_possible();
    CATALOG_EDITOR.with(|editor| {
        editor.borrow().as_ref().is_some_and(|component| {
            apply_motion_preferences!(component);
            let window = component.window();
            if window.is_minimized() {
                window.set_minimized(false);
            }
            let shown = window.show().is_ok();
            if shown {
                watch_rounded_window(window);
            }
            shown
        })
    })
}

pub(crate) fn focus_catalog_editor_capture() {
    CATALOG_EDITOR.with(|editor| {
        if let Some(editor) = editor.borrow().as_ref() {
            editor.invoke_focus_capture_scope();
        }
    });
}

pub(crate) fn focus_catalog_editor_description() {
    CATALOG_EDITOR.with(|editor| {
        if let Some(editor) = editor.borrow().as_ref() {
            editor.invoke_focus_description_input();
        }
    });
}

pub(crate) fn focus_catalog_editor_profile_field(app_field: bool) {
    CATALOG_EDITOR.with(|editor| {
        if let Some(editor) = editor.borrow().as_ref() {
            if app_field {
                editor.invoke_focus_profile_app_input();
            } else {
                editor.invoke_focus_profile_display_input();
            }
        }
    });
}

pub(crate) fn hide_catalog_editor() {
    if is_headless() {
        return;
    }
    CATALOG_EDITOR.with(|editor| {
        if let Some(component) = editor.borrow().as_ref() {
            let _ = component.window().hide();
        }
    });
}

pub(crate) fn show_history() -> bool {
    if is_headless() {
        return true;
    }
    crate::platform::windows::refresh_theme_if_possible();
    HISTORY.with(|history| {
        history.borrow().as_ref().is_some_and(|component| {
            apply_motion_preferences!(component);
            let window = component.window();
            if window.is_minimized() {
                window.set_minimized(false);
            }
            let shown = window.show().is_ok();
            if shown {
                watch_rounded_window(window);
            }
            shown
        })
    })
}

pub(crate) fn hide_history() {
    if is_headless() {
        return;
    }
    HISTORY.with(|history| {
        if let Some(component) = history.borrow().as_ref() {
            let _ = component.window().hide();
        }
    });
}

pub(crate) fn history_window_visible() -> bool {
    HISTORY.with(|history| {
        history
            .borrow()
            .as_ref()
            .is_some_and(|component| component.window().is_visible())
    })
}

pub(crate) fn set_history_native_backdrop(enabled: bool) {
    HISTORY.with(|history| {
        if let Some(component) = history.borrow().as_ref() {
            component.set_native_backdrop(enabled);
        }
    });
}

pub(crate) fn set_history(view: HistoryView<'_>) {
    HISTORY.with(|history| {
        if let Some(component) = history.borrow().as_ref() {
            let labels = |rows: &[(String, String)]| {
                ModelRc::from(Rc::new(VecModel::from(
                    rows.iter()
                        .map(|(text, _)| text.as_str().into())
                        .collect::<Vec<slint::SharedString>>(),
                )))
            };
            let types = |rows: &[(String, String)]| {
                ModelRc::from(Rc::new(VecModel::from(
                    rows.iter()
                        .map(|(_, kind)| kind.as_str().into())
                        .collect::<Vec<slint::SharedString>>(),
                )))
            };
            component.set_pinned_entries(labels(view.pinned_entries));
            component.set_pinned_types(types(view.pinned_entries));
            component.set_entries(ModelRc::from(Rc::new(VecModel::from(
                view.entries
                    .iter()
                    .map(|entry| HistoryEntryView {
                        label: entry.label.as_str().into(),
                        detail: entry.detail.as_str().into(),
                        tags: snippet_tag_model(&entry.tags),
                    })
                    .collect::<Vec<_>>(),
            ))));
            component.set_entry_count(view.entry_count as i32);
            component.set_entry_offset(view.entry_offset as i32);
            component.set_pinned_offset(view.pinned_offset as i32);
            component.set_query(view.query.into());
            component.set_search_open(view.search_open);
            component.set_snippet_mode(view.snippet_mode);
            component.set_delete_confirmation(view.delete_confirmation);
            component.set_delete_title(view.delete_title.into());
            component.set_clear_confirmation(view.clear_confirmation);
            apply_history_selection(
                component,
                &HistorySelectionView {
                    current: view.current,
                    pinned_current: view.pinned_current,
                    entry_current: view.entry_current,
                    preview_title: view.preview_title,
                    preview_content: view.preview_content,
                    preview_kind: view.preview_kind,
                    preview_monospace: view.preview_monospace,
                    preview_image: view.preview_image,
                    completion: view.completion,
                    clear_confirmation: view.clear_confirmation,
                    search_focused: view.search_focused,
                    quick_primary_label: view.quick_primary_label,
                    quick_status: view.quick_status,
                    quick_status_error: view.quick_status_error,
                    quick_menu_open: view.quick_menu_open,
                    quick_menu_selected: view.quick_menu_selected,
                    quick_actions: view.quick_actions,
                },
            );
        }
    });
}

pub(crate) fn update_history_selection(view: HistorySelectionView<'_>) {
    HISTORY.with(|history| {
        if let Some(component) = history.borrow().as_ref() {
            apply_history_selection(component, &view);
        }
    });
}

fn apply_history_selection(component: &ClipboardHistory, view: &HistorySelectionView<'_>) {
    component.set_clear_confirmation(view.clear_confirmation);
    component.set_pinned_current(view.pinned_current);
    component.set_entry_current(view.entry_current);
    component.set_current(view.current as i32);
    component.set_preview_title(view.preview_title.into());
    component.set_preview_content(view.preview_content.into());
    component.set_preview_kind(view.preview_kind.into());
    component.set_preview_kind_label(crate::lang::t(view.preview_kind).into());
    component.set_preview_monospace(view.preview_monospace);
    component.set_has_preview_image(view.preview_image.is_some());
    match view.preview_image {
        Some(image) => component.set_preview_image(image.clone()),
        None => component.set_preview_image(slint::Image::default()),
    }
    component.set_search_focused(view.search_focused);
    component.set_completion(view.completion.into());
    component.set_quick_primary_label(view.quick_primary_label.into());
    component.set_quick_status(view.quick_status.into());
    component.set_quick_status_error(view.quick_status_error);
    component.set_quick_menu_open(view.quick_menu_open);
    component.set_quick_menu_selected(view.quick_menu_selected as i32);
    component.set_quick_actions(ModelRc::from(Rc::new(VecModel::from(
        view.quick_actions
            .iter()
            .map(|label| label.as_str().into())
            .collect::<Vec<slint::SharedString>>(),
    ))));
}

fn snippet_tag_model(tags: &[crate::snippets::Tag]) -> ModelRc<SnippetTagView> {
    ModelRc::from(Rc::new(VecModel::from(
        tags.iter()
            .take(4)
            .map(|tag| SnippetTagView {
                label: format!(
                    "#{}{}",
                    tag.name.chars().take(10).collect::<String>(),
                    if tag.name.chars().count() > 10 {
                        "…"
                    } else {
                        ""
                    }
                )
                .into(),
                tint: tag_background(&tag.normalized),
                border: tag_border(&tag.normalized),
                foreground: tag_color(&tag.normalized),
            })
            .collect::<Vec<_>>(),
    )))
}

fn tag_color(tag: &str) -> slint::Color {
    let dark = theme_is_dark();
    match (tag_color_index(tag), dark) {
        (0, true) => slint::Color::from_rgb_u8(196, 181, 253),
        (0, false) => slint::Color::from_rgb_u8(109, 40, 217),
        (1, true) => slint::Color::from_rgb_u8(125, 211, 252),
        (1, false) => slint::Color::from_rgb_u8(3, 105, 161),
        (2, true) => slint::Color::from_rgb_u8(134, 239, 172),
        (2, false) => slint::Color::from_rgb_u8(21, 128, 61),
        (3, true) => slint::Color::from_rgb_u8(253, 164, 175),
        (3, false) => slint::Color::from_rgb_u8(190, 18, 60),
        (4, true) => slint::Color::from_rgb_u8(252, 211, 77),
        (4, false) => slint::Color::from_rgb_u8(180, 83, 9),
        (_, true) => slint::Color::from_rgb_u8(253, 186, 116),
        (_, false) => slint::Color::from_rgb_u8(194, 65, 12),
    }
}

fn tag_background(tag: &str) -> slint::Color {
    match tag_color_index(tag) {
        0 => slint::Color::from_argb_u8(26, 139, 92, 246),
        1 => slint::Color::from_argb_u8(26, 14, 165, 233),
        2 => slint::Color::from_argb_u8(26, 34, 197, 94),
        3 => slint::Color::from_argb_u8(26, 244, 63, 94),
        4 => slint::Color::from_argb_u8(26, 245, 158, 11),
        _ => slint::Color::from_argb_u8(26, 249, 115, 22),
    }
}

fn tag_border(tag: &str) -> slint::Color {
    match tag_color_index(tag) {
        0 => slint::Color::from_argb_u8(51, 139, 92, 246),
        1 => slint::Color::from_argb_u8(51, 14, 165, 233),
        2 => slint::Color::from_argb_u8(51, 34, 197, 94),
        3 => slint::Color::from_argb_u8(51, 244, 63, 94),
        4 => slint::Color::from_argb_u8(51, 245, 158, 11),
        _ => slint::Color::from_argb_u8(51, 249, 115, 22),
    }
}

fn tag_color_index(tag: &str) -> u32 {
    let hash = tag.bytes().fold(2_166_136_261_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(16_777_619)
    });
    hash % 6
}

pub(crate) fn set_snippet_editor(
    open: bool,
    is_new: bool,
    title: &str,
    content: &str,
    tags: &str,
    error: &str,
) {
    HISTORY.with(|history| {
        if let Some(component) = history.borrow().as_ref() {
            component.set_clipboard_editor_mode(false);
            component.set_clipboard_cursor_end(0);
            component.set_snippet_editor_open(open);
            component.set_snippet_editor_new(is_new);
            component.set_snippet_title(title.into());
            component.set_snippet_content(content.into());
            component.set_snippet_tags(tags.into());
            component.set_snippet_editor_error(error.into());
            if open {
                SNIPPET_FOCUS_TIMER.with(|timer| {
                    timer.borrow_mut().start(
                        slint::TimerMode::SingleShot,
                        Duration::from_millis(60),
                        || {
                            HISTORY.with(|history| {
                                if let Some(component) = history.borrow().as_ref() {
                                    component.invoke_focus_snippet_editor();
                                }
                            });
                        },
                    );
                });
            } else {
                SNIPPET_FOCUS_TIMER.with(|timer| timer.borrow_mut().stop());
            }
        }
    });
}

pub(crate) fn set_clipboard_editor(open: bool, content: &str, error: &str) {
    HISTORY.with(|history| {
        if let Some(component) = history.borrow().as_ref() {
            component.set_snippet_editor_new(false);
            component.set_clipboard_editor_mode(open);
            component.set_clipboard_cursor_end(content.len().min(i32::MAX as usize) as i32);
            component.set_snippet_title("".into());
            component.set_snippet_content(content.into());
            component.set_snippet_tags("".into());
            component.set_snippet_editor_error(error.into());
            component.set_snippet_editor_open(open);
            if open {
                SNIPPET_FOCUS_TIMER.with(|timer| {
                    timer.borrow_mut().start(
                        slint::TimerMode::SingleShot,
                        Duration::from_millis(60),
                        || {
                            HISTORY.with(|history| {
                                if let Some(component) = history.borrow().as_ref() {
                                    component.invoke_focus_snippet_editor();
                                }
                            });
                        },
                    );
                });
            } else {
                SNIPPET_FOCUS_TIMER.with(|timer| timer.borrow_mut().stop());
            }
        }
    });
}

pub(crate) fn focus_history_manager() {
    HISTORY.with(|history| {
        if let Some(component) = history.borrow().as_ref() {
            component.invoke_focus_history_manager();
        }
    });
}

pub(crate) fn history_hwnd() -> Option<isize> {
    if is_headless() {
        return None;
    }
    HISTORY.with(|history| history.borrow().as_ref().and_then(hwnd_for_history))
}

pub(crate) fn catalog_editor_hwnd() -> Option<isize> {
    if is_headless() {
        return None;
    }
    CATALOG_EDITOR.with(|editor| editor.borrow().as_ref().and_then(hwnd_for_editor))
}

fn hwnd_for_history(component: &ClipboardHistory) -> Option<isize> {
    let handle = component.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

fn hwnd_for_editor(component: &CatalogEditor) -> Option<isize> {
    let handle = component.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

fn hwnd_for(component: &ShortcutOverlay) -> Option<isize> {
    let handle = component.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

pub(crate) fn hwnd() -> Option<isize> {
    if is_headless() {
        return None;
    }
    OVERLAY.with(|overlay| {
        overlay
            .borrow()
            .as_ref()
            .and_then(slint::Weak::upgrade)
            .and_then(|component| hwnd_for(&component))
    })
}

pub(crate) fn set_current(index: usize) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            component.set_current(index as i32);
            component.set_scroll_row(selected_grid_row(
                index,
                component.get_favorite_count().max(0) as usize,
            ) as i32);
        }
    });
}

fn selected_grid_row(index: usize, favorite_count: usize) -> usize {
    index.saturating_sub(favorite_count) / 3
}

pub(crate) fn set_overlay_open(open: bool) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            if open {
                apply_motion_preferences!(component);
            }
            component.set_overlay_open(open);
        }
    });
}

pub(crate) fn set_overlay_icon(icon: Option<slint::Image>) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            let has_icon = icon.is_some();
            component.set_app_icon(icon.unwrap_or_default());
            component.set_has_app_icon(has_icon);
        }
    });
}

pub(crate) fn set_entries(profile: &crate::shortcuts::Profile, indices: &[usize]) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            set_entries_on(&component, profile, indices);
        }
    });
}

pub(crate) fn set_entry_labels(labels: &[String], entry_favorites: &[bool]) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            set_entry_models(&component, labels, entry_favorites);
            component.set_has_entries(!labels.is_empty());
        }
    });
}

fn set_entries_on(
    component: &ShortcutOverlay,
    profile: &crate::shortcuts::Profile,
    indices: &[usize],
) {
    let labels = indices
        .iter()
        .filter_map(|index| profile.shortcuts.get(*index))
        .map(|shortcut| crate::lang::t(shortcut.label).to_owned())
        .collect::<Vec<_>>();
    set_entry_models(component, &labels, &vec![false; labels.len()]);
    component.set_has_entries(!indices.is_empty());
}

fn set_entry_models(component: &ShortcutOverlay, labels: &[String], entry_favorites: &[bool]) {
    let favorite_count = entry_favorites
        .iter()
        .take_while(|favorite| **favorite)
        .take(5)
        .count()
        .min(labels.len());
    let mut favorite_labels = Vec::with_capacity(favorite_count);
    let mut favorite_combinations = Vec::with_capacity(favorite_count);
    let mut descriptions = Vec::with_capacity(labels.len() - favorite_count);
    let mut combinations = Vec::with_capacity(labels.len() - favorite_count);
    let mut favorites = Vec::with_capacity(labels.len() - favorite_count);
    for (index, label) in labels.iter().enumerate() {
        let favorite = entry_favorites.get(index).copied().unwrap_or(false);
        let label = if favorite {
            label.strip_prefix("★ ").unwrap_or(label)
        } else {
            label.as_str()
        };
        let (combination, description) = label
            .split_once(" — ")
            .map_or(("", label), |(combination, description)| {
                (combination, description)
            });
        if index < favorite_count {
            favorite_labels.push(description.into());
            favorite_combinations.push(split_keycaps(combination));
        } else {
            descriptions.push(description.into());
            combinations.push(split_keycaps(combination));
            favorites.push(favorite);
        }
    }
    let entry_count = descriptions.len();
    while descriptions.len() % 3 != 0 && !descriptions.is_empty() {
        descriptions.push("".into());
        combinations.push(Vec::new());
        favorites.push(false);
    }

    component.set_entries(ModelRc::from(Rc::new(VecModel::from(descriptions))));
    let keycap_models = |combinations: Vec<Vec<slint::SharedString>>| {
        ModelRc::from(Rc::new(VecModel::from(
            combinations
                .into_iter()
                .map(|keys| ModelRc::from(Rc::new(VecModel::from(keys))))
                .collect::<Vec<_>>(),
        )))
    };
    component.set_key_combinations(keycap_models(combinations));
    component.set_favorites(ModelRc::from(Rc::new(VecModel::from(favorite_labels))));
    component.set_favorite_key_combinations(keycap_models(favorite_combinations));
    component.set_remaining_favorites(ModelRc::from(Rc::new(VecModel::from(favorites))));
    component.set_favorite_count(favorite_count as i32);
    component.set_entry_count(entry_count as i32);
}

fn split_keycaps(combination: &str) -> Vec<slint::SharedString> {
    combination
        .split('+')
        .filter(|key| !key.is_empty())
        .map(Into::into)
        .collect()
}

pub(crate) fn set_native_backdrop(enabled: bool) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            component.set_native_backdrop(enabled);
        }
    });
}

pub(crate) fn set_search(query: &str, searching: bool) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            component.set_query(query.into());
            component.set_searching(searching);
            component.set_completion("".into());
        }
    });
}

pub(crate) fn set_search_completion(completion: &str) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            component.set_completion(completion.into());
        }
    });
}

pub(crate) fn set_status(status: &str) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            component.set_status(status.into());
        }
    });
}

pub(crate) fn selected_entry(profile: crate::shortcuts::ProfileId, index: usize) -> &'static str {
    let shortcuts = crate::shortcuts::profile(profile).shortcuts;
    crate::lang::t(shortcuts[index.min(shortcuts.len() - 1)].label)
}

#[cfg(debug_assertions)]
fn dispatch_key_to(window: &slint::Window, text: &str, down: bool) {
    use slint::platform::WindowEvent;
    let event = if down {
        WindowEvent::KeyPressed { text: text.into() }
    } else {
        WindowEvent::KeyReleased { text: text.into() }
    };
    let _ = window.dispatch_event_with_result(event);
}

#[cfg(debug_assertions)]
pub(crate) fn dispatch_buddybar_key(text: &str, down: bool) {
    BUDDYBAR.with(|buddybar| {
        if let Some(component) = buddybar.borrow().as_ref() {
            component.invoke_focus_search();
            dispatch_key_to(component.window(), text, down);
        }
    });
}

#[cfg(debug_assertions)]
pub(crate) fn dispatch_history_key(text: &str, down: bool) {
    HISTORY.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            dispatch_key_to(component.window(), text, down);
        }
    });
}

#[cfg(debug_assertions)]
pub(crate) fn dispatch_settings_key(text: &str, down: bool) {
    SETTINGS.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            dispatch_key_to(component.window(), text, down);
        }
    });
}

#[cfg(debug_assertions)]
pub(crate) fn focus_script_source() -> bool {
    SETTINGS.with(|slot| {
        let borrowed = slot.borrow();
        let Some(component) = borrowed.as_ref() else {
            return false;
        };
        if !component.get_script_editor_open() {
            return false;
        }
        component.invoke_focus_script_source();
        true
    })
}

#[cfg(debug_assertions)]
pub(crate) fn dispatch_catalog_key(text: &str, down: bool) {
    CATALOG_EDITOR.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            dispatch_key_to(component.window(), text, down);
        }
    });
}

#[cfg(debug_assertions)]
pub(crate) fn dispatch_overlay_key(text: &str, down: bool) {
    OVERLAY.with(|slot| {
        if let Some(component) = slot.borrow().as_ref().and_then(slint::Weak::upgrade) {
            dispatch_key_to(component.window(), text, down);
        }
    });
}

#[cfg(debug_assertions)]
pub(crate) fn focus_snippet_field(field: &str) -> bool {
    HISTORY.with(|slot| {
        let borrowed = slot.borrow();
        let Some(component) = borrowed.as_ref() else {
            return false;
        };
        match field {
            "title" | "snippet-title" => component.invoke_focus_snippet_title_input(),
            "content" | "snippet-content" | "clipboard-content" | "clipboard-text" => {
                component.invoke_focus_snippet_content_input()
            }
            "tags" | "snippet-tags" => component.invoke_focus_snippet_tags_input(),
            _ => return false,
        }
        true
    })
}

#[cfg(debug_assertions)]
pub(crate) fn focus_catalog_field(field: &str) -> bool {
    CATALOG_EDITOR.with(|slot| {
        let borrowed = slot.borrow();
        let Some(component) = borrowed.as_ref() else {
            return false;
        };
        match field {
            "app-name" | "app_name" => component.invoke_focus_profile_app_input(),
            "display-name" | "display_name" => component.invoke_focus_profile_display_input(),
            "filter" | "shortcut-filter" => component.invoke_focus_shortcut_filter_input(),
            "profile-filter" => component.invoke_focus_profile_filter_input(),
            "description" => component.invoke_focus_description_input(),
            _ => return false,
        }
        true
    })
}

#[cfg(debug_assertions)]
fn model_strings(model: &ModelRc<slint::SharedString>) -> Vec<String> {
    use slint::Model as _;
    model.iter().map(|value| value.to_string()).collect()
}

#[cfg(debug_assertions)]
pub(crate) fn buddybar_completion() -> String {
    BUDDYBAR.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|component| component.get_completion().to_string())
            .unwrap_or_default()
    })
}

#[cfg(debug_assertions)]
pub(crate) fn debug_snapshot_overlay() -> serde_json::Value {
    OVERLAY.with(|slot| {
        let Some(component) = slot.borrow().as_ref().and_then(slint::Weak::upgrade) else {
            return serde_json::Value::Null;
        };
        serde_json::json!({
            "open": component.get_overlay_open(),
            "current": component.get_current(),
            "status": component.get_status().to_string(),
            "entries": model_strings(&component.get_entries()),
            "favorites": model_strings(&component.get_favorites()),
            "favorite_count": component.get_favorite_count(),
            "entry_count": component.get_entry_count(),
            "query": component.get_query().to_string(),
            "completion": component.get_completion().to_string(),
            "searching": component.get_searching(),
            "has_entries": component.get_has_entries(),
            "has_app_icon": component.get_has_app_icon(),
        })
    })
}

#[cfg(debug_assertions)]
pub(crate) fn debug_snapshot_history() -> serde_json::Value {
    HISTORY.with(|slot| {
        let borrowed = slot.borrow();
        let Some(component) = borrowed.as_ref() else {
            return serde_json::Value::Null;
        };
        let rows: Vec<serde_json::Value> = {
            use slint::Model as _;
            component
                .get_entries()
                .iter()
                .map(|row| {
                    let tags: Vec<String> =
                        row.tags.iter().map(|tag| tag.label.to_string()).collect();
                    serde_json::json!({
                        "label": row.label.to_string(),
                        "detail": row.detail.to_string(),
                        "tags": tags,
                    })
                })
                .collect()
        };
        serde_json::json!({
            "pinned_entries": model_strings(&component.get_pinned_entries()),
            "pinned_types": model_strings(&component.get_pinned_types()),
            "entries": rows,
            "entry_count": component.get_entry_count(),
            "entry_offset": component.get_entry_offset(),
            "pinned_offset": component.get_pinned_offset(),
            "pinned_current": component.get_pinned_current(),
            "entry_current": component.get_entry_current(),
            "current": component.get_current(),
            "query": component.get_query().to_string(),
            "completion": component.get_completion().to_string(),
            "preview_title": component.get_preview_title().to_string(),
            "preview_content": component.get_preview_content().to_string(),
            "preview_kind": component.get_preview_kind().to_string(),
            "preview_monospace": component.get_preview_monospace(),
            "has_preview_image": component.get_has_preview_image(),
            "preview_image_size": if component.get_has_preview_image() {
                let size = component.get_preview_image().size();
                serde_json::json!([size.width, size.height])
            } else {
                serde_json::Value::Null
            },
            "search_open": component.get_search_open(),
            "search_focused": component.get_search_focused(),
            "snippet_mode": component.get_snippet_mode(),
            "snippet_editor_open": component.get_snippet_editor_open(),
            "snippet_editor_new": component.get_snippet_editor_new(),
            "clipboard_editor_open": component.get_clipboard_editor_mode(),
            "snippet_title": component.get_snippet_title().to_string(),
            "snippet_content": component.get_snippet_content().to_string(),
            "snippet_tags": component.get_snippet_tags().to_string(),
            "snippet_editor_error": component.get_snippet_editor_error().to_string(),
            "clipboard_content": component.get_snippet_content().to_string(),
            "clipboard_editor_error": component.get_snippet_editor_error().to_string(),
            "delete_confirmation": component.get_delete_confirmation(),
            "clear_confirmation": component.get_clear_confirmation(),
            "delete_title": component.get_delete_title().to_string(),
            "quick_primary_label": component.get_quick_primary_label().to_string(),
            "quick_status": component.get_quick_status().to_string(),
            "quick_status_error": component.get_quick_status_error(),
            "quick_menu_open": component.get_quick_menu_open(),
            "quick_menu_selected": component.get_quick_menu_selected(),
            "quick_actions": model_strings(&component.get_quick_actions()),
            "preview_kind_label": component.get_preview_kind_label().to_string(),
        })
    })
}

#[cfg(debug_assertions)]
pub(crate) fn debug_snapshot_settings() -> serde_json::Value {
    SETTINGS.with(|slot| {
        let borrowed = slot.borrow();
        let Some(component) = borrowed.as_ref() else {
            return serde_json::Value::Null;
        };
        use slint::Model as _;
        let tokens = |model: slint::ModelRc<slint::SharedString>| -> Vec<String> {
            model.iter().map(|token| token.to_string()).collect()
        };
        serde_json::json!({
            "tab": component.get_tab(),
            "error_text": component.get_error_text().to_string(),
            "tutorial_open": component.get_tutorial_open(),
            "script_editor_open": component.get_script_editor_open(),
            "script_source_draft": component.invoke_script_source().to_string(),
            "script_alias_draft": component.invoke_script_alias().to_string(),
            "script_alias_editor_open": component.get_script_alias_editor_open(),
            "script_alias_editor_name": component.get_script_alias_editor_name().to_string(),
            "script_alias_editor_error": component.get_script_alias_editor_error().to_string(),
            "script_alias_dialog_draft": component.invoke_script_alias_dialog().to_string(),
            "hold_delay": component.get_hold_delay(),
            "hold_delay_text": component.get_hold_delay_text().to_string(),
            "overlay_scale": component.get_overlay_scale(),
            "overlay_scale_text": component.get_overlay_scale_text().to_string(),
            "animations_mode": component.get_animations_mode(),
            "theme_mode": component.get_theme_mode(),
            "accent_mode": component.get_accent_mode(),
            "language_mode": component.get_language_mode(),
            "capture_enabled": component.get_capture_enabled(),
            "capture_images": component.get_capture_images(),
            "retention_days": component.get_retention_days(),
            "retention_text": component.get_retention_text().to_string(),
            "max_entries": component.get_max_entries(),
            "max_entries_text": component.get_max_entries_text().to_string(),
            "max_history_mib": component.get_max_history_mib(),
            "max_history_text": component.get_max_history_text().to_string(),
            "history_summary": component.get_history_summary().to_string(),
            "pause_keys": tokens(component.get_pause_keys()),
            "history_keys": tokens(component.get_history_keys()),
            "capture_keys": tokens(component.get_capture_keys()),
            "shortcut_exclusions": tokens(component.get_shortcut_exclusions()),
            "clipboard_exclusions": tokens(component.get_clipboard_exclusions()),
            "shortcut_exclusion_draft": component.get_shortcut_exclusion_draft().to_string(),
            "clipboard_exclusion_draft": component.get_clipboard_exclusion_draft().to_string(),
            "shortcut_exclusion_error": component.get_shortcut_exclusion_error().to_string(),
            "clipboard_exclusion_error": component.get_clipboard_exclusion_error().to_string(),
            "recording": component.get_recording(),
            "capture_tokens": tokens(component.get_capture_tokens()),
            "feedback_action": component.get_feedback_action(),
            "feedback_text": component.get_feedback_text().to_string(),
            "feedback_error": component.get_feedback_error(),
            "limit_open": component.get_limit_open(),
            "limit_title": component.get_limit_title().to_string(),
            "limit_summary": component.get_limit_summary().to_string(),
            "limit_value": component.get_limit_value().to_string(),
            "limit_removed": component.get_limit_removed().to_string(),
            "limit_freed": component.get_limit_freed().to_string(),
            "limit_warning": component.get_limit_warning().to_string(),
            "limit_confirm_label": component.get_limit_confirm_label().to_string(),
            "buddybar_ha_enabled": component.get_buddybar_ha_enabled(),
            "buddybar_ha_prefix": component.get_buddybar_ha_prefix().to_string(),
            "buddybar_ha_url_internal": component.get_buddybar_ha_url_internal().to_string(),
            "buddybar_ha_url_external": component.get_buddybar_ha_url_external().to_string(),
            "buddybar_ha_token_set": component.get_buddybar_ha_token_set(),
            "buddybar_ha_keep_open": component.get_buddybar_ha_keep_open(),
            "buddybar_ha_test_status": component.get_buddybar_ha_test_status().to_string(),
            "buddybar_ha_test_error": component.get_buddybar_ha_test_error(),
            "version": component.get_version().to_string(),
            "data_dir": component.get_data_dir().to_string(),
            "auto_update_check": component.get_auto_update_check(),
            "update_status": component.get_update_status().to_string(),
            "update_available": component.get_update_available(),
            "update_checking": component.get_update_checking(),
        })
    })
}

#[cfg(debug_assertions)]
pub(crate) fn debug_snapshot_catalog_editor() -> serde_json::Value {
    CATALOG_EDITOR.with(|slot| {
        let borrowed = slot.borrow();
        let Some(component) = borrowed.as_ref() else {
            return serde_json::Value::Null;
        };
        use slint::Model as _;
        let mut map = serde_json::Map::new();
        let mut profile_labels = Vec::new();
        let mut profile_rows = Vec::new();
        for row in component.get_profiles().iter() {
            profile_labels.push(format!("{} ({})", row.name, row.exe));
            profile_rows.push(serde_json::json!({
                "name": row.name.to_string(),
                "exe": row.exe.to_string(),
                "meta": row.meta.to_string(),
                "initial": row.initial.to_string(),
                "has_icon": row.has_icon,
                "custom": row.custom,
                "selected": row.selected,
            }));
        }
        let mut shortcut_labels = Vec::new();
        let mut shortcut_rows = Vec::new();
        for row in component.get_shortcuts().iter() {
            let keys: Vec<String> = row.keys.iter().map(|key| key.to_string()).collect();
            let label = if keys.is_empty() {
                format!("{}{}", if row.starred { "★ " } else { "" }, row.description)
            } else {
                format!(
                    "{}{} — {}",
                    if row.starred { "★ " } else { "" },
                    keys.join("+"),
                    row.description
                )
            };
            shortcut_labels.push(label.clone());
            shortcut_rows.push(serde_json::json!({
                "keys": keys,
                "description": row.description.to_string(),
                "detail": row.detail.to_string(),
                "starred": row.starred,
                "selected": row.selected,
                "label": label,
            }));
        }
        let string = |value: slint::SharedString| serde_json::Value::String(value.to_string());
        let insert = |map: &mut serde_json::Map<String, serde_json::Value>,
                      key: &str,
                      value: serde_json::Value| {
            map.insert(key.to_owned(), value);
        };
        insert(&mut map, "subtitle", string(component.get_subtitle()));
        insert(&mut map, "profile_rows", serde_json::json!(profile_rows));
        insert(&mut map, "profiles", serde_json::json!(profile_labels));
        insert(&mut map, "shortcut_rows", serde_json::json!(shortcut_rows));
        insert(&mut map, "shortcuts", serde_json::json!(shortcut_labels));
        insert(
            &mut map,
            "current_profile",
            serde_json::json!(component.get_current_profile()),
        );
        insert(
            &mut map,
            "current_shortcut",
            serde_json::json!(component.get_current_shortcut()),
        );
        insert(
            &mut map,
            "profile_count",
            string(component.get_profile_count()),
        );
        insert(
            &mut map,
            "profile_filter",
            string(component.get_profile_filter()),
        );
        insert(
            &mut map,
            "profile_name",
            string(component.get_profile_name()),
        );
        insert(&mut map, "profile_exe", string(component.get_profile_exe()));
        insert(
            &mut map,
            "profile_kind",
            string(component.get_profile_kind()),
        );
        insert(
            &mut map,
            "profile_custom",
            serde_json::json!(component.get_profile_custom()),
        );
        insert(
            &mut map,
            "has_profile",
            serde_json::json!(component.get_has_profile()),
        );
        insert(
            &mut map,
            "shortcut_count",
            string(component.get_shortcut_count()),
        );
        insert(
            &mut map,
            "has_shortcuts",
            serde_json::json!(component.get_has_shortcuts()),
        );
        insert(&mut map, "empty_title", string(component.get_empty_title()));
        insert(&mut map, "empty_hint", string(component.get_empty_hint()));
        insert(
            &mut map,
            "has_editor",
            serde_json::json!(component.get_has_editor()),
        );
        insert(
            &mut map,
            "editor_title",
            string(component.get_editor_title()),
        );
        insert(
            &mut map,
            "editor_save_label",
            string(component.get_editor_save_label()),
        );
        insert(&mut map, "editor_kind", string(component.get_editor_kind()));
        insert(
            &mut map,
            "editor_custom",
            serde_json::json!(component.get_editor_custom()),
        );
        insert(
            &mut map,
            "editor_existing",
            serde_json::json!(component.get_editor_existing()),
        );
        insert(
            &mut map,
            "editor_starred",
            serde_json::json!(component.get_editor_starred()),
        );
        insert(&mut map, "editor_uses", string(component.get_editor_uses()));
        insert(&mut map, "app_name", string(component.get_app_name()));
        insert(
            &mut map,
            "display_name",
            string(component.get_display_name()),
        );
        insert(&mut map, "description", string(component.get_description()));
        insert(
            &mut map,
            "description_error",
            string(component.get_description_error()),
        );
        insert(&mut map, "keys", string(component.get_keys()));
        insert(
            &mut map,
            "key_tokens",
            serde_json::json!(model_strings(&component.get_key_tokens())),
        );
        insert(&mut map, "keys_error", string(component.get_keys_error()));
        insert(&mut map, "filter", string(component.get_filter()));
        insert(
            &mut map,
            "profile_deletable",
            serde_json::json!(component.get_profile_deletable()),
        );
        insert(
            &mut map,
            "shortcut_selected",
            serde_json::json!(component.get_shortcut_selected()),
        );
        insert(
            &mut map,
            "shortcut_deletable",
            serde_json::json!(component.get_shortcut_deletable()),
        );
        insert(
            &mut map,
            "capture_active",
            serde_json::json!(component.get_capture_active()),
        );
        insert(
            &mut map,
            "capture_tokens",
            serde_json::json!(model_strings(&component.get_capture_tokens())),
        );
        insert(
            &mut map,
            "capture_hint",
            string(component.get_capture_hint()),
        );
        insert(
            &mut map,
            "capture_warn",
            serde_json::json!(component.get_capture_warn()),
        );
        insert(
            &mut map,
            "has_defaults",
            serde_json::json!(component.get_has_defaults()),
        );
        insert(
            &mut map,
            "default_key_tokens",
            serde_json::json!(model_strings(&component.get_default_key_tokens())),
        );
        insert(
            &mut map,
            "restore_enabled",
            serde_json::json!(component.get_restore_enabled()),
        );
        insert(
            &mut map,
            "default_hint",
            string(component.get_default_hint()),
        );
        insert(&mut map, "dirty", serde_json::json!(component.get_dirty()));
        insert(&mut map, "editor_note", string(component.get_editor_note()));
        insert(
            &mut map,
            "profile_dialog_open",
            serde_json::json!(component.get_profile_dialog_open()),
        );
        insert(
            &mut map,
            "profile_dialog_title",
            string(component.get_profile_dialog_title()),
        );
        insert(
            &mut map,
            "profile_name_error",
            string(component.get_profile_name_error()),
        );
        insert(
            &mut map,
            "profile_app_error",
            string(component.get_profile_app_error()),
        );
        insert(
            &mut map,
            "profile_has_icon",
            serde_json::json!(component.get_profile_has_icon()),
        );
        insert(
            &mut map,
            "profile_icon_draft_has",
            serde_json::json!(component.get_profile_icon_draft_has()),
        );
        insert(
            &mut map,
            "profile_icon_initial",
            string(component.get_profile_icon_initial()),
        );
        insert(
            &mut map,
            "profile_icon_status",
            string(component.get_profile_icon_status()),
        );
        insert(
            &mut map,
            "profile_icon_error",
            string(component.get_profile_icon_error()),
        );
        insert(
            &mut map,
            "profile_icon_reset_enabled",
            serde_json::json!(component.get_profile_icon_reset_enabled()),
        );
        insert(
            &mut map,
            "delete_profile_open",
            serde_json::json!(component.get_delete_profile_open()),
        );
        insert(
            &mut map,
            "delete_profile_name",
            string(component.get_delete_profile_name()),
        );
        insert(
            &mut map,
            "delete_profile_detail",
            string(component.get_delete_profile_detail()),
        );
        insert(
            &mut map,
            "delete_shortcut_open",
            serde_json::json!(component.get_delete_shortcut_open()),
        );
        insert(
            &mut map,
            "delete_shortcut_name",
            string(component.get_delete_shortcut_name()),
        );
        insert(&mut map, "status", string(component.get_status()));
        insert(
            &mut map,
            "status_tone",
            serde_json::json!(component.get_status_tone()),
        );
        serde_json::Value::Object(map)
    })
}

#[cfg(test)]
mod tests {
    use super::{
        BuddybarShellView, buddybar_window_height, selected_grid_row, split_keycaps, tag_border,
        tag_color,
    };

    #[test]
    fn horizontal_selection_changes_do_not_scroll_to_another_grid_row() {
        assert_eq!(selected_grid_row(5, 5), selected_grid_row(6, 5));
        assert_eq!(selected_grid_row(6, 5), selected_grid_row(7, 5));
        assert_eq!(selected_grid_row(7, 5), 0);
        assert_eq!(selected_grid_row(8, 5), 1);
        assert_eq!(selected_grid_row(0, 5), 0);
    }

    #[test]
    fn shortcut_chords_are_rendered_as_individual_keycaps() {
        assert_eq!(
            split_keycaps("Ctrl+Shift+T"),
            ["Ctrl", "Shift", "T"]
                .map(slint::SharedString::from)
                .to_vec()
        );
        assert!(split_keycaps("").is_empty());
    }

    #[test]
    fn snippet_tag_colors_are_stable_and_distinguish_common_tags() {
        assert_eq!(tag_color("work"), tag_color("work"));
        assert_ne!(tag_color("work"), tag_color("email"));
        assert_eq!(tag_border("work"), tag_border("work"));
        assert_ne!(tag_border("work"), tag_border("email"));
    }

    #[test]
    fn compact_height_applies_without_shell_and_yields_to_dialogs() {
        let mut shell = BuddybarShellView::default();
        assert_eq!(buddybar_window_height(true, true, &shell, false, 10), 70.0);
        assert_eq!(
            buddybar_window_height(false, true, &shell, false, 10),
            560.0
        );
        assert_eq!(
            buddybar_window_height(true, false, &shell, false, 10),
            560.0
        );
        shell.dialog_open = true;
        assert_eq!(buddybar_window_height(true, true, &shell, false, 10), 430.0);
        shell.dialog_open = false;
        shell.request = true;
        shell.status = "ok".into();
        assert_eq!(
            buddybar_window_height(false, false, &shell, false, 10),
            225.0
        );
        assert_eq!(
            buddybar_window_height(false, false, &shell, false, 78),
            240.0
        );
    }
}
