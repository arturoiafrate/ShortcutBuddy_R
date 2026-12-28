use crate::{
    app::{self, Action, Key, MonitorState, Session, WindowId},
    buddybar_script, script_dialogs, script_files,
    shortcuts::{self, Key as ShortcutKey, KeyEvent, NamedKey},
    ui::{
        self, BuddybarRowView, BuddybarShellView, CatalogEditorView, CatalogProfileRowView,
        CatalogShortcutRowView, Overlay, SettingsView, SnippetPickRowView,
    },
};
use crate::{
    clipboard::{self, LimitImpact, LimitKind},
    crypto::{Cipher, KEY_BYTES},
    history_cache::HistoryCache,
    icons::{self, IconError},
    images, quick_actions, settings,
    settings::{
        AnimationMode, HotkeyAction, LanguageMode, Settings, ShellPrefixError, ShellRoute,
        ShellTerminal,
    },
    snippet_transfer::{self, TransferError, TransferSnippet},
    snippets::{self, Identity},
    storage::{
        CatalogProfile, CatalogShortcut, History, IconSource, SavedCapture, ScriptLanguage,
        Snippet, UpdateEntryOutcome, encrypted_schema_version,
    },
    text_expansion::{self, LocalDateTime},
    update,
    writer::Writer,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    ffi::c_void,
    fs::{File, OpenOptions},
    io::Read,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows::Win32::Foundation::{
    COLORREF, CloseHandle, ERROR_CLASS_ALREADY_EXISTS, GetLastError, GlobalFree, HINSTANCE, HLOCAL,
    HWND, LPARAM, LRESULT, LocalFree, POINT, RECT, SetLastError, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DEFAULT_CHARSET,
    DEFAULT_PITCH, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
    DT_WORDBREAK, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, GetDIBits, GetMonitorInfoW,
    GetObjectW, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow, OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, SetWindowRgn, TRANSPARENT,
};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, COPYDATASTRUCT, CloseClipboard, EmptyClipboard, GetClipboardData,
    GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, GetKeyboardState, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, ReleaseCapture, SendInput, SetCapture,
    SetFocus, ToUnicodeEx, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F2,
    VK_F3, VK_INSERT, VK_K, VK_LCONTROL, VK_LEFT, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU,
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ExtractIconExW, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    FileOpenDialog, IFileOpenDialog, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, RemoveWindowSubclass, SHFILEINFOW, SHGFI_ICON,
    SHGFI_SMALLICON, SHGetFileInfoW, SIGDN_FILESYSPATH, SetWindowSubclass, Shell_NotifyIconW,
    ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DispatchMessageW,
    EVENT_OBJECT_DESTROY, EVENT_SYSTEM_FOREGROUND, FindWindowW, GA_ROOT, GWL_EXSTYLE, GWL_STYLE,
    GetAncestor, GetClassNameW, GetClientRect, GetCursorPos, GetForegroundWindow, GetIconInfo,
    GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HC_ACTION, HHOOK, HICON,
    HWND_MESSAGE, HWND_TOPMOST, ICON_BIG, ICON_SMALL, ICONINFO, IDI_APPLICATION, IsWindow,
    KBDLLHOOKSTRUCT, LoadIconW, MA_NOACTIVATE, MSG, MSLLHOOKSTRUCT, OBJID_WINDOW, PM_REMOVE,
    PeekMessageW, PostMessageW, SPI_GETCLIENTAREAANIMATION, SW_HIDE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow,
    SystemParametersInfoW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WINDOW_EX_STYLE, WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
    WM_COPYDATA, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_NCDESTROY, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETICON, WM_SIZE, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_USER, WNDCLASSW, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WindowFromPoint,
};

#[cfg(debug_assertions)]
mod debug;
mod processes;
mod shell;

const TO_UNICODE_NO_STATE_CHANGE: u32 = 4;
const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const HISTORY_WINDOW_ROWS: usize = 40;
const PINNED_WINDOW_ROWS: usize = 12;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct HistoryWindowState {
    visible: bool,
    snippet_mode: bool,
    result_count: usize,
    pinned_count: usize,
    pinned_start: usize,
    pinned_len: usize,
    entries_start: usize,
    entries_len: usize,
}

const BACKGROUND_JOB_LIMIT: usize = 3;

struct BackgroundJob {
    name: String,
    label: String,
    cancel: Arc<AtomicBool>,
}

struct MetadataCache {
    scripts: Option<Vec<crate::storage::BuddybarScript>>,
    expansions: Option<Vec<crate::storage::TextExpansion>>,
    ai_keys: HashSet<crate::ai::AiProvider>,
    ha_token_set: bool,
}

impl MetadataCache {
    fn load(history: &History) -> Self {
        Self {
            scripts: history.buddybar_scripts().ok(),
            expansions: history.text_expansions().ok(),
            ai_keys: crate::ai::AiProvider::ALL
                .into_iter()
                .filter(|provider| matches!(history.ai_api_key(*provider), Ok(Some(_))))
                .collect(),
            ha_token_set: matches!(history.ha_token(), Ok(Some(_))),
        }
    }
}

fn refresh_metadata(runtime: &mut Runtime) {
    runtime.metadata = MetadataCache::load(&runtime.history);
}

struct Runtime {
    session: Session,
    started: Instant,
    timer_active: bool,
    overlay_hwnd: isize,
    pending_delivery: Option<(WindowId, shortcuts::ProfileId, usize)>,
    pending_catalog_delivery: Option<CatalogDelivery>,
    monitor: MonitorState,
    history: History,
    metadata: MetadataCache,
    catalog_cache: std::collections::HashMap<String, Option<CatalogProfile>>,
    writer: Option<Writer>,
    capture_enabled: bool,
    capture_paused: bool,
    capture_toggle: HotkeyState,
    buddybar_hotkey: HotkeyState,
    buddybar_visible: bool,
    buddybar_activating: bool,
    buddybar_query: String,
    buddybar_selected: usize,
    buddybar_targets: Vec<BuddybarTarget>,
    buddybar_shell_launch_failed: bool,
    buddybar_inline_shell: Option<InlineShell>,
    buddybar_running_script_id: Option<i64>,
    background_jobs: Vec<BackgroundJob>,
    buddybar_pending_script: Option<PendingScriptConsent>,
    buddybar_snippet_pick: Option<PendingSnippetPicker>,
    buddybar_dialog: Option<PendingDialog>,
    buddybar_web_search_failed: bool,
    buddybar_file_open_failed: bool,
    file_search_outcome: Option<FileSearchOutcome>,
    file_search_inflight: Option<String>,
    file_search_seq: u64,
    file_search_cancel: Option<Arc<AtomicBool>>,
    buddybar_kill_active: bool,
    buddybar_kill_feedback: String,
    buddybar_kill_error: String,
    kill_processes: Option<Vec<crate::processes::ProcessInfo>>,
    kill_loading: bool,
    kill_seq: u64,
    ai_request: Option<Arc<AtomicBool>>,
    ha_snapshot: Option<HaSnapshot>,
    ha_fetch_inflight: bool,
    ha_fetch_seq: u64,
    ha_last_attempt: Option<Instant>,
    ha_auth_error: bool,
    ha_feedback: String,
    ha_refresh_error: Option<String>,
    ha_preferred_url: Option<(String, Instant)>,
    ha_test_inflight: bool,
    ha_test_seq: u64,
    ha_test_status: String,
    ha_test_error: bool,
    buddybar_apps: Vec<InstalledApp>,
    buddybar_apps_loaded: bool,
    buddybar_apps_loading: bool,
    history_hotkey: HotkeyState,
    pause_hotkey: HotkeyState,
    history_tab: HotkeyState,
    settings: Settings,
    settings_visible: bool,
    settings_was_running: bool,
    settings_tab: i32,
    data_dir: String,
    settings_error: String,
    settings_recording: Option<HotkeyAction>,
    settings_capture: Option<ShortcutCapture>,
    settings_feedback_action: Option<HotkeyAction>,
    settings_feedback: String,
    settings_feedback_error: bool,
    settings_pending_limit: Option<PendingLimit>,
    settings_shortcut_exclusion_draft: String,
    settings_clipboard_exclusion_draft: String,
    settings_shortcut_exclusion_error: String,
    settings_clipboard_exclusion_error: String,
    settings_picker: Option<SettingsExclusionKind>,
    settings_transfer_status: String,
    settings_transfer_status_error: bool,
    settings_script_edit_id: Option<i64>,
    settings_script_draft: Option<(String, String, String, ScriptLanguage, String)>,
    settings_script_delete_id: Option<i64>,
    settings_script_alias_target: Option<(i64, String, String)>,
    settings_script_alias_error: String,
    settings_expansion_edit_id: Option<i64>,
    settings_expansion_draft: Option<(String, String)>,
    settings_expansion_delete_id: Option<i64>,
    update_checking: bool,
    update_check_id: u64,
    update_result: Option<Result<update::CheckResult, ()>>,
    update_notified_version: Option<String>,
    own_clipboard_sequence: Option<u32>,
    history_visible: bool,
    history_activating: bool,
    history_key_up_to_swallow: Option<u32>,
    history_search_open: bool,
    history_search_focused: bool,
    cache: HistoryCache,
    cache_loaded: bool,
    cache_loading: bool,
    cache_load_seq: u64,
    cache_reload_after_load: bool,
    preview_image_inflight: Option<i64>,
    preview_image_seq: u64,
    history_query: String,
    history_kind_filter: crate::history_cache::KindFilter,
    history_selected: usize,
    history_matches: Vec<usize>,
    history_window: HistoryWindowState,
    snippet_mode: bool,
    snippet_query: String,
    snippet_selected: usize,
    snippet_matches: Vec<usize>,
    snippet_editor_visible: bool,
    snippet_editor_mode: SnippetEditorMode,
    snippet_saving: bool,
    delete_confirmation: bool,
    pending_snippet_delete: Option<i64>,
    clear_history_confirmation: bool,
    delete_title: String,
    history_destination: Option<WindowId>,
    pending_history_paste: Option<(WindowId, Instant)>,
    quick_status: String,
    quick_status_error: bool,
    quick_menu_open: bool,
    quick_menu_selected: usize,
    quick_pending_text: Option<String>,
    search_query: String,
    visible_indices: Vec<usize>,
    active_catalog: Option<CatalogProfile>,
    pending_catalog_restore: Option<PendingCatalogRestore>,
    catalog_consumed_keys: HashSet<u32>,
    catalog_editor_visible: bool,
    catalog_editor_was_running: bool,
    editor_profile_id: Option<i64>,
    editor_profile_indices: Vec<i64>,
    editor_profile_filter: String,
    editor_shortcut_id: Option<i64>,
    editor_new_shortcut: bool,
    editor_shortcut_indices: Vec<usize>,
    editor_filter: String,
    editor_keys_storage: String,
    editor_profile_draft: Option<(String, String)>,
    editor_profile_dialog: Option<ProfileDialogMode>,
    editor_profile_icon_action: IconDraftAction,
    editor_profile_icon_preview: Option<Vec<u8>>,
    editor_profile_icon_source: Option<IconSource>,
    editor_profile_icon_error: String,
    icon_extraction_attempted: HashSet<(i64, String)>,
    pending_icon_extractions: HashSet<i64>,
    editor_description_draft: Option<String>,
    editor_profile_dirty: bool,
    editor_shortcut_dirty: bool,
    editor_description_error: String,
    editor_keys_error: String,
    editor_profile_name_error: String,
    editor_profile_app_error: String,
    editor_delete_profile: bool,
    editor_delete_shortcut: bool,
    editor_capture_hint: String,
    editor_capture_warn: bool,
    editor_status: String,
    editor_status_tone: u8,
    editor_active_pane: EditorPane,
    key_capture: Option<ShortcutCapture>,
    #[cfg(debug_assertions)]
    debug: Option<debug::Runtime>,
}

#[derive(Clone)]
enum BuddybarTarget {
    Clipboard(i64),
    Snippet(i64),
    Application(String),
    Shell(Option<String>),
    InlineShell(String),
    Script(i64, Vec<String>),
    Ask(crate::ai::AiProvider, String),
    WebSearch(crate::search::SearchEngine, String),
    File(std::path::PathBuf, bool),
    Kill(crate::processes::ProcessInfo),
    HaAction {
        entity_id: String,
        verb: crate::home_assistant::ActionVerb,
    },
    HaDetail(String),
    CompleteReference(String),
    ExpansionBuiltin(&'static str),
    Expansion(i64),
    Catalog,
    History,
    SnippetSearch,
    Settings,
}

enum InlineShell {
    Running(Arc<AtomicBool>),
    Finished(Result<shell::Output, ()>),
}

struct FileSearchOutcome {
    key: String,
    hits: Vec<crate::fs_search::FsHit>,
    message: String,
}

struct HaSnapshot {
    entities: Vec<crate::home_assistant::Entity>,
    fetched_at: Instant,
}

const HA_SNAPSHOT_TTL: Duration = Duration::from_secs(15);
const HA_RETRY_INTERVAL: Duration = Duration::from_secs(30);
const HA_PREFERRED_TTL: Duration = Duration::from_secs(300);

struct PendingScriptConsent {
    id: i64,
    name: String,
    source: String,
    language: ScriptLanguage,
    args: Vec<String>,
    folders: Vec<String>,
    folder_error: String,
}

struct PendingSnippetPicker {
    query: String,
    selected: usize,
    respond: mpsc::Sender<Result<Option<String>, String>>,
}

struct PendingDialog {
    request: script_dialogs::DialogRequest,
    selected: usize,
    respond: mpsc::Sender<Result<Option<String>, String>>,
}

fn add_pending_script_folder(pending: &mut PendingScriptConsent, input: &str) -> bool {
    pending.folder_error.clear();
    match Path::new(input).canonicalize() {
        Ok(path) if path.is_dir() => {
            let folder = script_files::normalize_path_text(&path.to_string_lossy());
            if !pending
                .folders
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&folder))
            {
                pending.folders.push(folder);
            }
            true
        }
        _ => {
            pending.folder_error = crate::lang::t("Scegli una cartella esistente.").into();
            false
        }
    }
}

fn cancel_file_search(runtime: &mut Runtime) {
    if let Some(cancel) = runtime.file_search_cancel.take() {
        cancel.store(true, Ordering::Relaxed);
    }
    runtime.file_search_seq = runtime.file_search_seq.wrapping_add(1);
    runtime.file_search_inflight = None;
}

fn reset_kill_processes(runtime: &mut Runtime) {
    runtime.buddybar_kill_active = false;
    runtime.buddybar_kill_feedback.clear();
    runtime.buddybar_kill_error.clear();
    runtime.kill_seq = runtime.kill_seq.wrapping_add(1);
    runtime.kill_processes = None;
    runtime.kill_loading = false;
}

fn cancel_ha_fetch(runtime: &mut Runtime) {
    runtime.ha_fetch_seq = runtime.ha_fetch_seq.wrapping_add(1);
    runtime.ha_fetch_inflight = false;
}

fn reset_ha_fetch_state(runtime: &mut Runtime) {
    cancel_ha_fetch(runtime);
    runtime.ha_last_attempt = None;
    runtime.ha_auth_error = false;
}

fn invalidate_ha_cache(runtime: &mut Runtime) {
    cancel_ha_fetch(runtime);
    runtime.ha_snapshot = None;
    runtime.ha_last_attempt = None;
    runtime.ha_auth_error = false;
    runtime.ha_refresh_error = None;
    runtime.ha_preferred_url = None;
    runtime.ha_test_seq = runtime.ha_test_seq.wrapping_add(1);
    runtime.ha_test_inflight = false;
    runtime.ha_test_status.clear();
    runtime.ha_test_error = false;
}

fn catalog_profile_cached(runtime: &mut Runtime, executable: &str) -> Option<CatalogProfile> {
    let key = executable.to_lowercase();
    if let Some(cached) = runtime.catalog_cache.get(&key) {
        return cached.clone();
    }
    match runtime.history.catalog_profile(executable) {
        Ok(profile) => {
            runtime.catalog_cache.insert(key, profile.clone());
            profile
        }
        Err(error) => {
            eprintln!("[catalog] could not load app profile: {error}");
            None
        }
    }
}

fn invalidate_catalog_cache(runtime: &mut Runtime) {
    runtime.catalog_cache.clear();
}

fn ha_urls(runtime: &Runtime) -> Vec<crate::home_assistant::Endpoint> {
    let preferred = runtime
        .ha_preferred_url
        .as_ref()
        .filter(|(_, at)| at.elapsed() < HA_PREFERRED_TTL)
        .map(|(url, _)| url.as_str());
    crate::home_assistant::endpoints(
        &runtime.settings.buddybar_ha_url_internal,
        &runtime.settings.buddybar_ha_url_external,
        preferred,
    )
}

#[cfg(debug_assertions)]
fn ha_debug_simulated(runtime: &Runtime) -> bool {
    runtime.debug.is_some()
}

#[cfg(not(debug_assertions))]
fn ha_debug_simulated(_runtime: &Runtime) -> bool {
    false
}

fn cancel_inline_shell(runtime: &mut Runtime) {
    runtime.buddybar_running_script_id = None;
    runtime.buddybar_snippet_pick = None;
    runtime.buddybar_dialog = None;
    if let Some(InlineShell::Running(cancelled)) = runtime.buddybar_inline_shell.take() {
        cancelled.store(true, Ordering::Relaxed);
    }
}

struct InstalledApp {
    name: String,
    launch: String,
    source: String,
    icon: Option<(Vec<u8>, u32, u32)>,
}

#[derive(Default)]
struct ShortcutCapture {
    held_keys: HashSet<String>,
    tokens: Vec<String>,
    has_primary: bool,
}

#[derive(Debug, Eq, PartialEq)]
enum ShortcutCaptureUpdate {
    Continue,
    Cancel,
    Unsupported,
    Complete(Vec<String>),
}

#[derive(Clone, Copy)]
struct PendingCatalogRestore {
    app_id: i64,
    shortcut_id: i64,
}

#[derive(Clone, Copy)]
struct PendingLimit {
    kind: LimitKind,
    value: u32,
    impact: LimitImpact,
}

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttributeData {
    attribute: u32,
    data: *mut core::ffi::c_void,
    size: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttributeData) -> i32;

type RefreshedCatalogView = Option<(Vec<String>, Vec<bool>, usize, usize, String, bool)>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CatalogKeyAction {
    ToggleFavorite,
    RequestRestore,
    ConfirmRestore,
    CancelRestore,
}

struct CatalogDelivery {
    destination: WindowId,
    app_id: i64,
    shortcut_id: i64,
    events: Vec<KeyEvent>,
    label: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SnippetEditorMode {
    Closed,
    New,
    Edit(i64),
    Clipboard(i64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProfileDialogMode {
    New,
    Edit(i64),
}

#[derive(Clone, Debug, Default)]
enum IconDraftAction {
    #[default]
    Keep,
    SetUploaded(Vec<u8>),
    SetAuto {
        png: Vec<u8>,
        source: String,
    },
    Reset,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EditorPane {
    Profiles,
    Shortcuts,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SnippetSaveTarget {
    Create,
    Update(i64),
}

#[derive(Default)]
struct HotkeyState {
    key_down: bool,
    triggered: bool,
}

static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();

type UiCompletion = Box<dyn FnOnce() + Send + 'static>;

static WRITER_COMPLETIONS: OnceLock<Mutex<Vec<UiCompletion>>> = OnceLock::new();

fn writer_completions() -> &'static Mutex<Vec<UiCompletion>> {
    WRITER_COMPLETIONS.get_or_init(|| Mutex::new(Vec::new()))
}

fn queue_writer_completion(completion: impl FnOnce() + Send + 'static) {
    writer_completions()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(Box::new(completion));
}

fn schedule_writer_drain() {
    WRITER_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::Repeated,
            Duration::from_millis(10),
            drain_writer_completions,
        );
    });
}

fn drain_writer_completions() {
    loop {
        let completions = std::mem::take(
            &mut *writer_completions()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        if completions.is_empty() {
            break;
        }
        for completion in completions {
            completion();
        }
    }
    let pending = with_runtime(|runtime| {
        runtime
            .writer
            .as_ref()
            .is_some_and(|writer| writer.pending() > 0)
    });
    let queue_empty = writer_completions()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .is_empty();
    if !pending && queue_empty {
        WRITER_TIMER.with(|timer| timer.borrow().stop());
    }
}

#[cfg(debug_assertions)]
fn flush_writer_for_debug() {
    let flushed = with_runtime(|runtime| runtime.writer.as_ref().is_none_or(Writer::flush));
    if flushed {
        drain_writer_completions();
    }
}

struct Hooks {
    keyboard: HHOOK,
    foreground: HWINEVENTHOOK,
    destroyed: HWINEVENTHOOK,
}

struct Tray {
    hwnd: HWND,
    icon: HICON,
}

struct ScriptNotification {
    hwnd: Option<HWND>,
    text: String,
    detail: Option<(String, String)>,
    cancel_job: Option<Arc<AtomicBool>>,
    dpi: u32,
}

struct NotificationViewerState {
    heading: String,
    body: String,
    cancel_job: Option<Arc<AtomicBool>>,
}

thread_local! {
    static PREVIEW_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static BOOT_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static DELIVERY_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static HISTORY_PASTE_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static HISTORY_FOCUS_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static BUDDYBAR_FOCUS_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static UPDATE_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static UPDATE_TIMEOUT_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static WRITER_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static HOOKS: RefCell<Option<Hooks>> = const { RefCell::new(None) };
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    static SCRIPT_NOTIFICATION: RefCell<Option<ScriptNotification>> = const { RefCell::new(None) };
    static SCRIPT_NOTIFICATION_TIMER: RefCell<slint::Timer> = RefCell::new(slint::Timer::default());
    static NOTIFICATION_PRESSED: Cell<bool> = const { Cell::new(false) };
    static NOTIFICATION_VIEWER_STATE: RefCell<Option<NotificationViewerState>> =
        const { RefCell::new(None) };
    static PICKER_HOOK: RefCell<Option<HHOOK>> = const { RefCell::new(None) };
    static TRAY_MENU_HOOK: RefCell<Option<HHOOK>> = const { RefCell::new(None) };
    static TRAY_MENU_OPEN: Cell<bool> = const { Cell::new(false) };
    static TRAY_MENU_SHOWN_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    static PICKER_LEFT_DOWN: Cell<bool> = const { Cell::new(false) };
    static PICKER_RIGHT_DOWN: Cell<bool> = const { Cell::new(false) };
    static PICKER_CLICK_POINT: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static BOOT_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn system_animations_enabled() -> bool {
    let mut enabled = windows::core::BOOL(1);
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_err() || enabled.as_bool()
}

fn system_ui_is_english() -> bool {
    // Primary language of the Windows install; only it/en ship as UI languages.
    let lang_id = unsafe { windows::Win32::Globalization::GetSystemDefaultUILanguage() };
    lang_id & 0x3FF == 0x09
}

fn system_uses_dark_theme() -> bool {
    let mut light_theme: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            windows::core::w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light_theme as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status.0 == 0 && light_theme == 0
}

const FALLBACK_ACCENT: [u8; 3] = [0x77, 0x8a, 0xfa];

fn windows_accent_color() -> [u8; 3] {
    type DwmGetColorizationColorFn = unsafe extern "system" fn(*mut u32, *mut i32) -> i32;
    let Ok(module) = (unsafe { GetModuleHandleW(windows::core::w!("dwmapi.dll")) }) else {
        return FALLBACK_ACCENT;
    };
    let Some(function) =
        (unsafe { GetProcAddress(module, windows::core::s!("DwmGetColorizationColor")) })
    else {
        return FALLBACK_ACCENT;
    };
    // SAFETY: dwmapi exports this function with the declared Win32 ABI.
    let colorization: DwmGetColorizationColorFn = unsafe { std::mem::transmute(function) };
    let mut color = 0u32;
    let mut opaque_blend = 0i32;
    if unsafe { colorization(&mut color, &mut opaque_blend) } < 0 {
        return FALLBACK_ACCENT;
    }
    let rgb = [
        ((color >> 16) & 0xff) as u8,
        ((color >> 8) & 0xff) as u8,
        (color & 0xff) as u8,
    ];
    if rgb == [0, 0, 0] {
        FALLBACK_ACCENT
    } else {
        rgb
    }
}

fn theme_palette(settings: &Settings) -> (bool, [u8; 3]) {
    (
        settings.theme().resolves_dark(system_uses_dark_theme()),
        windows_accent_color(),
    )
}

fn refresh_theme_from_runtime() {
    let (dark, accent) = with_runtime(|runtime| theme_palette(&runtime.settings));
    ui::set_theme_palette(dark, accent);
    refresh_open_backdrops();
    refresh_script_notification_theme();
}

fn refresh_open_backdrops() {
    if ui::is_headless() {
        return;
    }
    if let Some(hwnd) = ui::hwnd() {
        let hwnd = HWND(hwnd as *mut _);
        ui::set_native_backdrop(set_acrylic_backdrop(hwnd));
    }
    if let Some(hwnd) = ui::history_hwnd() {
        let hwnd = HWND(hwnd as *mut _);
        ui::set_history_native_backdrop(set_acrylic_backdrop(hwnd));
    }
}

pub(crate) fn refresh_theme_if_possible() {
    let Some(runtime) = RUNTIME.get() else {
        return;
    };
    let Ok(runtime) = runtime.try_lock() else {
        return;
    };
    let (dark, accent) = theme_palette(&runtime.settings);
    drop(runtime);
    ui::set_theme_palette(dark, accent);
    refresh_open_backdrops();
    refresh_script_notification_theme();
}

const ROUNDED_WINDOW_SUBCLASS_ID: usize = 0x524F_554E;
const ROUNDED_WINDOW_RADIUS: f32 = 20.0;

fn set_rounded_window_region(hwnd: HWND, width: i32, height: i32) {
    if width <= 0 || height <= 0 {
        return;
    }
    let dpi = i64::from(unsafe { GetDpiForWindow(hwnd) }.max(96));
    let diameter = (((ROUNDED_WINDOW_RADIUS * 2.0 * dpi as f32) / 96.0).round() as i32).max(1);
    let region = unsafe { CreateRoundRectRgn(0, 0, width, height, diameter, diameter) };
    if region.0.is_null() {
        return;
    }
    if unsafe { SetWindowRgn(hwnd, Some(region), true) } == 0 {
        let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
    }
}

unsafe extern "system" fn rounded_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid: usize,
    _refdata: usize,
) -> LRESULT {
    if uid == ROUNDED_WINDOW_SUBCLASS_ID {
        match message {
            WM_SIZE => {
                let width = i32::from((lparam.0 & 0xffff) as u16);
                let height = i32::from(((lparam.0 >> 16) & 0xffff) as u16);
                set_rounded_window_region(hwnd, width, height);
            }
            WM_NCDESTROY => {
                let _ = unsafe {
                    RemoveWindowSubclass(
                        hwnd,
                        Some(rounded_window_proc),
                        ROUNDED_WINDOW_SUBCLASS_ID,
                    )
                };
            }
            _ => {}
        }
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

pub(crate) fn apply_rounded_window(hwnd: isize) {
    let hwnd = HWND(hwnd as *mut _);
    if hwnd.0.is_null() {
        return;
    }
    let _ = unsafe {
        SetWindowSubclass(
            hwnd,
            Some(rounded_window_proc),
            ROUNDED_WINDOW_SUBCLASS_ID,
            0,
        )
    };
    // Winit keeps WS_CAPTION on frameless windows for Aero Snap; strip it so the
    // native title bar cannot paint over Slint's custom header.
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
    let frameless = style & !(WS_CAPTION.0 as isize);
    if frameless != style {
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_STYLE, frameless);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        set_rounded_window_region(hwnd, rect.right - rect.left, rect.bottom - rect.top);
    }
}

pub(crate) fn animations_enabled() -> bool {
    let preference = RUNTIME
        .get()
        .map(|runtime| {
            runtime
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .settings
                .animations()
        })
        .unwrap_or(AnimationMode::System);
    preference.enabled(system_animations_enabled())
}

const TRAY_CALLBACK: u32 = WM_APP + 1;
const PICKER_CALLBACK: u32 = WM_APP + 2;
pub(crate) fn run() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(debug_assertions)]
    let debug_config = debug::Config::from_args()?;
    #[cfg(not(debug_assertions))]
    let debug_active = false;
    #[cfg(debug_assertions)]
    let debug_active = debug_config.is_some();
    #[cfg(debug_assertions)]
    let database_path = match &debug_config {
        Some(config) => config.prepare_database_path()?,
        None => history_database_path()?,
    };
    #[cfg(not(debug_assertions))]
    let database_path = history_database_path()?;
    let data_dir = database_path
        .parent()
        .map(|directory| directory.display().to_string())
        .unwrap_or_default();
    let cipher = load_or_create_cipher(&database_path)?;
    let writer_cipher = cipher.duplicate();
    let mut history = History::open(&database_path, cipher)
        .map_err(|_| "could not open ShortcutBuddy clipboard history database")?;
    let preferences = history
        .preferences()
        .map_err(|_| "could not read ShortcutBuddy settings")?;
    let settings = Settings::load(&preferences);
    let (theme_dark, theme_accent) = theme_palette(&settings);
    ui::set_theme_palette(theme_dark, theme_accent);
    #[cfg(debug_assertions)]
    let language = debug_config
        .as_ref()
        .and_then(|config| config.language)
        .unwrap_or_else(|| settings.language().resolve(system_ui_is_english()));
    #[cfg(not(debug_assertions))]
    let language = settings.language().resolve(system_ui_is_english());
    crate::lang::set(language);
    history.set_rules(settings.clipboard_rules());
    history
        .prune_expired_now()
        .map_err(|_| "could not apply ShortcutBuddy retention setting")?;
    let writer_history = History::open_writer(&database_path, writer_cipher)
        .map_err(|_| "could not open ShortcutBuddy database writer")?;
    let writer = Writer::spawn(writer_history, 64)
        .map_err(|_| "could not start ShortcutBuddy database writer")?;
    let capture_enabled = history
        .capture_enabled()
        .map_err(|_| "could not read ShortcutBuddy clipboard capture setting")?;
    let overlay = Overlay::new()?;
    // Must run after the first component exists; @tr bindings re-evaluate on the change.
    if language == crate::lang::Lang::English && slint::select_bundled_translation("en").is_err() {
        eprintln!("bundled English translations are unavailable");
    }
    ui::init_history(handle_history_action, handle_quick_action)?;
    ui::init_buddybar(handle_buddybar_action)?;
    ui::init_notification_viewer(
        copy_notification_viewer,
        close_notification_viewer,
        cancel_notification_viewer_job,
    )?;
    ui::init_tray_menu(handle_tray_menu_action)?;
    ui::init_catalog_editor(
        |action, index, first, second| handle_catalog_editor_action(action, index, &first, &second),
        || {
            close_catalog_editor();
            slint::CloseRequestResponse::HideWindow
        },
    )?;
    ui::init_settings(
        |action, index, first, second| handle_settings_action(action, index, &first, &second),
        |index, prefix| save_shell_prefix(index, &prefix).err().unwrap_or("").into(),
        |prefix| save_script_prefix(&prefix).err().unwrap_or("").into(),
        |kind, text| match kind.as_str() {
            "ai.prefix" => save_ai_prefix(&text).err().unwrap_or("").into(),
            "ai.model" => save_ai_model(&text).err().unwrap_or("").into(),
            "ai.key" => save_ai_key(&text).err().unwrap_or("").into(),
            "ai.remove" => {
                remove_ai_key();
                "".into()
            }
            "search.prefix" => save_search_prefix(0, &text).err().unwrap_or("").into(),
            "search.quick" => save_search_prefix(1, &text).err().unwrap_or("").into(),
            "file.prefix" => save_file_search_prefix(&text).err().unwrap_or("").into(),
            "kill.prefix" => save_kill_prefix(&text).err().unwrap_or("").into(),
            "ha.prefix" => save_ha_prefix(&text).err().unwrap_or("").into(),
            "ha.url-internal" => save_ha_url(true, &text).err().unwrap_or("").into(),
            "ha.url-external" => save_ha_url(false, &text).err().unwrap_or("").into(),
            "ha.token" => save_ha_token(&text).err().unwrap_or("").into(),
            "ha.remove-token" => {
                remove_ha_token();
                "".into()
            }
            _ => "".into(),
        },
        |name, description, source, language, alias| {
            let language = if language == 1 {
                ScriptLanguage::PowerShell
            } else {
                ScriptLanguage::JavaScript
            };
            save_script(&name, &description, &source, language, &alias)
                .err()
                .unwrap_or("")
                .into()
        },
        |name, content| save_expansion(&name, &content).err().unwrap_or("").into(),
        || {
            if ui::request_settings_close() {
                close_settings();
                slint::CloseRequestResponse::HideWindow
            } else {
                slint::CloseRequestResponse::KeepWindowShown
            }
        },
    )?;
    if debug_active {
        #[cfg(debug_assertions)]
        ui::set_headless(true);
    } else {
        overlay
            .show_to_create_hwnd()
            .map_err(|error| format!("showing Slint window failed: {error:?}"))?;
        if let Some(hwnd) = ui::hwnd() {
            apply_rounded_window(hwnd);
        }
        ui::show_splash()?;
    }
    RUNTIME.get_or_init(|| {
        let metadata = MetadataCache::load(&history);
        Mutex::new(Runtime {
            session: Session::default(),
            started: Instant::now(),
            timer_active: false,
            overlay_hwnd: 0,
            pending_delivery: None,
            pending_catalog_delivery: None,
            monitor: MonitorState::default(),
            history,
            metadata,
            catalog_cache: std::collections::HashMap::new(),
            writer: Some(writer),
            capture_enabled,
            capture_paused: false,
            capture_toggle: HotkeyState::default(),
            buddybar_hotkey: HotkeyState::default(),
            buddybar_visible: false,
            buddybar_activating: false,
            buddybar_query: String::new(),
            buddybar_selected: 0,
            buddybar_targets: Vec::new(),
            buddybar_shell_launch_failed: false,
            buddybar_inline_shell: None,
            buddybar_running_script_id: None,
            background_jobs: Vec::new(),
            buddybar_pending_script: None,
            buddybar_snippet_pick: None,
            buddybar_dialog: None,
            buddybar_web_search_failed: false,
            buddybar_file_open_failed: false,
            file_search_outcome: None,
            file_search_inflight: None,
            file_search_seq: 0,
            file_search_cancel: None,
            buddybar_kill_active: false,
            buddybar_kill_feedback: String::new(),
            buddybar_kill_error: String::new(),
            kill_processes: None,
            kill_loading: false,
            kill_seq: 0,
            ai_request: None,
            ha_snapshot: None,
            ha_fetch_inflight: false,
            ha_fetch_seq: 0,
            ha_last_attempt: None,
            ha_auth_error: false,
            ha_feedback: String::new(),
            ha_refresh_error: None,
            ha_preferred_url: None,
            ha_test_inflight: false,
            ha_test_seq: 0,
            ha_test_status: String::new(),
            ha_test_error: false,
            buddybar_apps: Vec::new(),
            buddybar_apps_loaded: false,
            buddybar_apps_loading: false,
            history_hotkey: HotkeyState::default(),
            pause_hotkey: HotkeyState::default(),
            history_tab: HotkeyState::default(),
            settings,
            settings_visible: false,
            settings_was_running: false,
            settings_tab: 0,
            data_dir,
            settings_error: String::new(),
            settings_recording: None,
            settings_capture: None,
            settings_feedback_action: None,
            settings_feedback: String::new(),
            settings_feedback_error: false,
            settings_pending_limit: None,
            settings_shortcut_exclusion_draft: String::new(),
            settings_clipboard_exclusion_draft: String::new(),
            settings_shortcut_exclusion_error: String::new(),
            settings_clipboard_exclusion_error: String::new(),
            settings_picker: None,
            settings_transfer_status: String::new(),
            settings_transfer_status_error: false,
            settings_script_edit_id: None,
            settings_script_draft: None,
            settings_script_delete_id: None,
            settings_script_alias_target: None,
            settings_script_alias_error: String::new(),
            settings_expansion_edit_id: None,
            settings_expansion_draft: None,
            settings_expansion_delete_id: None,
            update_checking: false,
            update_check_id: 0,
            update_result: None,
            update_notified_version: None,
            own_clipboard_sequence: None,
            history_visible: false,
            history_activating: false,
            history_key_up_to_swallow: None,
            history_search_open: false,
            history_search_focused: false,
            cache: HistoryCache::default(),
            cache_loaded: false,
            cache_loading: false,
            cache_load_seq: 0,
            cache_reload_after_load: false,
            preview_image_inflight: None,
            preview_image_seq: 0,
            history_query: String::new(),
            history_kind_filter: crate::history_cache::KindFilter::All,
            history_selected: 0,
            history_matches: Vec::new(),
            history_window: HistoryWindowState::default(),
            snippet_mode: false,
            snippet_query: String::new(),
            snippet_selected: 0,
            snippet_matches: Vec::new(),
            snippet_editor_visible: false,
            snippet_editor_mode: SnippetEditorMode::Closed,
            snippet_saving: false,
            delete_confirmation: false,
            pending_snippet_delete: None,
            clear_history_confirmation: false,
            delete_title: String::new(),
            history_destination: None,
            pending_history_paste: None,
            quick_status: String::new(),
            quick_status_error: false,
            quick_menu_open: false,
            quick_menu_selected: 0,
            quick_pending_text: None,
            search_query: String::new(),
            visible_indices: Vec::new(),
            active_catalog: None,
            pending_catalog_restore: None,
            catalog_consumed_keys: HashSet::new(),
            catalog_editor_visible: false,
            catalog_editor_was_running: false,
            editor_profile_id: None,
            editor_profile_indices: Vec::new(),
            editor_profile_filter: String::new(),
            editor_shortcut_id: None,
            editor_new_shortcut: false,
            editor_shortcut_indices: Vec::new(),
            editor_filter: String::new(),
            editor_keys_storage: String::new(),
            editor_profile_draft: None,
            editor_profile_dialog: None,
            editor_profile_icon_action: IconDraftAction::Keep,
            editor_profile_icon_preview: None,
            editor_profile_icon_source: None,
            editor_profile_icon_error: String::new(),
            icon_extraction_attempted: HashSet::new(),
            pending_icon_extractions: HashSet::new(),
            editor_description_draft: None,
            editor_profile_dirty: false,
            editor_shortcut_dirty: false,
            editor_description_error: String::new(),
            editor_keys_error: String::new(),
            editor_profile_name_error: String::new(),
            editor_profile_app_error: String::new(),
            editor_delete_profile: false,
            editor_delete_shortcut: false,
            editor_capture_hint: String::new(),
            editor_capture_warn: false,
            editor_status: String::new(),
            editor_status_tone: 0,
            editor_active_pane: EditorPane::Shortcuts,
            key_capture: None,
            #[cfg(debug_assertions)]
            debug: None,
        })
    });

    if !debug_active {
        with_runtime(ensure_history_cache);
    }
    if debug_active {
        #[cfg(debug_assertions)]
        if let Some(config) = debug_config {
            debug::start(config)?;
            if with_runtime(|runtime| runtime.settings.auto_update_check()) {
                start_auto_update_timer();
                start_update_check(true);
            }
        }
    } else {
        BOOT_TIMER.with(|timer| {
            timer.borrow_mut().start(
                slint::TimerMode::SingleShot,
                std::time::Duration::from_millis(1),
                initialize,
            );
        });
    }
    let event_loop = slint::run_event_loop_until_quit();
    #[cfg(debug_assertions)]
    if debug_active {
        debug::cleanup();
    }
    PREVIEW_TIMER.with(|timer| timer.borrow().stop());
    BOOT_TIMER.with(|timer| timer.borrow().stop());
    DELIVERY_TIMER.with(|timer| timer.borrow().stop());
    HISTORY_PASTE_TIMER.with(|timer| timer.borrow().stop());
    UPDATE_TIMER.with(|timer| timer.borrow().stop());
    UPDATE_TIMEOUT_TIMER.with(|timer| timer.borrow().stop());
    WRITER_TIMER.with(|timer| timer.borrow().stop());
    writer_completions()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    if let Some(writer) = with_runtime(|runtime| runtime.writer.take()) {
        drop(writer);
    }
    unhook();
    remove_tray();
    eprintln!("ShortcutBuddy input monitor stopped.");
    if let Some(error) = BOOT_ERROR.with(|error| error.borrow_mut().take()) {
        return Err(error.into());
    }
    event_loop.map_err(Into::into)
}

fn history_database_path() -> Result<PathBuf, String> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .ok_or("Windows local app-data directory is unavailable")?;
    let directory = PathBuf::from(local_app_data).join("ShortcutBuddy");
    std::fs::create_dir_all(&directory)
        .map_err(|_| "could not create ShortcutBuddy data directory")?;
    Ok(directory.join("history.sqlite"))
}

const KEY_FILE_NAME: &str = "history.key";
const KEY_FILE_MAGIC: &[u8] = b"SBCRYPT1";

fn load_or_create_cipher(database_path: &Path) -> Result<Cipher, Box<dyn std::error::Error>> {
    let key_path = database_path.with_file_name(KEY_FILE_NAME);
    if key_path.exists() {
        let stored = std::fs::read(&key_path)
            .map_err(|_| "could not read ShortcutBuddy encryption key file")?;
        return Ok(Cipher::from_key(&unprotect_key(&stored)?));
    }
    if database_path.exists() {
        let connection = rusqlite::Connection::open(database_path)
            .map_err(|_| "could not inspect ShortcutBuddy clipboard history database")?;
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| "could not inspect ShortcutBuddy clipboard history database")?;
        if version >= encrypted_schema_version() {
            return Err(
                "ShortcutBuddy encryption key is missing for the encrypted clipboard database"
                    .into(),
            );
        }
    }
    let key =
        Cipher::generate_key().map_err(|_| "could not generate ShortcutBuddy encryption key")?;
    let wrapped = protect_key(&key)?;
    let temp_path = key_path.with_extension("key.tmp");
    std::fs::write(&temp_path, wrapped)
        .map_err(|_| "could not write ShortcutBuddy encryption key file")?;
    std::fs::rename(&temp_path, &key_path)
        .map_err(|_| "could not save ShortcutBuddy encryption key file")?;
    Ok(Cipher::from_key(&key))
}

fn protect_key(key: &[u8; KEY_BYTES]) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: key.len() as u32,
        pbData: key.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            None::<&windows::core::PCWSTR>,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|_| {
            "Windows DPAPI could not protect the ShortcutBuddy encryption key".to_owned()
        })?;
    }
    let mut file = KEY_FILE_MAGIC.to_vec();
    file.extend_from_slice(&blob_bytes(&output));
    Ok(file)
}

fn unprotect_key(stored: &[u8]) -> Result<[u8; KEY_BYTES], String> {
    let blob = stored
        .strip_prefix(KEY_FILE_MAGIC)
        .ok_or("ShortcutBuddy encryption key file is invalid")?;
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(blob.len()).map_err(|_| "ShortcutBuddy encryption key is invalid")?,
        pbData: blob.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|_| {
            "Windows DPAPI could not unprotect the ShortcutBuddy encryption key".to_owned()
        })?;
    }
    let bytes = blob_bytes(&output);
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| "ShortcutBuddy encryption key has an invalid length".to_owned())
}

fn blob_bytes(blob: &CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if blob.pbData.is_null() || blob.cbData == 0 {
        return Vec::new();
    }
    let bytes = unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec() };
    unsafe {
        LocalFree(Some(HLOCAL(blob.pbData as *mut c_void)));
    }
    bytes
}

fn initialize() {
    let result = create_tray().and_then(|()| {
        if let Some(hwnd) = ui::splash_hwnd() {
            set_window_icon(HWND(hwnd as *mut _));
        }
        initialize_native_and_hooks()
    });
    if let Err(error) = result {
        ui::hide_splash();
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
        if with_runtime(|runtime| runtime.settings.auto_update_check()) {
            start_auto_update_timer();
            start_update_check(true);
        }
        update_tray();
        ui::hide_splash();
    }
}

fn initialize_native_and_hooks() -> Result<(), String> {
    let hwnd = ui::hwnd().ok_or("Slint did not expose a Win32 window handle")?;
    let native = HWND(hwnd as *mut _);
    set_window_icon(native);
    unsafe {
        let ex = GetWindowLongPtrW(native, GWL_EXSTYLE);
        let new_ex = (ex & !(WS_EX_APPWINDOW.0 as isize))
            | (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0 | WS_EX_LAYERED.0)
                as isize;
        SetLastError(WIN32_ERROR(0));
        let previous = SetWindowLongPtrW(native, GWL_EXSTYLE, new_ex);
        if previous == 0 && GetLastError() != WIN32_ERROR(0) {
            return Err(windows::core::Error::from_thread().to_string());
        }
        let backdrop_enabled = set_acrylic_backdrop(native);
        eprintln!(
            "[window] {}",
            if backdrop_enabled {
                "native Acrylic/blur backdrop enabled"
            } else {
                "native backdrop unavailable; using solid surface"
            }
        );
        ui::set_native_backdrop(backdrop_enabled);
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

fn set_acrylic_backdrop(hwnd: HWND) -> bool {
    // Windows does not publish this composition API in its supported import library.
    let Some(module) = (unsafe { GetModuleHandleW(windows::core::w!("user32.dll")).ok() }) else {
        return false;
    };
    let Some(function) =
        (unsafe { GetProcAddress(module, windows::core::s!("SetWindowCompositionAttribute")) })
    else {
        return false;
    };
    // SAFETY: user32 exports this function with the declared Win32 ABI.
    let set_attribute: SetWindowCompositionAttributeFn = unsafe { std::mem::transmute(function) };

    let apply = |state| {
        let mut policy = AccentPolicy {
            state,
            flags: 0,
            // Acrylic tint in ABGR, matching the active theme background.
            gradient_color: if ui::theme_is_dark() {
                0xCC1A1311
            } else {
                0xD9FAF4F1
            },
            animation_id: 0,
        };
        let mut data = WindowCompositionAttributeData {
            attribute: 19, // WCA_ACCENT_POLICY
            data: (&mut policy as *mut AccentPolicy).cast(),
            size: std::mem::size_of::<AccentPolicy>(),
        };
        // SAFETY: both structures remain alive for the duration of this call.
        unsafe { set_attribute(hwnd, &mut data) != 0 }
    };

    apply(4) || apply(3) // Acrylic, then blur on Windows versions without Acrylic.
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
    if unsafe { AddClipboardFormatListener(hwnd) }.is_err() {
        let _ = unsafe { DestroyWindow(hwnd) };
        return Err("Windows could not monitor clipboard updates".into());
    }
    let icon = match unsafe { LoadIconW(Some(HINSTANCE(instance.0)), IDI_APPLICATION) } {
        Ok(icon) => icon,
        Err(error) => {
            let _ = unsafe { DestroyWindow(hwnd) };
            return Err(error.to_string());
        }
    };
    let data = tray_data(hwnd, icon, "ShortcutBuddy · active");
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
        let _ = unsafe { RemoveClipboardFormatListener(hwnd) };
        let _ = unsafe { DestroyWindow(hwnd) };
        return Err("Windows could not add the ShortcutBuddy tray icon".into());
    }
    TRAY.with(|tray| *tray.borrow_mut() = Some(Tray { hwnd, icon }));
    Ok(())
}

fn set_window_icon(hwnd: HWND) {
    TRAY.with(|tray| {
        if let Some(icon) = tray.borrow().as_ref().map(|tray| tray.icon) {
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_BIG as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_SMALL as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
            }
        }
    });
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
    let (active, capture_enabled, capture_paused) = with_runtime(|runtime| {
        (
            runtime.monitor == MonitorState::Running,
            runtime.capture_enabled,
            runtime.capture_paused,
        )
    });
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow().as_ref() {
            let capture = if !capture_enabled {
                "capture off"
            } else if capture_paused {
                "capture paused"
            } else {
                "capture on"
            };
            let tip = if active {
                format!("ShortcutBuddy · active · {capture}")
            } else {
                format!("ShortcutBuddy · paused · {capture}")
            };
            let data = tray_data(tray.hwnd, tray.icon, &tip);
            let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
        }
    });
}

fn show_update_notification(version: &str) {
    let title = crate::lang::t("Aggiornamento disponibile");
    let message = crate::lang::tf(
        "È disponibile la versione {}. Apri Impostazioni > Informazioni per scaricarla.",
        &[version.to_owned()],
    );
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow().as_ref() {
            let mut data = tray_data(tray.hwnd, tray.icon, "");
            data.uFlags |= NIF_INFO;
            data.dwInfoFlags = NIIF_INFO;
            for (slot, unit) in data.szInfoTitle.iter_mut().zip(title.encode_utf16()) {
                *slot = unit;
            }
            for (slot, unit) in data.szInfo.iter_mut().zip(message.encode_utf16()) {
                *slot = unit;
            }
            let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
        }
    });
}

fn remove_tray() {
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow_mut().take() {
            let data = tray_data(tray.hwnd, tray.icon, "");
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
            let _ = unsafe { RemoveClipboardFormatListener(tray.hwnd) };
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
    if message == windows::Win32::UI::WindowsAndMessaging::WM_CLIPBOARDUPDATE {
        handle_clipboard_update(hwnd);
        return LRESULT(0);
    }
    if message == TRAY_CALLBACK && lparam.0 as u32 == WM_RBUTTONUP {
        show_tray_menu(hwnd);
        return LRESULT(0);
    }
    if message == PICKER_CALLBACK {
        if wparam.0 == 1 {
            cancel_settings_picker_from_hook();
        } else {
            let packed = lparam.0 as usize as u32;
            let point = POINT {
                x: i32::from((packed & 0xffff) as u16 as i16),
                y: i32::from(((packed >> 16) & 0xffff) as u16 as i16),
            };
            complete_settings_picker_from_hook(point);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn handle_clipboard_update(listener: HWND) {
    let sequence = unsafe { GetClipboardSequenceNumber() };
    let should_read = with_runtime(|runtime| {
        if runtime.own_clipboard_sequence == Some(sequence) {
            runtime.own_clipboard_sequence = None;
            return false;
        }
        runtime.own_clipboard_sequence = None;
        runtime.capture_enabled && !runtime.capture_paused
    });
    if !should_read {
        return;
    }
    let source_owner = unsafe { GetClipboardOwner().ok() };
    let source_excluded = clipboard_source_excluded(clipboard_source_window(source_owner));
    if source_excluded {
        return;
    }
    if let Some(text) = read_clipboard_text(Some(listener)) {
        capture_clipboard_text(text, false);
        return;
    }
    if !with_runtime(|runtime| runtime.settings.capture_images()) {
        return;
    }
    if let Some(image) = read_clipboard_image(Some(listener)) {
        capture_clipboard_raw_image(image, false);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum RawClipboardImage {
    Png(Vec<u8>),
    Dib(Vec<u8>),
}

fn clipboard_source_window(owner: Option<HWND>) -> Option<WindowId> {
    if let Some(owner) = owner.filter(|owner| !owner.0.is_null()) {
        if window_belongs_to_current_process(owner) {
            return None;
        }
        return window_id(owner);
    }
    let foreground = app_foreground()?;
    if !app_is_virtual() && window_belongs_to_current_process(HWND(foreground.0 as *mut _)) {
        return None;
    }
    Some(foreground)
}

fn window_belongs_to_current_process(hwnd: HWND) -> bool {
    let mut process_id = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut process_id));
    }
    process_id == std::process::id()
}

fn clipboard_source_excluded(source: Option<WindowId>) -> bool {
    let Some(source) = source else {
        return false;
    };
    let Some(path) = app_window_executable(source) else {
        return false;
    };
    with_runtime(|runtime| {
        runtime
            .settings
            .clipboard_exclusions()
            .contains_executable(Some(&path))
    })
}

fn capture_clipboard_text(text: String, source_excluded: bool) {
    if source_excluded || !clipboard::should_capture(true, false, &text) {
        return;
    }
    let queued = with_runtime(|runtime| {
        if !runtime.capture_enabled || runtime.capture_paused {
            return None;
        }
        let writer = runtime.writer.as_ref()?;
        let rules = runtime.settings.clipboard_rules();
        Some(writer.try_enqueue(move |history| {
            history.set_rules(rules);
            let result = history.capture_text(&text).map_err(|_| ());
            queue_writer_completion(move || finish_capture(result));
        }))
    });
    match queued {
        Some(true) => schedule_writer_drain(),
        Some(false) => eprintln!("[clipboard] writer queue full; capture dropped"),
        None => {}
    }
}

fn normalize_clipboard_image(raw: RawClipboardImage) -> Option<Vec<u8>> {
    match raw {
        RawClipboardImage::Png(png) => images::validate_png(&png).then_some(png),
        RawClipboardImage::Dib(dib) => images::dib_to_png(&dib),
    }
}

fn capture_clipboard_raw_image(raw: RawClipboardImage, source_excluded: bool) {
    if source_excluded {
        return;
    }
    if let RawClipboardImage::Png(png) = &raw
        && clipboard::image_info(png).is_none()
    {
        return;
    }
    let queued = with_runtime(|runtime| {
        if !runtime.capture_enabled || runtime.capture_paused || !runtime.settings.capture_images()
        {
            return None;
        }
        let writer = runtime.writer.as_ref()?;
        let rules = runtime.settings.clipboard_rules();
        Some(writer.try_enqueue(move |history| {
            history.set_rules(rules);
            let result = match normalize_clipboard_image(raw) {
                Some(png) => history.capture_image(&png).map_err(|_| ()),
                None => Ok(None),
            };
            queue_writer_completion(move || finish_capture(result));
        }))
    });
    match queued {
        Some(true) => schedule_writer_drain(),
        Some(false) => eprintln!("[clipboard] writer queue full; image capture dropped"),
        None => {}
    }
}

#[cfg(debug_assertions)]
fn capture_clipboard_image(png: Vec<u8>, source_excluded: bool) {
    capture_clipboard_raw_image(RawClipboardImage::Png(png), source_excluded);
}

fn finish_capture(result: Result<Option<SavedCapture>, ()>) {
    match result {
        Ok(Some(capture)) => {
            let visible = with_runtime(|runtime| {
                if runtime.cache_loaded {
                    runtime.cache.apply_capture(capture);
                }
                runtime.history_visible
            });
            if visible || history_is_open() {
                update_history_view();
            }
            if with_runtime(|runtime| runtime.settings_visible) {
                refresh_settings_view();
            }
        }
        Ok(None) => {}
        Err(()) => eprintln!("[clipboard] could not save clipboard entry"),
    }
}

fn read_clipboard_text(owner: Option<HWND>) -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() || OpenClipboard(owner).is_err() {
            return None;
        }
        let text = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            let memory = windows::Win32::Foundation::HGLOBAL(handle.0);
            let size = GlobalSize(memory) / std::mem::size_of::<u16>();
            let pointer = GlobalLock(memory).cast::<u16>();
            if pointer.is_null() {
                return None;
            }
            let value = if size == 0 {
                None
            } else {
                let units = std::slice::from_raw_parts(
                    pointer,
                    size.min(clipboard::MAX_ENTRY_BYTES.saturating_add(1)),
                );
                let end = units.iter().position(|unit| *unit == 0);
                end.and_then(|end| String::from_utf16(&units[..end]).ok())
            };
            let _ = GlobalUnlock(memory);
            value
        })();
        let _ = CloseClipboard();
        text
    }
}

fn read_clipboard_handle_bytes(
    handle: windows::Win32::Foundation::HANDLE,
    max_len: usize,
) -> Option<Vec<u8>> {
    let memory = windows::Win32::Foundation::HGLOBAL(handle.0);
    let size = unsafe { GlobalSize(memory) };
    if size == 0 || size > max_len {
        return None;
    }
    let pointer = unsafe { GlobalLock(memory) }.cast::<u8>();
    if pointer.is_null() {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(pointer, size) }.to_vec();
    let _ = unsafe { GlobalUnlock(memory) };
    Some(bytes)
}

fn clipboard_png_format() -> u32 {
    static FORMAT: OnceLock<u32> = OnceLock::new();
    *FORMAT.get_or_init(|| {
        let name: Vec<u16> = "PNG".encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { RegisterClipboardFormatW(windows::core::PCWSTR(name.as_ptr())) }
    })
}

fn read_clipboard_image(owner: Option<HWND>) -> Option<RawClipboardImage> {
    const MAX_DIB_BYTES: usize = (clipboard::MAX_IMAGE_PIXELS as usize) * 4 + 64 * 1024;
    unsafe {
        let png_format = clipboard_png_format();
        let has_png = png_format != 0 && IsClipboardFormatAvailable(png_format).is_ok();
        let has_dibv5 = IsClipboardFormatAvailable(CF_DIBV5).is_ok();
        let has_dib = IsClipboardFormatAvailable(CF_DIB).is_ok();
        if !has_png && !has_dibv5 && !has_dib {
            return None;
        }
        if OpenClipboard(owner).is_err() {
            return None;
        }
        let image = if has_png {
            GetClipboardData(png_format)
                .ok()
                .and_then(|handle| read_clipboard_handle_bytes(handle, clipboard::MAX_IMAGE_BYTES))
                .map(RawClipboardImage::Png)
        } else {
            let format = if has_dibv5 { CF_DIBV5 } else { CF_DIB };
            GetClipboardData(format)
                .ok()
                .and_then(|handle| read_clipboard_handle_bytes(handle, MAX_DIB_BYTES))
                .map(RawClipboardImage::Dib)
        };
        let _ = CloseClipboard();
        image
    }
}

fn show_tray_menu(_hwnd: HWND) {
    if TRAY_MENU_OPEN.get() {
        close_tray_menu();
        return;
    }
    let (catalog_label, capture_label, settings_label, exit_label) = with_runtime(|runtime| {
        let capture = crate::lang::tf(
            "{} cattura · {}",
            &[
                crate::lang::t(if runtime.capture_enabled {
                    "Disabilita"
                } else {
                    "Abilita"
                })
                .to_owned(),
                hotkey_label(runtime.settings.hotkey(HotkeyAction::Capture)),
            ],
        );
        (
            crate::lang::t("Modifica catalogo\0")
                .trim_end_matches('\0')
                .to_owned(),
            capture,
            crate::lang::t("Impostazioni…\0")
                .trim_end_matches('\0')
                .to_owned(),
            crate::lang::t("Esci\0").trim_end_matches('\0').to_owned(),
        )
    });
    if !ui::show_tray_menu(&catalog_label, &capture_label, &settings_label, &exit_label) {
        return;
    }
    let Some(raw) = ui::tray_menu_hwnd() else {
        close_tray_menu();
        return;
    };
    let menu = HWND(raw as *mut _);
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        close_tray_menu();
        return;
    }
    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let work = if !monitor.0.is_null() && unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        info.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        }
    };
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(menu, &mut rect) }.is_err() {
        close_tray_menu();
        return;
    }
    let width = (rect.right - rect.left).max(1);
    let height = (rect.bottom - rect.top).max(1);
    let mut x = point.x;
    let mut y = point.y;
    if x + width > work.right {
        x = work.right - width;
    }
    if y + height > work.bottom {
        y = work.bottom - height;
    }
    x = x.max(work.left);
    y = y.max(work.top);
    unsafe {
        let ex = GetWindowLongPtrW(menu, GWL_EXSTYLE);
        let new_ex =
            (ex & !(WS_EX_APPWINDOW.0 as isize)) | (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize;
        SetWindowLongPtrW(menu, GWL_EXSTYLE, new_ex);
        let _ = SetWindowPos(
            menu,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
    }
    activate_window(menu, true);
    ui::focus_tray_menu();
    TRAY_MENU_OPEN.set(true);
    TRAY_MENU_SHOWN_AT.with(|shown| shown.set(Some(Instant::now())));
    if let Ok(hook) = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(tray_menu_mouse_hook), None, 0) }
    {
        TRAY_MENU_HOOK.with(|slot| *slot.borrow_mut() = Some(hook));
    }
}

const EDITOR_STATUS_NORMAL: u8 = 0;
const EDITOR_STATUS_WARN: u8 = 1;
const EDITOR_STATUS_ERROR: u8 = 2;
const EDITOR_STATUS_OK: u8 = 3;

fn set_editor_status(runtime: &mut Runtime, text: impl Into<String>, tone: u8) {
    runtime.editor_status = text.into();
    runtime.editor_status_tone = tone;
}

fn stop_editor_capture(runtime: &mut Runtime) {
    runtime.key_capture = None;
    runtime.editor_capture_hint.clear();
    runtime.editor_capture_warn = false;
}

fn catalog_count(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

fn open_catalog_editor() {
    if with_runtime(|runtime| runtime.settings_visible) {
        close_settings();
    }
    let was_running = with_runtime(|runtime| runtime.monitor == MonitorState::Running);
    with_runtime(|runtime| {
        runtime.catalog_editor_was_running = was_running;
        runtime.catalog_editor_visible = true;
        runtime.editor_profile_id = None;
        runtime.editor_profile_indices.clear();
        runtime.editor_profile_filter.clear();
        runtime.editor_shortcut_id = None;
        runtime.editor_new_shortcut = false;
        runtime.editor_shortcut_indices.clear();
        runtime.editor_filter.clear();
        runtime.editor_keys_storage.clear();
        runtime.editor_profile_draft = None;
        runtime.editor_profile_dialog = None;
        clear_editor_profile_icon_state(runtime);
        runtime.editor_description_draft = None;
        runtime.editor_profile_dirty = false;
        runtime.editor_shortcut_dirty = false;
        runtime.editor_description_error.clear();
        runtime.editor_keys_error.clear();
        runtime.editor_profile_name_error.clear();
        runtime.editor_profile_app_error.clear();
        runtime.editor_delete_profile = false;
        runtime.editor_delete_shortcut = false;
        runtime.editor_capture_hint.clear();
        runtime.editor_capture_warn = false;
        runtime.editor_status.clear();
        runtime.editor_status_tone = EDITOR_STATUS_NORMAL;
        runtime.editor_active_pane = EditorPane::Shortcuts;
        runtime.key_capture = None;
    });
    close_history();
    pause_monitor();
    refresh_catalog_editor();
    if !ui::show_catalog_editor() {
        close_catalog_editor();
        eprintln!("[catalog] could not open editor window");
    } else {
        if let Some(hwnd) = ui::catalog_editor_hwnd() {
            set_window_icon(HWND(hwnd as *mut _));
        }
        ui::focus_catalog_editor_capture();
    }
}

fn close_catalog_editor() {
    ui::hide_catalog_editor();
    let resume = with_runtime(|runtime| {
        runtime.catalog_editor_visible = false;
        runtime.key_capture = None;
        runtime.editor_profile_dialog = None;
        clear_editor_profile_icon_state(runtime);
        runtime.editor_delete_profile = false;
        runtime.editor_delete_shortcut = false;
        runtime.editor_profile_draft = None;
        runtime.editor_description_draft = None;
        runtime.editor_profile_dirty = false;
        runtime.editor_shortcut_dirty = false;
        runtime.editor_capture_hint.clear();
        runtime.editor_capture_warn = false;
        std::mem::take(&mut runtime.catalog_editor_was_running)
    });
    if resume {
        resume_monitor();
    }
}

fn open_settings() {
    if with_runtime(|runtime| runtime.settings_visible) {
        let _ = ui::show_settings();
        focus_settings_window();
        ui::focus_settings_scope();
        return;
    }
    if with_runtime(|runtime| runtime.catalog_editor_visible) {
        close_catalog_editor();
    }
    let was_running = with_runtime(|runtime| runtime.monitor == MonitorState::Running);
    with_runtime(|runtime| {
        runtime.settings_was_running = was_running;
        runtime.settings_visible = true;
        runtime.settings_tab = 0;
        runtime.settings_error.clear();
        runtime.settings_recording = None;
        runtime.settings_capture = None;
        runtime.settings_feedback_action = None;
        runtime.settings_feedback.clear();
        runtime.settings_feedback_error = false;
        runtime.settings_transfer_status.clear();
        runtime.settings_transfer_status_error = false;
        runtime.settings_script_edit_id = None;
        runtime.settings_script_draft = None;
        runtime.settings_script_delete_id = None;
        runtime.settings_script_alias_target = None;
        runtime.settings_script_alias_error.clear();
        runtime.settings_pending_limit = None;
        runtime.settings_shortcut_exclusion_draft.clear();
        runtime.settings_clipboard_exclusion_draft.clear();
        runtime.settings_shortcut_exclusion_error.clear();
        runtime.settings_clipboard_exclusion_error.clear();
        runtime.ha_test_seq = runtime.ha_test_seq.wrapping_add(1);
        runtime.ha_test_inflight = false;
        runtime.ha_test_status.clear();
        runtime.ha_test_error = false;
    });
    close_history();
    pause_monitor();
    refresh_settings_view();
    if !ui::show_settings() {
        close_settings();
        eprintln!("[settings] could not open settings window");
    } else {
        if let Some(hwnd) = ui::settings_hwnd() {
            set_window_icon(HWND(hwnd as *mut _));
        }
        focus_settings_window();
        ui::focus_settings_scope();
    }
}

fn close_settings() {
    if with_runtime(|runtime| runtime.settings_picker.take()).is_some() {
        cleanup_settings_picker();
    }
    ui::hide_settings();
    let resume = with_runtime(|runtime| {
        runtime.settings_visible = false;
        runtime.settings_recording = None;
        runtime.settings_capture = None;
        runtime.settings_feedback_action = None;
        runtime.settings_feedback.clear();
        runtime.settings_feedback_error = false;
        runtime.settings_transfer_status.clear();
        runtime.settings_transfer_status_error = false;
        runtime.settings_pending_limit = None;
        runtime.settings_shortcut_exclusion_draft.clear();
        runtime.settings_clipboard_exclusion_draft.clear();
        runtime.settings_shortcut_exclusion_error.clear();
        runtime.settings_clipboard_exclusion_error.clear();
        runtime.settings_error.clear();
        std::mem::take(&mut runtime.settings_was_running)
    });
    if resume {
        resume_monitor();
    }
}

fn focus_settings_window() {
    if let Some(hwnd) = ui::settings_hwnd() {
        let hwnd = HWND(hwnd as *mut _);
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
    }
}

fn refresh_settings_view() {
    if !with_runtime(|runtime| runtime.settings_visible) {
        return;
    }
    let view = with_runtime(|runtime| settings_view(runtime));
    ui::set_settings(view);
}

fn finish_settings_action() {
    refresh_settings_view();
    if with_runtime(|runtime| runtime.settings_visible)
        && with_runtime(|runtime| runtime.settings_pending_limit.is_none())
        && !with_runtime(|runtime| {
            runtime.settings_script_draft.is_some()
                || runtime.settings_script_delete_id.is_some()
                || runtime.settings_script_alias_target.is_some()
        })
    {
        ui::focus_settings_scope();
    }
}

fn ai_model_for(settings: &settings::Settings, provider: crate::ai::AiProvider) -> &str {
    match provider {
        crate::ai::AiProvider::OpenAi => &settings.buddybar_ai_model,
        crate::ai::AiProvider::OpenCodeGo => &settings.ai_opencode_model,
        crate::ai::AiProvider::Claude => &settings.ai_claude_model,
        crate::ai::AiProvider::Gemini => &settings.ai_gemini_model,
    }
}

fn active_ai_model(settings: &settings::Settings) -> &str {
    ai_model_for(settings, settings.buddybar_ai_provider)
}

fn settings_save_error() -> &'static str {
    crate::lang::t("Salvataggio non riuscito. L’impostazione è rimasta al valore precedente.")
}

fn settings_count(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

fn format_settings_mib(bytes: i64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0)).replace('.', ",")
}

fn format_settings_limit(kind: LimitKind, value: u32) -> String {
    match kind {
        LimitKind::RetentionDays => settings_count(
            value as usize,
            crate::lang::t("giorno"),
            crate::lang::t("giorni"),
        ),
        LimitKind::MaxEntries => settings_count(
            value as usize,
            crate::lang::t("voce"),
            crate::lang::t("voci"),
        ),
        LimitKind::MaxHistoryMib => format!("{value} MiB"),
    }
}

fn limit_preference_key(kind: LimitKind) -> &'static str {
    match kind {
        LimitKind::RetentionDays => settings::RETENTION_DAYS_KEY,
        LimitKind::MaxEntries => settings::MAX_ENTRIES_KEY,
        LimitKind::MaxHistoryMib => settings::MAX_HISTORY_MIB_KEY,
    }
}

fn settings_hotkey_action_name(action: HotkeyAction) -> &'static str {
    match action {
        HotkeyAction::Pause => crate::lang::t("Pausa/riprendi promemoria"),
        HotkeyAction::History => crate::lang::t("Apri gestore appunti"),
        HotkeyAction::Capture => crate::lang::t("Attiva/disattiva cattura appunti"),
        HotkeyAction::Buddybar => crate::lang::t("Apri Buddybar"),
    }
}

fn settings_hotkey_error_message(error: settings::HotkeyError) -> String {
    match error {
        settings::HotkeyError::Conflict(other) => crate::lang::tf(
            "Combinazione già usata da «{}».",
            &[crate::lang::t(settings_hotkey_action_name(other)).to_owned()],
        ),
        settings::HotkeyError::MissingModifier => {
            crate::lang::t("Serve almeno un modificatore: Ctrl, Alt o Shift.").into()
        }
        settings::HotkeyError::UnsupportedKey => {
            crate::lang::t("Tasto non supportato per un tasto globale.").into()
        }
        settings::HotkeyError::Invalid => {
            crate::lang::t("Combinazione non valida: premi un modificatore e un tasto.").into()
        }
    }
}

fn settings_view(runtime: &Runtime) -> SettingsView {
    let scripts = runtime.metadata.scripts.clone();
    let expansions = runtime.metadata.expansions.clone();
    let stats = runtime.history.history_stats().unwrap_or_default();
    let recording = runtime
        .settings_recording
        .map(HotkeyAction::index)
        .unwrap_or(-1);
    let capture_tokens = runtime
        .settings_capture
        .as_ref()
        .map(|capture| capture.tokens.clone())
        .unwrap_or_default();
    let feedback_action = runtime
        .settings_feedback_action
        .map(HotkeyAction::index)
        .unwrap_or(-1);
    let (
        limit_open,
        limit_title,
        limit_summary,
        limit_value,
        limit_removed,
        limit_freed,
        limit_warning,
        limit_confirm_label,
    ) = if let Some(pending) = runtime.settings_pending_limit {
        let current = runtime.settings.limit_value(pending.kind);
        let title = match pending.kind {
            LimitKind::RetentionDays => crate::lang::t("Ridurre la conservazione?"),
            LimitKind::MaxEntries => crate::lang::t("Ridurre il numero massimo di voci?"),
            LimitKind::MaxHistoryMib => crate::lang::t("Ridurre la dimensione massima?"),
        };
        let name = match pending.kind {
            LimitKind::RetentionDays => crate::lang::t("la conservazione"),
            LimitKind::MaxEntries => crate::lang::t("il numero massimo di voci"),
            LimitKind::MaxHistoryMib => crate::lang::t("la dimensione massima"),
        };
        let summary = if pending.impact.removed_count > 0 {
            let count = pending.impact.removed_count;
            let mut args = vec![
                crate::lang::t(name).to_owned(),
                format_settings_limit(pending.kind, current),
                format_settings_limit(pending.kind, pending.value),
            ];
            let template = if count == 1 {
                "Riducendo {} da {} a {} verrà eliminata 1 voce non fissata. Le voci fissate non vengono toccate."
            } else {
                args.push(count.to_string());
                "Riducendo {} da {} a {} verranno eliminate {} voci non fissate. Le voci fissate non vengono toccate."
            };
            crate::lang::tf(template, &args)
        } else {
            crate::lang::t(
                "Il nuovo limite non elimina voci, ma le voci fissate occupano già più del limite consentito.",
            )
            .into()
        };
        let value = format!(
            "{} → {}",
            format_settings_limit(pending.kind, current),
            format_settings_limit(pending.kind, pending.value)
        );
        let removed = settings_count(
            pending.impact.removed_count,
            crate::lang::t("voce"),
            crate::lang::t("voci"),
        );
        let freed = format_settings_mib(pending.impact.removed_bytes);
        let warning = if pending.impact.pinned_exceeded {
            crate::lang::t("Le voci fissate superano già il nuovo limite: restano tutte e le nuove catture vengono ignorate finché non ne sblocchi o elimini alcune.").to_owned()
        } else {
            String::new()
        };
        let confirm_label = if pending.impact.removed_count > 0 {
            crate::lang::t("Applica e riduci")
        } else {
            "Applica"
        };
        (
            true,
            title.to_owned(),
            summary,
            value,
            removed,
            freed,
            warning,
            confirm_label.to_owned(),
        )
    } else {
        (
            false,
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        )
    };
    SettingsView {
        tab: runtime.settings_tab,
        error_text: if scripts.is_none() {
            crate::lang::t("Impossibile leggere gli script salvati.").into()
        } else if expansions.is_none() {
            crate::lang::t("Impossibile leggere le espansioni salvate.").into()
        } else {
            runtime.settings_error.clone()
        },
        hold_delay: runtime.settings.hold_delay_ms(),
        hold_delay_text: format!("{} ms", runtime.settings.hold_delay_ms()),
        overlay_scale: runtime.settings.overlay_scale_percent(),
        overlay_scale_text: format!("{}%", runtime.settings.overlay_scale_percent()),
        animations_mode: runtime.settings.animations().index(),
        theme_mode: runtime.settings.theme().index(),
        language_mode: runtime.settings.language().index(),
        capture_enabled: runtime.capture_enabled,
        capture_state: if runtime.capture_enabled {
            crate::lang::t("Attiva").into()
        } else {
            crate::lang::t("Disattivata").into()
        },
        capture_images: runtime.settings.capture_images(),
        retention_days: runtime.settings.retention_days(),
        retention_text: format_settings_limit(
            LimitKind::RetentionDays,
            runtime.settings.retention_days(),
        ),
        max_entries: runtime.settings.max_entries(),
        max_entries_text: format_settings_limit(
            LimitKind::MaxEntries,
            runtime.settings.max_entries(),
        ),
        max_history_mib: runtime.settings.max_history_mib(),
        max_history_text: format_settings_limit(
            LimitKind::MaxHistoryMib,
            runtime.settings.max_history_mib(),
        ),
        history_summary: crate::lang::tf(
            "Cronologia: {} · {} · {}",
            &[
                settings_count(
                    stats.entries,
                    crate::lang::t("voce"),
                    crate::lang::t("voci"),
                ),
                format_settings_mib(stats.bytes),
                settings_count(
                    stats.pinned,
                    crate::lang::t("fissata"),
                    crate::lang::t("fissate"),
                ),
            ],
        ),
        pause_keys: runtime.settings.hotkey(HotkeyAction::Pause).to_vec(),
        history_keys: runtime.settings.hotkey(HotkeyAction::History).to_vec(),
        capture_keys: runtime.settings.hotkey(HotkeyAction::Capture).to_vec(),
        buddybar_keys: runtime.settings.hotkey(HotkeyAction::Buddybar).to_vec(),
        buddybar_enabled: runtime.settings.buddybar_enabled(),
        buddybar_mode: runtime.settings.buddybar_mode().index(),
        buddybar_search_content: runtime.settings.buddybar_search_content(),
        buddybar_search_apps: runtime.settings.buddybar_search_apps(),
        buddybar_close_after_execution: runtime.settings.buddybar_close_after_execution(),
        buddybar_shell_enabled: runtime.settings.buddybar_shell_enabled,
        buddybar_shell_terminal: runtime.settings.buddybar_shell_terminal.index(),
        buddybar_shell_inline_prefix: runtime
            .settings
            .buddybar_shell_prefixes
            .get(ShellRoute::Inline)
            .into(),
        buddybar_shell_terminal_prefix: runtime
            .settings
            .buddybar_shell_prefixes
            .get(ShellRoute::Terminal)
            .into(),
        buddybar_scripts_enabled: runtime.settings.buddybar_scripts_enabled,
        buddybar_script_prefix: runtime.settings.buddybar_script_prefix.clone(),
        buddybar_ai_enabled: runtime.settings.buddybar_ai_enabled,
        buddybar_ai_prefix: runtime.settings.buddybar_ai_prefix.clone(),
        buddybar_ai_providers: crate::ai::AiProvider::ALL
            .iter()
            .map(|provider| provider.label().to_owned())
            .collect(),
        buddybar_ai_provider: runtime.settings.buddybar_ai_provider.index(),
        buddybar_ai_model: active_ai_model(&runtime.settings).to_owned(),
        ai_key_label: crate::lang::tf(
            "Chiave API {}",
            &[runtime.settings.buddybar_ai_provider.label().to_owned()],
        ),
        ai_api_key_set: runtime
            .metadata
            .ai_keys
            .contains(&runtime.settings.buddybar_ai_provider),
        buddybar_web_search_enabled: runtime.settings.buddybar_web_search_enabled,
        buddybar_web_search_engines: crate::search::SearchEngine::ALL
            .iter()
            .map(|engine| engine.label().to_owned())
            .collect(),
        buddybar_web_search_engine: runtime.settings.buddybar_web_search_engine.index(),
        buddybar_web_search_prefix: runtime.settings.buddybar_web_search_prefix.clone(),
        buddybar_web_search_quick_prefix: runtime.settings.buddybar_web_search_quick_prefix.clone(),
        buddybar_file_search_enabled: runtime.settings.buddybar_file_search_enabled,
        buddybar_file_search_backends: crate::fs_search::SearchBackend::ALL
            .iter()
            .map(|backend| crate::lang::t(backend.label()).to_owned())
            .collect(),
        buddybar_file_search_backend: runtime.settings.buddybar_file_search_backend.index(),
        buddybar_file_search_prefix: runtime.settings.buddybar_file_search_prefix.clone(),
        file_search_roots: runtime.settings.file_search_roots.paths().to_vec(),
        buddybar_kill_enabled: runtime.settings.buddybar_kill_enabled,
        buddybar_kill_prefix: runtime.settings.buddybar_kill_prefix.clone(),
        buddybar_ha_enabled: runtime.settings.buddybar_ha_enabled,
        buddybar_ha_prefix: runtime.settings.buddybar_ha_prefix.clone(),
        buddybar_ha_url_internal: runtime.settings.buddybar_ha_url_internal.clone(),
        buddybar_ha_url_external: runtime.settings.buddybar_ha_url_external.clone(),
        buddybar_ha_token_set: runtime.metadata.ha_token_set,
        buddybar_ha_keep_open: runtime.settings.buddybar_ha_keep_open,
        buddybar_ha_test_status: runtime.ha_test_status.clone(),
        buddybar_ha_test_error: runtime.ha_test_error,
        buddybar_scripts: scripts.map_or_else(Vec::new, |scripts| {
            scripts
                .into_iter()
                .map(|script| {
                    let language = match script.language {
                        ScriptLanguage::PowerShell => 1,
                        ScriptLanguage::JavaScript => 0,
                    };
                    (
                        script.name,
                        script.description,
                        language,
                        script.alias.unwrap_or_default(),
                    )
                })
                .collect()
        }),
        expansion_date_format: runtime.settings.expansion_date_format.clone(),
        expansion_time_format: runtime.settings.expansion_time_format.clone(),
        expansion_enabled: runtime.settings.expansion_enabled,
        expansions: expansions.map_or_else(Vec::new, |items| {
            items
                .into_iter()
                .map(|item| {
                    (
                        item.name,
                        item.content.lines().next().unwrap_or("").to_owned(),
                    )
                })
                .collect()
        }),
        expansion_editor_open: runtime.settings_expansion_draft.is_some(),
        expansion_editor_name: runtime
            .settings_expansion_draft
            .as_ref()
            .map_or("", |draft| draft.0.as_str())
            .into(),
        expansion_editor_content: runtime
            .settings_expansion_draft
            .as_ref()
            .map_or("", |draft| draft.1.as_str())
            .into(),
        expansion_delete_open: runtime.settings_expansion_delete_id.is_some(),
        script_editor_open: runtime.settings_script_draft.is_some(),
        script_editor_name: runtime
            .settings_script_draft
            .as_ref()
            .map_or("", |draft| draft.0.as_str())
            .into(),
        script_editor_description: runtime
            .settings_script_draft
            .as_ref()
            .map_or("", |draft| draft.1.as_str())
            .into(),
        script_editor_source: runtime
            .settings_script_draft
            .as_ref()
            .map_or("", |draft| draft.2.as_str())
            .into(),
        script_editor_language: runtime.settings_script_draft.as_ref().map_or(
            0,
            |draft| match draft.3 {
                ScriptLanguage::JavaScript => 0,
                ScriptLanguage::PowerShell => 1,
            },
        ),
        script_editor_alias: runtime
            .settings_script_draft
            .as_ref()
            .map_or("", |draft| draft.4.as_str())
            .into(),
        script_delete_open: runtime.settings_script_delete_id.is_some(),
        script_alias_editor_open: runtime.settings_script_alias_target.is_some(),
        script_alias_editor_name: runtime
            .settings_script_alias_target
            .as_ref()
            .map_or("", |target| target.1.as_str())
            .into(),
        script_alias_editor_value: runtime
            .settings_script_alias_target
            .as_ref()
            .map_or("", |target| target.2.as_str())
            .into(),
        script_alias_editor_error: runtime.settings_script_alias_error.clone(),
        shortcut_exclusions: runtime.settings.shortcut_exclusions().names().to_vec(),
        clipboard_exclusions: runtime.settings.clipboard_exclusions().names().to_vec(),
        shortcut_exclusion_draft: runtime.settings_shortcut_exclusion_draft.clone(),
        clipboard_exclusion_draft: runtime.settings_clipboard_exclusion_draft.clone(),
        shortcut_exclusion_error: runtime.settings_shortcut_exclusion_error.clone(),
        clipboard_exclusion_error: runtime.settings_clipboard_exclusion_error.clone(),
        recording,
        capture_tokens,
        feedback_action,
        feedback_text: runtime.settings_feedback.clone(),
        feedback_error: runtime.settings_feedback_error,
        limit_open,
        limit_title,
        limit_summary,
        limit_value,
        limit_removed,
        limit_freed,
        limit_warning,
        limit_confirm_label,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        data_dir: runtime.data_dir.clone(),
        transfer_status: runtime.settings_transfer_status.clone(),
        transfer_status_error: runtime.settings_transfer_status_error,
        auto_update_check: runtime.settings.auto_update_check(),
        update_status: if runtime.update_checking {
            crate::lang::t("Controllo aggiornamenti in corso…").into()
        } else {
            match &runtime.update_result {
                Some(Ok(update::CheckResult::UpToDate)) => {
                    crate::lang::t("ShortcutBuddy è aggiornato.").into()
                }
                Some(Ok(update::CheckResult::NoRelease)) => {
                    crate::lang::t("Non è ancora disponibile una release.").into()
                }
                Some(Ok(update::CheckResult::Available(version))) => crate::lang::tf(
                    "È disponibile la versione {}.",
                    std::slice::from_ref(version),
                ),
                Some(Err(())) => {
                    crate::lang::t("Controllo aggiornamenti non riuscito. Riprova più tardi.")
                        .into()
                }
                None => String::new(),
            }
        },
        update_available: runtime
            .update_result
            .as_ref()
            .is_some_and(|result| matches!(result, Ok(update::CheckResult::Available(_)))),
        update_checking: runtime.update_checking,
    }
}

fn finish_update_check(check_id: u64, result: Result<update::CheckResult, ()>, automatic: bool) {
    let (completed, notify) = with_runtime(|runtime| {
        if !update_check_is_current(runtime.update_checking, runtime.update_check_id, check_id) {
            return (false, None);
        }
        runtime.update_checking = false;
        let notify = if automatic {
            match &result {
                Ok(update::CheckResult::Available(version))
                    if runtime.update_notified_version.as_ref() != Some(version) =>
                {
                    runtime.update_notified_version = Some(version.clone());
                    Some(version.clone())
                }
                _ => None,
            }
        } else {
            None
        };
        runtime.update_result = Some(result);
        (true, notify)
    });
    if completed {
        UPDATE_TIMEOUT_TIMER.with(|timer| timer.borrow().stop());
    }
    refresh_settings_view();
    if let Some(version) = notify {
        show_update_notification(&version);
    }
}

fn update_check_is_current(checking: bool, active_id: u64, result_id: u64) -> bool {
    checking && active_id == result_id
}

fn start_update_check(automatic: bool) {
    let check_id = with_runtime(|runtime| {
        if runtime.update_checking {
            return None;
        }
        runtime.update_checking = true;
        runtime.update_check_id = runtime.update_check_id.wrapping_add(1);
        Some(runtime.update_check_id)
    });
    let Some(check_id) = check_id else {
        return;
    };
    refresh_settings_view();
    UPDATE_TIMEOUT_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(10),
            move || finish_update_check(check_id, Err(()), automatic),
        );
    });

    #[cfg(debug_assertions)]
    if with_runtime(|runtime| runtime.debug.is_some()) {
        finish_update_check(
            check_id,
            update::parse_latest_release(r#"{"tag_name":"v999.0.0"}"#, env!("CARGO_PKG_VERSION")),
            automatic,
        );
        return;
    }

    if std::thread::Builder::new()
        .name("shortcutbuddy-update-check".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(update::check_latest_release).unwrap_or(Err(()));
            let _ = slint::invoke_from_event_loop(move || {
                finish_update_check(check_id, result, automatic)
            });
        })
        .is_err()
    {
        finish_update_check(check_id, Err(()), automatic);
    }
}

fn check_updates_timer() {
    if with_runtime(|runtime| runtime.settings.auto_update_check()) {
        start_update_check(true);
    } else {
        UPDATE_TIMER.with(|timer| timer.borrow().stop());
    }
}

fn start_auto_update_timer() {
    UPDATE_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::Repeated,
            update::CHECK_INTERVAL,
            check_updates_timer,
        );
    });
}

fn clear_settings_feedback(runtime: &mut Runtime) {
    runtime.settings_feedback_action = None;
    runtime.settings_feedback.clear();
    runtime.settings_feedback_error = false;
}

fn save_settings_candidate(
    runtime: &mut Runtime,
    candidate: Settings,
    key: &str,
    value: &str,
) -> bool {
    match runtime.history.set_preference(key, value) {
        Ok(()) => {
            runtime.settings = candidate;
            runtime.settings_error.clear();
            true
        }
        Err(_) => {
            runtime.settings_error = settings_save_error().into();
            false
        }
    }
}

enum LimitStepOutcome {
    Unchanged,
    Pending,
    Applied { reload_cache: bool },
}

fn step_settings_limit(kind: LimitKind, delta: i32) {
    let Ok(now) = crate::storage::unix_time_seconds() else {
        with_runtime(|runtime| runtime.settings_error = settings_save_error().into());
        return;
    };
    let outcome = with_runtime(|runtime| {
        let current = runtime.settings.limit_value(kind);
        let step = i64::from(Settings::limit_step(kind));
        let candidate = (i64::from(current) + i64::from(delta) * step).clamp(
            i64::from(Settings::limit_min(kind)),
            i64::from(Settings::limit_max(kind)),
        ) as u32;
        if candidate == current {
            return LimitStepOutcome::Unchanged;
        }
        let mut next = runtime.settings.clone();
        if !next.set_limit(kind, candidate) {
            return LimitStepOutcome::Unchanged;
        }
        if candidate < current {
            match runtime.history.limit_impact(kind, candidate, now) {
                Ok(impact) if impact.removed_count > 0 || impact.pinned_exceeded => {
                    runtime.settings_pending_limit = Some(PendingLimit {
                        kind,
                        value: candidate,
                        impact,
                    });
                    runtime.settings_error.clear();
                    return LimitStepOutcome::Pending;
                }
                Ok(_) => {}
                Err(_) => {
                    runtime.settings_error = settings_save_error().into();
                    return LimitStepOutcome::Unchanged;
                }
            }
        }
        match runtime.history.apply_clipboard_limit(
            kind,
            candidate,
            limit_preference_key(kind),
            now,
        ) {
            Ok(_) => {
                runtime.settings = next;
                runtime
                    .history
                    .set_rules(runtime.settings.clipboard_rules());
                runtime.settings_error.clear();
                runtime.settings_pending_limit = None;
                LimitStepOutcome::Applied {
                    reload_cache: runtime.cache_loaded || runtime.cache_loading,
                }
            }
            Err(_) => {
                runtime.settings_error = settings_save_error().into();
                LimitStepOutcome::Unchanged
            }
        }
    });
    if let LimitStepOutcome::Applied { reload_cache } = outcome {
        if reload_cache {
            with_runtime(mark_history_cache_stale);
        }
        if with_runtime(|runtime| runtime.history_visible) {
            update_history_view();
        }
    }
}

fn confirm_settings_limit() {
    let Ok(now) = crate::storage::unix_time_seconds() else {
        with_runtime(|runtime| runtime.settings_error = settings_save_error().into());
        return;
    };
    let pending = with_runtime(|runtime| runtime.settings_pending_limit.take());
    let Some(pending) = pending else {
        return;
    };
    let applied = with_runtime(|runtime| {
        let mut next = runtime.settings.clone();
        if !next.set_limit(pending.kind, pending.value) {
            runtime.settings_error = settings_save_error().into();
            return false;
        }
        match runtime.history.apply_clipboard_limit(
            pending.kind,
            pending.value,
            limit_preference_key(pending.kind),
            now,
        ) {
            Ok(_) => {
                runtime.settings = next;
                runtime
                    .history
                    .set_rules(runtime.settings.clipboard_rules());
                runtime.settings_error.clear();
                true
            }
            Err(_) => {
                runtime.settings_error = settings_save_error().into();
                false
            }
        }
    });
    if applied {
        if with_runtime(|runtime| runtime.cache_loaded || runtime.cache_loading) {
            with_runtime(mark_history_cache_stale);
        }
        if with_runtime(|runtime| runtime.history_visible) {
            update_history_view();
        }
    }
}

fn start_or_cancel_settings_recording(action: Option<HotkeyAction>) {
    with_runtime(|runtime| {
        if runtime.settings_recording.is_some() && runtime.settings_recording == action {
            runtime.settings_recording = None;
            runtime.settings_capture = None;
            clear_settings_feedback(runtime);
        } else if let Some(action) = action {
            runtime.settings_recording = Some(action);
            runtime.settings_capture = Some(ShortcutCapture::default());
            runtime.settings_feedback_action = Some(action);
            runtime.settings_feedback =
                crate::lang::t("Premi Ctrl, Alt o Shift più un tasto. Esc annulla.").into();
            runtime.settings_feedback_error = false;
            runtime.settings_error.clear();
            runtime.capture_toggle = HotkeyState::default();
            runtime.history_hotkey = HotkeyState::default();
            runtime.pause_hotkey = HotkeyState::default();
        }
    });
}

fn handle_settings_capture_key(action_index: i32, token: &str, down: bool) {
    let Some(action) = HotkeyAction::from_index(action_index) else {
        return;
    };
    let updated = with_runtime(|runtime| {
        if runtime.settings_recording != Some(action) {
            return false;
        }
        let Some(mut capture) = runtime.settings_capture.take() else {
            return false;
        };
        match update_shortcut_capture(&mut capture, token, down) {
            ShortcutCaptureUpdate::Cancel => {
                runtime.settings_recording = None;
                runtime.settings_capture = None;
                clear_settings_feedback(runtime);
                false
            }
            ShortcutCaptureUpdate::Unsupported => {
                runtime.settings_capture = Some(capture);
                runtime.settings_feedback_action = Some(action);
                runtime.settings_feedback =
                    crate::lang::t("Tasto non supportato; premi Esc per annullare.").into();
                runtime.settings_feedback_error = true;
                false
            }
            ShortcutCaptureUpdate::Continue => {
                runtime.settings_capture = Some(capture);
                false
            }
            ShortcutCaptureUpdate::Complete(tokens) => {
                let mut candidate = runtime.settings.clone();
                match candidate.set_hotkey(action, &tokens) {
                    Ok(()) => {
                        let value = candidate.hotkey_json(action);
                        if save_settings_candidate(
                            runtime,
                            candidate,
                            action.preference_key(),
                            &value,
                        ) {
                            runtime.settings_recording = None;
                            runtime.settings_capture = None;
                            runtime.settings_feedback_action = Some(action);
                            runtime.settings_feedback = crate::lang::t(
                                "Combinazione aggiornata. La vecchia non è più attiva.",
                            )
                            .into();
                            runtime.settings_feedback_error = false;
                            runtime.capture_toggle = HotkeyState::default();
                            runtime.history_hotkey = HotkeyState::default();
                            runtime.pause_hotkey = HotkeyState::default();
                            true
                        } else {
                            runtime.settings_recording = None;
                            runtime.settings_capture = None;
                            clear_settings_feedback(runtime);
                            false
                        }
                    }
                    Err(error) => {
                        runtime.settings_capture = Some(ShortcutCapture::default());
                        runtime.settings_feedback_action = Some(action);
                        runtime.settings_feedback = settings_hotkey_error_message(error);
                        runtime.settings_feedback_error = true;
                        false
                    }
                }
            }
        }
    });
    if updated {
        update_tray();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SettingsExclusionKind {
    Shortcut,
    Clipboard,
}

impl SettingsExclusionKind {
    fn picker_destination(self) -> &'static str {
        match self {
            Self::Shortcut => crate::lang::t("Scorciatoie escluse"),
            Self::Clipboard => crate::lang::t("Appunti esclusi"),
        }
    }

    fn preference_key(self) -> &'static str {
        match self {
            Self::Shortcut => settings::SHORTCUT_EXCLUSIONS_KEY,
            Self::Clipboard => settings::CLIPBOARD_EXCLUSIONS_KEY,
        }
    }

    fn draft_mut(self, runtime: &mut Runtime) -> &mut String {
        match self {
            Self::Shortcut => &mut runtime.settings_shortcut_exclusion_draft,
            Self::Clipboard => &mut runtime.settings_clipboard_exclusion_draft,
        }
    }

    fn error_mut(self, runtime: &mut Runtime) -> &mut String {
        match self {
            Self::Shortcut => &mut runtime.settings_shortcut_exclusion_error,
            Self::Clipboard => &mut runtime.settings_clipboard_exclusion_error,
        }
    }
}

fn settings_exclusion_error_message(error: settings::ExclusionError) -> &'static str {
    match error {
        settings::ExclusionError::Empty => {
            crate::lang::t("Inserisci il nome di un eseguibile, per esempio app.exe.")
        }
        settings::ExclusionError::Path => {
            crate::lang::t("Inserisci solo il nome del file, senza percorso.")
        }
        settings::ExclusionError::Extension => crate::lang::t("Il nome deve terminare con .exe."),
        settings::ExclusionError::TooLong => {
            crate::lang::t("Il nome dell’eseguibile è troppo lungo.")
        }
        settings::ExclusionError::Invalid => crate::lang::t("Nome eseguibile non valido."),
        settings::ExclusionError::Duplicate => {
            crate::lang::t("Applicazione già presente nell’elenco.")
        }
    }
}

fn save_exclusion_list(
    runtime: &mut Runtime,
    kind: SettingsExclusionKind,
    candidate: Settings,
    json: &str,
) {
    match runtime.history.set_preference(kind.preference_key(), json) {
        Ok(()) => {
            runtime.settings = candidate;
            runtime.settings_error.clear();
            kind.draft_mut(runtime).clear();
            kind.error_mut(runtime).clear();
        }
        Err(_) => {
            *kind.error_mut(runtime) = settings_save_error().into();
        }
    }
}

fn add_settings_exclusion(kind: SettingsExclusionKind, value: &str) {
    with_runtime(|runtime| {
        let mut candidate = runtime.settings.clone();
        let serialized = match kind {
            SettingsExclusionKind::Shortcut => {
                match candidate.shortcut_exclusions_mut().add(value) {
                    Ok(()) => Ok(candidate.shortcut_exclusions().to_json()),
                    Err(error) => Err(error),
                }
            }
            SettingsExclusionKind::Clipboard => {
                match candidate.clipboard_exclusions_mut().add(value) {
                    Ok(()) => Ok(candidate.clipboard_exclusions().to_json()),
                    Err(error) => Err(error),
                }
            }
        };
        match serialized {
            Ok(json) => save_exclusion_list(runtime, kind, candidate, &json),
            Err(error) => {
                *kind.draft_mut(runtime) = value.to_owned();
                *kind.error_mut(runtime) = settings_exclusion_error_message(error).into();
            }
        }
    });
}

fn remove_settings_exclusion(kind: SettingsExclusionKind, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    with_runtime(|runtime| {
        let mut candidate = runtime.settings.clone();
        let removed = match kind {
            SettingsExclusionKind::Shortcut => candidate.shortcut_exclusions_mut().remove(index),
            SettingsExclusionKind::Clipboard => candidate.clipboard_exclusions_mut().remove(index),
        };
        if !removed {
            return;
        }
        let json = match kind {
            SettingsExclusionKind::Shortcut => candidate.shortcut_exclusions().to_json(),
            SettingsExclusionKind::Clipboard => candidate.clipboard_exclusions().to_json(),
        };
        save_exclusion_list(runtime, kind, candidate, &json);
    });
}

fn choose_settings_exclusion_file(kind: SettingsExclusionKind) {
    let Some(path) = pick_file_dialog(
        crate::lang::t("Scegli eseguibile"),
        crate::lang::t("Eseguibili Windows\0*.exe\0Tutti i file\0*.*\0\0"),
    ) else {
        return;
    };
    let Some(name) = path
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
    else {
        return;
    };
    with_runtime(|runtime| *kind.draft_mut(runtime) = name.clone());
    add_settings_exclusion(kind, &name);
}

fn set_settings_exclusion_draft(kind: SettingsExclusionKind, value: &str) {
    with_runtime(|runtime| {
        *kind.draft_mut(runtime) = value.to_owned();
        kind.error_mut(runtime).clear();
    });
}

fn cleanup_settings_picker() {
    PICKER_HOOK.with(|slot| {
        if let Some(hook) = slot.borrow_mut().take() {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
    });
    PICKER_LEFT_DOWN.set(false);
    PICKER_RIGHT_DOWN.set(false);
    ui::hide_picker_prompt();
}

fn place_picker_prompt() {
    let Some(raw) = ui::picker_prompt_hwnd() else {
        return;
    };
    let hwnd = HWND(raw as *mut _);
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_ex = (ex & !(WS_EX_APPWINDOW.0 as isize))
            | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0) as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if !monitor.0.is_null() && GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
            }
        };
        let mut rect = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect);
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        let x = work.left + (work.right - work.left - width) / 2;
        let y = work.top + 24;
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
    }
}

fn restore_settings_after_picker() {
    if ui::is_headless() {
        return;
    }
    if let Some(hwnd) = ui::settings_hwnd() {
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_RESTORE);
        }
    }
    focus_settings_window();
}

fn start_settings_window_picker(kind: SettingsExclusionKind) {
    if with_runtime(|runtime| runtime.settings_picker.is_some()) {
        return;
    }
    with_runtime(|runtime| {
        runtime.settings_picker = Some(kind);
        runtime.settings_error.clear();
        kind.error_mut(runtime).clear();
    });
    if ui::is_headless() {
        return;
    }
    let Ok(hook) = (unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(picker_mouse_hook), None, 0) })
    else {
        with_runtime(|runtime| {
            runtime.settings_picker = None;
            runtime.settings_error =
                crate::lang::t("Impossibile avviare la selezione della finestra.").into();
        });
        return;
    };
    PICKER_HOOK.with(|slot| *slot.borrow_mut() = Some(hook));
    PICKER_LEFT_DOWN.set(false);
    PICKER_RIGHT_DOWN.set(false);
    if let Some(hwnd) = ui::settings_hwnd() {
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_MINIMIZE);
        }
    }
    if !ui::show_picker_prompt(kind.picker_destination()) {
        cleanup_settings_picker();
        restore_settings_after_picker();
        with_runtime(|runtime| {
            runtime.settings_picker = None;
            runtime.settings_error =
                crate::lang::t("Impossibile mostrare l’avviso di selezione.").into();
        });
        return;
    }
    place_picker_prompt();
}

fn stop_settings_window_picker(cancel: bool, window: Option<WindowId>) -> bool {
    let Some(kind) = with_runtime(|runtime| runtime.settings_picker.take()) else {
        return false;
    };
    cleanup_settings_picker();
    restore_settings_after_picker();
    if !cancel {
        let name = window.and_then(executable_basename_for_window);
        if let Some(name) = name {
            add_settings_exclusion(kind, &name);
        } else {
            with_runtime(|runtime| {
                *kind.error_mut(runtime) =
                    crate::lang::t("Impossibile rilevare l’eseguibile della finestra selezionata.")
                        .into();
            });
        }
    }
    true
}

// shortcut: UWP windows resolve to ApplicationFrameHost.exe and elevated processes may refuse queries; manual and file-dialog entry remain.
fn executable_basename_for_window(id: WindowId) -> Option<String> {
    let path = app_window_executable(id)?;
    let name = path.rsplit(['\\', '/']).next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn pickable_window_at_point(point: POINT) -> Option<WindowId> {
    let hit = unsafe { WindowFromPoint(point) };
    if hit.0.is_null() {
        return None;
    }
    let root = unsafe { GetAncestor(hit, GA_ROOT) };
    let target = if root.0.is_null() { hit } else { root };
    if window_belongs_to_current_process(target) {
        return None;
    }
    let mut class = [0u16; 128];
    let length = unsafe { GetClassNameW(target, &mut class) } as usize;
    let class = String::from_utf16_lossy(&class[..length.min(class.len())]);
    if matches!(
        class.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "ForegroundStaging"
    ) {
        return None;
    }
    window_id(target)
}

fn post_picker_message(cancel: bool, point: (i32, i32)) {
    let packed = ((point.0 as u32 & 0xffff) | ((point.1 as u32 & 0xffff) << 16)) as usize as isize;
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow().as_ref() {
            let _ = unsafe {
                PostMessageW(
                    Some(tray.hwnd),
                    PICKER_CALLBACK,
                    WPARAM(usize::from(cancel)),
                    LPARAM(packed),
                )
            };
        }
    });
}

fn complete_settings_picker_from_hook(point: POINT) {
    let Some(target) = pickable_window_at_point(point) else {
        return;
    };
    if stop_settings_window_picker(false, Some(target)) {
        finish_settings_action();
    }
}

fn cancel_settings_picker_from_hook() {
    if stop_settings_window_picker(true, None) {
        finish_settings_action();
    }
}

fn handle_settings_action(action: i32, index: i32, first: &str, second: &str) {
    match action {
        0 => {
            let tab = index;
            if !(0..=6).contains(&tab) {
                return;
            }
            with_runtime(|runtime| {
                runtime.settings_tab = tab;
                runtime.settings_error.clear();
                runtime.settings_pending_limit = None;
                if tab != 2 {
                    runtime.settings_recording = None;
                    runtime.settings_capture = None;
                    clear_settings_feedback(runtime);
                }
            });
        }
        1 => {
            if index >= 0 {
                with_runtime(|runtime| {
                    let mut candidate = runtime.settings.clone();
                    if candidate.set_hold_delay_ms(index as u32) {
                        let value = candidate.hold_delay_ms().to_string();
                        save_settings_candidate(
                            runtime,
                            candidate,
                            settings::HOLD_DELAY_KEY,
                            &value,
                        );
                    }
                });
            }
        }
        2 => {
            if index >= 0 {
                with_runtime(|runtime| {
                    let mut candidate = runtime.settings.clone();
                    if candidate.set_overlay_scale_percent(index as u32) {
                        let value = candidate.overlay_scale_percent().to_string();
                        save_settings_candidate(
                            runtime,
                            candidate,
                            settings::OVERLAY_SCALE_KEY,
                            &value,
                        );
                    }
                });
            }
        }
        3 => {
            if !toggle_capture() {
                with_runtime(|runtime| {
                    runtime.settings_error = settings_save_error().into();
                });
            }
        }
        4 => step_settings_limit(LimitKind::RetentionDays, index),
        5 => step_settings_limit(LimitKind::MaxEntries, index),
        6 => step_settings_limit(LimitKind::MaxHistoryMib, index),
        7 => start_or_cancel_settings_recording(HotkeyAction::from_index(index)),
        8 => handle_settings_capture_key(index, first, second == "down"),
        9 => confirm_settings_limit(),
        10 => {
            with_runtime(|runtime| {
                runtime.settings_pending_limit = None;
            });
        }
        11 => {
            let directory = with_runtime(|runtime| runtime.data_dir.clone());
            if app_open_uri(&directory).is_err() {
                with_runtime(|runtime| {
                    runtime.settings_error =
                        crate::lang::t("Impossibile aprire la cartella dati.").into();
                });
            }
        }
        12 => {
            close_settings();
            return;
        }
        13 => set_settings_exclusion_draft(SettingsExclusionKind::Shortcut, first),
        14 => {
            set_settings_exclusion_draft(SettingsExclusionKind::Shortcut, first);
            add_settings_exclusion(SettingsExclusionKind::Shortcut, first);
        }
        15 => choose_settings_exclusion_file(SettingsExclusionKind::Shortcut),
        16 => remove_settings_exclusion(SettingsExclusionKind::Shortcut, index),
        17 => set_settings_exclusion_draft(SettingsExclusionKind::Clipboard, first),
        18 => {
            set_settings_exclusion_draft(SettingsExclusionKind::Clipboard, first);
            add_settings_exclusion(SettingsExclusionKind::Clipboard, first);
        }
        19 => choose_settings_exclusion_file(SettingsExclusionKind::Clipboard),
        20 => remove_settings_exclusion(SettingsExclusionKind::Clipboard, index),
        21 => open_settings_link("https://github.com/arturoiafrate/ShortcutBuddy_R"),
        22 => open_settings_link("https://www.linkedin.com/in/arturoiafrate"),
        23 => {
            let Some(mode) = AnimationMode::from_index(index) else {
                return;
            };
            let updated = with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.animations() == mode {
                    return false;
                }
                candidate.set_animations(mode);
                save_settings_candidate(runtime, candidate, settings::ANIMATIONS_KEY, mode.as_str())
            });
            if updated {
                ui::refresh_motion_preferences();
            }
        }
        24 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.set_capture_images(!candidate.capture_images());
                let value = candidate.capture_images().to_string();
                save_settings_candidate(runtime, candidate, settings::CAPTURE_IMAGES_KEY, &value);
            });
        }
        25 => start_settings_window_picker(SettingsExclusionKind::Shortcut),
        26 => start_settings_window_picker(SettingsExclusionKind::Clipboard),
        27 => {
            let Ok(target) = usize::try_from(index) else {
                return;
            };
            stop_settings_window_picker(false, Some(WindowId(target as isize)));
        }
        28 => {
            stop_settings_window_picker(true, None);
        }
        29 => export_snippet_transfer(SnippetExport::Backup),
        30 => import_snippet_backup(),
        31 => export_snippet_transfer(SnippetExport::Zip),
        32 => {
            let Some(mode) = LanguageMode::from_index(index) else {
                return;
            };
            let updated = with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.language() == mode {
                    return false;
                }
                candidate.set_language(mode);
                save_settings_candidate(runtime, candidate, settings::LANGUAGE_KEY, mode.as_str())
            });
            if updated {
                let language = mode.resolve(system_ui_is_english());
                crate::lang::set(language);
                let _ =
                    slint::select_bundled_translation(if language == crate::lang::Lang::English {
                        "en"
                    } else {
                        ""
                    });
            }
        }
        33 => {
            let enabled = with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.auto_update_check();
                candidate.set_auto_update_check(enabled);
                let value = enabled.to_string();
                save_settings_candidate(runtime, candidate, settings::AUTO_UPDATE_CHECK_KEY, &value)
                    .then_some(enabled)
            });
            if let Some(enabled) = enabled {
                if enabled {
                    start_auto_update_timer();
                    start_update_check(true);
                } else {
                    UPDATE_TIMER.with(|timer| timer.borrow().stop());
                }
            }
        }
        34 => start_update_check(false),
        35 => open_settings_link(update::RELEASES_URL),
        36 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.buddybar_enabled();
                candidate.set_buddybar_enabled(enabled);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_ENABLED_KEY,
                    &enabled.to_string(),
                );
            });
        }
        37 => {
            let Some(mode) = settings::BuddybarMode::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.set_buddybar_mode(mode);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_MODE_KEY,
                    mode.as_str(),
                );
            });
        }
        38 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.buddybar_search_content();
                candidate.set_buddybar_search_content(enabled);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SEARCH_CONTENT_KEY,
                    &enabled.to_string(),
                );
            });
        }
        39 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.buddybar_search_apps();
                candidate.set_buddybar_search_apps(enabled);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SEARCH_APPS_KEY,
                    &enabled.to_string(),
                );
            });
        }
        40 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.buddybar_close_after_execution();
                candidate.set_buddybar_close_after_execution(enabled);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_CLOSE_AFTER_EXECUTION_KEY,
                    &enabled.to_string(),
                );
            });
        }
        41 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_shell_enabled = !candidate.buddybar_shell_enabled;
                let value = candidate.buddybar_shell_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SHELL_ENABLED_KEY,
                    &value,
                );
            });
        }
        42 => {
            let Some(terminal) = ShellTerminal::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_shell_terminal = terminal;
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SHELL_TERMINAL_KEY,
                    terminal.as_str(),
                );
            });
        }
        43 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_scripts_enabled = !candidate.buddybar_scripts_enabled;
                let value = candidate.buddybar_scripts_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SCRIPTS_ENABLED_KEY,
                    &value,
                );
            });
        }
        63 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_ai_enabled = !candidate.buddybar_ai_enabled;
                let value = candidate.buddybar_ai_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_AI_ENABLED_KEY,
                    &value,
                );
            });
        }
        64 => {
            let Some(provider) = crate::ai::AiProvider::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.buddybar_ai_provider == provider {
                    return;
                }
                candidate.buddybar_ai_provider = provider;
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::AI_PROVIDER_KEY,
                    provider.as_str(),
                );
            });
        }
        65 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_web_search_enabled = !candidate.buddybar_web_search_enabled;
                let value = candidate.buddybar_web_search_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_WEB_SEARCH_ENABLED_KEY,
                    &value,
                );
            });
        }
        66 => {
            let Some(engine) = crate::search::SearchEngine::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.buddybar_web_search_engine == engine {
                    return;
                }
                candidate.buddybar_web_search_engine = engine;
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_WEB_SEARCH_ENGINE_KEY,
                    engine.as_str(),
                );
            });
        }
        44 => with_runtime(|runtime| {
            runtime.settings_script_edit_id = None;
            runtime.settings_script_draft = Some((
                String::new(),
                String::new(),
                "export async function main(args) {\n  console.log(args);\n  return 0;\n}".into(),
                ScriptLanguage::JavaScript,
                String::new(),
            ));
        }),
        45 => with_runtime(|runtime| {
            if let Ok(index) = usize::try_from(index)
                && let Some(script) = runtime
                    .metadata
                    .scripts
                    .as_deref()
                    .and_then(|scripts| scripts.get(index))
            {
                runtime.settings_script_edit_id = Some(script.id);
                runtime.settings_script_draft = Some((
                    script.name.clone(),
                    script.description.clone(),
                    script.source.clone(),
                    script.language,
                    script.alias.clone().unwrap_or_default(),
                ));
            }
        }),
        46 => with_runtime(|runtime| {
            runtime.settings_script_draft = None;
            runtime.settings_script_edit_id = None;
        }),
        47 => with_runtime(|runtime| {
            if let Ok(index) = usize::try_from(index)
                && let Some(script) = runtime
                    .metadata
                    .scripts
                    .as_deref()
                    .and_then(|scripts| scripts.get(index))
            {
                runtime.settings_script_delete_id = Some(script.id);
            }
        }),
        48 => with_runtime(|runtime| {
            if let Some(id) = runtime.settings_script_delete_id {
                match runtime.history.delete_buddybar_script(id) {
                    Ok(true) => {
                        runtime.settings_script_delete_id = None;
                        refresh_metadata(runtime);
                    }
                    Ok(false) => runtime.settings_script_delete_id = None,
                    Err(_) => runtime.settings_error = settings_save_error().into(),
                }
            }
        }),
        49 => with_runtime(|runtime| runtime.settings_script_delete_id = None),
        71 => with_runtime(|runtime| {
            runtime.settings_script_alias_error.clear();
            if let Ok(index) = usize::try_from(index)
                && let Some(script) = runtime
                    .metadata
                    .scripts
                    .as_deref()
                    .and_then(|scripts| scripts.get(index))
            {
                runtime.settings_script_alias_target = Some((
                    script.id,
                    script.name.clone(),
                    script.alias.clone().unwrap_or_default(),
                ));
            }
        }),
        72 => {
            let _ = apply_script_alias(first);
        }
        73 => with_runtime(|runtime| {
            runtime.settings_script_alias_target = None;
            runtime.settings_script_alias_error.clear();
        }),
        60 => {
            let refresh = with_runtime(|runtime| {
                if let Ok(index) = usize::try_from(index)
                    && let Some(script_id) = runtime
                        .metadata
                        .scripts
                        .as_deref()
                        .and_then(|scripts| scripts.get(index))
                        .map(|script| script.id)
                {
                    match runtime.history.revoke_script_apis(script_id) {
                        Ok(true) => {
                            refresh_metadata(runtime);
                            if runtime.buddybar_running_script_id == Some(script_id) {
                                cancel_inline_shell(runtime);
                            }
                            if runtime
                                .buddybar_pending_script
                                .as_ref()
                                .is_some_and(|pending| pending.id == script_id)
                            {
                                runtime.buddybar_pending_script = None;
                            }
                            return runtime.buddybar_visible;
                        }
                        Ok(false) => {}
                        Err(_) => runtime.settings_error = settings_save_error().into(),
                    }
                }
                false
            });
            if refresh {
                refresh_buddybar_view();
            }
        }
        61 => open_script_examples(),
        62 => {
            let Some(mode) = settings::ThemeMode::from_index(index) else {
                return;
            };
            let updated = with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.theme() == mode {
                    return false;
                }
                candidate.set_theme(mode);
                save_settings_candidate(runtime, candidate, settings::THEME_KEY, mode.as_str())
            });
            if updated {
                refresh_theme_from_runtime();
            }
        }
        50 | 51 => {
            let (key, value) = if action == 50 {
                (
                    settings::EXPANSION_DATE_FORMAT_KEY,
                    ["short", "iso", "long"].get(index as usize),
                )
            } else {
                (
                    settings::EXPANSION_TIME_FORMAT_KEY,
                    ["24", "12"].get(index as usize),
                )
            };
            if let Some(value) = value {
                with_runtime(|runtime| {
                    let mut candidate = runtime.settings.clone();
                    if action == 50 {
                        candidate.expansion_date_format = (*value).into();
                    } else {
                        candidate.expansion_time_format = (*value).into();
                    }
                    save_settings_candidate(runtime, candidate, key, value);
                });
            }
        }
        52 => with_runtime(|runtime| {
            runtime.settings_expansion_edit_id = None;
            runtime.settings_expansion_draft = Some((String::new(), String::new()));
        }),
        53 | 55 => with_runtime(|runtime| {
            if let Ok(index) = usize::try_from(index)
                && let Some(item) = runtime
                    .metadata
                    .expansions
                    .as_deref()
                    .and_then(|items| items.get(index))
            {
                if action == 53 {
                    runtime.settings_expansion_edit_id = Some(item.id);
                    runtime.settings_expansion_draft =
                        Some((item.name.clone(), item.content.clone()));
                } else {
                    runtime.settings_expansion_delete_id = Some(item.id);
                }
            }
        }),
        54 => with_runtime(|runtime| {
            runtime.settings_expansion_draft = None;
            runtime.settings_expansion_edit_id = None;
        }),
        56 => with_runtime(|runtime| {
            if let Some(id) = runtime.settings_expansion_delete_id {
                match runtime.history.delete_text_expansion(id) {
                    Ok(true) => {
                        runtime.settings_expansion_delete_id = None;
                        refresh_metadata(runtime);
                    }
                    Ok(false) => runtime.settings_expansion_delete_id = None,
                    Err(_) => runtime.settings_error = settings_save_error().into(),
                }
            }
        }),
        57 => with_runtime(|runtime| runtime.settings_expansion_delete_id = None),
        67 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_file_search_enabled = !candidate.buddybar_file_search_enabled;
                let value = candidate.buddybar_file_search_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_FILE_SEARCH_ENABLED_KEY,
                    &value,
                );
            });
        }
        68 => {
            let Some(backend) = crate::fs_search::SearchBackend::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.buddybar_file_search_backend == backend {
                    return;
                }
                candidate.buddybar_file_search_backend = backend;
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_FILE_SEARCH_BACKEND_KEY,
                    backend.as_str(),
                );
            });
        }
        69 => choose_file_search_root(),
        70 => remove_file_search_root(index),
        74 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_ha_enabled = !candidate.buddybar_ha_enabled;
                let value = candidate.buddybar_ha_enabled.to_string();
                if save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_HA_ENABLED_KEY,
                    &value,
                ) {
                    reset_ha_fetch_state(runtime);
                }
            });
        }
        75 => start_ha_test_connection(),
        76 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_ha_keep_open = !candidate.buddybar_ha_keep_open;
                let value = candidate.buddybar_ha_keep_open.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_HA_KEEP_OPEN_KEY,
                    &value,
                );
            });
        }
        77 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_kill_enabled = !candidate.buddybar_kill_enabled;
                let value = candidate.buddybar_kill_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_KILL_ENABLED_KEY,
                    &value,
                );
            });
        }
        58 => with_runtime(|runtime| {
            let mut candidate = runtime.settings.clone();
            candidate.expansion_enabled = !candidate.expansion_enabled;
            let value = candidate.expansion_enabled.to_string();
            save_settings_candidate(runtime, candidate, settings::EXPANSION_ENABLED_KEY, &value);
        }),
        _ => {}
    }
    if matches!(action, 41..=43 | 58 | 63..=70 | 74 | 77) {
        refresh_buddybar_after_shell_setting();
    }
    if !with_runtime(|runtime| runtime.settings_picker.is_some()) {
        finish_settings_action();
    }
}

fn save_prefix_slot(
    slot: settings::PrefixSlot,
    prefix: &str,
    refresh_buddybar: bool,
) -> Result<(), &'static str> {
    if prefix.starts_with(':') {
        return Err(crate::lang::t(
            "Il prefisso : è riservato alle espansioni di testo.",
        ));
    }
    let changed = with_runtime(|runtime| {
        if runtime.settings.prefix(slot) == prefix {
            return Ok(false);
        }
        let aliases = runtime
            .history
            .buddybar_script_aliases()
            .map_err(|_| settings_save_error())?;
        if aliases
            .iter()
            .any(|(_, alias)| alias.eq_ignore_ascii_case(prefix))
        {
            return Err(crate::lang::t("Questo prefisso è già in uso."));
        }
        let mut candidate = runtime.settings.clone();
        candidate.set_prefix(slot, prefix).map_err(|error| {
            crate::lang::t(match error {
                ShellPrefixError::Invalid => "Inserisci un prefisso senza spazi.",
                ShellPrefixError::Duplicate => "Questo prefisso è già in uso.",
            })
        })?;
        if save_settings_candidate(runtime, candidate, slot.preference_key(), prefix) {
            Ok(true)
        } else {
            runtime.settings_error.clear();
            Err(settings_save_error())
        }
    })?;
    if changed {
        refresh_settings_view();
        if refresh_buddybar {
            refresh_buddybar_after_shell_setting();
        }
    }
    Ok(())
}

fn save_shell_prefix(index: i32, prefix: &str) -> Result<(), &'static str> {
    let route = ShellRoute::from_index(index).ok_or("Unknown Shell prefix")?;
    let slot = match route {
        ShellRoute::Inline => settings::PrefixSlot::ShellInline,
        ShellRoute::Terminal => settings::PrefixSlot::ShellTerminal,
    };
    save_prefix_slot(slot, prefix, true)
}

fn save_script_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::Script, prefix, false)
}

fn save_ai_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::Ai, prefix, true)
}

fn save_search_prefix(index: i32, prefix: &str) -> Result<(), &'static str> {
    let slot = match index {
        0 => settings::PrefixSlot::Search,
        1 => settings::PrefixSlot::SearchQuick,
        _ => return Err("Unknown search prefix"),
    };
    save_prefix_slot(slot, prefix, true)
}

fn save_file_search_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::FileSearch, prefix, true)
}

fn save_kill_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::Kill, prefix, true)
}

fn choose_file_search_root() {
    let Some(path) = pick_settings_folder(crate::lang::t("Scegli cartella da cercare")) else {
        return;
    };
    add_file_search_root(&path.to_string_lossy());
}

fn add_file_search_root(path: &str) {
    with_runtime(|runtime| {
        let mut candidate = runtime.settings.clone();
        match candidate.file_search_roots.add(path) {
            Ok(()) => {
                let json = candidate.file_search_roots.to_json();
                save_settings_candidate(runtime, candidate, settings::FILE_SEARCH_ROOTS_KEY, &json);
            }
            Err(settings::RootError::Missing) => {
                runtime.settings_error =
                    crate::lang::t("La cartella selezionata non esiste più.").into();
            }
            Err(settings::RootError::Duplicate) => {
                runtime.settings_error =
                    crate::lang::t("Questa cartella è già nell’elenco o è contenuta in un’altra.")
                        .into();
            }
            Err(settings::RootError::Invalid) => {
                runtime.settings_error = crate::lang::t("Cartella non valida.").into();
            }
        }
    });
}

fn remove_file_search_root(index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    with_runtime(|runtime| {
        let mut candidate = runtime.settings.clone();
        if !candidate.file_search_roots.remove(index) {
            return;
        }
        let json = candidate.file_search_roots.to_json();
        save_settings_candidate(runtime, candidate, settings::FILE_SEARCH_ROOTS_KEY, &json);
    });
}

fn save_ai_model(model: &str) -> Result<(), &'static str> {
    let model = model.trim();
    if !settings::valid_ai_model(model) {
        return Err(crate::lang::t("Inserisci un modello valido senza spazi."));
    }
    let changed = with_runtime(|runtime| {
        if active_ai_model(&runtime.settings) == model {
            return Ok(false);
        }
        let mut candidate = runtime.settings.clone();
        let preference = match candidate.buddybar_ai_provider {
            crate::ai::AiProvider::OpenAi => {
                candidate.buddybar_ai_model = model.to_owned();
                settings::BUDDYBAR_AI_MODEL_KEY
            }
            crate::ai::AiProvider::OpenCodeGo => {
                candidate.ai_opencode_model = model.to_owned();
                settings::AI_OPENCODE_MODEL_KEY
            }
            crate::ai::AiProvider::Claude => {
                candidate.ai_claude_model = model.to_owned();
                settings::AI_CLAUDE_MODEL_KEY
            }
            crate::ai::AiProvider::Gemini => {
                candidate.ai_gemini_model = model.to_owned();
                settings::AI_GEMINI_MODEL_KEY
            }
        };
        if save_settings_candidate(runtime, candidate, preference, model) {
            Ok(true)
        } else {
            Err(settings_save_error())
        }
    })?;
    if changed {
        refresh_settings_view();
    }
    Ok(())
}

fn save_ai_key(key: &str) -> Result<(), &'static str> {
    let key = key.trim();
    if key.is_empty()
        || key.len() > 512
        || key
            .chars()
            .any(|value| value.is_whitespace() || value.is_control())
    {
        return Err(crate::lang::t("Inserisci una chiave API valida."));
    }
    let saved = with_runtime(|runtime| {
        let provider = runtime.settings.buddybar_ai_provider;
        if runtime.history.set_ai_api_key(provider, Some(key)).is_ok() {
            runtime.settings_error.clear();
            refresh_metadata(runtime);
            true
        } else {
            runtime.settings_error = settings_save_error().into();
            false
        }
    });
    if !saved {
        return Err(settings_save_error());
    }
    refresh_settings_view();
    Ok(())
}

fn remove_ai_key() {
    let removed = with_runtime(|runtime| {
        let provider = runtime.settings.buddybar_ai_provider;
        if runtime.history.set_ai_api_key(provider, None).is_ok() {
            runtime.settings_error.clear();
            refresh_metadata(runtime);
            true
        } else {
            runtime.settings_error = settings_save_error().into();
            false
        }
    });
    if removed {
        refresh_settings_view();
    }
}

fn save_ha_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::Ha, prefix, true)
}

fn save_ha_url(internal: bool, value: &str) -> Result<(), &'static str> {
    let url = crate::home_assistant::normalize_base_url(value)
        .map_err(|_| crate::lang::t("Inserisci un URL http:// o https:// valido."))?
        .unwrap_or_default();
    let changed = with_runtime(|runtime| {
        let current = if internal {
            &runtime.settings.buddybar_ha_url_internal
        } else {
            &runtime.settings.buddybar_ha_url_external
        };
        if current == &url {
            return Ok(false);
        }
        let mut candidate = runtime.settings.clone();
        let key = if internal {
            candidate.buddybar_ha_url_internal = url.clone();
            settings::BUDDYBAR_HA_URL_INTERNAL_KEY
        } else {
            candidate.buddybar_ha_url_external = url.clone();
            settings::BUDDYBAR_HA_URL_EXTERNAL_KEY
        };
        if save_settings_candidate(runtime, candidate, key, &url) {
            invalidate_ha_cache(runtime);
            Ok(true)
        } else {
            Err(settings_save_error())
        }
    })?;
    if changed {
        refresh_settings_view();
        refresh_buddybar_after_shell_setting();
    }
    Ok(())
}

fn save_ha_token(token: &str) -> Result<(), &'static str> {
    let token = token.trim();
    if token.is_empty()
        || token.len() > 512
        || token
            .chars()
            .any(|value| value.is_whitespace() || value.is_control())
    {
        return Err(crate::lang::t("Inserisci un token valido."));
    }
    let saved = with_runtime(|runtime| {
        if runtime.history.set_ha_token(Some(token)).is_ok() {
            runtime.settings_error.clear();
            refresh_metadata(runtime);
            invalidate_ha_cache(runtime);
            true
        } else {
            runtime.settings_error = settings_save_error().into();
            false
        }
    });
    if !saved {
        return Err(settings_save_error());
    }
    refresh_settings_view();
    refresh_buddybar_after_shell_setting();
    Ok(())
}

fn remove_ha_token() {
    let removed = with_runtime(|runtime| {
        if runtime.history.set_ha_token(None).is_ok() {
            runtime.settings_error.clear();
            refresh_metadata(runtime);
            invalidate_ha_cache(runtime);
            true
        } else {
            runtime.settings_error = settings_save_error().into();
            false
        }
    });
    if removed {
        refresh_settings_view();
        refresh_buddybar_after_shell_setting();
    }
}

fn start_ha_test_connection() {
    let started = with_runtime(|runtime| {
        if runtime.ha_test_inflight {
            return None;
        }
        let token = match runtime.history.ha_token() {
            Ok(Some(token)) => token,
            Ok(None) => {
                runtime.ha_test_status =
                    crate::lang::t("Inserisci il token di Home Assistant.").into();
                runtime.ha_test_error = true;
                return None;
            }
            Err(_) => {
                runtime.ha_test_status =
                    crate::lang::t("Impossibile leggere il token di Home Assistant.").into();
                runtime.ha_test_error = true;
                return None;
            }
        };
        let endpoints = ha_urls(runtime);
        if endpoints.is_empty() {
            runtime.ha_test_status =
                crate::lang::t("Inserisci almeno un URL di Home Assistant.").into();
            runtime.ha_test_error = true;
            return None;
        }
        runtime.ha_test_seq = runtime.ha_test_seq.wrapping_add(1);
        runtime.ha_test_inflight = true;
        runtime.ha_test_status = crate::lang::t("Verifica della connessione…").into();
        runtime.ha_test_error = false;
        Some((runtime.ha_test_seq, endpoints, token))
    });
    refresh_settings_view();
    let Some((seq, endpoints, token)) = started else {
        return;
    };
    #[cfg(debug_assertions)]
    if with_runtime(|runtime| runtime.debug.is_some()) {
        let result = if with_runtime(|runtime| {
            runtime
                .debug
                .as_ref()
                .is_some_and(|debug| debug.ha_network_fail)
        }) {
            Err(crate::home_assistant::HaError::Network)
        } else {
            Ok((
                crate::home_assistant::ConnectionInfo {
                    version: Some("2026.12.0".into()),
                    location: Some("Casa".into()),
                },
                endpoints[0].url.clone(),
            ))
        };
        finish_ha_test_connection(seq, result);
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("buddybar-ha-test".into())
        .spawn(move || {
            let result = crate::home_assistant::test_connection(&endpoints, &token);
            on_ui_thread(move || finish_ha_test_connection(seq, result));
        });
    if spawned.is_err() {
        finish_ha_test_connection(seq, Err(crate::home_assistant::HaError::Network));
    }
}

fn finish_ha_test_connection(
    seq: u64,
    result: Result<(crate::home_assistant::ConnectionInfo, String), crate::home_assistant::HaError>,
) {
    let updated = with_runtime(|runtime| {
        if runtime.ha_test_seq != seq || !runtime.ha_test_inflight {
            return false;
        }
        runtime.ha_test_inflight = false;
        match result {
            Ok((info, url)) => {
                runtime.ha_preferred_url = Some((url.clone(), Instant::now()));
                let mut description = info
                    .version
                    .map(|version| format!("Home Assistant {version}"))
                    .unwrap_or_else(|| "Home Assistant".to_owned());
                if let Some(location) = info.location {
                    description.push_str(&format!(" · {location}"));
                }
                runtime.ha_test_status =
                    crate::lang::tf("Connessione riuscita: {} ({}).", &[description, url]);
                runtime.ha_test_error = false;
            }
            Err(error) => {
                runtime.ha_test_status = crate::home_assistant::error_message(&error);
                runtime.ha_test_error = true;
            }
        }
        true
    });
    if updated {
        refresh_settings_view();
    }
}

fn normalize_script_alias(alias: &str) -> Option<&str> {
    let alias = alias.trim();
    (!alias.is_empty()).then_some(alias)
}

fn validate_script_alias_syntax(alias: &str) -> Result<(), &'static str> {
    if alias.starts_with(':') {
        return Err(crate::lang::t(
            "Il prefisso : è riservato alle espansioni di testo.",
        ));
    }
    if !settings::valid_buddybar_prefix(alias) {
        return Err(crate::lang::t("Inserisci un alias senza spazi."));
    }
    Ok(())
}

fn validate_script_alias(
    runtime: &Runtime,
    id: Option<i64>,
    alias: Option<&str>,
) -> Result<(), &'static str> {
    let Some(alias) = alias else {
        return Ok(());
    };
    validate_script_alias_syntax(alias)?;
    let conflicts_builtin = settings::PrefixSlot::ALL
        .iter()
        .any(|slot| runtime.settings.prefix(*slot).eq_ignore_ascii_case(alias));
    let aliases = runtime
        .history
        .buddybar_script_aliases()
        .map_err(|_| settings_save_error())?;
    let conflicts_alias = aliases.iter().any(|(existing_id, existing)| {
        Some(*existing_id) != id && existing.eq_ignore_ascii_case(alias)
    });
    if conflicts_builtin || conflicts_alias {
        return Err(crate::lang::t("Questo alias è già in uso."));
    }
    Ok(())
}

fn save_script_alias(alias: &str) -> Result<(), &'static str> {
    let alias = normalize_script_alias(alias);
    if let Some(alias) = alias {
        validate_script_alias_syntax(alias)?;
    }
    with_runtime(|runtime| {
        let Some(id) = runtime
            .settings_script_alias_target
            .as_ref()
            .map(|target| target.0)
        else {
            return Err(settings_save_error());
        };
        validate_script_alias(runtime, Some(id), alias)?;
        if !runtime
            .history
            .set_script_alias(id, alias)
            .map_err(|_| settings_save_error())?
        {
            return Err(settings_save_error());
        }
        refresh_metadata(runtime);
        Ok(())
    })
}

fn apply_script_alias(alias: &str) -> Result<(), &'static str> {
    let result = save_script_alias(alias);
    with_runtime(|runtime| {
        if result.is_ok() {
            runtime.settings_script_alias_target = None;
            runtime.settings_script_alias_error.clear();
        } else {
            runtime.settings_script_alias_error =
                result.err().unwrap_or(settings_save_error()).into();
        }
    });
    refresh_settings_view();
    result
}

fn save_script(
    name: &str,
    description: &str,
    source: &str,
    language: ScriptLanguage,
    alias: &str,
) -> Result<(), &'static str> {
    let name = name.trim();
    let alias = normalize_script_alias(alias);
    if name.is_empty()
        || !name.is_ascii()
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(crate::lang::t(
            "Usa solo lettere, numeri, trattino o underscore.",
        ));
    }
    if let Some(alias) = alias {
        validate_script_alias_syntax(alias)?;
    }
    if source.trim().is_empty() || source.len() > 256 * 1024 || description.len() > 1024 {
        return Err(crate::lang::t("Script o descrizione non validi."));
    }
    if language == ScriptLanguage::JavaScript {
        let mut context = boa_engine::Context::default();
        if boa_engine::Module::parse(boa_engine::Source::from_bytes(source), None, &mut context)
            .is_err()
        {
            return Err(crate::lang::t(
                "Il codice JavaScript contiene errori di sintassi.",
            ));
        }
    }
    let result = with_runtime(|runtime| {
        let id = runtime.settings_script_edit_id;
        validate_script_alias(runtime, id, alias)?;
        runtime
            .history
            .save_typed_script(id, name, description.trim(), source, language, alias)
            .map_err(|_| settings_save_error())
    });
    match result {
        Ok(Some(_)) => {
            with_runtime(|runtime| {
                runtime.settings_script_draft = None;
                runtime.settings_script_edit_id = None;
                refresh_metadata(runtime);
            });
            refresh_settings_view();
            Ok(())
        }
        Ok(None) => Err(settings_save_error()),
        Err(message) => Err(message),
    }
}

fn save_expansion(name: &str, content: &str) -> Result<(), &'static str> {
    let name = name.trim().strip_prefix(':').unwrap_or(name.trim());
    if !text_expansion::valid_name(name) {
        return Err(crate::lang::t(
            "Usa un nome diverso dai comandi predefiniti: lettere, numeri, trattino o underscore.",
        ));
    }
    if content.trim().is_empty() || content.len() > 1024 * 1024 {
        return Err(crate::lang::t(
            "Inserisci un testo non vuoto di massimo 1 MiB.",
        ));
    }
    let result = with_runtime(|runtime| {
        let id = runtime.settings_expansion_edit_id;
        let duplicate =
            runtime.history.text_expansions()?.iter().any(|item| {
                item.id != id.unwrap_or_default() && item.name.eq_ignore_ascii_case(name)
            });
        if duplicate {
            return Ok(None);
        }
        runtime.history.save_text_expansion(id, name, content)
    });
    match result {
        Ok(Some(_)) => {
            with_runtime(|runtime| {
                runtime.settings_expansion_draft = None;
                runtime.settings_expansion_edit_id = None;
                refresh_metadata(runtime);
            });
            refresh_settings_view();
            Ok(())
        }
        Ok(None) => Err(crate::lang::t("Questo comando è già in uso.")),
        Err(_) => Err(settings_save_error()),
    }
}

fn open_web_search(engine: crate::search::SearchEngine, query: String) {
    let close = with_runtime(|runtime| {
        runtime.buddybar_web_search_failed = false;
        runtime.settings.buddybar_close_after_execution()
    });
    let url = crate::search::search_url(engine, &query);
    if app_open_uri(&url).is_err() {
        with_runtime(|runtime| runtime.buddybar_web_search_failed = true);
        refresh_buddybar_view();
    } else if close {
        close_buddybar();
    } else {
        refresh_buddybar_view();
    }
}

fn reference_completion(runtime: &Runtime, query: &str) -> String {
    fn completing(tail: &str) -> Option<&str> {
        match crate::command::reference_input(tail) {
            crate::command::ReferenceInput::Completing { partial } if !partial.is_empty() => {
                Some(partial)
            }
            _ => None,
        }
    }
    for prefix in [
        runtime.settings.buddybar_web_search_prefix.as_str(),
        runtime.settings.buddybar_web_search_quick_prefix.as_str(),
    ] {
        if let Some(partial) = crate::command::prefix_tail(query, prefix).and_then(completing) {
            for engine in crate::search::SearchEngine::ALL {
                if engine.reference_matches(partial)
                    && let Some(suffix) = engine
                        .reference_completion(partial)
                        .filter(|suffix| !suffix.is_empty())
                {
                    return suffix;
                }
            }
        }
    }
    if let Some(partial) = crate::command::prefix_tail(query, &runtime.settings.buddybar_ai_prefix)
        .and_then(completing)
    {
        for provider in crate::ai::AiProvider::ALL {
            if runtime
                .history
                .ai_api_key(provider)
                .ok()
                .flatten()
                .is_some()
                && provider.reference_matches(partial)
                && let Some(suffix) = provider
                    .reference_completion(partial)
                    .filter(|suffix| !suffix.is_empty())
            {
                return suffix;
            }
        }
    }
    String::new()
}

fn refresh_buddybar_after_shell_setting() {
    let visible = with_runtime(|runtime| {
        runtime.buddybar_web_search_failed = false;
        runtime.buddybar_file_open_failed = false;
        cancel_file_search(runtime);
        runtime.file_search_outcome = None;
        if runtime.buddybar_visible {
            runtime.buddybar_shell_launch_failed = false;
            cancel_inline_shell(runtime);
        }
        runtime.buddybar_visible
    });
    if visible {
        refresh_buddybar_view();
    }
}

fn open_settings_link(url: &str) {
    if app_open_uri(url).is_err() {
        with_runtime(|runtime| {
            runtime.settings_error = crate::lang::t("Impossibile aprire il collegamento.").into();
        });
    }
}

fn script_examples_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = dir.join("sample-script.md");
        if candidate.is_file() {
            return candidate;
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let candidate = cwd.join("sample-script.md");
        if candidate.is_file() {
            return candidate;
        }
    }
    let fallback = std::env::temp_dir().join("ShortcutBuddy-sample-script.md");
    let _ = std::fs::write(&fallback, include_str!("../../sample-script.md"));
    fallback
}

fn open_script_examples() {
    let path = script_examples_path();
    if app_open_uri(&path.to_string_lossy()).is_err()
        && Command::new("notepad.exe").arg(&path).spawn().is_err()
    {
        with_runtime(|runtime| {
            runtime.settings_error = crate::lang::t("Impossibile aprire sample-script.md.").into();
        });
    }
}

#[derive(Clone, Copy)]
enum SnippetExport {
    Backup,
    Zip,
}

fn export_snippet_transfer(kind: SnippetExport) {
    let (title, filter, default_name, extension) = match kind {
        SnippetExport::Backup => (
            crate::lang::t("Esporta backup snippet"),
            crate::lang::t("Backup snippet ShortcutBuddy\0*.json\0Tutti i file\0*.*\0\0"),
            "shortcutbuddy-snippet.json",
            "json",
        ),
        SnippetExport::Zip => (
            crate::lang::t("Esporta snippet in ZIP"),
            crate::lang::t("Archivio ZIP\0*.zip\0Tutti i file\0*.*\0\0"),
            "shortcutbuddy-snippet.zip",
            "zip",
        ),
    };
    let Some(path) = pick_settings_save_file(title, filter, default_name, extension) else {
        return;
    };
    let snippets = match with_runtime(|runtime| runtime.history.snippets()) {
        Ok(snippets) => snippets,
        Err(_) => {
            set_snippet_transfer_status(
                crate::lang::t("Impossibile leggere gli snippet salvati."),
                true,
            );
            return;
        }
    };
    let transfer = transfer_snippets(&snippets);
    let result = write_file_atomically(&path, |file| match kind {
        SnippetExport::Backup => snippet_transfer::encode_backup(file, &transfer),
        SnippetExport::Zip => snippet_transfer::encode_zip(file, &transfer),
    });
    match result {
        Ok(()) => {
            let count = snippets.len();
            let message = match kind {
                SnippetExport::Backup => {
                    crate::lang::tf("Backup creato: {} snippet.", &[count.to_string()])
                }
                SnippetExport::Zip => crate::lang::tf(
                    "Archivio ZIP creato: {} file di testo.",
                    &[count.to_string()],
                ),
            };
            set_snippet_transfer_status(message, false);
        }
        Err(error) => set_snippet_transfer_status(transfer_error_message(error), true),
    }
}

fn import_snippet_backup() {
    let Some(path) = pick_settings_open_file(
        crate::lang::t("Importa backup snippet"),
        crate::lang::t("Backup snippet ShortcutBuddy\0*.json\0Tutti i file\0*.*\0\0"),
    ) else {
        return;
    };
    let bytes = match read_file_limited(&path, snippet_transfer::MAX_BACKUP_BYTES) {
        Ok(bytes) => bytes,
        Err(error) => {
            set_snippet_transfer_status(transfer_error_message(error), true);
            return;
        }
    };
    let drafts = match snippet_transfer::decode_backup(&bytes) {
        Ok(drafts) => drafts,
        Err(error) => {
            set_snippet_transfer_status(transfer_error_message(error), true);
            return;
        }
    };
    let result = with_runtime(|runtime| -> rusqlite::Result<(usize, usize)> {
        let existing = runtime
            .history
            .snippets()?
            .into_iter()
            .map(|snippet| Identity::new(&snippet.title, &snippet.content, &snippet.tags));
        let (pending, skipped) = snippets::new_for_import(existing, drafts);
        let added = pending.len();
        if !pending.is_empty() {
            runtime.history.insert_snippets(&pending)?;
            if runtime.cache_loaded || runtime.cache_loading {
                mark_history_cache_stale(runtime);
            }
        }
        Ok((added, skipped))
    });
    match result {
        Ok((0, 0)) => {
            set_snippet_transfer_status(crate::lang::t("Il backup non contiene snippet."), false)
        }
        Ok((0, skipped)) => set_snippet_transfer_status(
            crate::lang::tf(
                "Nessun nuovo snippet: {} già presenti.",
                &[skipped.to_string()],
            ),
            false,
        ),
        Ok((added, skipped)) => set_snippet_transfer_status(
            crate::lang::tf(
                "Snippet importati: {}. Già presenti saltati: {}.",
                &[added.to_string(), skipped.to_string()],
            ),
            false,
        ),
        Err(_) => set_snippet_transfer_status(
            crate::lang::t(
                "Importazione non riuscita. Gli snippet esistenti non sono stati modificati.",
            ),
            true,
        ),
    }
}

fn transfer_snippets(snippets: &[Snippet]) -> Vec<TransferSnippet<'_>> {
    snippets
        .iter()
        .map(|snippet| TransferSnippet {
            title: &snippet.title,
            content: &snippet.content,
            tags: snippet.tags.iter().map(|tag| tag.name.as_str()).collect(),
        })
        .collect()
}

fn set_snippet_transfer_status(message: impl Into<String>, error: bool) {
    let message = message.into();
    with_runtime(|runtime| {
        runtime.settings_transfer_status = message;
        runtime.settings_transfer_status_error = error;
    });
}

fn transfer_error_message(error: TransferError) -> &'static str {
    match error {
        TransferError::TooLarge => crate::lang::t("Il backup supera il limite di 256 MiB."),
        TransferError::TooMany => crate::lang::t("Il backup contiene troppi snippet."),
        TransferError::InvalidBackup => {
            crate::lang::t("Il file selezionato non è un backup di snippet valido.")
        }
        TransferError::UnsupportedVersion => {
            crate::lang::t("La versione del backup non è supportata.")
        }
        TransferError::InvalidSnippet => {
            crate::lang::t("Il backup contiene uno snippet non valido.")
        }
        TransferError::ReadFailed => crate::lang::t("Impossibile leggere il file di backup."),
        TransferError::WriteFailed => {
            crate::lang::t("Impossibile scrivere il file nella posizione scelta.")
        }
        TransferError::ArchiveFailed => crate::lang::t("Impossibile creare l’archivio ZIP."),
    }
}

fn read_file_limited(path: &Path, limit: u64) -> Result<Vec<u8>, TransferError> {
    let file = File::open(path).map_err(|_| TransferError::ReadFailed)?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| TransferError::ReadFailed)?;
    if bytes.len() as u64 > limit {
        Err(TransferError::TooLarge)
    } else {
        Ok(bytes)
    }
}

fn write_file_atomically(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), TransferError>,
) -> Result<(), TransferError> {
    let temporary = temporary_export_path(path).ok_or(TransferError::WriteFailed)?;
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|_| TransferError::WriteFailed)?;
        write(&mut file)?;
        file.sync_all().map_err(|_| TransferError::WriteFailed)?;
        drop(file);
        std::fs::rename(&temporary, path).map_err(|_| TransferError::WriteFailed)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn temporary_export_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_os_string();
    for attempt in 0..1000 {
        let mut candidate = name.clone();
        candidate.push(format!(".tmp-{}-{attempt}", std::process::id()));
        let candidate = path.with_file_name(candidate);
        if !candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

fn editor_modal_open(runtime: &Runtime) -> bool {
    runtime.editor_profile_dialog.is_some()
        || runtime.editor_delete_profile
        || runtime.editor_delete_shortcut
}

fn clear_editor_profile_icon_state(runtime: &mut Runtime) {
    runtime.editor_profile_icon_action = IconDraftAction::Keep;
    runtime.editor_profile_icon_preview = None;
    runtime.editor_profile_icon_source = None;
    runtime.editor_profile_icon_error.clear();
}

fn profile_initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map(|character| character.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".into())
}

fn read_icon_file(path: &Path) -> Result<Vec<u8>, IconError> {
    let length = std::fs::metadata(path)
        .map_err(|_| IconError::Invalid)?
        .len();
    if length > icons::MAX_ICON_FILE_BYTES as u64 {
        return Err(IconError::TooLarge);
    }
    std::fs::read(path).map_err(|_| IconError::Invalid)
}

fn icon_source_fingerprint(path: &Path) -> String {
    let metadata = std::fs::metadata(path).ok();
    let length = metadata.as_ref().map(|meta| meta.len()).unwrap_or(0);
    let modified = metadata
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}|{length}|{modified}", path.to_string_lossy())
}

fn choose_editor_profile_icon() {
    if with_runtime(|runtime| runtime.editor_profile_dialog.is_none()) {
        return;
    }
    let Some(path) = pick_file_dialog(
        crate::lang::t("Carica icona"),
        crate::lang::t("Icone PNG o ICO\0*.png;*.ico\0Tutti i file\0*.*\0\0"),
    ) else {
        return;
    };
    let normalized = read_icon_file(&path).and_then(|bytes| icons::normalize_icon_file(&bytes));
    with_runtime(|runtime| {
        if runtime.editor_profile_dialog.is_none() {
            return;
        }
        match normalized {
            Ok(png) => {
                runtime.editor_profile_icon_action = IconDraftAction::SetUploaded(png.clone());
                runtime.editor_profile_icon_preview = Some(png);
                runtime.editor_profile_icon_source = Some(IconSource::Uploaded);
                runtime.editor_profile_icon_error.clear();
                runtime.editor_profile_dirty = true;
            }
            Err(error) => runtime.editor_profile_icon_error = error.message().into(),
        }
    });
}

fn choose_editor_profile_exe_icon() {
    if with_runtime(|runtime| runtime.editor_profile_dialog.is_none()) {
        return;
    }
    let Some(path) = pick_file_dialog(
        crate::lang::t("Scegli eseguibile"),
        crate::lang::t("Eseguibili Windows\0*.exe\0Tutti i file\0*.*\0\0"),
    ) else {
        return;
    };
    let extracted = extract_executable_icon(&path)
        .ok_or(IconError::Invalid)
        .and_then(|(rgba, width, height)| icons::normalize_rgba(rgba, width, height));
    let source = icon_source_fingerprint(&path);
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    with_runtime(|runtime| {
        if runtime.editor_profile_dialog.is_none() {
            return;
        }
        match extracted {
            Ok(png) => {
                if let Some((app_name, _)) = runtime.editor_profile_draft.as_mut()
                    && app_name.trim().is_empty()
                {
                    *app_name = file_name;
                    runtime.editor_profile_app_error.clear();
                }
                runtime.editor_profile_icon_action = IconDraftAction::SetAuto {
                    png: png.clone(),
                    source,
                };
                runtime.editor_profile_icon_preview = Some(png);
                runtime.editor_profile_icon_source = Some(IconSource::Extracted);
                runtime.editor_profile_icon_error.clear();
                runtime.editor_profile_dirty = true;
            }
            Err(_) => {
                runtime.editor_profile_icon_error =
                    crate::lang::t("Impossibile estrarre un'icona dall'eseguibile selezionato.")
                        .into();
            }
        }
    });
}

fn reset_editor_profile_icon() {
    with_runtime(|runtime| {
        if runtime.editor_profile_dialog.is_none() {
            return;
        }
        let auto_png = match runtime.editor_profile_dialog {
            Some(ProfileDialogMode::Edit(id)) => runtime.history.auto_icon_png(id).ok().flatten(),
            _ => None,
        };
        runtime.editor_profile_icon_preview = auto_png;
        runtime.editor_profile_icon_source = runtime
            .editor_profile_icon_preview
            .as_ref()
            .map(|_| IconSource::Extracted);
        runtime.editor_profile_icon_action = if matches!(
            runtime.editor_profile_dialog,
            Some(ProfileDialogMode::Edit(_))
        ) {
            IconDraftAction::Reset
        } else {
            IconDraftAction::Keep
        };
        runtime.editor_profile_icon_error.clear();
        runtime.editor_profile_dirty = true;
    });
}

#[cfg(debug_assertions)]
fn debug_inject_editor_profile_icon(extracted: bool) {
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            rgba.extend_from_slice(&[
                (x * 4) as u8,
                (y * 4) as u8,
                220,
                if x > 8 && x < 56 && y > 8 && y < 56 {
                    255
                } else {
                    0
                },
            ]);
        }
    }
    let Ok(png) = icons::normalize_rgba(rgba, 64, 64) else {
        return;
    };
    with_runtime(|runtime| {
        if runtime.editor_profile_dialog.is_none() {
            return;
        }
        if extracted {
            runtime.editor_profile_icon_action = IconDraftAction::SetAuto {
                png: png.clone(),
                source: "debug-extracted-icon".into(),
            };
            runtime.editor_profile_icon_source = Some(IconSource::Extracted);
        } else {
            runtime.editor_profile_icon_action = IconDraftAction::SetUploaded(png.clone());
            runtime.editor_profile_icon_source = Some(IconSource::Uploaded);
        }
        runtime.editor_profile_icon_preview = Some(png);
        runtime.editor_profile_icon_error.clear();
        runtime.editor_profile_dirty = true;
    });
}

fn pick_file_dialog(title: &str, filter: &str) -> Option<PathBuf> {
    let owner = ui::catalog_editor_hwnd()
        .map(|hwnd| HWND(hwnd as *mut _))
        .unwrap_or_default();
    pick_open_file(owner, title, filter)
}

fn pick_settings_open_file(title: &str, filter: &str) -> Option<PathBuf> {
    let owner = ui::settings_hwnd()
        .map(|hwnd| HWND(hwnd as *mut _))
        .unwrap_or_default();
    pick_open_file(owner, title, filter)
}

fn pick_settings_folder(title: &str) -> Option<PathBuf> {
    let owner = ui::settings_hwnd()
        .map(|hwnd| HWND(hwnd as *mut _))
        .unwrap_or_default();
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let owned = init.is_ok();
    let result = pick_folder(owner, title);
    if owned {
        unsafe { CoUninitialize() };
    }
    result
}

fn pick_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .ok()?;
        dialog.SetTitle(windows::core::PCWSTR(wide.as_ptr())).ok()?;
        if dialog.Show(Some(owner)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = raw.to_string().ok()?;
        CoTaskMemFree(Some(raw.0 as *const _));
        let path = PathBuf::from(path);
        (!path.as_os_str().is_empty()).then_some(path)
    }
}

fn pick_open_file(owner: HWND, title: &str, filter: &str) -> Option<PathBuf> {
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let mut file = vec![0u16; 32_768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: windows::core::PCWSTR(filter.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: windows::core::PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrTitle: windows::core::PCWSTR(title.as_ptr()),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
        return None;
    }
    selected_dialog_path(&file)
}

fn pick_settings_save_file(
    title: &str,
    filter: &str,
    default_name: &str,
    extension: &str,
) -> Option<PathBuf> {
    let owner = ui::settings_hwnd()
        .map(|hwnd| HWND(hwnd as *mut _))
        .unwrap_or_default();
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let extension: Vec<u16> = extension.encode_utf16().chain(std::iter::once(0)).collect();
    let mut file = vec![0u16; 32_768];
    let default_name = default_name.encode_utf16().collect::<Vec<_>>();
    file[..default_name.len()].copy_from_slice(&default_name);
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: windows::core::PCWSTR(filter.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: windows::core::PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrTitle: windows::core::PCWSTR(title.as_ptr()),
        lpstrDefExt: windows::core::PCWSTR(extension.as_ptr()),
        Flags: OFN_EXPLORER
            | OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetSaveFileNameW(&mut dialog) }.as_bool() {
        return None;
    }
    selected_dialog_path(&file)
}

fn selected_dialog_path(file: &[u16]) -> Option<PathBuf> {
    let length = file.iter().position(|unit| *unit == 0)?;
    (length > 0).then(|| PathBuf::from(String::from_utf16_lossy(&file[..length])))
}

fn extract_executable_icon(path: &Path) -> Option<(Vec<u8>, u32, u32)> {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut large = HICON::default();
    let count = unsafe {
        ExtractIconExW(
            windows::core::PCWSTR(wide.as_ptr()),
            0,
            Some(&mut large),
            None,
            1,
        )
    };
    if count == 0 || large.0.is_null() {
        return None;
    }
    let result = icon_to_rgba(large);
    let _ = unsafe { DestroyIcon(large) };
    result
}

fn icon_to_rgba(icon: HICON) -> Option<(Vec<u8>, u32, u32)> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let result = if info.hbmColor.0.is_null() {
        None
    } else {
        bitmap_to_rgba(
            info.hbmColor,
            (!info.hbmMask.0.is_null()).then_some(info.hbmMask),
        )
    };
    if !info.hbmColor.0.is_null() {
        let _ = unsafe { DeleteObject(HGDIOBJ(info.hbmColor.0)) };
    }
    if !info.hbmMask.0.is_null() {
        let _ = unsafe { DeleteObject(HGDIOBJ(info.hbmMask.0)) };
    }
    result
}

fn bitmap_to_rgba(
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    mask: Option<windows::Win32::Graphics::Gdi::HBITMAP>,
) -> Option<(Vec<u8>, u32, u32)> {
    let mut info = BITMAP::default();
    if unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut info as *mut _ as *mut c_void),
        )
    } == 0
    {
        return None;
    }
    let (width, height) = (info.bmWidth, info.bmHeight);
    if width <= 0 || height <= 0 || width > 1024 || height > 1024 {
        return None;
    }
    let (width_u, height_u) = (width as u32, height as u32);
    let hdc = unsafe { GetDC(None) };
    if hdc.0.is_null() {
        return None;
    }
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let lines = unsafe {
        GetDIBits(
            hdc,
            bitmap,
            0,
            height_u,
            Some(rgba.as_mut_ptr() as *mut c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    let _ = unsafe { ReleaseDC(None, hdc) };
    if lines == 0 {
        return None;
    }
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    if !rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0) {
        let mut applied_mask = false;
        if let Some(mask) = mask {
            let hdc = unsafe { GetDC(None) };
            if !hdc.0.is_null() {
                let mut mask_bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: width,
                        biHeight: -height,
                        biPlanes: 1,
                        biBitCount: 1,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let stride = (width as usize).div_ceil(32) * 4;
                let mut mask_bits = vec![0u8; stride * height as usize];
                let lines = unsafe {
                    GetDIBits(
                        hdc,
                        mask,
                        0,
                        height_u,
                        Some(mask_bits.as_mut_ptr() as *mut c_void),
                        &mut mask_bmi,
                        DIB_RGB_COLORS,
                    )
                };
                let _ = unsafe { ReleaseDC(None, hdc) };
                if lines > 0 {
                    for y in 0..height as usize {
                        for x in 0..width as usize {
                            let bit = (mask_bits[y * stride + x / 8] >> (7 - (x % 8))) & 1;
                            rgba[(y * width as usize + x) * 4 + 3] = if bit == 0 { 255 } else { 0 };
                        }
                    }
                    applied_mask = true;
                }
            }
        }
        if !applied_mask {
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
        }
    }
    Some((rgba, width_u, height_u))
}

fn handle_catalog_editor_action(action: i32, index: i32, first: &str, second: &str) {
    if action == 11 {
        close_catalog_editor();
        return;
    }
    if !matches!(action, 10 | 15) {
        with_runtime(|runtime| {
            if runtime.key_capture.is_some() {
                stop_editor_capture(runtime);
            }
        });
    }
    match action {
        0 => select_editor_profile(index),
        1 => select_editor_shortcut(index),
        2 => set_editor_filter(first),
        3 => save_editor_profile(first, second),
        4 => request_delete_editor_profile(),
        5 => open_new_editor_profile(),
        6 | 16 => save_editor_shortcut(second),
        7 => open_new_editor_shortcut(),
        8 => request_delete_editor_shortcut(),
        9 => restore_editor_shortcut_keys(),
        10 => start_or_cancel_editor_capture(),
        12 => update_editor_profile_app_name(first),
        13 => update_editor_profile_display_name(first),
        14 => update_editor_description(first),
        15 => handle_catalog_editor_key(first, second == "down"),
        17 => set_editor_profile_filter(first),
        18 => close_editor_shortcut_panel(),
        19 => toggle_editor_favorite_selected(),
        20 => toggle_editor_favorite_index(index),
        21 => cancel_editor_profile_dialog(),
        22 => confirm_delete_editor_profile(),
        23 => cancel_delete_editor_profile(),
        24 => confirm_delete_editor_shortcut(),
        25 => cancel_delete_editor_shortcut(),
        26 => open_edit_editor_profile(),
        27 => editor_move_selection(index),
        28 => editor_toggle_pane(),
        29 => editor_enter(),
        30 => editor_escape(),
        31 => editor_f2(),
        32 => choose_editor_profile_icon(),
        33 => choose_editor_profile_exe_icon(),
        34 => reset_editor_profile_icon(),
        _ => {}
    }
    refresh_catalog_editor();
    let (capture_active, focus_description, profile_focus) = with_runtime(|runtime| {
        let profile_focus = if runtime.editor_profile_dialog.is_some() {
            if !runtime.editor_profile_name_error.is_empty() {
                Some(false)
            } else if !runtime.editor_profile_app_error.is_empty() {
                Some(true)
            } else {
                None
            }
        } else {
            None
        };
        let focus_description = runtime.editor_profile_dialog.is_none()
            && runtime.editor_active_pane == EditorPane::Shortcuts
            && (runtime.editor_new_shortcut || runtime.editor_shortcut_id.is_some())
            && matches!(action, 7 | 29);
        (
            action == 10 && runtime.key_capture.is_some(),
            focus_description,
            profile_focus,
        )
    });
    if capture_active {
        ui::focus_catalog_editor_capture();
    }
    if focus_description {
        ui::focus_catalog_editor_description();
    }
    if let Some(app_field) = profile_focus {
        ui::focus_catalog_editor_profile_field(app_field);
    }
}

fn select_editor_profile(index: i32) {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        runtime.editor_active_pane = EditorPane::Profiles;
        let Some(id) = runtime
            .editor_profile_indices
            .get(index.max(0) as usize)
            .copied()
        else {
            return;
        };
        select_editor_profile_in_runtime(runtime, id);
    });
}

fn select_editor_profile_in_runtime(runtime: &mut Runtime, id: i64) {
    if Some(id) == runtime.editor_profile_id {
        return;
    }
    if runtime.editor_shortcut_dirty {
        set_editor_status(
            runtime,
            crate::lang::t("Salva le modifiche o chiudi l'editor per scartarle"),
            EDITOR_STATUS_WARN,
        );
        return;
    }
    runtime.editor_profile_id = Some(id);
    runtime.editor_filter.clear();
    runtime.editor_shortcut_id = None;
    runtime.editor_new_shortcut = false;
    runtime.editor_keys_storage.clear();
    runtime.editor_description_draft = None;
    runtime.editor_shortcut_dirty = false;
    runtime.editor_description_error.clear();
    runtime.editor_keys_error.clear();
    runtime.editor_delete_shortcut = false;
    stop_editor_capture(runtime);
    runtime.editor_active_pane = EditorPane::Profiles;
    runtime.editor_status.clear();
    runtime.editor_status_tone = EDITOR_STATUS_NORMAL;
}

fn select_editor_shortcut(index: i32) {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        runtime.editor_active_pane = EditorPane::Shortcuts;
        let Some(profile_id) = runtime.editor_profile_id else {
            return;
        };
        let Some(shortcut_index) = runtime
            .editor_shortcut_indices
            .get(index.max(0) as usize)
            .copied()
        else {
            return;
        };
        let Some(shortcut) = runtime
            .history
            .catalog_profile_by_id(profile_id)
            .ok()
            .flatten()
            .and_then(|profile| profile.shortcuts.get(shortcut_index).cloned())
        else {
            return;
        };
        select_editor_shortcut_in_runtime(runtime, &shortcut);
    });
}

fn select_editor_shortcut_in_runtime(runtime: &mut Runtime, shortcut: &CatalogShortcut) {
    if runtime.editor_shortcut_dirty
        && (runtime.editor_new_shortcut || runtime.editor_shortcut_id != Some(shortcut.id))
    {
        set_editor_status(
            runtime,
            crate::lang::t("Salva la scorciatoia o chiudi l'editor per scartare le modifiche"),
            EDITOR_STATUS_WARN,
        );
        return;
    }
    if !runtime.editor_new_shortcut && runtime.editor_shortcut_id == Some(shortcut.id) {
        return;
    }
    runtime.editor_shortcut_id = Some(shortcut.id);
    runtime.editor_new_shortcut = false;
    runtime.editor_keys_storage = shortcut.keys_storage.clone();
    runtime.editor_description_draft = None;
    runtime.editor_shortcut_dirty = false;
    runtime.editor_description_error.clear();
    runtime.editor_keys_error.clear();
    runtime.editor_delete_shortcut = false;
    stop_editor_capture(runtime);
    runtime.editor_status.clear();
    runtime.editor_status_tone = EDITOR_STATUS_NORMAL;
}

fn set_editor_filter(filter: &str) {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        if runtime.editor_shortcut_dirty {
            set_editor_status(
                runtime,
                crate::lang::t("Salva la scorciatoia o chiudi l'editor per scartare le modifiche"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        runtime.editor_filter = filter.to_owned();
        runtime.editor_shortcut_id = None;
        runtime.editor_new_shortcut = false;
        runtime.editor_keys_storage.clear();
        runtime.editor_description_draft = None;
        runtime.editor_shortcut_dirty = false;
        runtime.editor_description_error.clear();
        runtime.editor_keys_error.clear();
        runtime.editor_delete_shortcut = false;
        stop_editor_capture(runtime);
    });
}

fn set_editor_profile_filter(filter: &str) {
    with_runtime(|runtime| {
        if !editor_modal_open(runtime) {
            runtime.editor_profile_filter = filter.to_owned();
        }
    });
}

fn open_new_editor_profile() {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        if runtime.editor_shortcut_dirty {
            set_editor_status(
                runtime,
                crate::lang::t("Salva le modifiche o chiudi l'editor per scartarle"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        stop_editor_capture(runtime);
        runtime.editor_profile_dialog = Some(ProfileDialogMode::New);
        runtime.editor_profile_draft = Some((String::new(), String::new()));
        runtime.editor_profile_dirty = false;
        runtime.editor_profile_name_error.clear();
        runtime.editor_profile_app_error.clear();
        clear_editor_profile_icon_state(runtime);
    });
}

fn open_edit_editor_profile() {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        if runtime.editor_shortcut_dirty {
            set_editor_status(
                runtime,
                crate::lang::t("Salva le modifiche o chiudi l'editor per scartarle"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        let Some(id) = runtime.editor_profile_id else {
            return;
        };
        let Some(profile) = runtime.history.catalog_profile_by_id(id).ok().flatten() else {
            return;
        };
        stop_editor_capture(runtime);
        runtime.editor_profile_dialog = Some(ProfileDialogMode::Edit(id));
        runtime.editor_profile_draft = Some((profile.app_name, profile.name));
        runtime.editor_profile_dirty = false;
        runtime.editor_profile_name_error.clear();
        runtime.editor_profile_app_error.clear();
        clear_editor_profile_icon_state(runtime);
        if let Ok(Some(icon)) = runtime.history.effective_icon(id) {
            runtime.editor_profile_icon_preview = Some(icon.png);
            runtime.editor_profile_icon_source = Some(icon.source);
        }
    });
}

fn update_editor_profile_app_name(app_name: &str) {
    with_runtime(|runtime| {
        if runtime.editor_profile_dialog.is_none() {
            return;
        }
        let display_name = runtime
            .editor_profile_draft
            .as_ref()
            .map(|draft| draft.1.clone())
            .unwrap_or_default();
        runtime.editor_profile_draft = Some((app_name.to_owned(), display_name));
        runtime.editor_profile_dirty = true;
        runtime.editor_profile_app_error.clear();
    });
}

fn update_editor_profile_display_name(display_name: &str) {
    with_runtime(|runtime| {
        if runtime.editor_profile_dialog.is_none() {
            return;
        }
        let app_name = runtime
            .editor_profile_draft
            .as_ref()
            .map(|draft| draft.0.clone())
            .unwrap_or_default();
        runtime.editor_profile_draft = Some((app_name, display_name.to_owned()));
        runtime.editor_profile_dirty = true;
        runtime.editor_profile_name_error.clear();
    });
}

fn validate_editor_profile_fields(
    app_name: &str,
    display_name: &str,
    profiles: &[CatalogProfile],
    editing_id: Option<i64>,
) -> (String, String) {
    let app_name = app_name.trim();
    let display_name = display_name.trim();
    let mut name_error = String::new();
    let mut app_error = String::new();
    if display_name.is_empty() {
        name_error = crate::lang::t("Inserisci un nome visualizzato.").into();
    } else if display_name.chars().any(char::is_control) {
        name_error = crate::lang::t("Il nome contiene caratteri non validi.").into();
    }
    if app_name.is_empty() {
        app_error = crate::lang::t("Inserisci il nome del file eseguibile.").into();
    } else if app_name.contains(['\\', '/']) {
        app_error = crate::lang::t("Usa solo il nome del file, senza cartelle.").into();
    } else if app_name.chars().any(char::is_control) {
        app_error = crate::lang::t("Il nome contiene caratteri non validi.").into();
    } else if profiles.iter().any(|profile| {
        Some(profile.id) != editing_id && profile.app_name.eq_ignore_ascii_case(app_name)
    }) {
        app_error = crate::lang::t("Esiste già un profilo con questo eseguibile.").into();
    }
    (name_error, app_error)
}

fn save_editor_profile(app_name: &str, display_name: &str) {
    with_runtime(|runtime| {
        let Some(mode) = runtime.editor_profile_dialog else {
            return;
        };
        runtime.editor_profile_draft = Some((app_name.to_owned(), display_name.to_owned()));
        let profiles = runtime.history.catalog_profiles().unwrap_or_default();
        let editing_id = match mode {
            ProfileDialogMode::New => None,
            ProfileDialogMode::Edit(id) => Some(id),
        };
        let (name_error, app_error) =
            validate_editor_profile_fields(app_name, display_name, &profiles, editing_id);
        if !name_error.is_empty() || !app_error.is_empty() {
            runtime.editor_profile_name_error = name_error;
            runtime.editor_profile_app_error = app_error;
            return;
        }
        let app_name = app_name.trim();
        let display_name = display_name.trim();
        let icon_action = runtime.editor_profile_icon_action.clone();
        match mode {
            ProfileDialogMode::New => match runtime
                .history
                .create_catalog_profile(app_name, display_name)
            {
                Ok(id) => {
                    if apply_profile_icon_action(&runtime.history, id, &icon_action).is_err() {
                        let _ = runtime.history.remove_catalog_profile(id);
                        runtime.editor_profile_icon_error =
                            crate::lang::t("Impossibile salvare l'icona del profilo.").into();
                        return;
                    }
                    invalidate_catalog_cache(runtime);
                    runtime.editor_profile_dialog = None;
                    runtime.editor_profile_draft = None;
                    runtime.editor_profile_dirty = false;
                    runtime.editor_profile_name_error.clear();
                    runtime.editor_profile_app_error.clear();
                    clear_editor_profile_icon_state(runtime);
                    runtime.editor_profile_id = Some(id);
                    runtime.editor_profile_filter.clear();
                    runtime.editor_filter.clear();
                    runtime.editor_shortcut_id = None;
                    runtime.editor_new_shortcut = false;
                    runtime.editor_keys_storage.clear();
                    runtime.editor_description_draft = None;
                    runtime.editor_shortcut_dirty = false;
                    runtime.editor_description_error.clear();
                    runtime.editor_keys_error.clear();
                    runtime.editor_delete_shortcut = false;
                    runtime.editor_active_pane = EditorPane::Shortcuts;
                    stop_editor_capture(runtime);
                    set_editor_status(
                        runtime,
                        crate::lang::t("Profilo salvato · aggiungi la prima scorciatoia"),
                        EDITOR_STATUS_OK,
                    );
                }
                Err(_) => {
                    runtime.editor_profile_app_error = crate::lang::t(
                        "Impossibile salvare il profilo; l'eseguibile potrebbe esistere già.",
                    )
                    .into();
                }
            },
            ProfileDialogMode::Edit(id) => {
                match runtime
                    .history
                    .update_catalog_profile(id, app_name, display_name)
                {
                    Ok(true) => {
                        if apply_profile_icon_action(&runtime.history, id, &icon_action).is_err() {
                            runtime.editor_profile_icon_error =
                                crate::lang::t("Impossibile salvare l'icona del profilo.").into();
                            return;
                        }
                        invalidate_catalog_cache(runtime);
                        runtime.editor_profile_dialog = None;
                        runtime.editor_profile_draft = None;
                        runtime.editor_profile_dirty = false;
                        runtime.editor_profile_name_error.clear();
                        runtime.editor_profile_app_error.clear();
                        clear_editor_profile_icon_state(runtime);
                        set_editor_status(
                            runtime,
                            crate::lang::t("Profilo salvato"),
                            EDITOR_STATUS_OK,
                        );
                    }
                    Ok(false) => {
                        runtime.editor_profile_dialog = None;
                        runtime.editor_profile_draft = None;
                        runtime.editor_profile_dirty = false;
                        runtime.editor_profile_name_error.clear();
                        runtime.editor_profile_app_error.clear();
                        clear_editor_profile_icon_state(runtime);
                        set_editor_status(
                            runtime,
                            crate::lang::t("Il profilo non esiste più"),
                            EDITOR_STATUS_ERROR,
                        );
                    }
                    Err(_) => {
                        runtime.editor_profile_app_error = crate::lang::t(
                            "Impossibile salvare il profilo; l'eseguibile potrebbe esistere già.",
                        )
                        .into();
                    }
                }
            }
        }
    });
}

fn apply_profile_icon_action(
    history: &History,
    profile_id: i64,
    action: &IconDraftAction,
) -> rusqlite::Result<()> {
    match action {
        IconDraftAction::Keep => Ok(()),
        IconDraftAction::SetUploaded(png) => {
            history.store_uploaded_icon(profile_id, png)?;
            Ok(())
        }
        IconDraftAction::SetAuto { png, source } => {
            history.store_auto_icon(profile_id, png, source)?;
            Ok(())
        }
        IconDraftAction::Reset => {
            history.reset_uploaded_icon(profile_id)?;
            Ok(())
        }
    }
}

fn schedule_auto_icon_extraction(profile_id: i64, path: PathBuf) {
    if !path.is_file() {
        return;
    }
    let fingerprint = icon_source_fingerprint(&path);
    let should_run = with_runtime(|runtime| {
        if runtime.pending_icon_extractions.contains(&profile_id)
            || runtime
                .icon_extraction_attempted
                .contains(&(profile_id, fingerprint.clone()))
            || runtime
                .history
                .auto_icon_source(profile_id)
                .ok()
                .flatten()
                .as_deref()
                == Some(fingerprint.as_str())
        {
            return false;
        }
        runtime
            .icon_extraction_attempted
            .insert((profile_id, fingerprint.clone()));
        runtime.pending_icon_extractions.insert(profile_id);
        true
    });
    if !should_run {
        return;
    }
    let thread_fingerprint = fingerprint.clone();
    let spawned = std::thread::Builder::new()
        .name("shortcutbuddy-app-icon".into())
        .spawn(move || {
            let extracted = extract_executable_icon(&path)
                .ok_or(IconError::Invalid)
                .and_then(|(rgba, width, height)| icons::normalize_rgba(rgba, width, height));
            on_ui_thread(move || {
                finish_auto_icon_extraction(profile_id, extracted, thread_fingerprint);
            });
        });
    if spawned.is_err() {
        with_runtime(|runtime| {
            runtime.pending_icon_extractions.remove(&profile_id);
            runtime
                .icon_extraction_attempted
                .remove(&(profile_id, fingerprint));
        });
    }
}

fn finish_auto_icon_extraction(
    profile_id: i64,
    extracted: Result<Vec<u8>, IconError>,
    source: String,
) {
    with_runtime(|runtime| {
        runtime.pending_icon_extractions.remove(&profile_id);
    });
    let Ok(png) = extracted else {
        return;
    };
    let queued = with_runtime(|runtime| {
        runtime.writer.as_ref().is_some_and(|writer| {
            writer.enqueue(move |history| {
                match history.store_auto_icon(profile_id, &png, &source) {
                    Ok(Some(revision)) => {
                        queue_writer_completion(move || on_auto_icon_stored(profile_id, revision));
                    }
                    Ok(None) => {}
                    Err(error) => eprintln!("[catalog] could not store app icon: {error}"),
                }
            })
        })
    });
    if queued {
        schedule_writer_drain();
    }
}

fn on_auto_icon_stored(profile_id: i64, revision: i64) {
    with_runtime(invalidate_catalog_cache);
    let overlay_profiles = with_runtime(|runtime| {
        runtime
            .session
            .is_visible()
            .then(|| runtime.active_catalog.as_ref().map(|catalog| catalog.id))
    });
    if overlay_profiles == Some(Some(profile_id)) {
        let icon = with_runtime(|runtime| {
            ui::profile_icon_image(profile_id, revision, || {
                runtime
                    .history
                    .effective_icon(profile_id)
                    .ok()
                    .flatten()
                    .map(|icon| icon.png)
            })
        });
        ui::set_overlay_icon(icon);
    }
    let editor_visible = with_runtime(|runtime| runtime.catalog_editor_visible);
    if editor_visible {
        refresh_catalog_editor();
    }
}

fn cancel_editor_profile_dialog() {
    with_runtime(|runtime| {
        if runtime.editor_profile_dialog.is_some() {
            runtime.editor_profile_dialog = None;
            runtime.editor_profile_draft = None;
            runtime.editor_profile_dirty = false;
            runtime.editor_profile_name_error.clear();
            runtime.editor_profile_app_error.clear();
            clear_editor_profile_icon_state(runtime);
        }
    });
}

fn request_delete_editor_profile() {
    with_runtime(|runtime| {
        if runtime.editor_delete_profile
            || runtime.editor_delete_shortcut
            || matches!(runtime.editor_profile_dialog, Some(ProfileDialogMode::New))
        {
            return;
        }
        let Some(id) = runtime.editor_profile_id else {
            set_editor_status(
                runtime,
                crate::lang::t("Seleziona un profilo personale da eliminare"),
                EDITOR_STATUS_WARN,
            );
            return;
        };
        let Some(profile) = runtime.history.catalog_profile_by_id(id).ok().flatten() else {
            return;
        };
        if !profile.user_defined {
            set_editor_status(
                runtime,
                "I profili predefiniti non possono essere eliminati",
                EDITOR_STATUS_WARN,
            );
            return;
        }
        if runtime.editor_shortcut_dirty {
            set_editor_status(
                runtime,
                crate::lang::t("Salva le modifiche o chiudi l'editor per scartarle"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        stop_editor_capture(runtime);
        runtime.editor_delete_profile = true;
    });
}

fn confirm_delete_editor_profile() {
    with_runtime(|runtime| {
        if !runtime.editor_delete_profile {
            return;
        }
        let Some(profile_id) = runtime.editor_profile_id else {
            runtime.editor_delete_profile = false;
            return;
        };
        let profiles = runtime.history.catalog_profiles().unwrap_or_default();
        let old_index = profiles
            .iter()
            .position(|profile| profile.id == profile_id)
            .unwrap_or(0);
        let next_id = profiles
            .get(old_index + 1)
            .or_else(|| {
                old_index
                    .checked_sub(1)
                    .and_then(|index| profiles.get(index))
            })
            .map(|profile| profile.id);
        match runtime.history.remove_catalog_profile(profile_id) {
            Ok(true) => {
                invalidate_catalog_cache(runtime);
                runtime.editor_delete_profile = false;
                runtime.editor_profile_dialog = None;
                runtime.editor_profile_draft = None;
                runtime.editor_profile_dirty = false;
                runtime.editor_profile_name_error.clear();
                runtime.editor_profile_app_error.clear();
                clear_editor_profile_icon_state(runtime);
                ui::forget_profile_icon(profile_id);
                runtime.editor_profile_id = next_id;
                runtime.editor_shortcut_id = None;
                runtime.editor_new_shortcut = false;
                runtime.editor_keys_storage.clear();
                runtime.editor_description_draft = None;
                runtime.editor_shortcut_dirty = false;
                runtime.editor_description_error.clear();
                runtime.editor_keys_error.clear();
                runtime.editor_filter.clear();
                runtime.editor_delete_shortcut = false;
                stop_editor_capture(runtime);
                set_editor_status(
                    runtime,
                    crate::lang::t("Profilo eliminato"),
                    EDITOR_STATUS_OK,
                );
            }
            Ok(false) => {
                runtime.editor_delete_profile = false;
                set_editor_status(
                    runtime,
                    "I profili predefiniti non possono essere eliminati",
                    EDITOR_STATUS_WARN,
                );
            }
            Err(_) => {
                runtime.editor_delete_profile = false;
                set_editor_status(
                    runtime,
                    crate::lang::t("Impossibile eliminare il profilo"),
                    EDITOR_STATUS_ERROR,
                );
            }
        }
    });
}

fn cancel_delete_editor_profile() {
    with_runtime(|runtime| runtime.editor_delete_profile = false);
}

fn open_new_editor_shortcut() {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        if runtime.editor_shortcut_dirty {
            set_editor_status(
                runtime,
                crate::lang::t("Salva le modifiche o chiudi l'editor per scartarle"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        if runtime.editor_profile_id.is_none() {
            set_editor_status(
                runtime,
                crate::lang::t("Crea un profilo prima di aggiungere scorciatoie"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        stop_editor_capture(runtime);
        runtime.editor_shortcut_id = None;
        runtime.editor_new_shortcut = true;
        runtime.editor_keys_storage.clear();
        runtime.editor_description_draft = Some(String::new());
        runtime.editor_shortcut_dirty = false;
        runtime.editor_description_error.clear();
        runtime.editor_keys_error.clear();
        runtime.editor_delete_shortcut = false;
        runtime.editor_active_pane = EditorPane::Shortcuts;
        set_editor_status(
            runtime,
            crate::lang::t("Nuova scorciatoia · compila la descrizione e registra i tasti"),
            EDITOR_STATUS_NORMAL,
        );
    });
}

fn close_editor_shortcut_panel() {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        if !runtime.editor_new_shortcut && runtime.editor_shortcut_id.is_none() {
            return;
        }
        if runtime.editor_shortcut_dirty {
            set_editor_status(
                runtime,
                crate::lang::t("Salva le modifiche o chiudi l'editor per scartarle"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        runtime.editor_shortcut_id = None;
        runtime.editor_new_shortcut = false;
        runtime.editor_keys_storage.clear();
        runtime.editor_description_draft = None;
        runtime.editor_shortcut_dirty = false;
        runtime.editor_description_error.clear();
        runtime.editor_keys_error.clear();
        runtime.editor_delete_shortcut = false;
        stop_editor_capture(runtime);
        runtime.editor_status.clear();
        runtime.editor_status_tone = EDITOR_STATUS_NORMAL;
    });
}

fn update_editor_description(text: &str) {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        if !runtime.editor_new_shortcut && runtime.editor_shortcut_id.is_none() {
            return;
        }
        runtime.editor_description_draft = Some(text.to_owned());
        runtime.editor_description_error.clear();
        update_editor_shortcut_dirty(runtime);
    });
}

fn editor_shortcut_dirty_state(
    is_new: bool,
    description_draft: Option<&str>,
    keys_storage: &str,
    shortcut: Option<&CatalogShortcut>,
) -> bool {
    if is_new {
        let description = description_draft.unwrap_or("");
        return !description.is_empty() || !editor_key_tokens(keys_storage).is_empty();
    }
    let Some(shortcut) = shortcut else {
        return false;
    };
    let description = description_draft.unwrap_or(&shortcut.description);
    description != shortcut.description
        || editor_key_tokens(keys_storage) != editor_key_tokens(&shortcut.keys_storage)
}

fn update_editor_shortcut_dirty(runtime: &mut Runtime) {
    let profile_id = runtime.editor_profile_id;
    let shortcut_id = runtime.editor_shortcut_id;
    let shortcut = profile_id
        .and_then(|profile_id| {
            runtime
                .history
                .catalog_profile_by_id(profile_id)
                .ok()
                .flatten()
        })
        .and_then(|profile| {
            let shortcut_id = shortcut_id?;
            profile
                .shortcuts
                .into_iter()
                .find(|shortcut| shortcut.id == shortcut_id)
        });
    runtime.editor_shortcut_dirty = editor_shortcut_dirty_state(
        runtime.editor_new_shortcut,
        runtime.editor_description_draft.as_deref(),
        &runtime.editor_keys_storage,
        shortcut.as_ref(),
    );
}

fn save_editor_shortcut(description: &str) {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        if !runtime.editor_new_shortcut && runtime.editor_shortcut_id.is_none() {
            return;
        }
        runtime.editor_description_draft = Some(description.to_owned());
        update_editor_shortcut_dirty(runtime);
        let trimmed = description.trim();
        let description_invalid = trimmed.is_empty() || trimmed.chars().any(char::is_control);
        let keys_storage = runtime.editor_keys_storage.clone();
        let keys_invalid =
            keys_storage.is_empty() || shortcuts::catalog_key_events(&keys_storage).is_err();
        runtime.editor_description_error = if description_invalid {
            if trimmed.is_empty() {
                crate::lang::t("Inserisci una descrizione.").into()
            } else {
                crate::lang::t("La descrizione non può contenere caratteri di controllo.").into()
            }
        } else {
            String::new()
        };
        runtime.editor_keys_error = if keys_invalid {
            crate::lang::t("Registra una combinazione di tasti.").into()
        } else {
            String::new()
        };
        if description_invalid || keys_invalid {
            set_editor_status(
                runtime,
                crate::lang::t("Correggi i campi evidenziati"),
                EDITOR_STATUS_ERROR,
            );
            return;
        }
        let Some(profile_id) = runtime.editor_profile_id else {
            set_editor_status(
                runtime,
                crate::lang::t("Crea un profilo prima di aggiungere scorciatoie"),
                EDITOR_STATUS_ERROR,
            );
            return;
        };
        if runtime.editor_new_shortcut {
            match runtime
                .history
                .create_catalog_shortcut(profile_id, &keys_storage, trimmed)
            {
                Ok(id) => {
                    invalidate_catalog_cache(runtime);
                    runtime.editor_new_shortcut = false;
                    runtime.editor_shortcut_id = Some(id);
                    runtime.editor_description_draft = None;
                    runtime.editor_shortcut_dirty = false;
                    runtime.editor_description_error.clear();
                    runtime.editor_keys_error.clear();
                    runtime.editor_filter.clear();
                    runtime.editor_delete_shortcut = false;
                    stop_editor_capture(runtime);
                    set_editor_status(
                        runtime,
                        crate::lang::t("Scorciatoia salvata"),
                        EDITOR_STATUS_OK,
                    );
                }
                Err(_) => {
                    runtime.editor_keys_error =
                        crate::lang::t("Impossibile salvare la scorciatoia.").into();
                    set_editor_status(
                        runtime,
                        crate::lang::t("Impossibile salvare la scorciatoia"),
                        EDITOR_STATUS_ERROR,
                    );
                }
            }
        } else if let Some(shortcut_id) = runtime.editor_shortcut_id {
            match runtime.history.update_catalog_shortcut(
                profile_id,
                shortcut_id,
                &keys_storage,
                trimmed,
            ) {
                Ok(true) => {
                    invalidate_catalog_cache(runtime);
                    runtime.editor_description_draft = None;
                    runtime.editor_shortcut_dirty = false;
                    runtime.editor_description_error.clear();
                    runtime.editor_keys_error.clear();
                    stop_editor_capture(runtime);
                    set_editor_status(
                        runtime,
                        crate::lang::t("Scorciatoia salvata"),
                        EDITOR_STATUS_OK,
                    );
                }
                Ok(false) => {
                    runtime.editor_shortcut_id = None;
                    runtime.editor_new_shortcut = false;
                    runtime.editor_keys_storage.clear();
                    runtime.editor_description_draft = None;
                    runtime.editor_shortcut_dirty = false;
                    set_editor_status(
                        runtime,
                        crate::lang::t("La scorciatoia non esiste più"),
                        EDITOR_STATUS_ERROR,
                    );
                }
                Err(_) => {
                    runtime.editor_keys_error =
                        crate::lang::t("Impossibile salvare la scorciatoia.").into();
                    set_editor_status(
                        runtime,
                        crate::lang::t("Impossibile salvare la scorciatoia"),
                        EDITOR_STATUS_ERROR,
                    );
                }
            }
        }
    });
}

fn request_delete_editor_shortcut() {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        if runtime.editor_new_shortcut || runtime.editor_shortcut_id.is_none() {
            set_editor_status(
                runtime,
                crate::lang::t("Seleziona una scorciatoia personale da eliminare"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        let (Some(profile_id), Some(shortcut_id)) =
            (runtime.editor_profile_id, runtime.editor_shortcut_id)
        else {
            return;
        };
        let Some(shortcut) = runtime
            .history
            .catalog_profile_by_id(profile_id)
            .ok()
            .flatten()
            .and_then(|profile| {
                profile
                    .shortcuts
                    .into_iter()
                    .find(|shortcut| shortcut.id == shortcut_id)
            })
        else {
            return;
        };
        if !shortcut.user_defined {
            set_editor_status(
                runtime,
                crate::lang::t("Le scorciatoie predefinite non possono essere eliminate"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        stop_editor_capture(runtime);
        runtime.editor_delete_shortcut = true;
    });
}

fn confirm_delete_editor_shortcut() {
    with_runtime(|runtime| {
        if !runtime.editor_delete_shortcut {
            return;
        }
        let (Some(profile_id), Some(shortcut_id)) =
            (runtime.editor_profile_id, runtime.editor_shortcut_id)
        else {
            runtime.editor_delete_shortcut = false;
            return;
        };
        match runtime
            .history
            .remove_catalog_shortcut(profile_id, shortcut_id)
        {
            Ok(true) => {
                invalidate_catalog_cache(runtime);
                runtime.editor_delete_shortcut = false;
                runtime.editor_shortcut_id = None;
                runtime.editor_new_shortcut = false;
                runtime.editor_keys_storage.clear();
                runtime.editor_description_draft = None;
                runtime.editor_shortcut_dirty = false;
                runtime.editor_description_error.clear();
                runtime.editor_keys_error.clear();
                stop_editor_capture(runtime);
                set_editor_status(
                    runtime,
                    crate::lang::t("Scorciatoia eliminata"),
                    EDITOR_STATUS_OK,
                );
            }
            Ok(false) => {
                runtime.editor_delete_shortcut = false;
                set_editor_status(
                    runtime,
                    crate::lang::t("Le scorciatoie predefinite non possono essere eliminate"),
                    EDITOR_STATUS_WARN,
                );
            }
            Err(_) => {
                runtime.editor_delete_shortcut = false;
                set_editor_status(
                    runtime,
                    crate::lang::t("Impossibile eliminare la scorciatoia"),
                    EDITOR_STATUS_ERROR,
                );
            }
        }
    });
}

fn cancel_delete_editor_shortcut() {
    with_runtime(|runtime| runtime.editor_delete_shortcut = false);
}

fn restore_editor_shortcut_keys() {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        let (Some(profile_id), Some(shortcut_id)) =
            (runtime.editor_profile_id, runtime.editor_shortcut_id)
        else {
            set_editor_status(
                runtime,
                crate::lang::t("Seleziona prima una scorciatoia"),
                EDITOR_STATUS_WARN,
            );
            return;
        };
        if runtime.editor_new_shortcut {
            return;
        }
        let Some(shortcut) = runtime
            .history
            .catalog_profile_by_id(profile_id)
            .ok()
            .flatten()
            .and_then(|profile| {
                profile
                    .shortcuts
                    .into_iter()
                    .find(|shortcut| shortcut.id == shortcut_id)
            })
        else {
            set_editor_status(
                runtime,
                crate::lang::t("La scorciatoia non esiste più"),
                EDITOR_STATUS_ERROR,
            );
            return;
        };
        if editor_key_tokens(&shortcut.default_keys).is_empty() {
            set_editor_status(
                runtime,
                crate::lang::t("Nessun tasto predefinito disponibile"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        runtime.editor_keys_storage = shortcut.default_keys.clone();
        runtime.editor_keys_error.clear();
        update_editor_shortcut_dirty(runtime);
        set_editor_status(
            runtime,
            crate::lang::t("Tasti predefiniti caricati nella bozza · salva per applicare"),
            EDITOR_STATUS_NORMAL,
        );
    });
}

fn toggle_editor_favorite(shortcut_id: i64) {
    let result = with_runtime(|runtime| -> rusqlite::Result<Option<(bool, String)>> {
        let Some(profile_id) = runtime.editor_profile_id else {
            return Ok(None);
        };
        let Some(starred) = runtime
            .history
            .toggle_catalog_favorite(profile_id, shortcut_id)?
        else {
            return Ok(None);
        };
        invalidate_catalog_cache(runtime);
        let description = runtime
            .history
            .catalog_profile_by_id(profile_id)?
            .and_then(|profile| {
                profile
                    .shortcuts
                    .into_iter()
                    .find(|shortcut| shortcut.id == shortcut_id)
            })
            .map(|shortcut| shortcut.description)
            .unwrap_or_default();
        Ok(Some((starred, description)))
    });
    match result {
        Ok(Some((starred, description))) => with_runtime(|runtime| {
            set_editor_status(
                runtime,
                format!(
                    "{description} · {}",
                    if starred {
                        "preferita"
                    } else {
                        "non preferita"
                    }
                ),
                EDITOR_STATUS_OK,
            );
        }),
        Ok(None) => {}
        Err(_) => with_runtime(|runtime| {
            set_editor_status(
                runtime,
                crate::lang::t("Impossibile aggiornare i preferiti"),
                EDITOR_STATUS_ERROR,
            );
        }),
    }
}

fn toggle_editor_favorite_selected() {
    let shortcut_id = with_runtime(|runtime| {
        if editor_modal_open(runtime) || runtime.editor_new_shortcut {
            None
        } else {
            runtime.editor_shortcut_id
        }
    });
    if let Some(shortcut_id) = shortcut_id {
        toggle_editor_favorite(shortcut_id);
    }
}

fn toggle_editor_favorite_index(index: i32) {
    let shortcut_id = with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return None;
        }
        let profile_id = runtime.editor_profile_id?;
        let shortcut_index = runtime
            .editor_shortcut_indices
            .get(index.max(0) as usize)
            .copied()?;
        runtime
            .history
            .catalog_profile_by_id(profile_id)
            .ok()
            .flatten()
            .and_then(|profile| profile.shortcuts.get(shortcut_index).map(|s| s.id))
    });
    if let Some(shortcut_id) = shortcut_id {
        toggle_editor_favorite(shortcut_id);
    }
}

fn start_or_cancel_editor_capture() {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        if !runtime.editor_new_shortcut && runtime.editor_shortcut_id.is_none() {
            return;
        }
        if runtime.key_capture.is_some() {
            stop_editor_capture(runtime);
            set_editor_status(
                runtime,
                crate::lang::t("Registrazione annullata"),
                EDITOR_STATUS_NORMAL,
            );
            return;
        }
        runtime.key_capture = Some(ShortcutCapture::default());
        runtime.editor_capture_hint =
            crate::lang::t("Premi la combinazione di tasti; Esc annulla").into();
        runtime.editor_capture_warn = false;
        runtime.editor_keys_error.clear();
        set_editor_status(
            runtime,
            crate::lang::t("In ascolto… premi la combinazione; Esc annulla"),
            EDITOR_STATUS_NORMAL,
        );
    });
}

fn handle_catalog_editor_key(key: &str, down: bool) {
    with_runtime(|runtime| {
        let Some(mut capture) = runtime.key_capture.take() else {
            return;
        };
        match update_shortcut_capture(&mut capture, key, down) {
            ShortcutCaptureUpdate::Cancel => {
                runtime.editor_capture_hint.clear();
                runtime.editor_capture_warn = false;
                set_editor_status(
                    runtime,
                    crate::lang::t("Registrazione annullata"),
                    EDITOR_STATUS_NORMAL,
                );
            }
            ShortcutCaptureUpdate::Unsupported => {
                runtime.key_capture = Some(capture);
                runtime.editor_capture_hint =
                    crate::lang::t("Tasto non supportato; premi Esc per annullare").into();
                runtime.editor_capture_warn = true;
            }
            ShortcutCaptureUpdate::Complete(tokens) => {
                if let Ok(json) = serde_json::to_string(&tokens) {
                    runtime.editor_keys_storage = json;
                    runtime.editor_keys_error.clear();
                    update_editor_shortcut_dirty(runtime);
                    runtime.editor_capture_hint.clear();
                    runtime.editor_capture_warn = false;
                    set_editor_status(
                        runtime,
                        crate::lang::t("Combinazione registrata"),
                        EDITOR_STATUS_OK,
                    );
                }
            }
            ShortcutCaptureUpdate::Continue => {
                runtime.editor_capture_hint = if capture.tokens.is_empty() {
                    crate::lang::t("Premi la combinazione di tasti; Esc annulla").into()
                } else {
                    format!("Registrazione: {}", capture.tokens.join(" + "))
                };
                runtime.editor_capture_warn = false;
                runtime.key_capture = Some(capture);
            }
        }
    });
}

fn editor_move_selection(delta: i32) {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        match runtime.editor_active_pane {
            EditorPane::Profiles => {
                let ids = runtime.editor_profile_indices.clone();
                if ids.is_empty() {
                    return;
                }
                let current = runtime
                    .editor_profile_id
                    .and_then(|id| ids.iter().position(|candidate| *candidate == id));
                let next = match current {
                    Some(index) => (index as i32 + delta).rem_euclid(ids.len() as i32) as usize,
                    None => {
                        if delta > 0 {
                            0
                        } else {
                            ids.len() - 1
                        }
                    }
                };
                let id = ids[next];
                select_editor_profile_in_runtime(runtime, id);
            }
            EditorPane::Shortcuts => {
                let indices = runtime.editor_shortcut_indices.clone();
                if indices.is_empty() {
                    return;
                }
                let Some(profile_id) = runtime.editor_profile_id else {
                    return;
                };
                let Some(profile) = runtime
                    .history
                    .catalog_profile_by_id(profile_id)
                    .ok()
                    .flatten()
                else {
                    return;
                };
                let current = if runtime.editor_new_shortcut {
                    None
                } else {
                    runtime.editor_shortcut_id.and_then(|id| {
                        indices.iter().position(|index| {
                            profile.shortcuts.get(*index).is_some_and(|s| s.id == id)
                        })
                    })
                };
                let next = match current {
                    Some(index) => (index as i32 + delta).rem_euclid(indices.len() as i32) as usize,
                    None => {
                        if delta > 0 {
                            0
                        } else {
                            indices.len() - 1
                        }
                    }
                };
                if let Some(shortcut) = profile.shortcuts.get(indices[next]).cloned() {
                    select_editor_shortcut_in_runtime(runtime, &shortcut);
                }
            }
        }
    });
}

fn editor_toggle_pane() {
    with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return;
        }
        runtime.editor_active_pane = match runtime.editor_active_pane {
            EditorPane::Profiles => EditorPane::Shortcuts,
            EditorPane::Shortcuts => EditorPane::Profiles,
        };
        set_editor_status(
            runtime,
            match runtime.editor_active_pane {
                EditorPane::Profiles => crate::lang::t("Elenco attivo: profili"),
                EditorPane::Shortcuts => crate::lang::t("Elenco attivo: scorciatoie"),
            },
            EDITOR_STATUS_NORMAL,
        );
    });
}

fn editor_enter() {
    let open_profile = with_runtime(|runtime| {
        if editor_modal_open(runtime) {
            return false;
        }
        match runtime.editor_active_pane {
            EditorPane::Profiles => runtime.editor_profile_id.is_some(),
            EditorPane::Shortcuts => {
                if !runtime.editor_new_shortcut && runtime.editor_shortcut_id.is_none() {
                    let Some(profile_id) = runtime.editor_profile_id else {
                        return false;
                    };
                    let Some(shortcut_index) = runtime.editor_shortcut_indices.first().copied()
                    else {
                        return false;
                    };
                    let Some(shortcut) = runtime
                        .history
                        .catalog_profile_by_id(profile_id)
                        .ok()
                        .flatten()
                        .and_then(|profile| profile.shortcuts.get(shortcut_index).cloned())
                    else {
                        return false;
                    };
                    select_editor_shortcut_in_runtime(runtime, &shortcut);
                }
                false
            }
        }
    });
    if open_profile {
        open_edit_editor_profile();
    }
}

fn editor_escape() {
    with_runtime(|runtime| {
        if runtime.editor_delete_profile {
            runtime.editor_delete_profile = false;
            return;
        }
        if runtime.editor_delete_shortcut {
            runtime.editor_delete_shortcut = false;
            return;
        }
        if runtime.editor_profile_dialog.is_some() {
            runtime.editor_profile_dialog = None;
            runtime.editor_profile_draft = None;
            runtime.editor_profile_dirty = false;
            runtime.editor_profile_name_error.clear();
            runtime.editor_profile_app_error.clear();
            clear_editor_profile_icon_state(runtime);
            return;
        }
        if runtime.editor_new_shortcut || runtime.editor_shortcut_id.is_some() {
            if runtime.editor_shortcut_dirty {
                set_editor_status(
                    runtime,
                    crate::lang::t("Salva le modifiche o chiudi l'editor per scartarle"),
                    EDITOR_STATUS_WARN,
                );
                return;
            }
            runtime.editor_shortcut_id = None;
            runtime.editor_new_shortcut = false;
            runtime.editor_keys_storage.clear();
            runtime.editor_description_draft = None;
            runtime.editor_shortcut_dirty = false;
            runtime.editor_description_error.clear();
            runtime.editor_keys_error.clear();
            runtime.editor_delete_shortcut = false;
            stop_editor_capture(runtime);
            runtime.editor_status.clear();
            runtime.editor_status_tone = EDITOR_STATUS_NORMAL;
            return;
        }
        if !runtime.editor_filter.is_empty() {
            runtime.editor_filter.clear();
            return;
        }
        if !runtime.editor_profile_filter.is_empty() {
            runtime.editor_profile_filter.clear();
        }
    });
}

fn editor_f2() {
    let mut target = None;
    with_runtime(|runtime| {
        if editor_modal_open(runtime) || runtime.editor_active_pane != EditorPane::Shortcuts {
            return;
        }
        if !runtime.editor_new_shortcut {
            target = runtime.editor_shortcut_id;
        }
        if target.is_some() {
            return;
        }
        if runtime.editor_shortcut_dirty {
            set_editor_status(
                runtime,
                crate::lang::t("Salva la scorciatoia o chiudi l'editor per scartare le modifiche"),
                EDITOR_STATUS_WARN,
            );
            return;
        }
        let Some(profile_id) = runtime.editor_profile_id else {
            return;
        };
        let Some(shortcut_index) = runtime.editor_shortcut_indices.first().copied() else {
            return;
        };
        let Some(shortcut) = runtime
            .history
            .catalog_profile_by_id(profile_id)
            .ok()
            .flatten()
            .and_then(|profile| profile.shortcuts.get(shortcut_index).cloned())
        else {
            return;
        };
        select_editor_shortcut_in_runtime(runtime, &shortcut);
        target = Some(shortcut.id);
    });
    if let Some(shortcut_id) = target {
        toggle_editor_favorite(shortcut_id);
    }
}

fn editor_matching_shortcuts(profile: &CatalogProfile, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    profile
        .shortcuts
        .iter()
        .enumerate()
        .filter_map(|(index, shortcut)| {
            if query.is_empty() {
                return Some(index);
            }
            let keys = editor_key_tokens(&shortcut.keys_storage)
                .join("+")
                .to_lowercase();
            let search = format!(
                "{} {} {}",
                shortcut.description,
                keys,
                keys.replace('+', " ")
            )
            .to_lowercase();
            search.contains(&query).then_some(index)
        })
        .collect()
}

fn editor_key_tokens(keys_storage: &str) -> Vec<String> {
    serde_json::from_str(keys_storage).unwrap_or_default()
}

fn refresh_catalog_editor() {
    let view = with_runtime(|runtime| {
        let profiles = runtime.history.catalog_profiles().unwrap_or_default();
        if runtime.editor_profile_id.is_none()
            && runtime.editor_profile_dialog.is_none()
            && let Some(first) = profiles.first()
        {
            runtime.editor_profile_id = Some(first.id);
            if let Some(shortcut) = first.shortcuts.first() {
                runtime.editor_shortcut_id = Some(shortcut.id);
                runtime.editor_new_shortcut = false;
                runtime.editor_keys_storage = shortcut.keys_storage.clone();
                runtime.editor_description_draft = None;
                runtime.editor_shortcut_dirty = false;
            }
        }
        if let Some(selected_id) = runtime.editor_profile_id
            && !profiles.iter().any(|profile| profile.id == selected_id)
        {
            let next_id = profiles.first().map(|profile| profile.id);
            runtime.editor_profile_id = next_id;
            runtime.editor_shortcut_id = None;
            runtime.editor_new_shortcut = false;
            runtime.editor_keys_storage.clear();
            runtime.editor_description_draft = None;
            runtime.editor_shortcut_dirty = false;
            runtime.editor_delete_profile = false;
            runtime.editor_delete_shortcut = false;
            stop_editor_capture(runtime);
        }
        let profile_query = runtime.editor_profile_filter.trim().to_lowercase();
        let visible_profiles: Vec<&CatalogProfile> = profiles
            .iter()
            .filter(|profile| {
                profile_query.is_empty()
                    || format!("{} {}", profile.name, profile.app_name)
                        .to_lowercase()
                        .contains(&profile_query)
            })
            .collect();
        runtime.editor_profile_indices =
            visible_profiles.iter().map(|profile| profile.id).collect();
        let profile_rows = visible_profiles
            .iter()
            .map(|profile| CatalogProfileRowView {
                name: profile.name.clone(),
                exe: profile.app_name.clone(),
                meta: format!(
                    "{} · {}",
                    profile.app_name,
                    catalog_count(profile.shortcuts.len(), "scorciatoia", "scorciatoie")
                ),
                initial: profile_initial(&profile.name),
                icon: profile.icon_revision.and_then(|revision| {
                    ui::profile_icon_image(profile.id, revision, || {
                        runtime
                            .history
                            .effective_icon(profile.id)
                            .ok()
                            .flatten()
                            .map(|icon| icon.png)
                    })
                }),
                custom: profile.user_defined,
                selected: Some(profile.id) == runtime.editor_profile_id,
            })
            .collect::<Vec<_>>();
        let selected_profile = runtime
            .editor_profile_id
            .and_then(|id| profiles.iter().find(|profile| profile.id == id));
        let selected_profile_icon = selected_profile.and_then(|profile| {
            profile.icon_revision.and_then(|revision| {
                ui::profile_icon_image(profile.id, revision, || {
                    runtime
                        .history
                        .effective_icon(profile.id)
                        .ok()
                        .flatten()
                        .map(|icon| icon.png)
                })
            })
        });
        let selected_profile_initial = selected_profile
            .map(|profile| profile_initial(&profile.name))
            .unwrap_or_default();

        let mut editor_open = selected_profile
            .is_some_and(|_| runtime.editor_new_shortcut || runtime.editor_shortcut_id.is_some());
        let mut selected_shortcut = if runtime.editor_new_shortcut {
            None
        } else {
            selected_profile.and_then(|profile| {
                let shortcut_id = runtime.editor_shortcut_id?;
                profile
                    .shortcuts
                    .iter()
                    .find(|shortcut| shortcut.id == shortcut_id)
            })
        };
        if editor_open && !runtime.editor_new_shortcut && selected_shortcut.is_none() {
            runtime.editor_shortcut_id = None;
            runtime.editor_new_shortcut = false;
            runtime.editor_keys_storage.clear();
            runtime.editor_description_draft = None;
            runtime.editor_shortcut_dirty = false;
            runtime.editor_description_error.clear();
            runtime.editor_keys_error.clear();
            editor_open = false;
            selected_shortcut = None;
        }

        let shortcut_indices = selected_profile
            .map(|profile| editor_matching_shortcuts(profile, &runtime.editor_filter))
            .unwrap_or_default();
        runtime.editor_shortcut_indices = shortcut_indices.clone();
        let shortcut_rows = selected_profile
            .map(|profile| {
                shortcut_indices
                    .iter()
                    .filter_map(|index| profile.shortcuts.get(*index))
                    .map(|shortcut| CatalogShortcutRowView {
                        keys: editor_key_tokens(&shortcut.keys_storage),
                        description: shortcut.description.clone(),
                        detail: format!(
                            "Usata {} · {}",
                            catalog_count(shortcut.usage_count.max(0) as usize, "volta", "volte"),
                            if shortcut.user_defined {
                                "Personale"
                            } else {
                                "Predefinita"
                            }
                        ),
                        starred: shortcut.starred,
                        selected: !runtime.editor_new_shortcut
                            && runtime.editor_shortcut_id == Some(shortcut.id),
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let total_shortcuts = selected_profile.map_or(0, |profile| profile.shortcuts.len());
        let shortcut_filter_active = !runtime.editor_filter.trim().is_empty();
        let has_shortcuts = !shortcut_rows.is_empty();
        let (empty_title, empty_hint) = if shortcut_filter_active {
            (
                crate::lang::t("Nessuna scorciatoia trovata"),
                crate::lang::t("Prova con un'altra ricerca."),
            )
        } else {
            (
                crate::lang::t("Nessuna scorciatoia"),
                crate::lang::t("Aggiungine una con + Nuova scorciatoia."),
            )
        };

        let key_tokens = editor_key_tokens(&runtime.editor_keys_storage);
        let default_key_tokens = selected_shortcut
            .map(|shortcut| editor_key_tokens(&shortcut.default_keys))
            .unwrap_or_default();
        let description = if runtime.editor_new_shortcut {
            runtime.editor_description_draft.clone().unwrap_or_default()
        } else {
            runtime
                .editor_description_draft
                .clone()
                .or_else(|| selected_shortcut.map(|shortcut| shortcut.description.clone()))
                .unwrap_or_default()
        };
        let restore_enabled = selected_shortcut.is_some()
            && !default_key_tokens.is_empty()
            && key_tokens != default_key_tokens;
        let dirty = editor_open
            && editor_shortcut_dirty_state(
                runtime.editor_new_shortcut,
                runtime.editor_description_draft.as_deref(),
                &runtime.editor_keys_storage,
                selected_shortcut,
            );
        runtime.editor_shortcut_dirty = dirty;
        let editor_custom = if runtime.editor_new_shortcut {
            true
        } else {
            selected_shortcut.is_some_and(|shortcut| shortcut.user_defined)
        };
        let editor_starred = selected_shortcut.is_some_and(|shortcut| shortcut.starred);
        let editor_uses = selected_shortcut
            .map(|shortcut| {
                format!(
                    "Usata {}",
                    catalog_count(shortcut.usage_count.max(0) as usize, "volta", "volte")
                )
            })
            .unwrap_or_default();
        let editor_note = if selected_shortcut.is_some() && !editor_custom {
            crate::lang::t("Le scorciatoie predefinite non possono essere eliminate; puoi modificarle o ripristinarne i tasti.").to_owned()
        } else {
            String::new()
        };
        let delete_profile_detail = selected_profile
            .map(|profile| match profile.shortcuts.len() {
                0 => crate::lang::t("Il profilo non contiene scorciatoie.").to_owned(),
                1 => crate::lang::t("Verrà rimossa anche la sua scorciatoia.").to_owned(),
                count => crate::lang::tf(
                    "Verranno rimosse anche le sue {} scorciatoie.",
                    &[count.to_string()],
                ),
            })
            .unwrap_or_default();

        CatalogEditorView {
            subtitle: selected_profile
                .map(|profile| {
                    let favorites = profile
                        .shortcuts
                        .iter()
                        .filter(|shortcut| shortcut.starred)
                        .count();
                    format!(
                        "{} · {} · {}",
                        profile.name,
                        catalog_count(profile.shortcuts.len(), "scorciatoia", "scorciatoie"),
                        catalog_count(favorites, "preferita", "preferite")
                    )
                })
                .unwrap_or_else(|| crate::lang::t("Nessun profilo selezionato").into()),
            status: runtime.editor_status.clone(),
            status_tone: i32::from(runtime.editor_status_tone),
            profiles: profile_rows,
            profile_count: format!("· {}", visible_profiles.len()),
            profile_filter: runtime.editor_profile_filter.clone(),
            current_profile: runtime
                .editor_profile_id
                .and_then(|id| visible_profiles.iter().position(|profile| profile.id == id))
                .map_or(-1, |index| index as i32),
            profile_name: selected_profile
                .map(|profile| profile.name.clone())
                .unwrap_or_default(),
            profile_exe: selected_profile
                .map(|profile| profile.app_name.clone())
                .unwrap_or_default(),
            profile_icon: selected_profile_icon,
            profile_initial: selected_profile_initial,
            profile_kind: if selected_profile.is_some_and(|profile| profile.user_defined) {
                crate::lang::t("Personale").into()
            } else {
                crate::lang::t("Predefinito").into()
            },
            profile_custom: selected_profile.is_some_and(|profile| profile.user_defined),
            profile_deletable: selected_profile.is_some_and(|profile| profile.user_defined),
            has_profile: selected_profile.is_some(),
            shortcut_filter: runtime.editor_filter.clone(),
            shortcut_count: if shortcut_filter_active {
                format!("· {} di {total_shortcuts}", shortcut_rows.len())
            } else {
                format!("· {total_shortcuts}")
            },
            shortcuts: shortcut_rows,
            has_shortcuts,
            empty_title: empty_title.into(),
            empty_hint: empty_hint.into(),
            current_shortcut: if runtime.editor_new_shortcut {
                -1
            } else {
                runtime
                    .editor_shortcut_id
                    .and_then(|id| {
                        shortcut_indices.iter().position(|index| {
                            selected_profile
                                .and_then(|profile| profile.shortcuts.get(*index))
                                .is_some_and(|shortcut| shortcut.id == id)
                        })
                    })
                    .map_or(-1, |index| index as i32)
            },
            has_editor: editor_open,
            editor_title: if runtime.editor_new_shortcut {
                crate::lang::t("Nuova scorciatoia").into()
            } else {
                crate::lang::t("Dettagli scorciatoia").into()
            },
            editor_save_label: if runtime.editor_new_shortcut {
                crate::lang::t("Aggiungi (Ctrl+S)").into()
            } else {
                crate::lang::t("Salva (Ctrl+S)").into()
            },
            editor_kind: if editor_custom {
                crate::lang::t("Personale").into()
            } else {
                crate::lang::t("Predefinita").into()
            },
            editor_custom,
            editor_existing: selected_shortcut.is_some(),
            editor_starred,
            editor_uses,
            description,
            description_error: runtime.editor_description_error.clone(),
            keys: key_tokens.join("+"),
            key_tokens,
            keys_error: runtime.editor_keys_error.clone(),
            capture_active: runtime.key_capture.is_some(),
            capture_tokens: runtime
                .key_capture
                .as_ref()
                .map(|capture| capture.tokens.clone())
                .unwrap_or_default(),
            capture_hint: runtime.editor_capture_hint.clone(),
            capture_warn: runtime.editor_capture_warn,
            has_defaults: selected_shortcut.is_some(),
            default_key_tokens,
            restore_enabled,
            default_hint: if restore_enabled {
                "I tasti attuali sono diversi da quelli predefiniti.".into()
            } else {
                crate::lang::t("Stai usando i tasti predefiniti.").into()
            },
            shortcut_selected: selected_shortcut.is_some(),
            shortcut_deletable: selected_shortcut.is_some_and(|shortcut| shortcut.user_defined),
            dirty,
            editor_note,
            profile_dialog_open: runtime.editor_profile_dialog.is_some(),
            profile_dialog_edit: matches!(
                runtime.editor_profile_dialog,
                Some(ProfileDialogMode::Edit(_))
            ),
            profile_dialog_title: match runtime.editor_profile_dialog {
                Some(ProfileDialogMode::New) => crate::lang::t("Nuovo profilo").into(),
                Some(ProfileDialogMode::Edit(_)) => crate::lang::t("Modifica profilo").into(),
                None => String::new(),
            },
            app_name: runtime
                .editor_profile_draft
                .as_ref()
                .map(|draft| draft.0.clone())
                .unwrap_or_default(),
            display_name: runtime
                .editor_profile_draft
                .as_ref()
                .map(|draft| draft.1.clone())
                .unwrap_or_default(),
            profile_name_error: runtime.editor_profile_name_error.clone(),
            profile_app_error: runtime.editor_profile_app_error.clone(),
            profile_icon_draft: runtime
                .editor_profile_icon_preview
                .as_deref()
                .and_then(ui::draft_icon_image),
            profile_icon_initial: profile_initial(
                runtime
                    .editor_profile_draft
                    .as_ref()
                    .map(|draft| draft.1.as_str())
                    .unwrap_or(""),
            ),
            profile_icon_status: if runtime.editor_profile_icon_preview.is_none() {
                crate::lang::t("Nessuna icona · verrà mostrato il fallback").into()
            } else if runtime.editor_profile_icon_source == Some(IconSource::Uploaded) {
                crate::lang::t("Icona caricata (PNG/ICO)").into()
            } else {
                crate::lang::t("Icona estratta dall'eseguibile").into()
            },
            profile_icon_error: runtime.editor_profile_icon_error.clone(),
            profile_icon_reset_enabled: {
                let auto_png = match runtime.editor_profile_dialog {
                    Some(ProfileDialogMode::Edit(id)) => {
                        runtime.history.auto_icon_png(id).ok().flatten()
                    }
                    _ => None,
                };
                match (
                    runtime.editor_profile_icon_preview.as_ref(),
                    auto_png.as_ref(),
                ) {
                    (None, None) => false,
                    (Some(preview), Some(auto)) => {
                        preview != auto
                            || runtime.editor_profile_icon_source != Some(IconSource::Extracted)
                    }
                    _ => true,
                }
            },
            delete_profile_open: runtime.editor_delete_profile,
            delete_profile_name: selected_profile
                .map(|profile| profile.name.clone())
                .unwrap_or_default(),
            delete_profile_detail,
            delete_shortcut_open: runtime.editor_delete_shortcut,
            delete_shortcut_name: selected_shortcut
                .map(|shortcut| shortcut.description.clone())
                .unwrap_or_default(),
        }
    });
    ui::set_catalog_editor(view);
}

fn update_shortcut_capture(
    capture: &mut ShortcutCapture,
    key: &str,
    down: bool,
) -> ShortcutCaptureUpdate {
    let Some(key) = normalize_capture_token(key) else {
        return ShortcutCaptureUpdate::Unsupported;
    };
    if down {
        if key == "Escape" && capture.tokens.is_empty() {
            return ShortcutCaptureUpdate::Cancel;
        }
        if !capture.held_keys.insert(key.clone()) {
            return ShortcutCaptureUpdate::Continue;
        }
        if !capture.tokens.contains(&key) {
            capture.tokens.push(key.clone());
        }
        capture.has_primary |= !is_modifier_token(&key);
        return ShortcutCaptureUpdate::Continue;
    }

    if capture.held_keys.remove(&key) && capture.held_keys.is_empty() && capture.has_primary {
        ShortcutCaptureUpdate::Complete(capture.tokens.clone())
    } else {
        ShortcutCaptureUpdate::Continue
    }
}

fn normalize_capture_token(token: &str) -> Option<String> {
    let token = match token {
        "Control" => "Ctrl",
        "Return" => "Enter",
        "Esc" => "Escape",
        "Del" => "Delete",
        "Windows" | "Meta" => "Win",
        _ => token,
    };
    if is_modifier_token(token)
        || matches!(
            token,
            "Backspace"
                | "Tab"
                | "Enter"
                | "Escape"
                | "Space"
                | "Delete"
                | "Insert"
                | "Home"
                | "End"
                | "PageUp"
                | "PageDown"
                | "Left"
                | "Up"
                | "Right"
                | "Down"
                | "NumpadAdd"
                | "NumpadSubtract"
                | "NumpadDivide"
        )
        || matches!(
            token.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()),
            Some(1..=24)
        )
    {
        return Some(token.to_owned());
    }
    let mut chars = token.chars();
    let first = chars.next()?;
    if chars.next().is_none() {
        return Some(if first.is_ascii_alphabetic() {
            first.to_ascii_uppercase().to_string()
        } else {
            first.to_string()
        });
    }
    None
}

fn is_modifier_token(token: &str) -> bool {
    matches!(token, "Ctrl" | "Shift" | "Alt" | "Win")
}

fn pause_monitor() {
    let (active, hwnd) = with_runtime(|runtime| {
        let active = runtime.monitor.pause();
        if active {
            runtime.pending_delivery = None;
            runtime.pending_catalog_delivery = None;
            runtime.pending_catalog_restore = None;
            runtime.active_catalog = None;
            let _ = runtime.session.cancel();
        }
        (active, runtime.overlay_hwnd)
    });
    if !active {
        return;
    }
    close_history();
    PREVIEW_TIMER.with(|timer| timer.borrow().stop());
    DELIVERY_TIMER.with(|timer| timer.borrow().stop());
    with_runtime(|runtime| runtime.timer_active = false);
    hide_overlay(hwnd);
    update_tray();
}

fn toggle_monitor_pause() {
    match with_runtime(|runtime| runtime.monitor) {
        MonitorState::Running => pause_monitor(),
        MonitorState::Paused => resume_monitor(),
        MonitorState::Exited => {}
    }
}

fn resume_monitor() {
    if with_runtime(|runtime| runtime.settings_visible) {
        return;
    }
    if with_runtime(|runtime| runtime.monitor.resume()) {
        update_tray();
    }
}

fn tray_menu_foreground_closes(
    shown_at: Option<Instant>,
    now: Instant,
    menu_hwnd: Option<isize>,
    foreground: Option<isize>,
) -> bool {
    let Some(menu_hwnd) = menu_hwnd else {
        return false;
    };
    if foreground == Some(menu_hwnd) {
        return false;
    }
    shown_at.is_some_and(|at| now.saturating_duration_since(at) >= Duration::from_millis(250))
}

fn handle_tray_menu_action(action: i32) {
    match action {
        0 => {
            open_catalog_editor();
            close_tray_menu();
        }
        1 => {
            toggle_capture();
            close_tray_menu();
        }
        2 => {
            open_settings();
            close_tray_menu();
        }
        3 => {
            close_tray_menu();
            exit_application();
        }
        4 => close_tray_menu(),
        _ => {}
    }
}

fn close_tray_menu() {
    TRAY_MENU_HOOK.with(|slot| {
        if let Some(hook) = slot.borrow_mut().take() {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
    });
    TRAY_MENU_SHOWN_AT.with(|shown| shown.set(None));
    if TRAY_MENU_OPEN.replace(false) {
        ui::hide_tray_menu();
    }
}

unsafe extern "system" fn tray_menu_mouse_hook(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if code != HC_ACTION as i32 || !TRAY_MENU_OPEN.get() {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        if matches!(wparam.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let inside = ui::tray_menu_hwnd().is_some_and(|raw| {
                let hwnd = HWND(raw as *mut _);
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect).is_ok()
                    && info.pt.x >= rect.left
                    && info.pt.x < rect.right
                    && info.pt.y >= rect.top
                    && info.pt.y < rect.bottom
            });
            if !inside {
                on_ui_thread(close_tray_menu);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

fn exit_application() {
    close_history();
    close_settings();
    hide_script_notification();
    close_notification_viewer();
    close_tray_menu();
    if let Some(token) = with_runtime(|runtime| runtime.ai_request.take()) {
        token.store(true, Ordering::Relaxed);
    }
    let background = with_runtime(|runtime| {
        runtime
            .background_jobs
            .drain(..)
            .map(|job| job.cancel)
            .collect::<Vec<_>>()
    });
    for token in background {
        token.store(true, Ordering::Relaxed);
    }
    pause_monitor();
    with_runtime(|runtime| runtime.monitor.exit());
    remove_tray();
    let _ = slint::quit_event_loop();
}

unsafe extern "system" fn picker_mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code != HC_ACTION as i32 {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        if !with_runtime(|runtime| runtime.settings_picker.is_some()) {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        match wparam.0 as u32 {
            WM_LBUTTONDOWN => {
                let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                PICKER_CLICK_POINT.set((info.pt.x, info.pt.y));
                PICKER_LEFT_DOWN.set(true);
                return LRESULT(1);
            }
            WM_LBUTTONUP if PICKER_LEFT_DOWN.replace(false) => {
                post_picker_message(false, PICKER_CLICK_POINT.get());
                return LRESULT(1);
            }
            WM_RBUTTONDOWN => {
                PICKER_RIGHT_DOWN.set(true);
                return LRESULT(1);
            }
            WM_RBUTTONUP if PICKER_RIGHT_DOWN.replace(false) => {
                post_picker_message(true, (0, 0));
                return LRESULT(1);
            }
            _ => {}
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code != HC_ACTION as i32 {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        let key = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        // Do not react to our own injected shortcut events.
        if key
            .flags
            .contains(windows::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT_FLAGS(0x10))
        {
            return CallNextHookEx(None, code, wparam, lparam);
        }

        let message = wparam.0 as u32;
        let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
        let up = message == WM_KEYUP || message == WM_SYSKEYUP;
        if (down || up)
            && process_key_event(
                key.vkCode,
                key.scanCode,
                down,
                key.flags
                    .contains(windows::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT_FLAGS(1)),
            )
        {
            return LRESULT(1);
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

// Returns true when the key is consumed and must not reach the foreground app.
fn shortcut_overlay_excluded(foreground: WindowId) -> bool {
    let Some(path) = app_window_executable(foreground) else {
        return false;
    };
    with_runtime(|runtime| {
        runtime
            .settings
            .shortcut_exclusions()
            .contains_executable(Some(&path))
    })
}

fn process_key_event(vk: u32, scan_code: u32, down: bool, extended: bool) -> bool {
    #[cfg(debug_assertions)]
    with_runtime(|runtime| {
        if let Some(debug) = runtime.debug.as_mut() {
            debug.set_key(vk, down);
        }
    });

    if with_runtime(|runtime| runtime.settings_picker.is_some()) {
        if vk == VK_ESCAPE.0 as u32 {
            if down {
                on_ui_thread(cancel_settings_picker_from_hook);
            }
            return true;
        }
        return false;
    }
    if with_runtime(|runtime| runtime.catalog_editor_visible || runtime.snippet_editor_visible) {
        if !down && vk == VK_TAB.0 as u32 {
            with_runtime(|runtime| runtime.history_tab = HotkeyState::default());
        }
        return false;
    }
    if with_runtime(|runtime| runtime.settings_visible && runtime.settings_recording.is_some()) {
        return false;
    }
    if let Some((swallow, toggle)) = global_hotkey_step(HotkeyAction::Capture, vk, scan_code, down)
    {
        if toggle {
            on_ui_thread(|| {
                toggle_capture();
            });
        }
        if swallow {
            return true;
        }
    }
    if with_runtime(|runtime| runtime.settings.buddybar_enabled())
        && let Some((swallow, open)) =
            global_hotkey_step(HotkeyAction::Buddybar, vk, scan_code, down)
    {
        if open {
            on_ui_thread(open_buddybar);
        }
        if swallow {
            return true;
        }
    }
    if let Some((swallow, open)) = global_hotkey_step(HotkeyAction::History, vk, scan_code, down) {
        if open {
            capture_history_destination(app_foreground());
            on_ui_thread(open_history);
        }
        if swallow {
            return true;
        }
    }
    if let Some((_, pause)) = global_hotkey_step(HotkeyAction::Pause, vk, scan_code, down)
        && pause
    {
        on_ui_thread(toggle_monitor_pause);
    }

    if !down
        && with_runtime(|runtime| {
            if runtime.history_key_up_to_swallow == Some(vk) {
                runtime.history_key_up_to_swallow = None;
                true
            } else {
                false
            }
        })
    {
        return true;
    }
    if handle_history_key(vk, scan_code, down) {
        return true;
    }
    if history_is_open() {
        return false;
    }
    if let Some(swallow) = handle_catalog_key(vk, down) {
        return swallow;
    }
    if with_runtime(|runtime| runtime.monitor != MonitorState::Running) {
        return false;
    }

    if let Some(swallow) = handle_search_key(vk, scan_code, down) {
        return swallow;
    }
    if down && vk == VK_SPACE.0 as u32 && start_search() {
        return true;
    }

    if down {
        let handled = if matches!(
            vk,
            value if value == VK_UP.0 as u32
                || value == VK_DOWN.0 as u32
                || value == VK_LEFT.0 as u32
                || value == VK_RIGHT.0 as u32
        ) {
            navigate_shortcut_grid(vk)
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
            return true;
        }
    }

    let mapped = match vk {
        v if v == VK_CONTROL.0 as u32 => {
            if extended {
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
            let foreground = app_foreground();
            let overlay_excluded = matches!(mapped, Key::LeftControl | Key::RightControl)
                && foreground.is_some_and(shortcut_overlay_excluded);
            if matches!(mapped, Key::LeftControl | Key::RightControl) {
                eprintln!(
                    "[input] Ctrl down; foreground HWND={}",
                    foreground.map_or_else(|| "none".to_owned(), |id| format!("{:#x}", id.0))
                );
            }
            if !overlay_excluded {
                let (action, start_timer, stop_timer, hwnd, delay) = with_runtime(|runtime| {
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
                    (
                        action,
                        start_timer,
                        stop_timer,
                        runtime.overlay_hwnd,
                        runtime.settings.hold_delay_ms(),
                    )
                });
                if start_timer {
                    start_preview_timer(delay);
                } else if stop_timer {
                    stop_preview_timer();
                }
                dispatch(action, hwnd);
            }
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
    false
}

fn toggle_capture() -> bool {
    let result = with_runtime(|runtime| {
        let enabled = !runtime.capture_enabled;
        runtime.history.set_capture_enabled(enabled)?;
        runtime.capture_enabled = enabled;
        runtime.capture_paused = false;
        runtime.settings_error.clear();
        Ok::<_, rusqlite::Error>(enabled)
    });
    let saved = match result {
        Ok(enabled) => {
            eprintln!(
                "[clipboard] capture {}",
                if enabled { "enabled" } else { "disabled" }
            );
            true
        }
        Err(_) => {
            eprintln!("[clipboard] could not update capture setting");
            false
        }
    };
    update_tray();
    if with_runtime(|runtime| runtime.settings_visible) {
        if !saved {
            with_runtime(|runtime| runtime.settings_error = settings_save_error().into());
        }
        refresh_settings_view();
    }
    saved
}

#[cfg(debug_assertions)]
fn pause_capture() {
    let changed = with_runtime(|runtime| {
        if runtime.capture_enabled && !runtime.capture_paused {
            runtime.capture_paused = true;
            true
        } else {
            false
        }
    });
    if changed {
        update_tray();
    }
}

#[cfg(debug_assertions)]
fn resume_capture() {
    let changed = with_runtime(|runtime| {
        if runtime.capture_enabled && runtime.capture_paused {
            runtime.capture_paused = false;
            true
        } else {
            false
        }
    });
    if changed {
        update_tray();
    }
}

fn open_history() {
    capture_history_destination(app_foreground());
    let (action, overlay_hwnd) = with_runtime(|runtime| {
        ensure_history_cache(runtime);
        if let Ok(now) = crate::storage::unix_time_seconds() {
            let retention = runtime.settings.clipboard_rules().retention_seconds;
            runtime
                .cache
                .prune_expired(clipboard::expiration_cutoff(now, retention));
        }
        runtime.history_query.clear();
        runtime.history_kind_filter = crate::history_cache::KindFilter::All;
        runtime.snippet_query.clear();
        runtime.history_selected = if runtime.cache_loaded {
            runtime.cache.first_unpinned_entry()
        } else {
            0
        };
        runtime.snippet_selected = 0;
        runtime.snippet_mode = false;
        runtime.history_search_open = false;
        runtime.history_search_focused = false;
        runtime.history_tab = HotkeyState::default();
        runtime.history_key_up_to_swallow = None;
        runtime.snippet_editor_visible = false;
        runtime.snippet_editor_mode = SnippetEditorMode::Closed;
        runtime.delete_confirmation = false;
        runtime.pending_snippet_delete = None;
        runtime.clear_history_confirmation = false;
        reset_quick_state(runtime);
        runtime.history_visible = true;
        runtime.history_activating = true;
        refresh_history_filters(runtime);
        (runtime.session.cancel(), runtime.overlay_hwnd)
    });
    dispatch(action, overlay_hwnd);
    ui::set_snippet_editor(false, false, "", "", "", "");
    update_history_view();
    if !ui::show_history() {
        with_runtime(|runtime| {
            runtime.history_visible = false;
            runtime.history_activating = false;
        });
        eprintln!("[clipboard] could not open history window");
    } else if let Some(hwnd) = ui::history_hwnd() {
        let hwnd = HWND(hwnd as *mut _);
        focus_history_window();
        ui::focus_history_manager();
        set_window_icon(hwnd);
        ui::set_history_native_backdrop(set_acrylic_backdrop(hwnd));
        schedule_history_focus();
    } else {
        with_runtime(|runtime| runtime.history_activating = false);
    }
}

fn open_buddybar() {
    if !with_runtime(|runtime| runtime.settings.buddybar_enabled()) {
        return;
    }
    if with_runtime(|runtime| runtime.buddybar_visible) {
        close_buddybar();
        return;
    }
    if with_runtime(|runtime| runtime.history_visible) {
        close_history();
    }
    capture_history_destination(app_foreground());
    if app_is_virtual() && !with_runtime(|runtime| runtime.buddybar_apps_loaded) {
        with_runtime(|runtime| {
            runtime.buddybar_apps = vec![InstalledApp {
                name: "Blocco note".into(),
                launch: "debug-app:notepad".into(),
                source: "App di test".into(),
                icon: None,
            }];
            runtime.buddybar_apps_loaded = true;
        });
    }
    let start_app_scan = with_runtime(|runtime| {
        if runtime.buddybar_apps_loaded || runtime.buddybar_apps_loading {
            false
        } else {
            runtime.buddybar_apps_loading = true;
            true
        }
    });
    if start_app_scan
        && std::thread::Builder::new()
            .name("buddybar-app-discovery".into())
            .spawn(|| {
                let mut apps = installed_apps();
                load_app_icons(&mut apps);
                let _ = slint::invoke_from_event_loop(move || {
                    let visible = with_runtime(|runtime| {
                        runtime.buddybar_apps = apps;
                        runtime.buddybar_apps_loaded = true;
                        runtime.buddybar_apps_loading = false;
                        runtime.buddybar_visible
                    });
                    if visible {
                        refresh_buddybar_view();
                    }
                });
            })
            .is_err()
    {
        with_runtime(|runtime| runtime.buddybar_apps_loading = false);
    }
    let (action, overlay_hwnd) = with_runtime(|runtime| {
        reset_ha_fetch_state(runtime);
        runtime.ha_feedback.clear();
        ensure_history_cache(runtime);
        if let Ok(now) = crate::storage::unix_time_seconds() {
            let retention = runtime.settings.clipboard_rules().retention_seconds;
            runtime
                .cache
                .prune_expired(clipboard::expiration_cutoff(now, retention));
        }
        runtime.buddybar_visible = true;
        runtime.buddybar_activating = true;
        runtime.buddybar_query.clear();
        runtime.buddybar_selected = 0;
        runtime.buddybar_targets.clear();
        reset_kill_processes(runtime);
        let action = runtime.session.cancel();
        (action, runtime.overlay_hwnd)
    });
    dispatch(action, overlay_hwnd);
    refresh_buddybar_view();
    if !ui::show_buddybar() {
        close_buddybar();
        eprintln!("[buddybar] could not open command bar");
    } else if let Some(hwnd) = ui::buddybar_hwnd() {
        let hwnd = HWND(hwnd as *mut _);
        position_buddybar(hwnd, with_runtime(|runtime| runtime.history_destination));
        set_window_icon(hwnd);
        activate_window(hwnd, true);
        BUDDYBAR_FOCUS_TIMER.with(|timer| {
            timer.borrow_mut().start(
                slint::TimerMode::SingleShot,
                Duration::from_millis(120),
                || {
                    let (visible, destination) = with_runtime(|runtime| {
                        runtime.buddybar_activating = false;
                        (runtime.buddybar_visible, runtime.history_destination)
                    });
                    if visible {
                        let foreground = app_foreground();
                        let matches = foreground.is_some_and(|foreground| {
                            Some(foreground) == destination
                                || Some(foreground.0) == ui::buddybar_hwnd()
                        });
                        if matches && let Some(hwnd) = ui::buddybar_hwnd() {
                            activate_window(HWND(hwnd as *mut _), true);
                            ui::focus_buddybar_search();
                        } else if foreground.is_some() {
                            close_buddybar();
                        }
                    }
                },
            );
        });
    } else {
        with_runtime(|runtime| runtime.buddybar_activating = false);
    }
}

fn position_buddybar(hwnd: HWND, destination: Option<WindowId>) {
    let Some(destination) = destination else {
        return;
    };
    let monitor =
        unsafe { MonitorFromWindow(HWND(destination.0 as *mut _), MONITOR_DEFAULTTONEAREST) };
    if monitor.0.is_null() {
        return;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut rect = RECT::default();
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
        || unsafe { GetWindowRect(hwnd, &mut rect) }.is_err()
    {
        return;
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let work = info.rcWork;
    let x = work.left + ((work.right - work.left) - width) / 2;
    let y = work.top + ((work.bottom - work.top) / 5).max(0);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE,
        );
    }
}

fn notification_origin(work: RECT, width: i32, height: i32) -> POINT {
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

const SCRIPT_NOTIFICATION_WIDTH: i32 = 340;
const SCRIPT_NOTIFICATION_HEIGHT: i32 = 112;

fn notification_pixels(value: i32, dpi: u32) -> i32 {
    ((i64::from(value) * i64::from(dpi)) / 96).clamp(1, i64::from(i32::MAX)) as i32
}

fn theme_colorref(rgb: [u8; 3]) -> COLORREF {
    COLORREF(u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16))
}

fn mix_theme_color(base: [u8; 3], other: [u8; 3], factor: f32) -> [u8; 3] {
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

fn validate_notification_text(text: &str) -> Result<(), ()> {
    if text.trim().is_empty() || text.chars().count() > 250 || text.chars().any(char::is_control) {
        return Err(());
    }
    Ok(())
}

fn refresh_script_notification_theme() {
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

fn hide_script_notification() {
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

fn hide_script_notification_if_text(expected: &str) {
    let matches = SCRIPT_NOTIFICATION.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|notification| notification.text == expected)
    });
    if matches {
        hide_script_notification();
    }
}

fn show_script_notification(text: &str) -> Result<(), ()> {
    show_script_notification_with_detail(text, None, None)
}

fn show_detailed_script_notification(summary: &str, heading: &str, body: &str) -> Result<(), ()> {
    show_script_notification_with_detail(summary, Some((heading.to_owned(), body.to_owned())), None)
}

fn show_background_progress_notification(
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

fn show_script_notification_with_detail(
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

fn activate_script_notification() {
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

fn open_notification_viewer(heading: &str, body: &str) {
    open_notification_viewer_with_cancel(heading, body, None);
}

fn open_notification_viewer_with_cancel(
    heading: &str,
    body: &str,
    cancel_job: Option<Arc<AtomicBool>>,
) {
    let can_cancel = cancel_job.is_some();
    NOTIFICATION_VIEWER_STATE.with(|slot| {
        *slot.borrow_mut() = Some(NotificationViewerState {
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

fn present_notification_viewer(previous: HWND) {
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

fn copy_notification_viewer() {
    let body = NOTIFICATION_VIEWER_STATE
        .with(|slot| slot.borrow().as_ref().map(|state| state.body.clone()));
    if let Some(body) = body {
        let _ = app_clipboard_write(&body);
    }
}

fn close_notification_viewer() {
    NOTIFICATION_VIEWER_STATE.with(|slot| {
        slot.borrow_mut().take();
    });
    ui::hide_notification_viewer();
}

fn cancel_notification_viewer_job() {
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
fn current_notification_viewer_can_cancel() -> bool {
    NOTIFICATION_VIEWER_STATE.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|state| state.cancel_job.is_some())
    })
}

#[cfg(debug_assertions)]
fn current_script_notification() -> Option<String> {
    SCRIPT_NOTIFICATION.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|notification| !notification.text.is_empty())
            .map(|notification| notification.text.clone())
    })
}

#[cfg(debug_assertions)]
fn current_notification_viewer() -> Option<(String, String)> {
    NOTIFICATION_VIEWER_STATE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|state| (state.heading.clone(), state.body.clone()))
    })
}

fn close_buddybar() {
    with_runtime(|runtime| {
        runtime.buddybar_visible = false;
        runtime.buddybar_activating = false;
        runtime.buddybar_query.clear();
        runtime.buddybar_targets.clear();
        runtime.buddybar_selected = 0;
        runtime.buddybar_shell_launch_failed = false;
        runtime.buddybar_web_search_failed = false;
        runtime.buddybar_file_open_failed = false;
        runtime.buddybar_pending_script = None;
        runtime.ha_feedback.clear();
        cancel_file_search(runtime);
        runtime.file_search_outcome = None;
        reset_kill_processes(runtime);
        cancel_ha_fetch(runtime);
        cancel_inline_shell(runtime);
        runtime.history_destination = None;
    });
    ui::hide_buddybar();
}

fn buddybar_script_row(
    script: &crate::storage::BuddybarScript,
    target: i32,
    section_start: bool,
) -> BuddybarRowView {
    let detail = if script.description.is_empty() {
        crate::lang::t(match script.language {
            ScriptLanguage::PowerShell => "Script PowerShell 7",
            ScriptLanguage::JavaScript => "Script JavaScript",
        })
        .to_owned()
    } else {
        script.description.clone()
    };
    BuddybarRowView {
        title: script.name.clone(),
        detail,
        target,
        kind: 4,
        section: crate::lang::t("SCRIPT").into(),
        section_start,
        icon: None,
        glyph: "›_".into(),
    }
}

fn ha_row_kind(tone: crate::home_assistant::GlyphTone) -> i32 {
    match tone {
        crate::home_assistant::GlyphTone::Active => 8,
        crate::home_assistant::GlyphTone::Inactive => 9,
        crate::home_assistant::GlyphTone::Neutral => 10,
    }
}

fn push_ha_entity_row(
    entity: &crate::home_assistant::Entity,
    prefix_text: &str,
    targets: &mut Vec<BuddybarTarget>,
    rows: &mut Vec<BuddybarRowView>,
) {
    let hint = crate::home_assistant::action_hint(&entity.entity_id);
    let detail = if hint.is_empty() {
        entity.state_text()
    } else {
        format!("{} · {}", entity.state_text(), hint)
    };
    if hint.is_empty() {
        targets.push(BuddybarTarget::HaDetail(entity.entity_id.clone()));
    } else {
        targets.push(BuddybarTarget::CompleteReference(format!(
            "{} {} ",
            prefix_text, entity.entity_id
        )));
    }
    rows.push(BuddybarRowView {
        title: entity.name.clone(),
        detail,
        target: (targets.len() - 1) as i32,
        kind: ha_row_kind(crate::home_assistant::entity_tone(entity)),
        section: "HOME ASSISTANT".into(),
        section_start: rows.is_empty(),
        icon: None,
        glyph: crate::home_assistant::entity_glyph(entity).into(),
    });
}

fn push_ha_action_row(
    entity: &crate::home_assistant::Entity,
    action: crate::home_assistant::ActionVerb,
    targets: &mut Vec<BuddybarTarget>,
    rows: &mut Vec<BuddybarRowView>,
) {
    targets.push(BuddybarTarget::HaAction {
        entity_id: entity.entity_id.clone(),
        verb: action,
    });
    let (glyph, tone) = crate::home_assistant::action_glyph(entity, action);
    rows.push(BuddybarRowView {
        title: entity.name.clone(),
        detail: format!("{} · {}", action.token(), entity.state_text()),
        target: (targets.len() - 1) as i32,
        kind: ha_row_kind(tone),
        section: "HOME ASSISTANT".into(),
        section_start: rows.is_empty(),
        icon: None,
        glyph: glyph.into(),
    });
}

fn ha_completion(runtime: &Runtime, tail: &str) -> String {
    use crate::home_assistant::{
        action_completion, actions_for, entity_completion, exact_entity, parse_tail,
    };
    let Some(snapshot) = runtime.ha_snapshot.as_ref() else {
        return String::new();
    };
    let parsed = parse_tail(tail);
    if parsed.action.is_some() {
        return String::new();
    }
    if tail.ends_with(char::is_whitespace) {
        if let Some(entity) = exact_entity(&snapshot.entities, parsed.filter)
            && let Some(action) = actions_for(&entity.entity_id).first()
        {
            return action.token().to_owned();
        }
        return String::new();
    }
    if let Some((before, last)) = tail.trim_end().rsplit_once(char::is_whitespace) {
        let base = before.trim_end();
        if let Some(suffix) = action_completion(&snapshot.entities, base, last) {
            return suffix;
        }
    }
    entity_completion(&snapshot.entities, tail.trim()).unwrap_or_default()
}

fn ha_query_results(
    runtime: &mut Runtime,
    query: &str,
    tail: &str,
) -> (Vec<BuddybarRowView>, Vec<BuddybarTarget>, String, String) {
    use crate::home_assistant::{
        MAX_QUERY_CHARS, RESULT_LIMIT, actions_for, exact_entity, filter_entities, parse_tail,
    };
    let mut rows = Vec::new();
    let mut targets = Vec::new();
    let mut message = String::new();
    let mut completion = String::new();
    if !runtime.settings.buddybar_ha_enabled {
        message = crate::lang::t(
            "Attiva Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
        )
        .into();
        return (rows, targets, message, completion);
    }
    let has_url = !runtime.settings.buddybar_ha_url_internal.is_empty()
        || !runtime.settings.buddybar_ha_url_external.is_empty();
    let has_token = runtime.metadata.ha_token_set;
    if !has_url && !has_token {
        message = crate::lang::t(
            "Configura URL e token di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
        )
        .into();
        return (rows, targets, message, completion);
    }
    if !has_url {
        message = crate::lang::t(
            "Inserisci un URL di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
        )
        .into();
        return (rows, targets, message, completion);
    }
    if !has_token {
        message = crate::lang::t(
            "Inserisci il token di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
        )
        .into();
        return (rows, targets, message, completion);
    }
    if tail.chars().count() > MAX_QUERY_CHARS {
        message = crate::lang::tf(
            "Il testo è troppo lungo (massimo {} caratteri).",
            &[MAX_QUERY_CHARS.to_string()],
        );
        return (rows, targets, message, completion);
    }
    let now = Instant::now();
    let stale = runtime
        .ha_snapshot
        .as_ref()
        .is_none_or(|snapshot| now.duration_since(snapshot.fetched_at) >= HA_SNAPSHOT_TTL);
    let can_attempt = runtime
        .ha_last_attempt
        .is_none_or(|attempt| now.duration_since(attempt) >= HA_RETRY_INTERVAL);
    if stale && !runtime.ha_fetch_inflight && can_attempt && !runtime.ha_auth_error {
        runtime.ha_last_attempt = Some(now);
        if ha_debug_simulated(runtime) {
            #[cfg(debug_assertions)]
            {
                let failed = runtime
                    .debug
                    .as_ref()
                    .is_some_and(|debug| debug.ha_network_fail);
                if failed {
                    runtime.ha_refresh_error = Some(crate::home_assistant::error_message(
                        &crate::home_assistant::HaError::Network,
                    ));
                } else {
                    runtime.ha_snapshot = Some(HaSnapshot {
                        entities: debug::synthetic_ha_entities(),
                        fetched_at: now,
                    });
                    runtime.ha_refresh_error = None;
                }
            }
        } else {
            start_ha_fetch(runtime);
        }
    }
    let parsed = parse_tail(tail);
    if runtime.ha_snapshot.is_some() {
        completion = ha_completion(runtime, tail);
    }
    let prefix_text = &query[..runtime.settings.buddybar_ha_prefix.len()];
    if parsed.action.is_none() && parsed.filter.is_empty() {
        if let Some(snapshot) = runtime.ha_snapshot.as_ref() {
            let recent = runtime.settings.buddybar_ha_recent.clone();
            for entity_id in &recent {
                if rows.len() >= RESULT_LIMIT {
                    break;
                }
                if let Some(entity) = snapshot
                    .entities
                    .iter()
                    .find(|entity| &entity.entity_id == entity_id)
                {
                    push_ha_entity_row(entity, prefix_text, &mut targets, &mut rows);
                }
            }
            if rows.is_empty() {
                message = crate::lang::t(
                    "Nessuna entità Home Assistant recente. Digita il nome di un’entità.",
                )
                .into();
            }
        }
    } else if let Some(snapshot) = runtime.ha_snapshot.as_ref() {
        let completed = if parsed.action.is_none() && tail.ends_with(char::is_whitespace) {
            exact_entity(&snapshot.entities, parsed.filter)
                .filter(|entity| !actions_for(&entity.entity_id).is_empty())
        } else {
            None
        };
        if let Some(entity) = completed {
            for action in actions_for(&entity.entity_id) {
                push_ha_action_row(entity, action, &mut targets, &mut rows);
            }
        } else if let Some(action) = parsed.action {
            let matches = filter_entities(&snapshot.entities, parsed.filter);
            for entity in matches
                .into_iter()
                .filter(|entity| actions_for(&entity.entity_id).contains(&action))
                .take(RESULT_LIMIT)
            {
                push_ha_action_row(entity, action, &mut targets, &mut rows);
            }
            if rows.is_empty() {
                message = crate::lang::tf(
                    "Nessuna entità Home Assistant corrispondente per {}.",
                    &[action.token().to_owned()],
                );
            }
        } else {
            let matches = filter_entities(&snapshot.entities, parsed.filter);
            for entity in matches.into_iter().take(RESULT_LIMIT) {
                push_ha_entity_row(entity, prefix_text, &mut targets, &mut rows);
            }
            if rows.is_empty() && !parsed.filter.is_empty() {
                message = crate::lang::tf(
                    "Nessuna entità Home Assistant corrispondente a “{}”.",
                    &[parsed.filter.to_owned()],
                );
            }
        }
    }
    match &runtime.ha_refresh_error {
        Some(error) if rows.is_empty() && runtime.ha_snapshot.is_none() => {
            message = format!(
                "{} {}",
                crate::lang::t("Impossibile aggiornare Home Assistant."),
                error
            );
        }
        None if rows.is_empty() && runtime.ha_snapshot.is_none() => {
            message = crate::lang::t("Caricamento da Home Assistant…").into();
        }
        Some(error) if !rows.is_empty() => {
            message = crate::lang::tf(
                "Aggiornamento non riuscito: {}",
                std::slice::from_ref(error),
            );
        }
        _ => {}
    }
    (rows, targets, message, completion)
}

fn buddybar_kill_tail<'a>(query: &'a str, prefix: &str) -> Option<&'a str> {
    (query.len() > prefix.len())
        .then(|| crate::command::prefix_tail(query, prefix))
        .flatten()
}

fn refresh_buddybar_view() {
    let (query, selected, compact, rows, shell_view) = with_runtime(|runtime| {
        let query = runtime.buddybar_query.clone();
        let mut rows = Vec::new();
        let mut targets = Vec::new();
        let compact = runtime.settings.buddybar_mode() == settings::BuddybarMode::Compact;
        if runtime.buddybar_kill_active
            && buddybar_kill_tail(&query, &runtime.settings.buddybar_kill_prefix).is_none()
        {
            reset_kill_processes(runtime);
        }
        let prefixes = &runtime.settings.buddybar_shell_prefixes;
        if let Some(name_query) = query.strip_prefix(':').filter(|_| {
            buddybar_script::parse_command(&query, &runtime.settings.buddybar_script_prefix)
                .is_none()
                && prefixes.request(&query).is_none()
                && crate::command::parse_command(&query, &runtime.settings.buddybar_ai_prefix)
                    .is_none()
                && crate::command::parse_command(
                    &query,
                    &runtime.settings.buddybar_web_search_prefix,
                )
                .is_none()
                && crate::command::parse_command(
                    &query,
                    &runtime.settings.buddybar_web_search_quick_prefix,
                )
                .is_none()
        }) {
            if !runtime.settings.expansion_enabled {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let view = buddybar_shell_view(
                    runtime,
                    crate::lang::t(
                        "Attiva Espansione testo in Impostazioni → Buddybar → Azioni disponibili.",
                    ),
                );
                return (query, 0, compact, rows, view);
            }
            for name in text_expansion::BUILTINS {
                if text_expansion::matches(name, name_query) {
                    targets.push(BuddybarTarget::ExpansionBuiltin(name));
                    rows.push(BuddybarRowView {
                        title: format!(":{name}"),
                        detail: builtin_expansion(runtime, name).unwrap_or_default(),
                        target: (targets.len() - 1) as i32,
                        kind: 5,
                        section: crate::lang::t("ESPANSIONE TESTO").into(),
                        section_start: rows.is_empty(),
                        icon: None,
                        glyph: ":".into(),
                    });
                }
            }
            match runtime.metadata.expansions.as_deref() {
                Some(items) => {
                    for item in items
                        .iter()
                        .filter(|item| text_expansion::matches(&item.name, name_query))
                    {
                        targets.push(BuddybarTarget::Expansion(item.id));
                        rows.push(BuddybarRowView {
                            title: format!(":{}", item.name),
                            detail: item
                                .content
                                .lines()
                                .next()
                                .unwrap_or("")
                                .chars()
                                .take(100)
                                .collect(),
                            target: (targets.len() - 1) as i32,
                            kind: 5,
                            section: crate::lang::t("ESPANSIONE TESTO").into(),
                            section_start: rows.is_empty(),
                            icon: None,
                            glyph: ":".into(),
                        });
                    }
                }
                None => {
                    runtime.buddybar_targets.clear();
                    let view = buddybar_shell_view(
                        runtime,
                        crate::lang::t("Impossibile leggere le espansioni salvate."),
                    );
                    return (query, 0, compact, Vec::new(), view);
                }
            }
            runtime.buddybar_targets = targets;
            runtime.buddybar_selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            let selected = runtime.buddybar_selected;
            let mut view = buddybar_shell_view(runtime, "");
            if rows.is_empty() {
                view.message = crate::lang::t("Nessuna espansione corrispondente.").into();
            }
            return (query, selected, compact, rows, view);
        }
        if let Some(script_tokens) =
            buddybar_script::parse_command(&query, &runtime.settings.buddybar_script_prefix)
        {
            let message = if !runtime.settings.buddybar_scripts_enabled {
                crate::lang::t("Attiva Script in Impostazioni → Buddybar → Azioni disponibili.")
            } else if script_tokens.is_err() {
                crate::lang::t("Virgolette o escape non completati.")
            } else {
                ""
            };
            if !message.is_empty() {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let mut view = buddybar_shell_view(runtime, message);
                view.request = true;
                view.inline = true;
                view.listing = true;
                return (query, 0, compact, rows, view);
            }
            let tokens = script_tokens.expect("validated script tokens");
            let name_query = tokens.first().map_or("", String::as_str);
            match runtime.metadata.scripts.as_deref() {
                Some(scripts) => {
                    let completion = buddybar_script::completion(
                        &query,
                        &runtime.settings.buddybar_script_prefix,
                        scripts.iter().map(|script| script.name.as_str()),
                    );
                    for script in scripts.iter().filter(|script| {
                        script
                            .name
                            .to_lowercase()
                            .starts_with(&name_query.to_lowercase())
                    }) {
                        let args = tokens.iter().skip(1).cloned().collect::<Vec<_>>();
                        let target = targets.len() as i32;
                        targets.push(BuddybarTarget::Script(script.id, args));
                        rows.push(buddybar_script_row(script, target, rows.is_empty()));
                    }
                    runtime.buddybar_targets = targets;
                    runtime.buddybar_selected =
                        runtime.buddybar_selected.min(rows.len().saturating_sub(1));
                    let selected = runtime.buddybar_selected;
                    let mut view = buddybar_shell_view(runtime, "");
                    if !name_query.is_empty() && rows.is_empty() {
                        view.message = crate::lang::t("Nessuno script corrispondente.").into();
                    } else if name_query.is_empty() && rows.is_empty() {
                        view.message = crate::lang::t("Nessuno script salvato.").into();
                    }
                    view.completion = if view.consent_name.is_empty()
                        && !view.snippet_pick_open
                        && !view.dialog_open
                    {
                        completion.unwrap_or_default()
                    } else {
                        String::new()
                    };
                    view.request = true;
                    view.inline = true;
                    view.listing = true;
                    return (query, selected, compact, rows, view);
                }
                None => {
                    let mut view = buddybar_shell_view(
                        runtime,
                        crate::lang::t("Impossibile leggere gli script salvati."),
                    );
                    view.request = true;
                    view.inline = true;
                    view.listing = true;
                    return (query, 0, compact, rows, view);
                }
            }
        }
        if let Some((route, command)) = prefixes.request(&query) {
            let inline = route == ShellRoute::Inline;
            let message = if !runtime.settings.buddybar_shell_enabled {
                crate::lang::t("Attiva Shell in Impostazioni → Buddybar → Azioni disponibili.")
                    .into()
            } else if command == Some("") {
                crate::lang::tf(
                    "Scrivi un comando dopo {} e lo spazio.",
                    &[prefixes.get(route).into()],
                )
            } else {
                rows.push(buddybar_shell_row(
                    runtime.settings.buddybar_shell_terminal,
                    command,
                    inline,
                ));
                targets.push(match (inline, command) {
                    (true, Some(command)) => BuddybarTarget::InlineShell(command.to_owned()),
                    _ => BuddybarTarget::Shell(command.map(str::to_owned)),
                });
                String::new()
            };
            runtime.buddybar_targets = targets;
            runtime.buddybar_selected = 0;
            let mut view = buddybar_shell_view(runtime, &message);
            view.request = true;
            view.inline = inline;
            return (query, 0, compact, rows, view);
        }
        if let Some(tail) =
            crate::command::prefix_tail(&query, &runtime.settings.buddybar_file_search_prefix)
        {
            let mut message;
            if !runtime.settings.buddybar_file_search_enabled {
                message = crate::lang::t(
                    "Attiva Ricerca file in Impostazioni → Buddybar → Azioni disponibili.",
                )
                .to_owned();
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
            } else if tail.trim().is_empty() {
                message = crate::lang::t(
                    "Scrivi il nome di un file o di una cartella dopo il prefisso e uno spazio.",
                )
                .to_owned();
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
            } else if tail.chars().count() > FILE_SEARCH_MAX_QUERY_CHARS {
                message =
                    crate::lang::t("Il testo da cercare è troppo lungo (massimo 200 caratteri).")
                        .to_owned();
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
            } else {
                let outcome = match runtime.file_search_outcome.take() {
                    Some(outcome) if outcome.key == query => Some(outcome),
                    other => {
                        runtime.file_search_outcome = other;
                        None
                    }
                };
                match outcome {
                    Some(outcome) => {
                        message = if runtime.buddybar_file_open_failed {
                            crate::lang::t("Impossibile aprire l’elemento selezionato.").to_owned()
                        } else {
                            outcome.message.clone()
                        };
                        for hit in &outcome.hits {
                            targets.push(BuddybarTarget::File(hit.path.clone(), hit.is_dir));
                            rows.push(BuddybarRowView {
                                title: hit.name.clone(),
                                detail: hit
                                    .path
                                    .parent()
                                    .map(|parent| parent.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                                target: (targets.len() - 1) as i32,
                                kind: 7,
                                section: crate::lang::t("FILE E CARTELLE").into(),
                                section_start: rows.is_empty(),
                                icon: None,
                                glyph: if hit.is_dir { "▸" } else { "•" }.into(),
                            });
                        }
                        if message.is_empty() && rows.is_empty() {
                            message =
                                crate::lang::t("Nessun file o cartella corrispondente.").to_owned();
                        }
                        runtime.file_search_outcome = Some(outcome);
                    }
                    None => {
                        message = crate::lang::t("Ricerca in corso…").to_owned();
                        if runtime.file_search_inflight.as_deref() != Some(query.as_str()) {
                            start_file_search(runtime, &query, tail.trim());
                        }
                    }
                }
            }
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.request = true;
            view.inline = true;
            view.listing = true;
            return (query, selected, compact, rows, view);
        }
        if let Some(tail) = buddybar_kill_tail(&query, &runtime.settings.buddybar_kill_prefix) {
            let mut completion = String::new();
            let mut message;
            if !runtime.settings.buddybar_kill_enabled {
                message = crate::lang::t(
                    "Attiva Kill processi in Impostazioni → Buddybar → Azioni disponibili.",
                )
                .to_owned();
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
            } else {
                if !runtime.buddybar_kill_active {
                    runtime.buddybar_kill_active = true;
                    runtime.buddybar_kill_feedback.clear();
                    runtime.buddybar_kill_error.clear();
                    start_process_list(runtime);
                }
                message = runtime.buddybar_kill_error.clone();
                if let Some(processes) = runtime.kill_processes.clone() {
                    let tail = tail.trim();
                    completion = crate::processes::completion(&processes, tail);
                    for process in
                        crate::processes::filter(&processes, tail, crate::processes::MAX_RESULTS)
                    {
                        targets.push(BuddybarTarget::Kill(process.clone()));
                        rows.push(BuddybarRowView {
                            title: process.name.clone(),
                            detail: format!("PID {}", process.pid),
                            target: (targets.len() - 1) as i32,
                            kind: 8,
                            section: crate::lang::t("PROCESSI").into(),
                            section_start: rows.is_empty(),
                            icon: None,
                            glyph: "×".into(),
                        });
                    }
                    if message.is_empty() && rows.is_empty() {
                        message = crate::lang::t("Nessun processo corrispondente.").to_owned();
                    }
                } else if runtime.kill_loading {
                    message = crate::lang::t("Caricamento processi.").to_owned();
                }
            }
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.request = true;
            view.inline = true;
            view.listing = true;
            view.completion = completion;
            view.feedback = runtime.buddybar_kill_feedback.clone();
            return (query, selected, compact, rows, view);
        }
        if let Some(tail) =
            crate::command::prefix_tail(&query, &runtime.settings.buddybar_ha_prefix)
        {
            let (rows, targets, message, completion) = ha_query_results(runtime, &query, tail);
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.request = true;
            view.inline = true;
            view.listing = true;
            view.completion = completion;
            return (query, selected, compact, rows, view);
        }
        let search_match =
            crate::command::prefix_tail(&query, &runtime.settings.buddybar_web_search_prefix)
                .map(|tail| (&runtime.settings.buddybar_web_search_prefix, tail))
                .or_else(|| {
                    crate::command::prefix_tail(
                        &query,
                        &runtime.settings.buddybar_web_search_quick_prefix,
                    )
                    .map(|tail| (&runtime.settings.buddybar_web_search_quick_prefix, tail))
                });
        if let Some((prefix, tail)) = search_match {
            if !runtime.settings.buddybar_web_search_enabled {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let mut view = buddybar_shell_view(
                    runtime,
                    crate::lang::t(
                        "Attiva Ricerca web in Impostazioni → Buddybar → Azioni disponibili.",
                    ),
                );
                view.request = true;
                view.inline = true;
                view.listing = true;
                return (query, 0, compact, rows, view);
            }
            let input = crate::command::reference_input(tail);
            let mut message = String::new();
            let mut completion = String::new();
            match input {
                crate::command::ReferenceInput::List
                | crate::command::ReferenceInput::Completing { .. } => {
                    let (partial, list_all) = match input {
                        crate::command::ReferenceInput::List => ("", true),
                        crate::command::ReferenceInput::Completing { partial } => (partial, false),
                        _ => unreachable!(),
                    };
                    for (index, engine) in crate::search::SearchEngine::ALL
                        .into_iter()
                        .filter(|engine| engine.reference_matches(partial))
                        .enumerate()
                    {
                        let suffix = engine.reference_completion(partial);
                        let new_query = if list_all {
                            format!("{} @{} ", &query[..prefix.len()], engine.command_names()[0])
                        } else {
                            format!("{}{} ", query, suffix.as_deref().unwrap_or(""))
                        };
                        if index == 0
                            && !list_all
                            && !partial.is_empty()
                            && let Some(suffix) = suffix.filter(|suffix| !suffix.is_empty())
                        {
                            completion = suffix;
                        }
                        targets.push(BuddybarTarget::CompleteReference(new_query));
                        rows.push(BuddybarRowView {
                            title: format!("@{}", engine.command_names()[0]),
                            detail: engine.label().into(),
                            target: (targets.len() - 1) as i32,
                            kind: 6,
                            section: crate::lang::t("RICERCA WEB").into(),
                            section_start: index == 0,
                            icon: None,
                            glyph: "@".into(),
                        });
                    }
                    if rows.is_empty() {
                        message = crate::lang::tf(
                            "Nessun motore di ricerca corrispondente a @{}.",
                            &[partial.to_owned()],
                        );
                    }
                }
                crate::command::ReferenceInput::Resolved { name, rest } => {
                    if let Some(engine) = crate::search::SearchEngine::from_command_name(name) {
                        if rest.is_empty() {
                            message = crate::lang::tf(
                                "Scrivi il testo da cercare dopo @{}.",
                                &[engine.command_names()[0].to_owned()],
                            );
                        } else if rest.chars().count() > crate::search::MAX_QUERY_CHARS {
                            message = crate::lang::tf(
                                "Il testo da cercare è troppo lungo (massimo {} caratteri).",
                                &[crate::search::MAX_QUERY_CHARS.to_string()],
                            );
                        } else {
                            if runtime.buddybar_web_search_failed {
                                message =
                                    crate::lang::t("Impossibile aprire il browser predefinito.")
                                        .to_owned();
                            }
                            targets.push(BuddybarTarget::WebSearch(engine, rest.to_owned()));
                            rows.push(BuddybarRowView {
                                title: crate::lang::tf(
                                    "Cerca \"{}\" con {}",
                                    &[rest.to_owned(), engine.label().to_owned()],
                                ),
                                detail: crate::lang::t(
                                    "Apre il risultato nel browser predefinito.",
                                )
                                .into(),
                                target: 0,
                                kind: 6,
                                section: crate::lang::t("RICERCA WEB").into(),
                                section_start: true,
                                icon: None,
                                glyph: "?".into(),
                            });
                        }
                    } else {
                        message = crate::lang::tf(
                            "Motore di ricerca sconosciuto: @{}.",
                            &[name.to_owned()],
                        );
                    }
                }
                crate::command::ReferenceInput::Plain => {
                    let text = tail.trim();
                    if text.chars().count() > crate::search::MAX_QUERY_CHARS {
                        message = crate::lang::tf(
                            "Il testo da cercare è troppo lungo (massimo {} caratteri).",
                            &[crate::search::MAX_QUERY_CHARS.to_string()],
                        );
                    } else {
                        let engine = runtime.settings.buddybar_web_search_engine;
                        if runtime.buddybar_web_search_failed {
                            message = crate::lang::t("Impossibile aprire il browser predefinito.")
                                .to_owned();
                        }
                        targets.push(BuddybarTarget::WebSearch(engine, text.to_owned()));
                        rows.push(BuddybarRowView {
                            title: crate::lang::tf(
                                "Cerca \"{}\" con {}",
                                &[text.to_owned(), engine.label().to_owned()],
                            ),
                            detail: crate::lang::t("Apre il risultato nel browser predefinito.")
                                .into(),
                            target: 0,
                            kind: 6,
                            section: crate::lang::t("RICERCA WEB").into(),
                            section_start: true,
                            icon: None,
                            glyph: "?".into(),
                        });
                    }
                }
            }
            let listing = !completion.is_empty()
                || matches!(
                    input,
                    crate::command::ReferenceInput::List
                        | crate::command::ReferenceInput::Completing { .. }
                );
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.completion = completion;
            view.request = true;
            view.inline = true;
            view.listing = listing;
            return (query, selected, compact, rows, view);
        }
        if let Some(tail) =
            crate::command::prefix_tail(&query, &runtime.settings.buddybar_ai_prefix)
        {
            if !runtime.settings.buddybar_ai_enabled {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let mut view = buddybar_shell_view(
                    runtime,
                    crate::lang::t("Attiva AI in Impostazioni → Buddybar → Azioni disponibili."),
                );
                view.request = true;
                view.inline = true;
                view.listing = true;
                return (query, 0, compact, rows, view);
            }
            let input = crate::command::reference_input(tail);
            let mut message = String::new();
            let mut completion = String::new();
            match input {
                crate::command::ReferenceInput::List
                | crate::command::ReferenceInput::Completing { .. } => {
                    let (partial, list_all) = match input {
                        crate::command::ReferenceInput::List => ("", true),
                        crate::command::ReferenceInput::Completing { partial } => (partial, false),
                        _ => unreachable!(),
                    };
                    for (index, provider) in crate::ai::AiProvider::ALL
                        .into_iter()
                        .filter(|provider| {
                            runtime.metadata.ai_keys.contains(provider)
                                && provider.reference_matches(partial)
                        })
                        .enumerate()
                    {
                        let suffix = provider.reference_completion(partial);
                        let new_query = if list_all {
                            format!(
                                "{} @{} ",
                                &query[..runtime.settings.buddybar_ai_prefix.len()],
                                provider.command_names()[0]
                            )
                        } else {
                            format!("{}{} ", query, suffix.as_deref().unwrap_or(""))
                        };
                        if index == 0
                            && !list_all
                            && !partial.is_empty()
                            && let Some(suffix) = suffix.filter(|suffix| !suffix.is_empty())
                        {
                            completion = suffix;
                        }
                        let model = ai_model_for(&runtime.settings, provider);
                        let detail = if model.trim().is_empty() {
                            provider.label().to_owned()
                        } else {
                            format!("{} · {}", provider.label(), model)
                        };
                        targets.push(BuddybarTarget::CompleteReference(new_query));
                        rows.push(BuddybarRowView {
                            title: format!("@{}", provider.command_names()[0]),
                            detail,
                            target: (targets.len() - 1) as i32,
                            kind: 6,
                            section: "AI".into(),
                            section_start: index == 0,
                            icon: None,
                            glyph: "@".into(),
                        });
                    }
                    if rows.is_empty() {
                        message = if partial.is_empty() {
                            crate::lang::t(
                                "Nessun provider AI configurato. Aggiungi una chiave API in Impostazioni → Buddybar → Azioni disponibili.",
                            )
                            .to_owned()
                        } else {
                            crate::lang::tf(
                                "Nessun provider AI corrispondente a @{}.",
                                &[partial.to_owned()],
                            )
                        };
                    }
                }
                crate::command::ReferenceInput::Resolved { name, rest } => {
                    if let Some(provider) = crate::ai::AiProvider::from_command_name(name) {
                        let model = ai_model_for(&runtime.settings, provider).trim().to_owned();
                        if rest.is_empty() {
                            message = crate::lang::tf(
                                "Scrivi la domanda dopo @{}.",
                                &[provider.command_names()[0].to_owned()],
                            );
                        } else if rest.chars().count() > crate::ai::MAX_QUESTION_CHARS {
                            message = crate::lang::tf(
                                "La domanda è troppo lunga (massimo {} caratteri).",
                                &[crate::ai::MAX_QUESTION_CHARS.to_string()],
                            );
                        } else if model.is_empty() {
                            message = crate::lang::t(
                                "Configura il modello AI in Impostazioni → Buddybar → Azioni disponibili.",
                            )
                            .to_owned();
                        } else if runtime.metadata.ai_keys.contains(&provider) {
                            targets.push(BuddybarTarget::Ask(provider, rest.to_owned()));
                            rows.push(BuddybarRowView {
                                title: rest.to_owned(),
                                detail: crate::lang::tf(
                                    "Chiedi a {} con il modello {}",
                                    &[provider.label().to_owned(), model],
                                ),
                                target: 0,
                                kind: 6,
                                section: "AI".into(),
                                section_start: true,
                                icon: None,
                                glyph: "AI".into(),
                            });
                        } else {
                            message = crate::lang::tf(
                                "Inserisci la chiave API {} in Impostazioni → Buddybar → Azioni disponibili.",
                                &[provider.label().to_owned()],
                            );
                        }
                    } else {
                        message =
                            crate::lang::tf("Provider AI sconosciuto: @{}.", &[name.to_owned()]);
                    }
                }
                crate::command::ReferenceInput::Plain => {
                    let question = tail.trim();
                    let provider = runtime.settings.buddybar_ai_provider;
                    let model = ai_model_for(&runtime.settings, provider).trim().to_owned();
                    if question.chars().count() > crate::ai::MAX_QUESTION_CHARS {
                        message = crate::lang::tf(
                            "La domanda è troppo lunga (massimo {} caratteri).",
                            &[crate::ai::MAX_QUESTION_CHARS.to_string()],
                        );
                    } else if model.is_empty() {
                        message = crate::lang::t(
                            "Configura il modello AI in Impostazioni → Buddybar → Azioni disponibili.",
                        )
                        .to_owned();
                    } else if runtime.metadata.ai_keys.contains(&provider) {
                        targets.push(BuddybarTarget::Ask(provider, question.to_owned()));
                        rows.push(BuddybarRowView {
                            title: question.to_owned(),
                            detail: crate::lang::tf(
                                "Chiedi a {} con il modello {}",
                                &[provider.label().to_owned(), model],
                            ),
                            target: 0,
                            kind: 6,
                            section: "AI".into(),
                            section_start: true,
                            icon: None,
                            glyph: "AI".into(),
                        });
                    } else {
                        message = crate::lang::tf(
                            "Inserisci la chiave API {} in Impostazioni → Buddybar → Azioni disponibili.",
                            &[provider.label().to_owned()],
                        );
                    }
                }
            }
            let listing = !completion.is_empty()
                || matches!(
                    input,
                    crate::command::ReferenceInput::List
                        | crate::command::ReferenceInput::Completing { .. }
                );
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.completion = completion;
            view.request = true;
            view.inline = true;
            view.listing = listing;
            return (query, selected, compact, rows, view);
        }
        let alias_match = runtime.metadata.scripts.as_deref().and_then(|scripts| {
            scripts.iter().find_map(|script| {
                let alias = script.alias.as_deref().filter(|alias| !alias.is_empty())?;
                buddybar_script::parse_command(&query, alias).map(|tokens| (script.id, tokens))
            })
        });
        if let Some((id, tokens)) = alias_match {
            let message = if !runtime.settings.buddybar_scripts_enabled {
                crate::lang::t("Attiva Script in Impostazioni  Buddybar  Azioni disponibili.")
            } else if tokens.is_err() {
                crate::lang::t("Virgolette o escape non completati.")
            } else {
                ""
            };
            if !message.is_empty() {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let mut view = buddybar_shell_view(runtime, message);
                view.request = true;
                view.inline = true;
                view.listing = true;
                return (query, 0, compact, rows, view);
            }
            let args = tokens.expect("validated alias tokens");
            match runtime.metadata.scripts.as_deref() {
                Some(scripts) => {
                    if let Some(script) = scripts.iter().find(|script| script.id == id) {
                        targets.push(BuddybarTarget::Script(id, args));
                        rows.push(buddybar_script_row(script, 0, true));
                        runtime.buddybar_targets = targets;
                        runtime.buddybar_selected = 0;
                        let mut view = buddybar_shell_view(runtime, "");
                        view.request = true;
                        view.inline = true;
                        view.listing = true;
                        return (query, 0, compact, rows, view);
                    }
                }
                None => {
                    let mut view = buddybar_shell_view(
                        runtime,
                        crate::lang::t("Impossibile leggere gli script salvati."),
                    );
                    view.request = true;
                    view.inline = true;
                    view.listing = true;
                    return (query, 0, compact, rows, view);
                }
            }
        }
        let search = query.trim().to_lowercase();
        if runtime.settings.buddybar_shell_enabled
            && !search.is_empty()
            && "shell".starts_with(&search)
        {
            rows.push(buddybar_shell_row(
                runtime.settings.buddybar_shell_terminal,
                None,
                false,
            ));
            targets.push(BuddybarTarget::Shell(None));
        }
        if !compact || !query.trim().is_empty() {
            for (name, detail, glyph, target) in [
                (
                    "Apri Clipboard",
                    "Vai alla cronologia degli appunti",
                    "▣",
                    BuddybarTarget::History,
                ),
                (
                    "Cerca snippet",
                    "Testi salvati e pronti da incollare",
                    "✎",
                    BuddybarTarget::SnippetSearch,
                ),
                (
                    "Apri catalogo scorciatoie",
                    "Profili e combinazioni",
                    "▤",
                    BuddybarTarget::Catalog,
                ),
                (
                    "Apri impostazioni",
                    "Preferenze di ShortcutBuddy",
                    "⚙",
                    BuddybarTarget::Settings,
                ),
            ] {
                if query.trim().is_empty()
                    || format!("{name} {detail}")
                        .to_lowercase()
                        .contains(&query.trim().to_lowercase())
                {
                    targets.push(target);
                    rows.push(BuddybarRowView {
                        title: crate::lang::t(name).into(),
                        detail: crate::lang::t(detail).into(),
                        target: (targets.len() - 1) as i32,
                        kind: 2,
                        section: "SHORTCUTBUDDY".into(),
                        section_start: false,
                        icon: None,
                        glyph: glyph.into(),
                    });
                }
            }
        }
        if runtime.settings.buddybar_search_content() && (!compact || !query.trim().is_empty()) {
            for index in runtime.cache.filter_entries(&query).into_iter().take(6) {
                if let Some(entry) = runtime.cache.entry(index) {
                    let (title, glyph) = if entry.image.is_some() {
                        ("Immagine".to_owned(), "▧")
                    } else {
                        let title = entry.text.lines().next().unwrap_or("").trim();
                        let title = if title.chars().count() > 70 {
                            format!("{}…", title.chars().take(69).collect::<String>())
                        } else {
                            title.to_owned()
                        };
                        (title, "▣")
                    };
                    targets.push(BuddybarTarget::Clipboard(entry.id));
                    rows.push(BuddybarRowView {
                        title,
                        detail: crate::lang::t("Appunti").into(),
                        target: (targets.len() - 1) as i32,
                        kind: 0,
                        section: "CONTENUTI".into(),
                        section_start: false,
                        icon: None,
                        glyph: glyph.into(),
                    });
                }
            }
            for index in runtime.cache.filter_snippets(&query).into_iter().take(6) {
                if let Some(snippet) = runtime.cache.snippet(index) {
                    targets.push(BuddybarTarget::Snippet(snippet.id));
                    rows.push(BuddybarRowView {
                        title: snippet.title.clone(),
                        detail: crate::lang::t("Snippet").into(),
                        target: (targets.len() - 1) as i32,
                        kind: 1,
                        section: "CONTENUTI".into(),
                        section_start: false,
                        icon: None,
                        glyph: "≡".into(),
                    });
                }
            }
        }
        if runtime.settings.buddybar_search_apps() && (!compact || !query.trim().is_empty()) {
            let query = query.trim().to_lowercase();
            for app in runtime
                .buddybar_apps
                .iter()
                .filter(|app| app.name.to_lowercase().contains(&query))
                .take(18)
            {
                targets.push(BuddybarTarget::Application(app.launch.clone()));
                let icon = app.icon.as_ref().map(|(rgba, width, height)| {
                    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        rgba, *width, *height,
                    );
                    slint::Image::from_rgba8(buffer)
                });
                rows.push(BuddybarRowView {
                    title: app.name.clone(),
                    detail: app.source.clone(),
                    target: (targets.len() - 1) as i32,
                    kind: 3,
                    section: "APP INSTALLATE".into(),
                    section_start: false,
                    icon,
                    glyph: "◉".into(),
                });
            }
        }
        let section_starts: Vec<bool> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| index == 0 || rows[index - 1].section != row.section)
            .collect();
        for (row, start) in rows.iter_mut().zip(section_starts) {
            row.section_start = start;
        }
        runtime.buddybar_targets = targets;
        runtime.buddybar_selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
        (
            query,
            runtime.buddybar_selected,
            compact,
            rows,
            buddybar_shell_view(runtime, ""),
        )
    });
    ui::set_buddybar(&query, &rows, selected, compact, shell_view);
}

const FILE_SEARCH_MAX_QUERY_CHARS: usize = 200;
const FILE_SEARCH_DEBOUNCE_MS: u64 = 150;

fn start_file_search(runtime: &mut Runtime, key: &str, tail: &str) {
    if let Some(cancel) = runtime.file_search_cancel.take() {
        cancel.store(true, Ordering::Relaxed);
    }
    runtime.file_search_seq = runtime.file_search_seq.wrapping_add(1);
    let seq = runtime.file_search_seq;
    let cancelled = Arc::new(AtomicBool::new(false));
    runtime.file_search_cancel = Some(cancelled.clone());
    runtime.file_search_inflight = Some(key.to_owned());
    let backend = runtime.settings.buddybar_file_search_backend;
    let roots = runtime.settings.file_search_roots.paths().to_vec();
    let tail = tail.to_owned();
    let key_owned = key.to_owned();
    let worker_cancelled = cancelled;
    let spawned = std::thread::Builder::new()
        .name("buddybar-files".into())
        .spawn(move || {
            for _ in 0..(FILE_SEARCH_DEBOUNCE_MS / 10) {
                if worker_cancelled.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let result = run_file_search(backend, &roots, &tail, &worker_cancelled);
            if worker_cancelled.load(Ordering::Relaxed) {
                return;
            }
            let (hits, message) = match result {
                Ok(hits) => (hits, String::new()),
                Err(message) => (Vec::new(), message),
            };
            on_ui_thread(move || finish_file_search(seq, key_owned, hits, message));
        });
    if spawned.is_err() {
        runtime.file_search_inflight = None;
        runtime.file_search_outcome = Some(FileSearchOutcome {
            key: key.to_owned(),
            hits: Vec::new(),
            message: crate::lang::t("Ricerca file non disponibile.").into(),
        });
    }
}

fn finish_file_search(seq: u64, key: String, hits: Vec<crate::fs_search::FsHit>, message: String) {
    let current = with_runtime(|runtime| {
        if runtime.file_search_seq != seq
            || runtime.file_search_inflight.as_deref() != Some(key.as_str())
        {
            return false;
        }
        runtime.file_search_inflight = None;
        runtime.file_search_outcome = Some(FileSearchOutcome { key, hits, message });
        runtime.buddybar_visible
    });
    if current {
        refresh_buddybar_view();
    }
}

fn start_process_list(runtime: &mut Runtime) {
    runtime.kill_seq = runtime.kill_seq.wrapping_add(1);
    let seq = runtime.kill_seq;
    runtime.kill_loading = true;
    runtime.kill_processes = None;
    let spawned = std::thread::Builder::new()
        .name("buddybar-processes".into())
        .spawn(move || {
            let result = processes::list_processes();
            on_ui_thread(move || finish_process_list(seq, result));
        });
    if spawned.is_err() {
        runtime.kill_loading = false;
        runtime.buddybar_kill_error =
            crate::lang::t("Impossibile leggere i processi attivi.").into();
    }
}

fn finish_process_list(seq: u64, result: Result<Vec<crate::processes::ProcessInfo>, ()>) {
    let current = with_runtime(|runtime| {
        if runtime.kill_seq != seq || !runtime.buddybar_kill_active {
            return false;
        }
        runtime.kill_loading = false;
        match result {
            Ok(processes) => runtime.kill_processes = Some(processes),
            Err(()) => {
                runtime.buddybar_kill_error =
                    crate::lang::t("Impossibile leggere i processi attivi.").into();
            }
        }
        runtime.buddybar_visible && runtime.buddybar_kill_active
    });
    if current {
        refresh_buddybar_view();
    }
}

fn terminate_buddybar_process(process: crate::processes::ProcessInfo) {
    use crate::processes::KillFailure;
    let result = processes::kill_process(&process);
    with_runtime(|runtime| match result {
        Ok(()) => {
            if let Some(processes) = runtime.kill_processes.as_mut() {
                processes.retain(|item| item.pid != process.pid || item.started != process.started);
            }
            runtime.buddybar_kill_error.clear();
            runtime.buddybar_kill_feedback = crate::lang::tf(
                "Processo terminato: {} (PID {}).",
                &[process.name.clone(), process.pid.to_string()],
            );
        }
        Err(failure) => {
            runtime.buddybar_kill_feedback.clear();
            runtime.buddybar_kill_error = match failure {
                KillFailure::SelfProcess => {
                    crate::lang::t("Non puoi terminare ShortcutBuddy da qui.")
                }
                KillFailure::Protected => {
                    crate::lang::t("Processo di sistema protetto: non può essere terminato.")
                }
                KillFailure::NotFound => crate::lang::t("Il processo non è più in esecuzione."),
                KillFailure::AccessDenied => {
                    crate::lang::t("Permesso negato: il processo richiede privilegi superiori.")
                }
                KillFailure::Failed => crate::lang::t("Impossibile terminare il processo."),
            }
            .into();
            if failure == KillFailure::NotFound
                && let Some(processes) = runtime.kill_processes.as_mut()
            {
                processes.retain(|item| item.pid != process.pid || item.started != process.started);
            }
        }
    });
    refresh_buddybar_view();
}

fn start_ha_fetch(runtime: &mut Runtime) {
    let endpoints = ha_urls(runtime);
    let Ok(Some(token)) = runtime.history.ha_token() else {
        return;
    };
    runtime.ha_fetch_seq = runtime.ha_fetch_seq.wrapping_add(1);
    let seq = runtime.ha_fetch_seq;
    runtime.ha_fetch_inflight = true;
    let spawned = std::thread::Builder::new()
        .name("buddybar-ha".into())
        .spawn(move || {
            let result = crate::home_assistant::fetch_entities(&endpoints, &token);
            on_ui_thread(move || finish_ha_fetch(seq, result));
        });
    if spawned.is_err() {
        runtime.ha_fetch_inflight = false;
        runtime.ha_refresh_error = Some(crate::home_assistant::error_message(
            &crate::home_assistant::HaError::Network,
        ));
    }
}

fn finish_ha_fetch(
    seq: u64,
    result: Result<(Vec<crate::home_assistant::Entity>, String), crate::home_assistant::HaError>,
) {
    let refresh = with_runtime(|runtime| {
        if runtime.ha_fetch_seq != seq || !runtime.ha_fetch_inflight {
            return false;
        }
        runtime.ha_fetch_inflight = false;
        match result {
            Ok((entities, url)) => {
                let now = Instant::now();
                runtime.ha_snapshot = Some(HaSnapshot {
                    entities,
                    fetched_at: now,
                });
                runtime.ha_refresh_error = None;
                runtime.ha_auth_error = false;
                runtime.ha_preferred_url = Some((url, now));
            }
            Err(error) => {
                runtime.ha_auth_error = matches!(
                    error,
                    crate::home_assistant::HaError::Http { status: 401 | 403 }
                );
                runtime.ha_refresh_error = Some(crate::home_assistant::error_message(&error));
            }
        }
        runtime.buddybar_visible
            && crate::command::prefix_tail(
                &runtime.buddybar_query,
                &runtime.settings.buddybar_ha_prefix,
            )
            .is_some()
    });
    if refresh {
        refresh_buddybar_view();
    }
}

fn run_file_search(
    backend: crate::fs_search::SearchBackend,
    roots: &[String],
    query: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<crate::fs_search::FsHit>, String> {
    match backend {
        crate::fs_search::SearchBackend::Live => {
            Ok(crate::fs_search::search_live(roots, query, cancelled))
        }
        crate::fs_search::SearchBackend::Everything => search_everything(query, roots, cancelled),
    }
}

const EVERYTHING_IPC_IS_DB_LOADED: usize = 401;
const EVERYTHING_IPC_COPYDATAQUERYW: usize = 2;
const EVERYTHING_IPC_ITEM_FOLDER: u32 = 1;
const EVERYTHING_IPC_MATCH_PATH: u32 = 4;
const EVERYTHING_RESULT_LIMIT: u32 = 500;
const EVERYTHING_REPLY_ID: u32 = 0x5342;
const EVERYTHING_SEARCH_TIMEOUT_MS: u64 = 2_000;

thread_local! {
    static EVERYTHING_REPLY: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn everything_ipc_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_COPYDATA {
        // SAFETY: Everything sends a COPYDATASTRUCT pointer in lParam for WM_COPYDATA.
        let data = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
        if data.dwData == EVERYTHING_REPLY_ID as usize && !data.lpData.is_null() {
            // SAFETY: cbData bytes are readable for the duration of the message.
            let bytes = unsafe {
                std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize)
            };
            EVERYTHING_REPLY.with(|slot| {
                *slot.borrow_mut() = Some(bytes.to_vec());
            });
            return LRESULT(1);
        }
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn everything_ipc_window() -> Option<HWND> {
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    let class_name = windows::core::w!("ShortcutBuddyEverythingIpc");
    let class = WNDCLASSW {
        lpfnWndProc: Some(everything_ipc_window_proc),
        hInstance: HINSTANCE(instance.0),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::RegisterClassW(&class);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            class_name,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(HINSTANCE(instance.0)),
            None,
        )
    }
    .ok()?;
    Some(hwnd)
}

fn everything_query_once(
    everything: HWND,
    reply: HWND,
    search: &str,
    cancelled: &AtomicBool,
) -> Option<Vec<u8>> {
    EVERYTHING_REPLY.with(|slot| {
        *slot.borrow_mut() = None;
    });
    let wide: Vec<u16> = search.encode_utf16().chain(std::iter::once(0)).collect();
    let mut payload = Vec::with_capacity(20 + wide.len() * 2);
    payload.extend_from_slice(&(reply.0 as u32).to_le_bytes());
    payload.extend_from_slice(&EVERYTHING_REPLY_ID.to_le_bytes());
    payload.extend_from_slice(&EVERYTHING_IPC_MATCH_PATH.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&EVERYTHING_RESULT_LIMIT.to_le_bytes());
    for unit in &wide {
        payload.extend_from_slice(&unit.to_le_bytes());
    }
    let data = COPYDATASTRUCT {
        dwData: EVERYTHING_IPC_COPYDATAQUERYW,
        cbData: payload.len() as u32,
        lpData: payload.as_ptr() as *mut c_void,
    };
    let accepted = unsafe {
        SendMessageW(
            everything,
            WM_COPYDATA,
            Some(WPARAM(reply.0 as usize)),
            Some(LPARAM(&data as *const _ as isize)),
        )
    };
    if accepted.0 == 0 {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(EVERYTHING_SEARCH_TIMEOUT_MS);
    loop {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, Some(reply), 0, 0, PM_REMOVE) }.as_bool() {
            let _ = unsafe { TranslateMessage(&message) };
            unsafe { DispatchMessageW(&message) };
        }
        if let Some(bytes) = EVERYTHING_REPLY.with(|slot| slot.borrow_mut().take()) {
            return Some(bytes);
        }
        if cancelled.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wide_string_at(bytes: &[u8], offset: usize) -> Option<String> {
    if offset >= bytes.len() {
        return None;
    }
    let mut units = Vec::new();
    let mut cursor = offset;
    while cursor + 1 < bytes.len() {
        let unit = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]);
        if unit == 0 {
            break;
        }
        units.push(unit);
        cursor += 2;
    }
    Some(String::from_utf16_lossy(&units))
}

fn everything_list_hits(bytes: &[u8]) -> Vec<crate::fs_search::FsHit> {
    let dword = |offset: usize| -> Option<u32> {
        let slice = bytes.get(offset..offset + 4)?;
        Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    };
    // EVERYTHING_IPC_LISTW: seven DWORDs, then numitems ITEMW entries of three DWORDs.
    let num_items = dword(20).unwrap_or(0) as usize;
    let mut hits = Vec::new();
    for index in 0..num_items {
        let base = 28 + index * 12;
        let Some(flags) = dword(base) else { break };
        let Some(name_offset) = dword(base + 4) else {
            break;
        };
        let Some(path_offset) = dword(base + 8) else {
            break;
        };
        let name = wide_string_at(bytes, name_offset as usize).unwrap_or_default();
        let path = wide_string_at(bytes, path_offset as usize).unwrap_or_default();
        if name.is_empty() && path.is_empty() {
            continue;
        }
        let full = if path.is_empty() {
            name.clone()
        } else if path.ends_with('\\') || path.ends_with('/') {
            format!("{path}{name}")
        } else {
            format!("{path}\\{name}")
        };
        hits.push(crate::fs_search::FsHit {
            path: PathBuf::from(full),
            name,
            is_dir: flags & EVERYTHING_IPC_ITEM_FOLDER != 0,
        });
    }
    hits
}

fn search_everything_inner(
    everything: HWND,
    reply: HWND,
    query: &str,
    roots: &[String],
    cancelled: &AtomicBool,
) -> Result<Vec<crate::fs_search::FsHit>, String> {
    let tokens = crate::fs_search::tokens(query);
    let terms = tokens
        .iter()
        .map(|token| format!("\"{}\"", token.replace('"', " ")))
        .collect::<Vec<_>>()
        .join(" ");
    let mut hits = Vec::new();
    let mut queried = false;
    for root in roots {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let search = format!("path:\"{}\" {terms}", root.trim_end_matches(['\\', '/']));
        let Some(bytes) = everything_query_once(everything, reply, &search, cancelled) else {
            if cancelled.load(Ordering::Relaxed) {
                return Ok(Vec::new());
            }
            return Err(crate::lang::t("Everything non risponde.").into());
        };
        queried = true;
        hits.extend(everything_list_hits(&bytes).into_iter().filter(|hit| {
            crate::fs_search::under_roots(&hit.path.to_string_lossy(), std::slice::from_ref(root))
        }));
    }
    if !queried {
        return Err(crate::lang::t("Everything non risponde.").into());
    }
    Ok(crate::fs_search::rank(
        hits,
        query,
        crate::fs_search::MAX_RESULTS,
    ))
}

fn search_everything(
    query: &str,
    roots: &[String],
    cancelled: &AtomicBool,
) -> Result<Vec<crate::fs_search::FsHit>, String> {
    if crate::fs_search::tokens(query).is_empty() || roots.is_empty() {
        return Ok(Vec::new());
    }
    let Ok(everything) =
        (unsafe { FindWindowW(windows::core::w!("EVERYTHING_TASKBAR_NOTIFICATION"), None) })
    else {
        return Err(crate::lang::t("Everything non è installato o non è in esecuzione.").into());
    };
    let loaded = unsafe {
        SendMessageW(
            everything,
            WM_USER,
            Some(WPARAM(EVERYTHING_IPC_IS_DB_LOADED)),
            Some(LPARAM(0)),
        )
    };
    if loaded.0 == 0 {
        return Err(crate::lang::t("Everything non è pronto. Riprova tra poco.").into());
    }
    let Some(reply) = everything_ipc_window() else {
        return Err(crate::lang::t("Everything non risponde.").into());
    };
    let result = search_everything_inner(everything, reply, query, roots, cancelled);
    let _ = unsafe { DestroyWindow(reply) };
    result
}

fn builtin_expansion(runtime: &Runtime, name: &str) -> Option<String> {
    let time = unsafe { GetLocalTime() };
    text_expansion::expand_builtin(
        name,
        LocalDateTime {
            year: time.wYear,
            month: time.wMonth,
            day: time.wDay,
            weekday: time.wDayOfWeek,
            hour: time.wHour,
            minute: time.wMinute,
        },
        &runtime.settings.expansion_date_format,
        &runtime.settings.expansion_time_format,
    )
}

fn buddybar_shell_view(runtime: &Runtime, message: &str) -> BuddybarShellView {
    use crate::lang::t;
    let wsl = runtime.settings.buddybar_shell_terminal == ShellTerminal::Wsl;
    let wsl_unavailable = "Impossibile avviare WSL. Verifica che WSL sia installato.";
    let mut view = BuddybarShellView {
        message: if runtime.buddybar_shell_launch_failed {
            if wsl {
                t(wsl_unavailable)
            } else {
                t("Impossibile aprire il terminale.")
            }
        } else {
            message
        }
        .into(),
        feedback: runtime.ha_feedback.clone(),
        ..Default::default()
    };
    if let Some(pending) = &runtime.buddybar_pending_script {
        view.consent_name = pending.name.clone();
        view.consent_folders = pending.folders.clone();
        view.consent_error = pending.folder_error.clone();
        view.consent_powershell = pending.language == ScriptLanguage::PowerShell;
    }
    if let Some(pending) = &runtime.buddybar_snippet_pick {
        let matches = runtime.cache.filter_snippets(&pending.query);
        view.snippet_pick_open = true;
        view.snippet_pick_query = pending.query.clone();
        view.snippet_pick_selected = pending.selected.min(matches.len().saturating_sub(1)) as i32;
        view.snippet_pick_rows = matches
            .into_iter()
            .filter_map(|index| runtime.cache.snippet(index))
            .map(|snippet| SnippetPickRowView {
                title: snippet.title.clone(),
                detail: snippet
                    .tags
                    .iter()
                    .map(|tag| format!("#{}", tag.name))
                    .collect::<Vec<_>>()
                    .join(" "),
            })
            .collect();
    }
    if let Some(dialog) = &runtime.buddybar_dialog {
        view.dialog_open = true;
        view.dialog_kind = dialog.request.kind.code();
        view.dialog_prompt = dialog.request.prompt.clone();
        view.dialog_input = dialog.request.input.clone();
        view.dialog_options = dialog.request.options.clone();
        view.dialog_selected = dialog
            .selected
            .min(dialog.request.options.len().saturating_sub(1))
            as i32;
    }
    match &runtime.buddybar_inline_shell {
        Some(InlineShell::Running(_)) => {
            view.status = t("In esecuzione…").into();
            view.running = true;
        }
        Some(InlineShell::Finished(Ok(output))) => {
            view.status = output.exit_code.map_or_else(
                || t("Tempo limite raggiunto").into(),
                |code| crate::lang::tf("Codice di uscita: {}", &[code.to_string()]),
            );
            view.error = output.exit_code != Some(0);
            view.output = if output.text.is_empty() {
                t("Nessun output.").into()
            } else {
                output.text.clone()
            };
            if output.truncated {
                view.output.push_str("\n\n");
                view.output.push_str(t("Output troncato."));
            }
        }
        Some(InlineShell::Finished(Err(()))) => {
            view.status = if wsl {
                t(wsl_unavailable)
            } else {
                t("Impossibile eseguire il comando.")
            }
            .into();
            view.error = true;
        }
        None => {}
    }
    view
}

fn validate_snippet_query(query: Option<&str>) -> Result<String, String> {
    match query {
        None => Ok(String::new()),
        Some(query) if query.chars().count() <= 200 && !query.chars().any(char::is_control) => {
            Ok(query.to_owned())
        }
        Some(_) => Err("Invalid snippet search query.".into()),
    }
}

fn picked_snippet_content(cache: &HistoryCache, query: &str, selected: usize) -> Option<String> {
    cache
        .filter_snippets(query)
        .get(selected)
        .and_then(|index| cache.snippet(*index))
        .map(|snippet| snippet.content.clone())
}

fn cancel_script_interaction() {
    let updated = with_runtime(|runtime| {
        let had_interaction = runtime.buddybar_snippet_pick.take().is_some()
            | runtime.buddybar_dialog.take().is_some();
        if !had_interaction {
            return false;
        }
        if let Some(InlineShell::Running(cancelled)) = runtime.buddybar_inline_shell.take() {
            cancelled.store(true, Ordering::Relaxed);
            runtime.buddybar_running_script_id = None;
            runtime.buddybar_inline_shell = Some(InlineShell::Finished(Ok(shell::Output {
                text: crate::lang::t("Esecuzione annullata.").into(),
                exit_code: Some(1),
                truncated: false,
            })));
        }
        true
    });
    if updated {
        refresh_buddybar_view();
    }
}

fn accept_snippet_pick(index: i32) {
    let accepted = with_runtime(|runtime| {
        let content = {
            let pick = runtime.buddybar_snippet_pick.as_ref()?;
            let selected = usize::try_from(index).ok()?;
            picked_snippet_content(&runtime.cache, &pick.query, selected)?
        };
        let pick = runtime.buddybar_snippet_pick.take()?;
        Some((pick.respond, content))
    });
    if let Some((respond, content)) = accepted {
        let _ = respond.send(Ok(Some(content)));
        refresh_buddybar_view();
    }
}

fn move_snippet_pick(delta: i32) {
    with_runtime(|runtime| {
        let Some((current, count)) = runtime.buddybar_snippet_pick.as_ref().map(|pick| {
            (
                pick.selected,
                runtime.cache.filter_snippets(&pick.query).len(),
            )
        }) else {
            return;
        };
        if count == 0 {
            return;
        }
        if let Some(pick) = runtime.buddybar_snippet_pick.as_mut() {
            pick.selected = if delta < 0 {
                current.min(count - 1).saturating_sub(1)
            } else {
                (current + 1).min(count - 1)
            };
        }
    });
    refresh_buddybar_view();
}

fn update_dialog_input(text: &str) {
    with_runtime(|runtime| {
        if let Some(dialog) = runtime.buddybar_dialog.as_mut() {
            dialog.request.input = text.to_owned();
        }
    });
}

fn select_dialog_option(index: i32) {
    let changed = with_runtime(|runtime| {
        let Some(dialog) = runtime.buddybar_dialog.as_mut() else {
            return false;
        };
        if dialog.request.kind != script_dialogs::DialogKind::Choice {
            return false;
        }
        let Ok(index) = usize::try_from(index) else {
            return false;
        };
        if index >= dialog.request.options.len() || index == dialog.selected {
            return false;
        }
        dialog.selected = index;
        true
    });
    if changed {
        refresh_buddybar_view();
    }
}

fn move_dialog_selection(delta: i32) {
    let changed = with_runtime(|runtime| {
        let Some(dialog) = runtime.buddybar_dialog.as_mut() else {
            return false;
        };
        if dialog.request.kind != script_dialogs::DialogKind::Choice
            || dialog.request.options.is_empty()
        {
            return false;
        }
        let last = dialog.request.options.len() - 1;
        let selected = if delta < 0 {
            dialog.selected.min(last).saturating_sub(1)
        } else {
            (dialog.selected + 1).min(last)
        };
        if selected == dialog.selected {
            return false;
        }
        dialog.selected = selected;
        true
    });
    if changed {
        refresh_buddybar_view();
    }
}

fn accept_dialog(index: i32, text: &str) {
    let finished = with_runtime(|runtime| {
        let dialog = runtime.buddybar_dialog.take()?;
        let result = match dialog.request.kind {
            script_dialogs::DialogKind::Message => Ok(None),
            script_dialogs::DialogKind::Confirm => dialog.request.confirm_response(true),
            script_dialogs::DialogKind::Text | script_dialogs::DialogKind::Password => {
                dialog.request.text_response(text)
            }
            script_dialogs::DialogKind::Choice => usize::try_from(index)
                .map_err(|_| "Invalid choice.".to_owned())
                .and_then(|index| dialog.request.choice_response(index)),
        };
        Some((dialog.respond, result))
    });
    if let Some((respond, result)) = finished {
        let _ = respond.send(result);
        refresh_buddybar_view();
    }
}

fn answer_confirm_dialog(yes: bool) {
    let finished = with_runtime(|runtime| {
        if runtime
            .buddybar_dialog
            .as_ref()
            .is_none_or(|dialog| dialog.request.kind != script_dialogs::DialogKind::Confirm)
        {
            return None;
        }
        let dialog = runtime.buddybar_dialog.take()?;
        Some((dialog.respond, dialog.request.confirm_response(yes)))
    });
    if let Some((respond, result)) = finished {
        let _ = respond.send(result);
        refresh_buddybar_view();
    }
}

fn await_host_response(
    token: &AtomicBool,
    receiver: &mpsc::Receiver<Result<Option<String>, String>>,
) -> Result<Option<String>, String> {
    loop {
        if token.load(Ordering::Relaxed) {
            return Err("Script cancelled.".into());
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("Buddybar is unavailable.".into());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn schedule_host_interaction(
    ui_token: Arc<AtomicBool>,
    sender: mpsc::Sender<Result<Option<String>, String>>,
    setup: impl FnOnce(&mut Runtime, mpsc::Sender<Result<Option<String>, String>>) -> Result<(), String>
    + Send
    + 'static,
) -> Result<(), String> {
    let sender_error = sender.clone();
    slint::invoke_from_event_loop(move || {
        if ui_token.load(Ordering::Relaxed) {
            let _ = sender_error.send(Err("Script cancelled.".into()));
            return;
        }
        let result = with_runtime(|runtime| setup(runtime, sender));
        if let Err(error) = result {
            let _ = sender_error.send(Err(error));
        } else {
            refresh_buddybar_view();
        }
    })
    .map_err(|_| "Buddybar is unavailable.".to_owned())
}

fn buddybar_shell_row(
    terminal: ShellTerminal,
    command: Option<&str>,
    inline: bool,
) -> BuddybarRowView {
    let name = match terminal {
        ShellTerminal::PowerShell => "PowerShell",
        ShellTerminal::Cmd => "CMD",
        ShellTerminal::Wsl => crate::lang::t("WSL · distribuzione predefinita"),
    };
    let title = match (inline, command.is_some()) {
        (true, _) => "Esegui nella Buddybar · {}",
        (false, true) => "Esegui nel terminale · {}",
        (false, false) => "Apri {}",
    };
    BuddybarRowView {
        title: crate::lang::tf(title, &[name.into()]),
        detail: command
            .unwrap_or_else(|| crate::lang::t("Apri il terminale senza eseguire un comando."))
            .into(),
        target: 0,
        kind: 4,
        section: crate::lang::t("MODULO SHELL").into(),
        section_start: true,
        icon: None,
        glyph: ">_".into(),
    }
}

fn handle_buddybar_action(action: i32, index: i32, text: slint::SharedString) {
    match action {
        0 => close_buddybar(),
        5 => {
            let pending = with_runtime(|runtime| {
                let mut pending = runtime.buddybar_pending_script.take()?;
                if !text.is_empty() && !add_pending_script_folder(&mut pending, text.as_str()) {
                    runtime.buddybar_pending_script = Some(pending);
                    return None;
                }
                let current = runtime
                    .history
                    .buddybar_scripts()
                    .ok()?
                    .into_iter()
                    .find(|script| script.id == pending.id)?;
                if current.source != pending.source || current.language != pending.language {
                    return None;
                }
                if runtime
                    .history
                    .approve_script(pending.id, &pending.folders)
                    .ok()?
                {
                    Some(pending)
                } else {
                    None
                }
            });
            if let Some(pending) = pending {
                start_buddybar_script(pending.id, pending.args);
            } else {
                refresh_buddybar_view();
            }
        }
        6 => {
            with_runtime(|runtime| runtime.buddybar_pending_script = None);
            refresh_buddybar_view();
        }
        7 => {
            with_runtime(|runtime| {
                let Some(pending) = runtime.buddybar_pending_script.as_mut() else {
                    return;
                };
                add_pending_script_folder(pending, text.as_str());
            });
            refresh_buddybar_view();
        }
        8 => {
            with_runtime(|runtime| {
                if let Some(pending) = runtime.buddybar_pending_script.as_mut()
                    && index >= 0
                    && (index as usize) < pending.folders.len()
                {
                    pending.folders.remove(index as usize);
                }
            });
            refresh_buddybar_view();
        }
        10 => {
            with_runtime(|runtime| {
                if let Some(pick) = runtime.buddybar_snippet_pick.as_mut() {
                    pick.query = text.to_string();
                    pick.selected = 0;
                }
            });
            refresh_buddybar_view();
        }
        11 => cancel_script_interaction(),
        12 => accept_snippet_pick(index),
        13 => move_snippet_pick(-1),
        14 => move_snippet_pick(1),
        20 => update_dialog_input(text.as_str()),
        21 => select_dialog_option(index),
        22 => accept_dialog(index, text.as_str()),
        23 => cancel_script_interaction(),
        24 => move_dialog_selection(index),
        25 => answer_confirm_dialog(false),
        1 => {
            with_runtime(|runtime| {
                runtime.buddybar_query = text.to_string();
                runtime.ha_feedback.clear();
                runtime.buddybar_kill_feedback.clear();
                runtime.buddybar_kill_error.clear();
                runtime.buddybar_selected = 0;
                runtime.buddybar_shell_launch_failed = false;
                runtime.buddybar_web_search_failed = false;
                runtime.buddybar_file_open_failed = false;
                cancel_file_search(runtime);
                runtime.file_search_outcome = None;
                cancel_inline_shell(runtime);
            });
            refresh_buddybar_view();
        }
        2 => execute_buddybar_selection(index),
        3 | 4 => {
            with_runtime(|runtime| {
                let count = runtime.buddybar_targets.len();
                if count > 0 {
                    runtime.buddybar_selected = if action == 3 {
                        runtime.buddybar_selected.saturating_sub(1)
                    } else {
                        (runtime.buddybar_selected + 1).min(count - 1)
                    };
                }
            });
            refresh_buddybar_view();
        }
        _ => {}
    }
}

fn installed_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    for variable in ["APPDATA", "PROGRAMDATA"] {
        if let Some(root) = std::env::var_os(variable) {
            collect_start_menu_apps(
                &PathBuf::from(root).join("Microsoft\\Windows\\Start Menu\\Programs"),
                0,
                &mut apps,
            );
        }
    }

    if let Ok(output) = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); Get-StartApps | Select-Object Name, AppID | ConvertTo-Json -Compress",
        ])
        .output()
        && output.status.success()
        && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&output.stdout)
    {
        let rows = value.as_array().cloned().unwrap_or_else(|| vec![value]);
        for row in rows {
            let Some(name) = row["Name"].as_str().map(str::trim) else {
                continue;
            };
            let Some(app_id) = row["AppID"].as_str().map(str::trim) else {
                continue;
            };
            if name.is_empty()
                || app_id.is_empty()
                || name.chars().any(char::is_control)
                || app_id.chars().any(char::is_control)
            {
                continue;
            }
            let launch = format!("shell:AppsFolder\\{app_id}");
            apps.push(InstalledApp {
                name: name.to_owned(),
                launch,
                source: "Microsoft Store".into(),
                icon: None,
            });
        }
    }

    apps.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.launch.cmp(&right.launch))
    });
    apps.dedup_by(|left, right| {
        left.name.eq_ignore_ascii_case(&right.name) && left.launch == right.launch
    });
    apps
}

fn collect_start_menu_apps(directory: &Path, depth: u8, apps: &mut Vec<InstalledApp>) {
    if depth > 10 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_start_menu_apps(&path, depth + 1, apps);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
        {
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.is_empty() || name.chars().any(char::is_control) {
                continue;
            }
            apps.push(InstalledApp {
                name: name.to_owned(),
                launch: path.to_string_lossy().into_owned(),
                source: "Menu Start".into(),
                icon: None,
            });
        }
    }
}

fn load_app_icons(apps: &mut [InstalledApp]) {
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let owned = init.is_ok();
    for app in apps {
        if app.icon.is_none() {
            app.icon = shell_icon(&app.launch);
        }
    }
    if owned {
        unsafe { CoUninitialize() };
    }
}

fn shell_icon(path: &str) -> Option<(Vec<u8>, u32, u32)> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut info = SHFILEINFOW::default();
    let result = unsafe {
        SHGetFileInfoW(
            windows::core::PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        )
    };
    if result == 0 || info.hIcon.0.is_null() {
        return None;
    }
    let icon = icon_to_rgba(info.hIcon);
    let _ = unsafe { DestroyIcon(info.hIcon) };
    icon
}

fn execute_buddybar_selection(index: i32) {
    let target = with_runtime(|runtime| {
        if !runtime.buddybar_visible {
            return None;
        }
        usize::try_from(index)
            .ok()
            .and_then(|index| runtime.buddybar_targets.get(index).cloned())
    });
    match target {
        Some(BuddybarTarget::CompleteReference(query)) => {
            with_runtime(|runtime| {
                runtime.buddybar_query = query;
                runtime.buddybar_selected = 0;
                runtime.buddybar_shell_launch_failed = false;
                runtime.buddybar_web_search_failed = false;
                runtime.buddybar_file_open_failed = false;
                cancel_file_search(runtime);
                runtime.file_search_outcome = None;
                cancel_inline_shell(runtime);
            });
            refresh_buddybar_view();
            ui::move_buddybar_cursor_to_end();
        }
        Some(BuddybarTarget::Catalog) => {
            close_buddybar();
            open_catalog_editor();
        }
        Some(BuddybarTarget::History) => {
            close_buddybar();
            open_history();
        }
        Some(BuddybarTarget::SnippetSearch) => {
            close_buddybar();
            open_history();
            handle_history_action(1, 1, "".into(), "".into(), "".into());
        }
        Some(BuddybarTarget::Settings) => {
            close_buddybar();
            open_settings();
        }
        Some(BuddybarTarget::Clipboard(id)) => {
            let entry = with_runtime(|runtime| {
                runtime
                    .cache
                    .filter_entries(&runtime.buddybar_query)
                    .into_iter()
                    .filter_map(|index| runtime.cache.entry(index))
                    .find(|entry| entry.id == id)
                    .cloned()
            });
            let Some(entry) = entry else { return };
            let result = if let Some(image) = entry.image {
                with_runtime(|runtime| runtime.history.image_png(id).ok().flatten())
                    .ok_or(())
                    .and_then(|png| app_clipboard_write_image(&png, image.width, image.height))
            } else {
                app_clipboard_write(&entry.text)
            };
            if result.is_err() {
                eprintln!("[buddybar] could not restore selected clipboard item");
                return;
            }
            if with_runtime(|runtime| runtime.settings.buddybar_close_after_execution()) {
                close_buddybar();
            }
        }
        Some(BuddybarTarget::Snippet(id)) => {
            let snippet = with_runtime(|runtime| {
                runtime
                    .cache
                    .filter_snippets(&runtime.buddybar_query)
                    .into_iter()
                    .filter_map(|index| runtime.cache.snippet(index))
                    .find(|snippet| snippet.id == id)
                    .map(|snippet| snippet.content.clone())
            });
            let Some(snippet) = snippet else { return };
            paste_buddybar_text(&snippet);
        }
        Some(BuddybarTarget::ExpansionBuiltin(name)) => {
            if let Some(text) = with_runtime(|runtime| builtin_expansion(runtime, name)) {
                paste_buddybar_text(&text);
            }
        }
        Some(BuddybarTarget::Expansion(id)) => {
            let text = with_runtime(|runtime| {
                runtime
                    .history
                    .text_expansions()
                    .ok()?
                    .into_iter()
                    .find(|item| item.id == id)
                    .map(|item| item.content)
            });
            if let Some(text) = text {
                paste_buddybar_text(&text);
            }
        }
        Some(BuddybarTarget::Application(launch)) => {
            if app_open_uri(&launch).is_err() {
                eprintln!("[buddybar] could not launch selected application");
            } else if with_runtime(|runtime| runtime.settings.buddybar_close_after_execution()) {
                close_buddybar();
            }
        }
        Some(BuddybarTarget::Shell(command)) => {
            let (enabled, terminal, close) = with_runtime(|runtime| {
                (
                    runtime.settings.buddybar_shell_enabled,
                    runtime.settings.buddybar_shell_terminal,
                    runtime.settings.buddybar_close_after_execution(),
                )
            });
            if enabled {
                let failed = launch_buddybar_shell(terminal, command.as_deref()).is_err();
                if !failed && close {
                    close_buddybar();
                } else {
                    with_runtime(|runtime| runtime.buddybar_shell_launch_failed = failed);
                    refresh_buddybar_view();
                }
            }
        }
        Some(BuddybarTarget::InlineShell(command)) => start_inline_shell(command),
        Some(BuddybarTarget::Ask(provider, question)) => start_ai_ask(provider, question),
        Some(BuddybarTarget::HaAction { entity_id, verb }) => start_ha_action(entity_id, verb),
        Some(BuddybarTarget::HaDetail(entity_id)) => show_ha_detail(&entity_id),
        Some(BuddybarTarget::WebSearch(engine, query)) => open_web_search(engine, query),
        Some(BuddybarTarget::File(path, _is_dir)) => {
            let target = path.to_string_lossy().into_owned();
            if app_open_uri(&target).is_err() {
                with_runtime(|runtime| runtime.buddybar_file_open_failed = true);
                refresh_buddybar_view();
            } else if with_runtime(|runtime| runtime.settings.buddybar_close_after_execution()) {
                close_buddybar();
            }
        }
        Some(BuddybarTarget::Kill(process)) => terminate_buddybar_process(process),
        Some(BuddybarTarget::Script(id, args)) => start_buddybar_script(id, args),
        None => {}
    }
}

fn paste_buddybar_text(text: &str) {
    let (destination, close) = with_runtime(|runtime| {
        (
            runtime.history_destination,
            runtime.settings.buddybar_close_after_execution(),
        )
    });
    let Some(destination) = destination.filter(|window| app_window_exists(*window)) else {
        close_buddybar();
        return;
    };
    let foreground_matches = if app_is_virtual() {
        app_foreground() == Some(destination)
    } else {
        app_foreground() == ui::buddybar_hwnd().map(WindowId)
    };
    if !foreground_matches {
        close_buddybar();
        return;
    }
    if app_clipboard_write(text).is_err() {
        eprintln!("[buddybar] could not prepare selected text");
        return;
    }
    if close {
        close_buddybar();
    }
    app_set_foreground(destination);
    with_runtime(|runtime| {
        runtime.pending_history_paste =
            Some((destination, Instant::now() + Duration::from_secs(1)));
    });
    schedule_history_paste();
}

fn launch_buddybar_shell(terminal: ShellTerminal, command: Option<&str>) -> std::io::Result<()> {
    #[cfg(debug_assertions)]
    if let Some(result) = with_runtime(|runtime| {
        let debug = runtime.debug.as_mut()?;
        Some(if debug.shell_unavailable {
            Err(std::io::ErrorKind::NotFound.into())
        } else {
            debug
                .shell_launches
                .push((terminal.as_str(), command.map(str::to_owned)));
            Ok(())
        })
    }) {
        return result;
    }
    shell::open_terminal(terminal, command)
}

fn start_inline_shell(command: String) {
    let Some((terminal, cancelled)) = with_runtime(|runtime| {
        if !runtime.settings.buddybar_shell_enabled
            || matches!(runtime.buddybar_inline_shell, Some(InlineShell::Running(_)))
        {
            return None;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        runtime.buddybar_inline_shell = Some(InlineShell::Running(cancelled.clone()));
        runtime.buddybar_running_script_id = None;
        Some((runtime.settings.buddybar_shell_terminal, cancelled))
    }) else {
        return;
    };
    #[cfg(debug_assertions)]
    if let Some(result) = with_runtime(|runtime| {
        runtime
            .debug
            .as_mut()
            .map(|debug| debug.inline_shell(terminal, &command))
    }) {
        finish_inline_shell(&cancelled, result);
        return;
    }
    refresh_buddybar_view();
    let worker_token = cancelled.clone();
    if std::thread::Builder::new()
        .name("buddybar-shell".into())
        .spawn(move || {
            let result = shell::run_inline(terminal, &command, &worker_token).map_err(|_| ());
            on_ui_thread(move || finish_inline_shell(&worker_token, result));
        })
        .is_err()
    {
        finish_inline_shell(&cancelled, Err(()));
    }
}

fn start_ai_ask(provider: crate::ai::AiProvider, question: String) {
    let question = question.trim().to_owned();
    if question.is_empty() {
        return;
    }
    let (model, api_key, session) = with_runtime(|runtime| {
        if let Some(previous) = runtime.ai_request.take() {
            previous.store(true, Ordering::Relaxed);
        }
        let model = ai_model_for(&runtime.settings, provider).trim().to_owned();
        let api_key = runtime.history.ai_api_key(provider);
        let session = if provider == crate::ai::AiProvider::OpenCodeGo {
            Some(runtime.history.ai_opencode_session())
        } else {
            None
        };
        (model, api_key, session)
    });
    let api_key = match api_key {
        Ok(Some(key)) => key,
        Ok(None) => {
            close_buddybar();
            open_notification_viewer(
                crate::ai::error_title(),
                &crate::lang::tf(
                    "Inserisci la chiave API {} in Impostazioni → Buddybar → Azioni disponibili.",
                    &[provider.label().to_owned()],
                ),
            );
            return;
        }
        Err(_) => {
            close_buddybar();
            open_notification_viewer(
                crate::ai::error_title(),
                crate::lang::t("Impossibile leggere la chiave API."),
            );
            return;
        }
    };
    if model.is_empty() {
        close_buddybar();
        open_notification_viewer(
            crate::ai::error_title(),
            crate::lang::t(
                "Configura il modello AI in Impostazioni → Buddybar → Azioni disponibili.",
            ),
        );
        return;
    }
    let session = match session {
        Some(Ok(session)) => Some(session),
        Some(Err(_)) => {
            close_buddybar();
            open_notification_viewer(
                crate::ai::error_title(),
                crate::lang::t("Impossibile preparare la sessione OpenCode Go."),
            );
            return;
        }
        None => None,
    };
    let token = Arc::new(AtomicBool::new(false));
    with_runtime(|runtime| runtime.ai_request = Some(token.clone()));
    #[cfg(debug_assertions)]
    let simulated = with_runtime(|runtime| {
        if let Some(debug) = runtime.debug.as_mut() {
            debug.ai_requests.push(debug::AiRequestLog {
                provider: provider.as_str().to_owned(),
                model: model.clone(),
                question: question.clone(),
                token: token.clone(),
            });
            true
        } else {
            false
        }
    });
    #[cfg(not(debug_assertions))]
    let simulated = false;
    close_buddybar();
    let _ = show_script_notification(&crate::ai::thinking_text());
    if simulated {
        return;
    }
    let worker_token = token.clone();
    let spawn = std::thread::Builder::new()
        .name("buddybar-ai".into())
        .spawn(move || {
            let result = crate::ai::ask(provider, &api_key, &model, session.as_deref(), &question)
                .map_err(|error| crate::ai::error_message(&error));
            if worker_token.load(Ordering::Relaxed) {
                return;
            }
            let finish_token = worker_token.clone();
            let _ = slint::invoke_from_event_loop(move || {
                finish_ai_ask(finish_token, result);
            });
        });
    if spawn.is_err() {
        finish_ai_ask(
            token,
            Err(crate::lang::t("Impossibile avviare la richiesta AI.").to_owned()),
        );
    }
}

fn finish_ai_ask(token: Arc<AtomicBool>, result: Result<crate::ai::AiAnswer, String>) -> bool {
    let current = with_runtime(|runtime| {
        if token.load(Ordering::Relaxed)
            || !runtime
                .ai_request
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &token))
        {
            return false;
        }
        runtime.ai_request = None;
        true
    });
    if !current {
        return false;
    }
    hide_script_notification_if_text(&crate::ai::thinking_text());
    match result {
        Ok(answer) => {
            let title = answer.title.trim();
            let heading = if title.is_empty() {
                crate::ai::fallback_title()
            } else {
                title
            };
            open_notification_viewer(heading, answer.answer.trim());
        }
        Err(message) => open_notification_viewer(crate::ai::error_title(), message.trim()),
    }
    true
}

fn show_ha_detail(entity_id: &str) {
    let entity = with_runtime(|runtime| {
        runtime.ha_snapshot.as_ref().and_then(|snapshot| {
            snapshot
                .entities
                .iter()
                .find(|entity| entity.entity_id == entity_id)
                .cloned()
        })
    });
    if let Some(entity) = entity {
        close_buddybar();
        open_notification_viewer(&entity.name, &crate::home_assistant::entity_detail(&entity));
    }
}

fn finish_ha_action(
    result: Result<(Vec<crate::home_assistant::Entity>, String), crate::home_assistant::HaError>,
) {
    match result {
        Ok((states, url)) => {
            let refresh = with_runtime(|runtime| {
                if !url.is_empty() {
                    runtime.ha_preferred_url = Some((url, Instant::now()));
                }
                if let Some(snapshot) = runtime.ha_snapshot.as_mut() {
                    if !states.is_empty() {
                        crate::home_assistant::merge_states(&mut snapshot.entities, &states);
                    }
                    // Home Assistant usually returns an empty array for service calls:
                    // mark the snapshot stale so the next view fetches fresh states.
                    snapshot.fetched_at = Instant::now()
                        .checked_sub(HA_SNAPSHOT_TTL)
                        .unwrap_or_else(Instant::now);
                }
                cancel_ha_fetch(runtime);
                runtime.ha_last_attempt = None;
                runtime.ha_auth_error = false;
                runtime.ha_refresh_error = None;
                let refresh = runtime.buddybar_visible
                    && crate::command::prefix_tail(
                        &runtime.buddybar_query,
                        &runtime.settings.buddybar_ha_prefix,
                    )
                    .is_some();
                if refresh {
                    runtime.ha_feedback = crate::lang::t("Comando inviato").to_owned();
                }
                refresh
            });
            if refresh {
                refresh_buddybar_view();
            }
        }
        Err(error) => {
            with_runtime(|runtime| runtime.ha_feedback.clear());
            let message = crate::home_assistant::error_message(&error);
            open_notification_viewer(crate::home_assistant::error_title(), &message);
        }
    }
}

#[cfg(debug_assertions)]
fn simulate_ha_action(
    call: &crate::home_assistant::ServiceCall,
) -> Option<Result<(Vec<crate::home_assistant::Entity>, String), crate::home_assistant::HaError>> {
    with_runtime(|runtime| {
        let debug = runtime.debug.as_mut()?;
        if debug.ha_network_fail {
            Some(Err(crate::home_assistant::HaError::Network))
        } else {
            debug.ha_actions.push(debug::HaActionLog {
                entity_id: call.entity_id.clone(),
                service: call.path.clone(),
            });
            Some(Ok((Vec::new(), String::new())))
        }
    })
}

fn start_ha_action(entity_id: String, verb: crate::home_assistant::ActionVerb) {
    let Some(call) = crate::home_assistant::service_call(&entity_id, verb) else {
        return;
    };
    let (enabled, keep_open, endpoints, token) = with_runtime(|runtime| {
        if !runtime.settings.buddybar_ha_enabled {
            return (false, false, Vec::new(), Ok(None));
        }
        let mut recent = runtime.settings.buddybar_ha_recent.clone();
        let previous = recent.clone();
        crate::home_assistant::record_recent(&mut recent, &entity_id);
        if recent != previous {
            let json = crate::home_assistant::recent_to_json(&recent);
            let mut candidate = runtime.settings.clone();
            candidate.buddybar_ha_recent = recent;
            save_settings_candidate(runtime, candidate, settings::BUDDYBAR_HA_RECENT_KEY, &json);
        }
        (
            true,
            runtime.settings.buddybar_ha_keep_open,
            ha_urls(runtime),
            runtime.history.ha_token(),
        )
    });
    if !enabled {
        return;
    }
    let token = match token {
        Ok(Some(token)) => token,
        Ok(None) => {
            close_buddybar();
            open_notification_viewer(
                crate::home_assistant::error_title(),
                crate::lang::t(
                    "Inserisci il token di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
                ),
            );
            return;
        }
        Err(_) => {
            close_buddybar();
            open_notification_viewer(
                crate::home_assistant::error_title(),
                crate::lang::t("Impossibile leggere il token di Home Assistant."),
            );
            return;
        }
    };
    if endpoints.is_empty() {
        close_buddybar();
        open_notification_viewer(
            crate::home_assistant::error_title(),
            crate::lang::t(
                "Inserisci un URL di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
            ),
        );
        return;
    }
    if !keep_open {
        close_buddybar();
    }
    #[cfg(debug_assertions)]
    if let Some(result) = simulate_ha_action(&call) {
        finish_ha_action(result);
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("buddybar-ha-action".into())
        .spawn(move || {
            let result = crate::home_assistant::call_service(&endpoints, &token, &call);
            on_ui_thread(move || finish_ha_action(result));
        });
    if spawned.is_err() {
        finish_ha_action(Err(crate::home_assistant::HaError::Network));
    }
}

fn start_buddybar_script(id: i64, args: Vec<String>) {
    let Some((name, source, api_approved, language, folders, token)) = with_runtime(|runtime| {
        if !runtime.settings.buddybar_scripts_enabled
            || matches!(runtime.buddybar_inline_shell, Some(InlineShell::Running(_)))
        {
            return None;
        }
        let script = runtime
            .history
            .buddybar_scripts()
            .ok()?
            .into_iter()
            .find(|script| script.id == id)?;
        if !script.approved {
            runtime.buddybar_pending_script = Some(PendingScriptConsent {
                id,
                name: script.name,
                source: script.source,
                language: script.language,
                args: args.clone(),
                folders: Vec::new(),
                folder_error: String::new(),
            });
            return None;
        }
        let token = Arc::new(AtomicBool::new(false));
        runtime.buddybar_inline_shell = Some(InlineShell::Running(token.clone()));
        runtime.buddybar_running_script_id = Some(id);
        Some((
            script.name,
            script.source,
            script.api_approved,
            script.language,
            script.folders,
            token,
        ))
    }) else {
        refresh_buddybar_view();
        return;
    };

    #[cfg(debug_assertions)]
    if let Some(output) = with_runtime(|runtime| {
        runtime
            .debug
            .as_mut()
            .map(|debug| debug.run_script(name.clone(), args.clone()))
    }) {
        if source.contains("buddy.background") {
            with_runtime(|runtime| {
                runtime.background_jobs.push(BackgroundJob {
                    name: name.clone(),
                    label: "debug job".into(),
                    cancel: token.clone(),
                });
                runtime.buddybar_inline_shell = None;
                runtime.buddybar_running_script_id = None;
            });
            if with_runtime(|runtime| runtime.buddybar_visible) {
                close_buddybar();
            }
            let display = "debug job".to_owned();
            let summary = crate::lang::tf(
                "Script {} in esecuzione in background.",
                std::slice::from_ref(&display),
            );
            let heading = crate::lang::tf("Script {}", std::slice::from_ref(&display));
            let body = crate::lang::t(
                "Il lavoro continua anche chiudendo Buddybar. Premi Annulla per interromperlo.",
            )
            .to_owned();
            let _ = show_background_progress_notification(&summary, &heading, &body, token.clone());
            refresh_buddybar_view();
            return;
        }
        finish_inline_shell(&token, Ok(output));
        return;
    }

    refresh_buddybar_view();
    let worker_token = token.clone();
    let script_name = name;
    if std::thread::Builder::new()
        .name("buddybar-script".into())
        .spawn(move || {
            let host_token = worker_token.clone();
            let result = Ok(
                match buddybar_script::invoke_worker(
                    &source,
                    &args,
                    &worker_token,
                    api_approved,
                    language.as_str(),
                    move |operation, data| {
                        if host_token.load(Ordering::Relaxed) {
                            return Err("Script cancelled.".into());
                        }
                        if !api_approved {
                            return Err("Authorize this script's Buddybar APIs before using them."
                                .into());
                        }
                        if operation == "background" {
                            let label = data.unwrap_or("").trim();
                            if label.chars().count() > 80
                                || label.chars().any(char::is_control)
                            {
                                return Err("Invalid background label.".into());
                            }
                            let label = label.to_owned();
                            let started = with_runtime(|runtime| -> Result<bool, String> {
                                if runtime
                                    .background_jobs
                                    .iter()
                                    .any(|job| Arc::ptr_eq(&job.cancel, &host_token))
                                {
                                    return Ok(false);
                                }
                                if runtime.background_jobs.len() >= BACKGROUND_JOB_LIMIT {
                                    return Err(crate::lang::t(
                                        "Troppi script in esecuzione in background.",
                                    )
                                    .to_owned());
                                }
                                runtime.background_jobs.push(BackgroundJob {
                                    name: script_name.clone(),
                                    label: label.clone(),
                                    cancel: host_token.clone(),
                                });
                                runtime.buddybar_inline_shell = None;
                                runtime.buddybar_running_script_id = None;
                                Ok(true)
                            })?;
                            if started {
                                let cancel_job = host_token.clone();
                                let display = if label.is_empty() {
                                    script_name.clone()
                                } else {
                                    label.clone()
                                };
                                on_ui_thread(move || {
                                    if with_runtime(|runtime| runtime.buddybar_visible) {
                                        close_buddybar();
                                    }
                                    let summary = crate::lang::tf(
                                        "Script {} in esecuzione in background.",
                                        std::slice::from_ref(&display),
                                    );
                                    let heading = crate::lang::tf(
                                        "Script {}",
                                        std::slice::from_ref(&display),
                                    );
                                    let body = crate::lang::t(
                                        "Il lavoro continua anche chiudendo Buddybar. Premi Annulla per interromperlo.",
                                    )
                                    .to_owned();
                                    let _ = show_background_progress_notification(
                                        &summary, &heading, &body, cancel_job,
                                    );
                                    refresh_buddybar_view();
                                });
                            } else {
                                on_ui_thread(refresh_buddybar_view);
                            }
                            return Ok(None);
                        }
                        if operation.starts_with("files.") {
                            return script_files::handle(&folders, operation, data);
                        }
                        if operation == "snippets.pick" || operation.starts_with("dialogs.") {
                            let (sender, receiver) = mpsc::channel();
                            let ui_token = host_token.clone();
                            if operation == "snippets.pick" {
                                let query = validate_snippet_query(data)?;
                                schedule_host_interaction(
                                    ui_token,
                                    sender,
                                    move |runtime, respond| {
                                        if runtime.buddybar_snippet_pick.is_some()
                                            || runtime.buddybar_dialog.is_some()
                                        {
                                            return Err(
                                                "Another script interaction is already open."
                                                    .to_owned(),
                                            );
                                        }
                                        if !runtime.buddybar_visible {
                                            return Err("Buddybar is unavailable.".to_owned());
                                        }
                                        runtime.buddybar_snippet_pick =
                                            Some(PendingSnippetPicker {
                                                query,
                                                selected: 0,
                                                respond,
                                            });
                                        Ok(())
                                    },
                                )?;
                            } else {
                                let request =
                                    script_dialogs::DialogRequest::parse(operation, data)?;
                                schedule_host_interaction(
                                    ui_token,
                                    sender,
                                    move |runtime, respond| {
                                        if runtime.buddybar_snippet_pick.is_some()
                                            || runtime.buddybar_dialog.is_some()
                                        {
                                            return Err(
                                                "Another script interaction is already open."
                                                    .to_owned(),
                                            );
                                        }
                                        if !runtime.buddybar_visible {
                                            return Err("Buddybar is unavailable.".to_owned());
                                        }
                                        runtime.buddybar_dialog = Some(PendingDialog {
                                            request,
                                            selected: 0,
                                            respond,
                                        });
                                        Ok(())
                                    },
                                )?;
                            }
                            return await_host_response(&host_token, &receiver);
                        }
                        let operation = operation.to_owned();
                        let data = data.map(str::to_owned);
                        let (sender, receiver) = mpsc::channel();
                        let ui_token = host_token.clone();
                        slint::invoke_from_event_loop(move || {
                            let result = if ui_token.load(Ordering::Relaxed) {
                                Err("Script cancelled.".into())
                            } else {
                                match operation.as_str() {
                                    "clipboard.readText" => match read_clipboard_text(None) {
                                        Some(text) if text.len() <= 256 * 1024 => Ok(Some(text)),
                                        Some(_) => Err("Clipboard text is too large.".into()),
                                        None => Ok(None),
                                    },
                                    "clipboard.writeText" => data
                                        .as_deref()
                                        .filter(|text| text.len() <= 256 * 1024)
                                        .ok_or_else(|| "Invalid clipboard text.".to_owned())
                                        .and_then(|text| {
                                            app_clipboard_write(text).map(|()| None).map_err(|()| {
                                                "Could not write clipboard.".to_owned()
                                            })
                                        }),
                                    "notify" => data
                                        .as_deref()
                                        .ok_or_else(|| "Invalid notification text.".to_owned())
                                        .and_then(|text| {
                                            validate_notification_text(text).map_err(|()| {
                                                "Invalid notification text.".to_owned()
                                            })?;
                                            show_script_notification(text).map(|()| None).map_err(
                                                |()| "Could not show script notification.".to_owned(),
                                            )
                                        }),
                                    _ => Err("Unknown Buddybar API.".into()),
                                }
                            };
                            let _ = sender.send(result);
                        })
                        .map_err(|_| "Buddybar is unavailable.".to_owned())?;
                        await_host_response(&host_token, &receiver)
                    },
                ) {
                    Ok(output) => {
                        let text = if output.missing_pwsh {
                            crate::lang::t(
                                "PowerShell 7 non disponibile. Installa pwsh per eseguire questo script.",
                            )
                            .to_owned()
                        } else if output.timed_out {
                            let mut text = output.text;
                            if !text.trim().is_empty() && !text.ends_with('\n') {
                                text.push('\n');
                            }
                            text.push_str(crate::lang::t(
                                "Tempo massimo di esecuzione superato.",
                            ));
                            text
                        } else {
                            output.text
                        };
                        shell::Output {
                            text,
                            exit_code: output.exit_code,
                            truncated: false,
                        }
                    }
                    Err(_) => shell::Output {
                        text: crate::lang::t("Impossibile avviare lo script.").into(),
                        exit_code: Some(1),
                        truncated: false,
                    },
                },
            );
            on_ui_thread(move || finish_script_run(&worker_token, result));
        })
        .is_err()
    {
        finish_inline_shell(
            &token,
            Ok(shell::Output {
                text: crate::lang::t("Impossibile avviare lo script.").into(),
                exit_code: Some(1),
                truncated: false,
            }),
        );
    }
}

fn finish_script_run(token: &Arc<AtomicBool>, result: Result<shell::Output, ()>) {
    let job = with_runtime(|runtime| {
        runtime
            .background_jobs
            .iter()
            .position(|job| Arc::ptr_eq(&job.cancel, token))
            .map(|index| runtime.background_jobs.remove(index))
    });
    let Some(job) = job else {
        finish_inline_shell(token, result);
        return;
    };
    let display = if job.label.is_empty() {
        job.name.clone()
    } else {
        job.label.clone()
    };
    let (heading, body, summary) = match &result {
        Ok(output) => {
            let mut details = String::new();
            if !output.text.trim().is_empty() {
                details.push_str(output.text.trim_end());
                details.push('\n');
            }
            let status = match output.exit_code {
                Some(0) => crate::lang::t("Completato.").to_owned(),
                Some(code) => crate::lang::tf("Terminato con codice {}.", &[code.to_string()]),
                None => crate::lang::t("Tempo massimo di esecuzione superato.").to_owned(),
            };
            details.push_str(&status);
            let summary = if output.exit_code == Some(0) {
                crate::lang::tf("Script {} completato.", std::slice::from_ref(&display))
            } else {
                crate::lang::tf(
                    "Script {} terminato: {}",
                    &[display.clone(), status.clone()],
                )
            };
            (display.clone(), details, summary)
        }
        Err(_) => (
            display.clone(),
            crate::lang::t("Impossibile avviare lo script.").to_owned(),
            crate::lang::tf("Script {} non avviato.", std::slice::from_ref(&display)),
        ),
    };
    let summary: String = summary.chars().take(250).collect();
    let _ = show_detailed_script_notification(&summary, &heading, &body);
}

fn finish_inline_shell(token: &Arc<AtomicBool>, result: Result<shell::Output, ()>) {
    let updated = with_runtime(|runtime| match &runtime.buddybar_inline_shell {
        Some(InlineShell::Running(current)) if Arc::ptr_eq(current, token) => {
            runtime.buddybar_inline_shell = Some(InlineShell::Finished(result));
            runtime.buddybar_running_script_id = None;
            runtime.buddybar_snippet_pick = None;
            runtime.buddybar_dialog = None;
            true
        }
        _ => false,
    });
    if updated {
        refresh_buddybar_view();
    }
}

fn refresh_history_filters(runtime: &mut Runtime) {
    runtime.history_matches = runtime
        .cache
        .filter_entries_by_kind(&runtime.history_query, runtime.history_kind_filter);
    runtime.snippet_matches = runtime.cache.filter_snippets(&runtime.snippet_query);
}

fn history_cache_snapshot(
    history: &History,
) -> rusqlite::Result<(Vec<crate::storage::Entry>, Vec<Snippet>)> {
    Ok((history.entries()?, history.snippets()?))
}

fn ensure_history_cache(runtime: &mut Runtime) {
    if runtime.cache_loaded || runtime.cache_loading {
        return;
    }
    #[cfg(debug_assertions)]
    if runtime.debug.is_some() {
        if let Ok((entries, snippets)) = history_cache_snapshot(&runtime.history) {
            runtime.cache = HistoryCache::new(entries, snippets);
            runtime.cache_loaded = true;
            refresh_history_filters(runtime);
        }
        return;
    }
    let Some(writer) = runtime.writer.as_ref() else {
        return;
    };
    runtime.cache_load_seq = runtime.cache_load_seq.wrapping_add(1);
    let seq = runtime.cache_load_seq;
    let queued = writer.try_enqueue(move |history| {
        let result = history_cache_snapshot(history);
        queue_writer_completion(move || finish_history_cache_load(seq, result));
    });
    if queued {
        runtime.cache_loading = true;
        schedule_writer_drain();
    }
}

fn finish_history_cache_load(
    seq: u64,
    result: rusqlite::Result<(Vec<crate::storage::Entry>, Vec<Snippet>)>,
) {
    let installed = with_runtime(|runtime| {
        if runtime.cache_load_seq != seq || !runtime.cache_loading {
            return false;
        }
        runtime.cache_loading = false;
        if runtime.cache_reload_after_load {
            runtime.cache_reload_after_load = false;
            ensure_history_cache(runtime);
            return false;
        }
        match result {
            Ok((entries, snippets)) => {
                runtime.cache = HistoryCache::new(entries, snippets);
                runtime.cache_loaded = true;
                refresh_history_filters(runtime);
                if runtime.history_visible
                    && runtime.history_query.is_empty()
                    && !runtime.snippet_mode
                {
                    runtime.history_selected = runtime.cache.first_unpinned_entry();
                } else {
                    runtime.history_selected = runtime
                        .history_selected
                        .min(runtime.history_matches.len().saturating_sub(1));
                }
                runtime.snippet_selected = runtime
                    .snippet_selected
                    .min(runtime.snippet_matches.len().saturating_sub(1));
                true
            }
            Err(_) => {
                eprintln!("[clipboard] could not load manager entries");
                false
            }
        }
    });
    if !installed {
        return;
    }
    let (history_visible, buddybar_visible) =
        with_runtime(|runtime| (runtime.history_visible, runtime.buddybar_visible));
    if history_visible {
        update_history_view();
    }
    if buddybar_visible {
        refresh_buddybar_view();
    }
}

fn mark_history_cache_stale(runtime: &mut Runtime) {
    if runtime.cache_loading {
        runtime.cache_reload_after_load = true;
    } else if runtime.cache_loaded && reload_history_cache(runtime).is_err() {
        runtime.cache_loaded = false;
    }
}

fn reload_history_cache(runtime: &mut Runtime) -> rusqlite::Result<()> {
    let selected_entry_id = if runtime.history_visible && !runtime.snippet_mode {
        selected_entry_in(runtime).map(|entry| entry.id)
    } else {
        None
    };
    let selected_snippet_id = if runtime.history_visible && runtime.snippet_mode {
        selected_snippet_in(runtime).map(|snippet| snippet.id)
    } else {
        None
    };
    let entries = runtime.history.entries()?;
    let snippets = runtime.history.snippets()?;
    runtime.cache = HistoryCache::new(entries, snippets);
    runtime.cache_loaded = true;
    refresh_history_filters(runtime);
    runtime.history_selected = runtime
        .history_selected
        .min(runtime.history_matches.len().saturating_sub(1));
    runtime.snippet_selected = runtime
        .snippet_selected
        .min(runtime.snippet_matches.len().saturating_sub(1));
    if let Some(id) = selected_entry_id {
        runtime.history_selected =
            runtime
                .cache
                .position_of_entry(&runtime.history_matches, id, runtime.history_selected);
    }
    if let Some(id) = selected_snippet_id {
        runtime.snippet_selected = runtime.cache.position_of_snippet(
            &runtime.snippet_matches,
            id,
            runtime.snippet_selected,
        );
        runtime.snippet_selected = runtime
            .snippet_selected
            .min(runtime.snippet_matches.len().saturating_sub(1));
    }
    Ok(())
}

fn complete_write_failure(message: &'static str) {
    let reloaded = with_runtime(|runtime| {
        if !runtime.cache_loaded {
            return true;
        }
        reload_history_cache(runtime).is_ok()
    });
    if !reloaded {
        eprintln!("[clipboard] could not reload manager snapshot");
    }
    let visible = with_runtime(|runtime| {
        runtime.quick_status = message.to_owned();
        runtime.quick_status_error = true;
        runtime.history_visible
    });
    if visible {
        update_history_view();
    }
}

fn selected_snippet_in(runtime: &Runtime) -> Option<&Snippet> {
    runtime
        .snippet_matches
        .get(runtime.snippet_selected)
        .and_then(|&index| runtime.cache.snippet(index))
}

fn selected_entry_in(runtime: &Runtime) -> Option<&crate::storage::Entry> {
    runtime
        .history_matches
        .get(runtime.history_selected)
        .and_then(|&index| runtime.cache.entry(index))
}

fn selected_snippet() -> Option<Snippet> {
    with_runtime(|runtime| selected_snippet_in(runtime).cloned())
}

enum QuickSelection {
    None,
    Unavailable(bool),
    Ready(quick_actions::Action, String),
}

fn reset_quick_state(runtime: &mut Runtime) {
    runtime.quick_status.clear();
    runtime.quick_status_error = false;
    runtime.quick_menu_open = false;
    runtime.quick_menu_selected = 0;
    runtime.quick_pending_text = None;
}

fn clear_quick_state() {
    with_runtime(reset_quick_state);
}

fn no_quick_action_message(snippet: bool) -> String {
    if snippet {
        crate::lang::t("Nessuna azione rapida disponibile per questo snippet.").into()
    } else {
        crate::lang::t("Nessuna azione rapida disponibile per questo testo.").into()
    }
}

fn current_quick_selection() -> QuickSelection {
    let (visible, snippet_mode, blocked) = with_runtime(|runtime| {
        (
            runtime.history_visible,
            runtime.snippet_mode,
            runtime.delete_confirmation || runtime.snippet_editor_visible,
        )
    });
    if !visible || blocked {
        return QuickSelection::None;
    }
    if snippet_mode {
        let Some(snippet) = selected_snippet() else {
            return QuickSelection::None;
        };
        match quick_actions::primary_for(snippet.kind) {
            Some(action) => QuickSelection::Ready(action, snippet.content),
            None => QuickSelection::Unavailable(true),
        }
    } else {
        with_runtime(|runtime| {
            let Some(entry) = selected_entry_in(runtime) else {
                return QuickSelection::None;
            };
            match quick_actions::primary_for(entry.kind) {
                Some(action) => QuickSelection::Ready(action, entry.text.clone()),
                None => QuickSelection::Unavailable(false),
            }
        })
    }
}

fn handle_quick_action(code: i32, index: i32) {
    match code {
        0 => execute_quick_primary(),
        1 => toggle_quick_menu(),
        2 => close_quick_menu(),
        3 => {
            if index >= 0 {
                with_runtime(|runtime| runtime.quick_menu_selected = index as usize);
            }
            execute_quick_primary();
        }
        4 => move_quick_menu(-1),
        5 => move_quick_menu(1),
        _ => {}
    }
}

fn toggle_quick_menu() {
    match current_quick_selection() {
        QuickSelection::Ready(..) => {
            with_runtime(|runtime| {
                runtime.quick_menu_open = !runtime.quick_menu_open;
                runtime.quick_menu_selected = 0;
                if runtime.quick_menu_open {
                    runtime.quick_status.clear();
                    runtime.quick_status_error = false;
                }
            });
            update_history_view();
        }
        QuickSelection::Unavailable(snippet) => {
            with_runtime(|runtime| {
                runtime.quick_menu_open = false;
                runtime.quick_menu_selected = 0;
                runtime.quick_status = no_quick_action_message(snippet);
                runtime.quick_status_error = false;
            });
            update_history_view();
        }
        QuickSelection::None => {}
    }
}

fn close_quick_menu() {
    let changed =
        with_runtime(|runtime| runtime.quick_menu_open || runtime.quick_menu_selected != 0);
    if !changed {
        return;
    }
    with_runtime(|runtime| {
        runtime.quick_menu_open = false;
        runtime.quick_menu_selected = 0;
    });
    update_history_view();
}

fn move_quick_menu(_delta: i32) {
    // The menu currently has one primary action; arrow navigation starts when more actions exist.
}

fn execute_quick_primary() {
    match current_quick_selection() {
        QuickSelection::None => {}
        QuickSelection::Unavailable(snippet) => {
            with_runtime(|runtime| {
                runtime.quick_menu_open = false;
                runtime.quick_menu_selected = 0;
                runtime.quick_pending_text = None;
                runtime.quick_status = no_quick_action_message(snippet);
                runtime.quick_status_error = false;
            });
            update_history_view();
        }
        QuickSelection::Ready(action, content) => {
            with_runtime(|runtime| {
                runtime.quick_menu_open = false;
                runtime.quick_menu_selected = 0;
            });
            match quick_actions::apply(action, &content) {
                Ok(quick_actions::Outcome::ExternalUri(uri)) => match app_open_uri(&uri) {
                    Ok(()) => close_history(),
                    Err(()) => {
                        with_runtime(|runtime| {
                            runtime.quick_pending_text = None;
                            runtime.quick_status =
                                crate::lang::t("Impossibile aprire il collegamento.").into();
                            runtime.quick_status_error = true;
                        });
                        update_history_view();
                    }
                },
                Ok(quick_actions::Outcome::Copied(text)) => match app_clipboard_write(&text) {
                    Ok(()) => {
                        with_runtime(|runtime| {
                            runtime.quick_pending_text = Some(text);
                            runtime.quick_status = crate::lang::tf(
                                "{} · copiato negli appunti · Invio incolla",
                                &[action.label().to_owned()],
                            );
                            runtime.quick_status_error = false;
                        });
                        update_history_view();
                    }
                    Err(()) => {
                        with_runtime(|runtime| {
                            runtime.quick_pending_text = None;
                            runtime.quick_status =
                                crate::lang::t("Impossibile scrivere negli appunti.").into();
                            runtime.quick_status_error = true;
                        });
                        update_history_view();
                    }
                },
                Err(quick_actions::Error::InvalidContent) => {
                    with_runtime(|runtime| {
                        runtime.quick_pending_text = None;
                        runtime.quick_status =
                            crate::lang::t("Contenuto non valido per questa azione.").into();
                        runtime.quick_status_error = true;
                    });
                    update_history_view();
                }
                Err(quick_actions::Error::TooLarge) => {
                    with_runtime(|runtime| {
                        runtime.quick_pending_text = None;
                        runtime.quick_status =
                            crate::lang::t("Risultato troppo grande per gli appunti.").into();
                        runtime.quick_status_error = true;
                    });
                    update_history_view();
                }
            }
        }
    }
}

fn app_open_uri(uri: &str) -> Result<(), ()> {
    #[cfg(debug_assertions)]
    let simulated = with_runtime(|runtime| {
        let Some(debug) = runtime.debug.as_mut() else {
            return false;
        };
        debug.record_opened(uri);
        true
    });
    #[cfg(debug_assertions)]
    if simulated {
        return Ok(());
    }
    let operation: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            windows::core::PCWSTR(operation.as_ptr()),
            windows::core::PCWSTR(target.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(())
    }
}

fn handle_history_action(
    action: i32,
    index: i32,
    title: slint::SharedString,
    content: slint::SharedString,
    tags: slint::SharedString,
) {
    if index >= 0 {
        with_runtime(|runtime| runtime.snippet_selected = index as usize);
    }
    match action {
        0 | 1 => {
            with_runtime(|runtime| {
                runtime.snippet_mode = action == 1;
                runtime.history_search_open = false;
                runtime.history_search_focused = false;
                runtime.delete_confirmation = false;
                runtime.pending_snippet_delete = None;
                runtime.delete_title.clear();
                reset_quick_state(runtime);
            });
            update_history_view();
        }
        2 => {
            with_runtime(|runtime| {
                runtime.snippet_mode = true;
                runtime.snippet_editor_visible = true;
                runtime.snippet_editor_mode = SnippetEditorMode::New;
                runtime.delete_confirmation = false;
                runtime.pending_snippet_delete = None;
                runtime.delete_title.clear();
                reset_quick_state(runtime);
            });
            ui::set_snippet_editor(true, true, "", "", "", "");
            update_history_view();
        }
        3 => {
            let Some(snippet) = selected_snippet() else {
                return;
            };
            with_runtime(|runtime| {
                runtime.snippet_mode = true;
                runtime.snippet_editor_visible = true;
                runtime.snippet_editor_mode = SnippetEditorMode::Edit(snippet.id);
                runtime.delete_confirmation = false;
                reset_quick_state(runtime);
            });
            let tags = snippet
                .tags
                .iter()
                .map(|tag| format!("#{}", tag.name))
                .collect::<Vec<_>>()
                .join(", ");
            ui::set_snippet_editor(true, false, &snippet.title, &snippet.content, &tags, "");
            update_history_view();
        }
        4 => begin_snippet_delete(),
        5 => match with_runtime(|runtime| runtime.snippet_editor_mode) {
            SnippetEditorMode::Clipboard(_) => save_clipboard_edit(&content),
            _ => save_snippet(&title, &content, &tags),
        },
        6 => {
            let mode = with_runtime(|runtime| {
                let mode = runtime.snippet_editor_mode;
                runtime.snippet_editor_visible = false;
                runtime.snippet_editor_mode = SnippetEditorMode::Closed;
                mode
            });
            if matches!(mode, SnippetEditorMode::Clipboard(_)) {
                ui::set_clipboard_editor(false, "", "");
            } else {
                ui::set_snippet_editor(false, false, "", "", "", "");
            }
            update_history_view();
        }
        7 => confirm_snippet_delete(),
        8 => {
            with_runtime(|runtime| {
                runtime.delete_confirmation = false;
                runtime.pending_snippet_delete = None;
                runtime.delete_title.clear();
            });
            update_history_view();
        }
        9 => close_history(),
        10 => navigate_history_selection(false),
        11 => navigate_history_selection(true),
        12 => {
            if with_runtime(|runtime| runtime.delete_confirmation) {
                confirm_snippet_delete();
            } else if with_runtime(|runtime| runtime.snippet_mode) {
                paste_snippet_selection();
            } else {
                restore_history_selection();
            }
        }
        13 => {
            if !with_runtime(|runtime| runtime.delete_confirmation) {
                if with_runtime(|runtime| runtime.snippet_mode) {
                    handle_history_action(3, -1, "".into(), "".into(), "".into());
                } else {
                    begin_clipboard_edit();
                }
            }
        }
        20 => {
            if !with_runtime(|runtime| runtime.delete_confirmation || runtime.snippet_mode) {
                toggle_history_pin();
            }
        }
        14 => {
            if !with_runtime(|runtime| runtime.delete_confirmation) {
                if with_runtime(|runtime| runtime.snippet_mode) {
                    begin_snippet_delete();
                } else {
                    delete_history_selection();
                }
            }
        }
        15 => {
            with_runtime(|runtime| {
                if runtime.delete_confirmation || !runtime.history_search_open {
                    return;
                }
                reset_quick_state(runtime);
                if runtime.snippet_mode {
                    runtime.snippet_query.pop();
                    runtime.snippet_selected = 0;
                } else {
                    runtime.history_query.pop();
                    runtime.history_selected = 0;
                }
                runtime.history_search_focused = true;
            });
            update_history_view();
        }
        16 => {
            let control_down = title == "ctrl";
            let changed = with_runtime(|runtime| {
                if runtime.delete_confirmation {
                    return false;
                }
                reset_quick_state(runtime);
                if !runtime.history_search_open || control_down {
                    runtime.history_search_open = true;
                    runtime.history_search_focused = true;
                } else if runtime.snippet_mode {
                    runtime.snippet_query.push(' ');
                } else {
                    runtime.history_query.push(' ');
                }
                true
            });
            if changed {
                update_history_view();
            }
        }
        18 => {
            let changed = with_runtime(|runtime| {
                if runtime.delete_confirmation || !runtime.history_search_open {
                    return false;
                }
                reset_quick_state(runtime);
                if runtime.snippet_mode {
                    runtime.snippet_query.push_str(&title);
                } else {
                    runtime.history_query.push_str(&title);
                }
                runtime.history_search_focused = true;
                true
            });
            if changed {
                update_history_view();
            }
        }
        21 => copy_history_selection(),
        22 => toggle_history_kind_filter(),
        23 => begin_clear_history_confirmation(),
        24 => confirm_clear_history(),
        25 => cancel_clear_history_confirmation(),
        19 => {
            with_runtime(|runtime| {
                if runtime.history_search_open {
                    reset_quick_state(runtime);
                    runtime.history_search_open = false;
                    runtime.history_search_focused = false;
                    if runtime.snippet_mode {
                        runtime.snippet_query.clear();
                    } else {
                        runtime.history_query.clear();
                    }
                }
            });
            update_history_view();
        }
        _ => {}
    }
}

fn copy_history_selection() {
    enum CopySource {
        Text(String),
        Image(Vec<u8>),
    }
    let source = with_runtime(|runtime| -> Option<CopySource> {
        if runtime.snippet_mode {
            return selected_snippet_in(runtime)
                .map(|snippet| CopySource::Text(snippet.content.clone()));
        }
        let entry = selected_entry_in(runtime)?;
        if entry.image.is_some() {
            runtime
                .history
                .image_png(entry.id)
                .ok()
                .flatten()
                .map(CopySource::Image)
        } else {
            Some(CopySource::Text(entry.text.clone()))
        }
    });
    let copied = match source {
        Some(CopySource::Text(text)) => set_clipboard_text(&text).is_ok(),
        Some(CopySource::Image(png)) => set_clipboard_image(&png).is_ok(),
        None => false,
    };
    with_runtime(|runtime| {
        reset_quick_state(runtime);
        runtime.quick_status = if copied {
            crate::lang::t("Copiato negli appunti").to_owned()
        } else {
            crate::lang::t("Impossibile copiare l'elemento.").to_owned()
        };
        runtime.quick_status_error = !copied;
    });
    update_history_view();
}

fn begin_clipboard_edit() {
    let Some(entry) = with_runtime(|runtime| selected_entry_in(runtime).cloned()) else {
        return;
    };
    if entry.image.is_some() {
        return;
    }
    with_runtime(|runtime| {
        runtime.snippet_editor_visible = true;
        runtime.snippet_editor_mode = SnippetEditorMode::Clipboard(entry.id);
        runtime.delete_confirmation = false;
        runtime.pending_snippet_delete = None;
        runtime.delete_title.clear();
        reset_quick_state(runtime);
    });
    ui::set_clipboard_editor(true, &entry.text, "");
    update_history_view();
}

fn edit_text_error_message(error: clipboard::EditTextError) -> &'static str {
    match error {
        clipboard::EditTextError::Empty => crate::lang::t("Il testo non può essere vuoto."),
        clipboard::EditTextError::TooLarge => crate::lang::t("Testo troppo grande: massimo 1 MiB."),
    }
}

fn save_clipboard_edit(content: &str) {
    let editor_mode = with_runtime(|runtime| runtime.snippet_editor_mode);
    let SnippetEditorMode::Clipboard(id) = editor_mode else {
        return;
    };
    if with_runtime(|runtime| runtime.snippet_saving) {
        return;
    }
    if let Err(error) = clipboard::validate_edit_text(content) {
        ui::set_clipboard_editor(true, content, edit_text_error_message(error));
        return;
    }
    let text = content.to_owned();
    let queued = with_runtime(|runtime| {
        let Some(writer) = runtime.writer.as_ref() else {
            return false;
        };
        runtime.snippet_saving = true;
        let rules = runtime.settings.clipboard_rules();
        let queued = writer.enqueue(move |history| {
            history.set_rules(rules);
            let result = history.update_entry_text(id, &text).map_err(|_| ());
            queue_writer_completion(move || finish_clipboard_edit(result, &text));
        });
        if !queued {
            runtime.snippet_saving = false;
        }
        queued
    });
    if queued {
        schedule_writer_drain();
    } else {
        eprintln!("[clipboard] could not enqueue history update");
        ui::set_clipboard_editor(
            true,
            content,
            crate::lang::t("Impossibile salvare l'elemento."),
        );
    }
}

fn finish_clipboard_edit(result: Result<UpdateEntryOutcome, ()>, text: &str) {
    with_runtime(|runtime| runtime.snippet_saving = false);
    match result {
        Ok(UpdateEntryOutcome::Updated(entry)) => {
            let id = entry.id;
            with_runtime(|runtime| {
                runtime.cache.replace_entry(entry);
                refresh_history_filters(runtime);
                reset_quick_state(runtime);
                runtime.history_selected = runtime.cache.position_of_entry(
                    &runtime.history_matches,
                    id,
                    runtime.history_selected,
                );
                runtime.snippet_editor_visible = false;
                runtime.snippet_editor_mode = SnippetEditorMode::Closed;
                runtime.history_tab = HotkeyState::default();
                runtime.history_key_up_to_swallow = None;
            });
            ui::set_clipboard_editor(false, "", "");
            update_history_view();
        }
        Ok(outcome) => {
            let message: String = match outcome {
                UpdateEntryOutcome::NotFound => crate::lang::t("Elemento non trovato.").into(),
                UpdateEntryOutcome::Duplicate => {
                    crate::lang::t("Esiste già un elemento con questo testo.").into()
                }
                UpdateEntryOutcome::Invalid => {
                    crate::lang::t("Il testo non può essere vuoto.").into()
                }
                UpdateEntryOutcome::TooLarge => {
                    crate::lang::t("Testo troppo grande: massimo 1 MiB.").into()
                }
                UpdateEntryOutcome::HistoryFull => crate::lang::tf(
                    "La cronologia supererebbe il limite di {} MiB.",
                    &[with_runtime(|runtime| runtime.settings.max_history_mib()).to_string()],
                ),
                UpdateEntryOutcome::Updated(_) => unreachable!(),
            };
            ui::set_clipboard_editor(true, text, &message);
        }
        Err(()) => {
            eprintln!("[clipboard] could not update history entry");
            ui::set_clipboard_editor(
                true,
                text,
                crate::lang::t("Impossibile salvare l'elemento."),
            );
        }
    }
}

fn save_snippet(title: &str, content: &str, tags: &str) {
    let editor_mode = with_runtime(|runtime| runtime.snippet_editor_mode);
    let Some(save_target) = snippet_save_target(editor_mode) else {
        return;
    };
    if with_runtime(|runtime| runtime.snippet_saving) {
        return;
    }
    let Some(draft) = snippets::draft(title, content, tags) else {
        ui::set_snippet_editor(
            true,
            editor_mode == SnippetEditorMode::New,
            title,
            content,
            tags,
            crate::lang::t(
                "Nome e testo sono obbligatori; testo max 1 MiB, max 32 tag da 64 byte.",
            ),
        );
        return;
    };
    let tags_input = tags.to_owned();
    let queued = with_runtime(|runtime| {
        let Some(writer) = runtime.writer.as_ref() else {
            return false;
        };
        runtime.snippet_saving = true;
        let queued = writer.enqueue(move |history| {
            let result = match save_target {
                SnippetSaveTarget::Create => history.create_snippet(&draft).map(Some),
                SnippetSaveTarget::Update(id) => history.update_snippet(id, &draft),
            }
            .map_err(|_| ());
            let title = draft.title;
            let content = draft.content;
            queue_writer_completion(move || {
                finish_snippet_save(result, editor_mode, title, content, tags_input);
            });
        });
        if !queued {
            runtime.snippet_saving = false;
        }
        queued
    });
    if queued {
        schedule_writer_drain();
    } else {
        eprintln!("[snippets] could not enqueue snippet save");
        ui::set_snippet_editor(
            true,
            editor_mode == SnippetEditorMode::New,
            title,
            content,
            tags,
            crate::lang::t("Impossibile salvare lo snippet."),
        );
    }
}

fn finish_snippet_save(
    result: Result<Option<Snippet>, ()>,
    editor_mode: SnippetEditorMode,
    title: String,
    content: String,
    tags: String,
) {
    with_runtime(|runtime| runtime.snippet_saving = false);
    match result {
        Ok(Some(snippet)) => {
            let saved_id = snippet.id;
            with_runtime(|runtime| {
                runtime.cache.upsert_snippet(snippet);
                runtime.snippet_query.clear();
                refresh_history_filters(runtime);
                reset_quick_state(runtime);
                runtime.snippet_selected =
                    runtime
                        .cache
                        .position_of_snippet(&runtime.snippet_matches, saved_id, 0);
                runtime.snippet_mode = true;
                runtime.snippet_editor_visible = false;
                runtime.snippet_editor_mode = SnippetEditorMode::Closed;
                runtime.history_tab = HotkeyState::default();
                runtime.history_key_up_to_swallow = None;
            });
            ui::set_snippet_editor(false, false, "", "", "", "");
            update_history_view();
        }
        Ok(None) => {
            ui::set_snippet_editor(
                true,
                editor_mode == SnippetEditorMode::New,
                &title,
                &content,
                &tags,
                crate::lang::t("Snippet non trovato."),
            );
        }
        Err(()) => {
            eprintln!("[snippets] could not save snippet");
            ui::set_snippet_editor(
                true,
                editor_mode == SnippetEditorMode::New,
                &title,
                &content,
                &tags,
                crate::lang::t("Impossibile salvare lo snippet."),
            );
        }
    }
}

fn focus_history_window() {
    if let Some(hwnd) = ui::history_hwnd() {
        activate_window(HWND(hwnd as *mut _), true);
    }
}

fn schedule_history_focus() {
    HISTORY_FOCUS_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(100),
            || {
                if history_is_open() {
                    if app_foreground().map(|id| id.0) != ui::history_hwnd() {
                        focus_history_window();
                    }
                    ui::focus_history_manager();
                }
                with_runtime(|runtime| runtime.history_activating = false);
            },
        );
    });
}

fn activate_history_window() {
    if let Some(hwnd) = ui::history_hwnd() {
        activate_window(HWND(hwnd as *mut _), false);
    }
}

fn activate_window(hwnd: HWND, focus: bool) {
    let current_thread = unsafe { GetCurrentThreadId() };
    let foreground = unsafe { GetForegroundWindow() };
    let foreground_thread = unsafe { GetWindowThreadProcessId(foreground, None) };
    let attached = foreground_thread != 0
        && foreground_thread != current_thread
        && unsafe { AttachThreadInput(current_thread, foreground_thread, true).as_bool() };
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        if focus {
            let _ = SetFocus(Some(hwnd));
        }
        if attached {
            let _ = AttachThreadInput(current_thread, foreground_thread, false);
        }
    }
}

fn begin_snippet_delete() {
    let Some(snippet) = selected_snippet() else {
        return;
    };
    with_runtime(|runtime| {
        reset_quick_state(runtime);
        runtime.delete_confirmation = true;
        runtime.pending_snippet_delete = Some(snippet.id);
        runtime.delete_title = snippet.title;
    });
    update_history_view();
}

fn confirm_snippet_delete() {
    let id = with_runtime(|runtime| runtime.pending_snippet_delete);
    let Some(id) = id else {
        return;
    };
    let queued = with_runtime(|runtime| {
        if runtime.writer.is_none() {
            return false;
        }
        runtime.cache.remove_snippet(id);
        refresh_history_filters(runtime);
        reset_quick_state(runtime);
        runtime.snippet_selected = runtime
            .snippet_selected
            .min(runtime.snippet_matches.len().saturating_sub(1));
        runtime.delete_confirmation = false;
        runtime.pending_snippet_delete = None;
        runtime.delete_title.clear();
        runtime.writer.as_ref().is_some_and(|writer| {
            writer.enqueue(move |history| {
                if history.delete_snippet(id).is_err() {
                    queue_writer_completion(|| {
                        eprintln!("[snippets] could not delete snippet");
                        complete_write_failure(crate::lang::t("Impossibile eliminare lo snippet."));
                    });
                }
            })
        })
    });
    if queued {
        schedule_writer_drain();
        update_history_view();
    } else {
        eprintln!("[snippets] could not enqueue snippet delete");
        complete_write_failure(crate::lang::t("Impossibile eliminare lo snippet."));
    }
}

fn close_history() {
    HISTORY_FOCUS_TIMER.with(|timer| timer.borrow_mut().stop());
    with_runtime(|runtime| {
        runtime.history_visible = false;
        runtime.history_activating = false;
        runtime.history_destination = None;
        runtime.history_tab = HotkeyState::default();
        runtime.history_hotkey = HotkeyState::default();
        runtime.snippet_editor_visible = false;
        runtime.snippet_editor_mode = SnippetEditorMode::Closed;
        runtime.delete_confirmation = false;
        runtime.pending_snippet_delete = None;
        runtime.clear_history_confirmation = false;
        reset_quick_state(runtime);
        cancel_preview_image(runtime);
    });
    ui::forget_preview_image();
    update_history_view();
    ui::set_snippet_editor(false, false, "", "", "", "");
    ui::hide_history();
}

fn capture_history_destination(foreground: Option<WindowId>) {
    let history_hwnd = ui::history_hwnd();
    let overlay_hwnd = ui::hwnd();
    let settings_hwnd = ui::settings_hwnd();
    let tray_hwnd = TRAY.with(|tray| tray.borrow().as_ref().map(|tray| tray.hwnd.0 as isize));
    let foreground = foreground.filter(|window| {
        ![history_hwnd, overlay_hwnd, settings_hwnd, tray_hwnd]
            .into_iter()
            .flatten()
            .any(|hwnd| hwnd == window.0)
    });
    with_runtime(|runtime| {
        if runtime.history_destination.is_none() {
            runtime.history_destination = runtime.session.destination().or(foreground);
        }
    });
}

struct HistorySelectionParts {
    selected: usize,
    pinned_count: usize,
    preview_title: String,
    preview_content: String,
    preview_kind: &'static str,
    preview_monospace: bool,
    preview_image: Option<slint::Image>,
    quick_primary_label: String,
    quick_actions: Vec<String>,
}

fn cancel_preview_image(runtime: &mut Runtime) {
    runtime.preview_image_inflight = None;
    runtime.preview_image_seq = runtime.preview_image_seq.wrapping_add(1);
    ui::forget_preview_image();
}

fn start_preview_image_load(runtime: &mut Runtime, entry_id: i64) {
    cancel_preview_image(runtime);
    runtime.preview_image_seq = runtime.preview_image_seq.wrapping_add(1);
    let seq = runtime.preview_image_seq;
    runtime.preview_image_inflight = Some(entry_id);
    #[cfg(debug_assertions)]
    if runtime.debug.is_some() {
        let _ = ui::preview_image(entry_id, || {
            runtime.history.image_png(entry_id).ok().flatten()
        });
        runtime.preview_image_inflight = None;
        return;
    }
    let Ok(handle) = runtime.history.read_handle() else {
        runtime.preview_image_inflight = None;
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("history-preview".into())
        .spawn(move || {
            let result = handle
                .image_png(entry_id)
                .ok()
                .flatten()
                .and_then(|png| crate::images::decode_png_rgba(&png))
                .map(|rgba| {
                    let (width, height) = rgba.dimensions();
                    (rgba.into_raw(), width, height)
                });
            on_ui_thread(move || finish_preview_image_load(seq, entry_id, result));
        });
    if spawned.is_err() {
        runtime.preview_image_inflight = None;
    }
}

fn finish_preview_image_load(seq: u64, entry_id: i64, result: Option<(Vec<u8>, u32, u32)>) {
    let refreshed = with_runtime(|runtime| {
        if runtime.preview_image_seq != seq || runtime.preview_image_inflight != Some(entry_id) {
            return false;
        }
        runtime.preview_image_inflight = None;
        if !runtime.history_visible
            || runtime.snippet_mode
            || !selected_entry_in(runtime).is_some_and(|entry| entry.id == entry_id)
        {
            return false;
        }
        let Some((rgba, width, height)) = result else {
            return false;
        };
        ui::cache_preview_image(entry_id, rgba, width, height).is_some()
    });
    if refreshed {
        update_history_selection();
    }
}

fn history_selection_parts(runtime: &mut Runtime) -> HistorySelectionParts {
    let visible = runtime.history_visible;
    if runtime.snippet_mode {
        cancel_preview_image(runtime);
        let count = if visible {
            runtime.snippet_matches.len()
        } else {
            0
        };
        runtime.snippet_selected = runtime.snippet_selected.min(count.saturating_sub(1));
        let selected_index = runtime.snippet_selected;
        let selected = visible
            .then(|| {
                runtime
                    .snippet_matches
                    .get(selected_index)
                    .and_then(|&index| runtime.cache.snippet(index))
                    .map(|snippet| (snippet.title.clone(), snippet.content.clone(), snippet.kind))
            })
            .flatten();
        let (title, content, kind) = match selected {
            Some((title, content, kind)) => (title, content, Some(kind)),
            None => (String::new(), String::new(), None),
        };
        let (preview_kind, preview_monospace) = preview_format(kind);
        let quick_action = kind.and_then(quick_actions::primary_for);
        return HistorySelectionParts {
            selected: selected_index,
            pinned_count: 0,
            preview_title: title,
            preview_content: content,
            preview_kind,
            preview_monospace,
            preview_image: None,
            quick_primary_label: quick_action
                .map(|action| action.label().to_owned())
                .unwrap_or_default(),
            quick_actions: quick_action
                .map(|action| vec![action.label().to_owned()])
                .unwrap_or_default(),
        };
    }
    let count = if visible {
        runtime.history_matches.len()
    } else {
        0
    };
    runtime.history_selected = runtime.history_selected.min(count.saturating_sub(1));
    let selected_index = runtime.history_selected;
    let entry = visible
        .then(|| {
            runtime
                .history_matches
                .get(selected_index)
                .and_then(|&index| runtime.cache.entry(index))
                .cloned()
        })
        .flatten();
    let pinned_count = if visible {
        runtime
            .history_matches
            .iter()
            .take_while(|&&index| runtime.cache.entry(index).is_some_and(|entry| entry.pinned))
            .count()
    } else {
        0
    };
    let preview_title = if entry.is_some() {
        "Anteprima".to_owned()
    } else {
        String::new()
    };
    let preview_content = match &entry {
        Some(entry) if let Some(info) = entry.image => image_caption(info),
        Some(entry) => entry.text.clone(),
        None => String::new(),
    };
    let (preview_kind, preview_monospace) = match &entry {
        Some(entry) if entry.image.is_some() => ("Immagine", false),
        Some(entry) => (entry.kind.label(), entry.kind.is_monospace()),
        None => ("", false),
    };
    let preview_image = match &entry {
        Some(entry) if entry.image.is_some() => {
            if let Some(image) = ui::cached_preview_image(entry.id) {
                Some(image)
            } else {
                if runtime.preview_image_inflight != Some(entry.id) {
                    start_preview_image_load(runtime, entry.id);
                }
                ui::cached_preview_image(entry.id)
            }
        }
        _ => {
            cancel_preview_image(runtime);
            None
        }
    };
    let quick_action = entry
        .as_ref()
        .filter(|entry| entry.image.is_none())
        .and_then(|entry| quick_actions::primary_for(entry.kind));
    HistorySelectionParts {
        selected: selected_index,
        pinned_count,
        preview_title,
        preview_content,
        preview_kind,
        preview_monospace,
        preview_image,
        quick_primary_label: quick_action
            .map(|action| action.label().to_owned())
            .unwrap_or_default(),
        quick_actions: quick_action
            .map(|action| vec![action.label().to_owned()])
            .unwrap_or_default(),
    }
}

fn next_window_start(
    previous_start: usize,
    selected: Option<usize>,
    total: usize,
    size: usize,
) -> usize {
    if total <= size {
        return 0;
    }
    let max_start = total - size;
    let Some(selected) = selected.filter(|&index| index < total) else {
        return 0;
    };
    let previous_start = previous_start.min(max_start);
    if (previous_start..previous_start + size).contains(&selected) {
        previous_start
    } else {
        selected.saturating_sub(size / 2).min(max_start)
    }
}

fn plan_history_window(
    previous: HistoryWindowState,
    visible: bool,
    snippet_mode: bool,
    selected: usize,
    result_count: usize,
    pinned_count: usize,
) -> HistoryWindowState {
    if !visible || result_count == 0 {
        return HistoryWindowState::default();
    }
    let pinned_count = if snippet_mode {
        0
    } else {
        pinned_count.min(result_count)
    };
    let recent_count = result_count - pinned_count;
    let same_mode = previous.visible && previous.snippet_mode == snippet_mode;
    let (previous_pinned, previous_entries) = if same_mode {
        (previous.pinned_start, previous.entries_start)
    } else {
        (0, 0)
    };
    let pinned_selected = (!snippet_mode && selected < pinned_count).then_some(selected);
    let entries_selected = if snippet_mode {
        (selected < result_count).then_some(selected)
    } else if selected >= pinned_count && selected - pinned_count < recent_count {
        Some(selected - pinned_count)
    } else {
        None
    };
    HistoryWindowState {
        visible: true,
        snippet_mode,
        result_count,
        pinned_count,
        pinned_start: next_window_start(
            previous_pinned,
            pinned_selected,
            pinned_count,
            PINNED_WINDOW_ROWS,
        ),
        pinned_len: pinned_count.min(PINNED_WINDOW_ROWS),
        entries_start: next_window_start(
            previous_entries,
            entries_selected,
            recent_count,
            HISTORY_WINDOW_ROWS,
        ),
        entries_len: recent_count.min(HISTORY_WINDOW_ROWS),
    }
}

fn runtime_history_window(
    runtime: &Runtime,
    selection: &HistorySelectionParts,
) -> HistoryWindowState {
    let result_count = if runtime.snippet_mode {
        runtime.snippet_matches.len()
    } else {
        runtime.history_matches.len()
    };
    plan_history_window(
        runtime.history_window,
        runtime.history_visible,
        runtime.snippet_mode,
        selection.selected,
        result_count,
        selection.pinned_count,
    )
}

fn history_local_currents(window: &HistoryWindowState, selected: usize) -> (i32, i32) {
    let pinned_current = if window.visible
        && !window.snippet_mode
        && selected >= window.pinned_start
        && selected < window.pinned_start + window.pinned_len
        && selected < window.pinned_count
    {
        (selected - window.pinned_start) as i32
    } else {
        -1
    };
    let entries_base = window.pinned_count + window.entries_start;
    let entry_current = if window.visible
        && selected >= entries_base
        && selected < entries_base + window.entries_len
    {
        (selected - entries_base) as i32
    } else {
        -1
    };
    (pinned_current, entry_current)
}

fn update_history_selection() {
    let (
        needs_rebuild,
        selection,
        window,
        search_focused,
        quick_status,
        quick_status_error,
        quick_menu_open,
        quick_menu_selected,
        clear_confirmation,
    ) = with_runtime(|runtime| {
        let selection = history_selection_parts(runtime);
        let window = runtime_history_window(runtime, &selection);
        (
            window != runtime.history_window,
            selection,
            window,
            runtime.history_search_focused,
            runtime.quick_status.clone(),
            runtime.quick_status_error,
            runtime.quick_menu_open,
            runtime.quick_menu_selected,
            runtime.clear_history_confirmation,
        )
    });
    if needs_rebuild {
        update_history_view();
        return;
    }
    let (pinned_current, entry_current) = history_local_currents(&window, selection.selected);
    ui::update_history_selection(ui::HistorySelectionView {
        clear_confirmation,
        current: selection.selected,
        pinned_current,
        entry_current,
        preview_title: &selection.preview_title,
        preview_content: &selection.preview_content,
        preview_kind: selection.preview_kind,
        preview_monospace: selection.preview_monospace,
        preview_image: selection.preview_image.as_ref(),
        search_focused,
        quick_primary_label: &selection.quick_primary_label,
        quick_status: &quick_status,
        quick_status_error,
        quick_menu_open,
        quick_menu_selected,
        quick_actions: &selection.quick_actions,
    });
}

fn update_history_view() {
    let (
        query,
        selected,
        search_open,
        search_focused,
        entry_count,
        entry_offset,
        pinned_offset,
        pinned_current,
        entry_current,
        pinned_entries,
        entries,
        snippet_mode,
        delete_confirmation,
        clear_confirmation,
        delete_title,
        preview_title,
        preview_content,
        preview_kind,
        preview_monospace,
        preview_image,
        quick_status,
        quick_status_error,
        quick_menu_open,
        quick_menu_selected,
        quick_primary_label,
        quick_actions,
    ) = with_runtime(|runtime| {
        refresh_history_filters(runtime);
        let selection = history_selection_parts(runtime);
        let visible = runtime.history_visible;
        let snippet_mode = runtime.snippet_mode;
        let window = runtime_history_window(runtime, &selection);
        runtime.history_window = window;
        let (pinned_current, entry_current) = history_local_currents(&window, selection.selected);
        let pinned = if visible && !snippet_mode && window.pinned_len > 0 {
            let start = window.pinned_start;
            runtime.history_matches[start..start + window.pinned_len]
                .iter()
                .filter_map(|&index| runtime.cache.entry(index))
                .map(|entry| (entry_row_label(entry), entry_row_detail(entry)))
                .collect()
        } else {
            Vec::new()
        };
        let entries = if !visible || window.entries_len == 0 {
            Vec::new()
        } else if snippet_mode {
            let start = window.entries_start;
            runtime.snippet_matches[start..start + window.entries_len]
                .iter()
                .filter_map(|&index| runtime.cache.snippet(index))
                .map(|snippet| ui::HistoryRow {
                    label: history_preview(&snippet.title),
                    detail: history_preview(&snippet.content),
                    tags: snippet.tags.clone(),
                })
                .collect()
        } else {
            let start = window.pinned_count + window.entries_start;
            runtime.history_matches[start..start + window.entries_len]
                .iter()
                .filter_map(|&index| runtime.cache.entry(index))
                .map(|entry| ui::HistoryRow {
                    label: entry_row_label(entry),
                    detail: entry_row_detail(entry),
                    tags: Vec::new(),
                })
                .collect()
        };
        (
            if snippet_mode {
                runtime.snippet_query.clone()
            } else {
                runtime.history_query.clone()
            },
            selection.selected,
            runtime.history_search_open,
            runtime.history_search_focused,
            window.result_count.saturating_sub(window.pinned_count),
            window.entries_start,
            window.pinned_start,
            pinned_current,
            entry_current,
            pinned,
            entries,
            snippet_mode,
            snippet_mode && runtime.delete_confirmation,
            runtime.clear_history_confirmation,
            if snippet_mode {
                runtime.delete_title.clone()
            } else {
                String::new()
            },
            selection.preview_title,
            selection.preview_content,
            selection.preview_kind,
            selection.preview_monospace,
            selection.preview_image,
            runtime.quick_status.clone(),
            runtime.quick_status_error,
            runtime.quick_menu_open,
            runtime.quick_menu_selected,
            selection.quick_primary_label,
            selection.quick_actions,
        )
    });
    ui::set_history(ui::HistoryView {
        pinned_entries: &pinned_entries,
        entries: &entries,
        entry_count,
        entry_offset,
        pinned_offset,
        pinned_current,
        entry_current,
        query: &query,
        current: selected,
        preview_title: &preview_title,
        preview_content: &preview_content,
        preview_kind,
        preview_monospace,
        preview_image: preview_image.as_ref(),
        search_open,
        search_focused,
        snippet_mode,
        delete_confirmation,
        clear_confirmation,
        delete_title: &delete_title,
        quick_primary_label: &quick_primary_label,
        quick_status: &quick_status,
        quick_status_error,
        quick_menu_open,
        quick_menu_selected,
        quick_actions: &quick_actions,
    });
}

fn navigate_history(
    selected: &mut usize,
    search_open: bool,
    search_focused: &mut bool,
    result_count: usize,
    down: bool,
) {
    if result_count == 0 {
        return;
    }
    if down {
        if *search_focused {
            *search_focused = false;
            *selected = 0;
        } else {
            *selected = (*selected + 1).min(result_count - 1);
        }
    } else if !*search_focused {
        if search_open && *selected == 0 {
            *search_focused = true;
        } else if *selected > 0 {
            *selected -= 1;
        }
    }
}

fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0).replace('.', ",")
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0)).replace('.', ",")
    }
}

fn image_caption(info: clipboard::ImageInfo) -> String {
    format!(
        "{}×{} · {}",
        info.width,
        info.height,
        format_bytes(info.byte_len)
    )
}

fn entry_row_label(entry: &crate::storage::Entry) -> String {
    match entry.image {
        Some(info) => crate::lang::tf(
            "Immagine {}×{}",
            &[info.width.to_string(), info.height.to_string()],
        ),
        None => history_preview(&entry.text),
    }
}

fn entry_row_detail(entry: &crate::storage::Entry) -> String {
    match entry.image {
        Some(info) => format_bytes(info.byte_len),
        None => crate::lang::t(entry.kind.label()).to_owned(),
    }
}

fn history_preview(text: &str) -> String {
    let mut characters = text.chars();
    let preview = characters
        .by_ref()
        .take(100)
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    if characters.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

fn preview_format(kind: Option<clipboard::ContentKind>) -> (&'static str, bool) {
    kind.map_or(("", false), |kind| (kind.label(), kind.is_monospace()))
}

fn history_is_open() -> bool {
    if ui::is_headless() {
        with_runtime(|runtime| runtime.history_visible)
    } else {
        ui::history_window_visible()
    }
}

fn handle_history_key(vk: u32, scan_code: u32, down: bool) -> bool {
    if !ui::is_headless()
        && !ui::history_hwnd()
            .is_some_and(|hwnd| app_foreground().is_some_and(|foreground| foreground.0 == hwnd))
    {
        // The manager only reaches this path while focused in headless builds;
        // on a real desktop the Slint window handles its keys and other apps keep theirs.
        return false;
    }
    if vk == VK_TAB.0 as u32 {
        let visible = history_is_open();
        let (swallow, toggle) = with_runtime(|runtime| {
            let (swallow, toggle) = history_tab_edge(&mut runtime.history_tab, down, visible);
            if toggle {
                runtime.snippet_mode = !runtime.snippet_mode;
                runtime.history_search_open = false;
                runtime.history_search_focused = false;
                runtime.delete_confirmation = false;
                runtime.pending_snippet_delete = None;
                runtime.clear_history_confirmation = false;
                reset_quick_state(runtime);
            }
            (swallow, toggle)
        });
        if toggle {
            update_history_view();
            eprintln!(
                "[input] manager mode={}",
                if with_runtime(|runtime| runtime.snippet_mode) {
                    "snippet"
                } else {
                    "clipboard"
                }
            );
        }
        return visible && swallow;
    }
    if !history_is_open() {
        return false;
    }
    if matches!(
        vk,
        0x10 | 0x11 | 0x12 | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5
    ) {
        return false;
    }
    if !down {
        return true;
    }
    if with_runtime(|runtime| runtime.clear_history_confirmation) {
        if vk == VK_RETURN.0 as u32 {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
            confirm_clear_history();
        } else if vk == VK_ESCAPE.0 as u32 {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
            cancel_clear_history_confirmation();
        }
        return true;
    }
    if with_runtime(|runtime| runtime.delete_confirmation)
        && vk != VK_RETURN.0 as u32
        && vk != VK_ESCAPE.0 as u32
    {
        return true;
    }
    let control_down = app_key_down(VK_CONTROL.0 as u32);
    if control_down && vk == VK_K.0 as u32 {
        handle_quick_action(1, -1);
        return true;
    }
    if control_down && vk == VK_RETURN.0 as u32 {
        with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
        handle_quick_action(0, -1);
        return true;
    }
    if control_down
        && vk == VK_DELETE.0 as u32
        && app_key_down(VK_SHIFT.0 as u32)
        && !with_runtime(|runtime| runtime.snippet_mode)
    {
        begin_clear_history_confirmation();
        return true;
    }
    if control_down
        && vk == 0x54
        && !with_runtime(|runtime| runtime.snippet_mode || runtime.delete_confirmation)
    {
        toggle_history_kind_filter();
        return true;
    }
    if with_runtime(|runtime| runtime.quick_menu_open) {
        if vk == VK_ESCAPE.0 as u32 {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
            handle_quick_action(2, -1);
        } else if vk == VK_UP.0 as u32 {
            handle_quick_action(4, -1);
        } else if vk == VK_DOWN.0 as u32 {
            handle_quick_action(5, -1);
        } else if vk == VK_RETURN.0 as u32 {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
            handle_quick_action(3, -1);
        } else if vk == VK_TAB.0 as u32 {
            handle_quick_action(2, -1);
        }
        return true;
    }

    match vk {
        value if value == VK_UP.0 as u32 || value == VK_DOWN.0 as u32 => {
            navigate_history_selection(value == VK_DOWN.0 as u32);
        }
        value if value == VK_RETURN.0 as u32 => {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(value));
            if with_runtime(|runtime| runtime.delete_confirmation) {
                confirm_snippet_delete();
            } else if with_runtime(|runtime| runtime.snippet_mode) {
                paste_snippet_selection();
            } else {
                restore_history_selection();
            }
        }
        value if value == VK_ESCAPE.0 as u32 => {
            let (search_open, cancelled_delete) = with_runtime(|runtime| {
                runtime.history_key_up_to_swallow = Some(value);
                if runtime.delete_confirmation {
                    runtime.delete_confirmation = false;
                    runtime.pending_snippet_delete = None;
                    (false, true)
                } else if runtime.history_search_open {
                    reset_quick_state(runtime);
                    runtime.history_search_open = false;
                    runtime.history_search_focused = false;
                    if runtime.snippet_mode {
                        runtime.snippet_query.clear();
                    } else {
                        runtime.history_query.clear();
                    }
                    (true, false)
                } else {
                    (false, false)
                }
            });
            if search_open || cancelled_delete {
                on_ui_thread(update_history_view);
            } else {
                eprintln!("[input] manager closed by Escape");
                on_ui_thread(close_history);
            }
        }
        value if value == VK_F2.0 as u32 => {
            if with_runtime(|runtime| runtime.snippet_mode) {
                activate_history_window();
                on_ui_thread(|| {
                    handle_history_action(3, -1, "".into(), "".into(), "".into());
                });
            } else {
                activate_history_window();
                on_ui_thread(|| {
                    handle_history_action(13, -1, "".into(), "".into(), "".into());
                });
            }
        }
        value if value == VK_F3.0 as u32 => {
            if !with_runtime(|runtime| runtime.snippet_mode) {
                handle_history_action(20, -1, "".into(), "".into(), "".into());
            }
        }
        value if value == VK_INSERT.0 as u32 => {
            if with_runtime(|runtime| runtime.snippet_mode) {
                activate_history_window();
                on_ui_thread(|| {
                    handle_history_action(2, -1, "".into(), "".into(), "".into());
                });
            }
        }
        value if value == VK_DELETE.0 as u32 => {
            if with_runtime(|runtime| runtime.snippet_mode) {
                if !with_runtime(|runtime| runtime.delete_confirmation) {
                    begin_snippet_delete();
                }
            } else {
                delete_history_selection();
            }
        }
        value if value == VK_BACK.0 as u32 => {
            with_runtime(|runtime| {
                if runtime.history_search_open {
                    reset_quick_state(runtime);
                    if runtime.snippet_mode {
                        runtime.snippet_query.pop();
                        runtime.snippet_selected = 0;
                    } else {
                        runtime.history_query.pop();
                        runtime.history_selected = 0;
                    }
                    runtime.history_search_focused = true;
                }
            });
            update_history_view();
        }
        value if value == VK_SPACE.0 as u32 => {
            let control_down = app_key_down(VK_CONTROL.0 as u32);
            with_runtime(|runtime| {
                reset_quick_state(runtime);
                if !runtime.history_search_open || control_down {
                    runtime.history_search_open = true;
                    runtime.history_search_focused = true;
                } else if runtime.snippet_mode {
                    runtime.snippet_query.push(' ');
                } else {
                    runtime.history_query.push(' ');
                }
            });
            update_history_view();
        }
        _ => {
            let control_down = app_key_down(VK_CONTROL.0 as u32);
            let layout_window = if app_is_virtual() {
                None
            } else {
                app_foreground().map(|id| HWND(id.0 as *mut _))
            };
            if !control_down
                && let Some(text) = translate_search_key_for_window(layout_window, vk, scan_code)
            {
                with_runtime(|runtime| {
                    if runtime.history_search_open {
                        reset_quick_state(runtime);
                        if runtime.snippet_mode {
                            runtime.snippet_query.push_str(&text);
                        } else {
                            runtime.history_query.push_str(&text);
                        }
                        runtime.history_search_focused = true;
                    }
                });
                update_history_view();
            }
        }
    }
    true
}

fn navigate_history_selection(down: bool) {
    clear_quick_state();
    with_runtime(|runtime| {
        let count = if runtime.snippet_mode {
            runtime.snippet_matches.len()
        } else {
            runtime.history_matches.len()
        };
        if runtime.snippet_mode {
            navigate_history(
                &mut runtime.snippet_selected,
                runtime.history_search_open,
                &mut runtime.history_search_focused,
                count,
                down,
            );
        } else {
            navigate_history(
                &mut runtime.history_selected,
                runtime.history_search_open,
                &mut runtime.history_search_focused,
                count,
                down,
            );
        }
    });
    update_history_selection();
}

fn finish_toggle_pin(id: i64, result: Result<crate::storage::TogglePinOutcome, ()>) {
    match result {
        Ok(outcome) => {
            let changed = with_runtime(|runtime| {
                if !runtime.cache_loaded {
                    return false;
                }
                let mut removed = false;
                for removed_id in outcome.removed_ids {
                    removed |= runtime.cache.remove_entry(removed_id);
                }
                if outcome.pinned.is_none() {
                    removed |= runtime.cache.remove_entry(id);
                }
                if removed {
                    refresh_history_filters(runtime);
                    runtime.history_selected = runtime.cache.position_of_entry(
                        &runtime.history_matches,
                        id,
                        runtime.history_selected,
                    );
                }
                removed && runtime.history_visible
            });
            if changed {
                update_history_view();
            }
        }
        Err(()) => {
            eprintln!("[clipboard] could not toggle history pin");
            complete_write_failure(crate::lang::t("Impossibile aggiornare il fissaggio."));
        }
    }
}

fn toggle_history_pin() {
    clear_quick_state();
    let queued = with_runtime(|runtime| {
        let Some(entry) = selected_entry_in(runtime) else {
            return true;
        };
        let id = entry.id;
        let pinned = !entry.pinned;
        if runtime.writer.is_none() {
            return false;
        }
        runtime.cache.set_pinned(id, pinned);
        refresh_history_filters(runtime);
        runtime.history_selected =
            runtime
                .cache
                .position_of_entry(&runtime.history_matches, id, runtime.history_selected);
        let rules = runtime.settings.clipboard_rules();
        runtime.writer.as_ref().is_some_and(|writer| {
            writer.enqueue(move |history| {
                history.set_rules(rules);
                let result = history.toggle_pin_tracked(id).map_err(|_| ());
                queue_writer_completion(move || finish_toggle_pin(id, result));
            })
        })
    });
    if queued {
        schedule_writer_drain();
        update_history_view();
    } else {
        eprintln!("[clipboard] could not enqueue history pin");
        complete_write_failure(crate::lang::t("Impossibile aggiornare il fissaggio."));
    }
}

fn toggle_history_kind_filter() {
    with_runtime(|runtime| {
        if runtime.snippet_mode || runtime.delete_confirmation || runtime.clear_history_confirmation
        {
            return;
        }
        runtime.history_kind_filter = runtime.history_kind_filter.next();
        reset_quick_state(runtime);
        refresh_history_filters(runtime);
        runtime.history_selected = runtime
            .history_selected
            .min(runtime.history_matches.len().saturating_sub(1));
        runtime.quick_status = runtime.history_kind_filter.label().to_owned();
    });
    update_history_view();
}

fn begin_clear_history_confirmation() {
    with_runtime(|runtime| {
        if runtime.snippet_mode || runtime.clear_history_confirmation {
            return;
        }
        reset_quick_state(runtime);
        runtime.clear_history_confirmation = true;
    });
    update_history_view();
}

fn cancel_clear_history_confirmation() {
    with_runtime(|runtime| {
        runtime.clear_history_confirmation = false;
        runtime.quick_status.clear();
        runtime.quick_status_error = false;
    });
    update_history_view();
}

fn confirm_clear_history() {
    let queued = with_runtime(|runtime| {
        runtime.clear_history_confirmation = false;
        runtime.quick_status.clear();
        if runtime.writer.is_none() {
            return false;
        }
        runtime.cache.remove_unpinned_entries();
        refresh_history_filters(runtime);
        runtime.history_selected = runtime
            .history_selected
            .min(runtime.history_matches.len().saturating_sub(1));
        runtime.writer.as_ref().is_some_and(|writer| {
            writer.enqueue(move |history| {
                if history.clear_unpinned_history().is_err() {
                    queue_writer_completion(|| {
                        complete_write_failure(crate::lang::t(
                            "Impossibile svuotare la cronologia.",
                        ));
                    });
                }
            })
        })
    });
    if queued {
        schedule_writer_drain();
        update_history_view();
    } else {
        complete_write_failure(crate::lang::t("Impossibile svuotare la cronologia."));
    }
}

fn delete_history_selection() {
    clear_quick_state();
    let queued = with_runtime(|runtime| {
        let Some(id) = selected_entry_in(runtime).map(|entry| entry.id) else {
            return true;
        };
        if runtime.writer.is_none() {
            return false;
        }
        runtime.cache.remove_entry(id);
        refresh_history_filters(runtime);
        runtime.history_selected = runtime
            .history_selected
            .min(runtime.history_matches.len().saturating_sub(1));
        runtime.writer.as_ref().is_some_and(|writer| {
            writer.enqueue(move |history| {
                if history.remove(id).is_err() {
                    queue_writer_completion(|| {
                        eprintln!("[clipboard] could not remove history entry");
                        complete_write_failure(crate::lang::t("Impossibile rimuovere l'elemento."));
                    });
                }
            })
        })
    });
    if queued {
        schedule_writer_drain();
        update_history_view();
    } else {
        eprintln!("[clipboard] could not enqueue history delete");
        complete_write_failure(crate::lang::t("Impossibile rimuovere l'elemento."));
    }
}

fn restore_history_selection() {
    let pending = with_runtime(|runtime| runtime.quick_pending_text.clone());
    if let Some(text) = pending {
        paste_selected_text(&text);
        return;
    }
    let entry = with_runtime(|runtime| selected_entry_in(runtime).cloned());
    let Some(entry) = entry else {
        return;
    };
    if let Some(info) = entry.image {
        let png = with_runtime(|runtime| runtime.history.image_png(entry.id).ok().flatten());
        let Some(png) = png else {
            eprintln!("[clipboard] could not load selected image for paste");
            return;
        };
        paste_selected_image(&png, info.width, info.height);
    } else {
        paste_selected_text(&entry.text);
    }
}

fn paste_snippet_selection() {
    let pending = with_runtime(|runtime| runtime.quick_pending_text.clone());
    if let Some(text) = pending {
        paste_selected_text(&text);
        return;
    }
    let Some(snippet) = selected_snippet() else {
        return;
    };
    paste_selected_text(&snippet.content);
}

fn paste_selected_text(text: &str) {
    if app_clipboard_write(text).is_err() {
        eprintln!("[clipboard] could not prepare selected text for paste");
        return;
    }
    finish_clipboard_paste();
}

fn paste_selected_image(png: &[u8], width: u32, height: u32) {
    if app_clipboard_write_image(png, width, height).is_err() {
        eprintln!("[clipboard] could not prepare selected image for paste");
        return;
    }
    finish_clipboard_paste();
}

fn finish_clipboard_paste() {
    let destination = with_runtime(|runtime| runtime.history_destination);
    close_history();
    if let Some(destination) = destination {
        if !app_window_exists(destination) {
            eprintln!("[clipboard] original window is no longer available; content remains copied");
            return;
        }
        app_set_foreground(destination);
        with_runtime(|runtime| {
            runtime.pending_history_paste =
                Some((destination, Instant::now() + Duration::from_secs(1)));
        });
        schedule_history_paste();
    }
}

fn schedule_history_paste() {
    HISTORY_PASTE_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(25),
            attempt_history_paste,
        );
    });
}

fn attempt_history_paste() {
    let pending = with_runtime(|runtime| runtime.pending_history_paste);
    let Some((destination, deadline)) = pending else {
        return;
    };
    if Instant::now() >= deadline {
        with_runtime(|runtime| runtime.pending_history_paste = None);
        eprintln!("[clipboard] automatic paste timed out; content remains copied");
        return;
    }
    if app_key_down(VK_CONTROL.0 as u32) {
        schedule_history_paste();
        return;
    }
    if app_foreground() != Some(destination) || !app_window_exists(destination) {
        with_runtime(|runtime| runtime.pending_history_paste = None);
        eprintln!("[clipboard] focus changed; content remains copied");
        return;
    }
    with_runtime(|runtime| runtime.pending_history_paste = None);
    let events = shortcuts::paste_events();
    match app_send_events(&events) {
        Ok(()) => record_delivery(Some(destination), &events, "paste"),
        Err(_) => eprintln!("[clipboard] automatic paste failed; text remains copied"),
    }
}

fn set_clipboard_text(text: &str) -> Result<(), ()> {
    let owner = TRAY.with(|tray| tray.borrow().as_ref().map(|tray| tray.hwnd));
    let wide = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        let memory =
            GlobalAlloc(GMEM_MOVEABLE, wide.len() * std::mem::size_of::<u16>()).map_err(|_| ())?;
        let pointer = GlobalLock(memory).cast::<u16>();
        if pointer.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), pointer, wide.len());
        let _ = GlobalUnlock(memory);
        if OpenClipboard(owner).is_err() {
            let _ = GlobalFree(Some(memory));
            return Err(());
        }
        let result = EmptyClipboard()
            .and_then(|()| {
                SetClipboardData(
                    CF_UNICODETEXT,
                    Some(windows::Win32::Foundation::HANDLE(memory.0)),
                )
            })
            .map(|_| ());
        if result.is_err() {
            let _ = GlobalFree(Some(memory));
        } else {
            let sequence = GetClipboardSequenceNumber();
            with_runtime(|runtime| runtime.own_clipboard_sequence = Some(sequence));
        }
        let _ = CloseClipboard();
        result.map_err(|_| ())
    }
}

fn alloc_global_bytes(bytes: &[u8]) -> Result<windows::Win32::Foundation::HGLOBAL, ()> {
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) }.map_err(|_| ())?;
    let pointer = unsafe { GlobalLock(memory) }.cast::<u8>();
    if pointer.is_null() {
        let _ = unsafe { GlobalFree(Some(memory)) };
        return Err(());
    }
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len()) };
    let _ = unsafe { GlobalUnlock(memory) };
    Ok(memory)
}

fn set_clipboard_image(png: &[u8]) -> Result<(), ()> {
    let dib = images::png_to_dib(png).ok_or(())?;
    let png_memory = alloc_global_bytes(png)?;
    let dib_memory = match alloc_global_bytes(&dib) {
        Ok(memory) => memory,
        Err(()) => {
            let _ = unsafe { GlobalFree(Some(png_memory)) };
            return Err(());
        }
    };
    let owner = TRAY.with(|tray| tray.borrow().as_ref().map(|tray| tray.hwnd));
    unsafe {
        if OpenClipboard(owner).is_err() {
            let _ = GlobalFree(Some(png_memory));
            let _ = GlobalFree(Some(dib_memory));
            return Err(());
        }
        if EmptyClipboard().is_err() {
            let _ = GlobalFree(Some(png_memory));
            let _ = GlobalFree(Some(dib_memory));
            let _ = CloseClipboard();
            return Err(());
        }
        let png_result = SetClipboardData(
            clipboard_png_format(),
            Some(windows::Win32::Foundation::HANDLE(png_memory.0)),
        );
        if png_result.is_err() {
            let _ = GlobalFree(Some(png_memory));
        }
        let dib_result = SetClipboardData(
            CF_DIB,
            Some(windows::Win32::Foundation::HANDLE(dib_memory.0)),
        );
        if dib_result.is_err() {
            let _ = GlobalFree(Some(dib_memory));
        }
        let result = if png_result.is_ok() || dib_result.is_ok() {
            let sequence = GetClipboardSequenceNumber();
            with_runtime(|runtime| runtime.own_clipboard_sequence = Some(sequence));
            Ok(())
        } else {
            Err(())
        };
        let _ = CloseClipboard();
        result
    }
}

#[cfg(debug_assertions)]
fn write_dib_only_to_clipboard(dib: &[u8]) -> Result<(), ()> {
    let memory = alloc_global_bytes(dib)?;
    let owner = TRAY.with(|tray| tray.borrow().as_ref().map(|tray| tray.hwnd));
    unsafe {
        if OpenClipboard(owner).is_err() {
            let _ = GlobalFree(Some(memory));
            return Err(());
        }
        if EmptyClipboard().is_err() {
            let _ = GlobalFree(Some(memory));
            let _ = CloseClipboard();
            return Err(());
        }
        let result = SetClipboardData(CF_DIB, Some(windows::Win32::Foundation::HANDLE(memory.0)));
        if result.is_err() {
            let _ = GlobalFree(Some(memory));
            let _ = CloseClipboard();
            return Err(());
        }
        let sequence = GetClipboardSequenceNumber();
        with_runtime(|runtime| runtime.own_clipboard_sequence = Some(sequence));
        let _ = CloseClipboard();
        Ok(())
    }
}

fn handle_catalog_key(vk: u32, down: bool) -> Option<bool> {
    let (swallow, action) = with_runtime(|runtime| {
        let catalog_active = runtime.monitor == MonitorState::Running
            && runtime.session.is_visible()
            && runtime.active_catalog.is_some();
        let (swallow, action) = catalog_key_decision(
            &mut runtime.catalog_consumed_keys,
            vk,
            down,
            catalog_active,
            runtime.pending_catalog_restore.is_some(),
        );
        if action == Some(CatalogKeyAction::RequestRestore)
            && let Some((app_id, shortcut, selected)) = selected_catalog_shortcut(runtime)
        {
            runtime.pending_catalog_restore = Some(PendingCatalogRestore {
                app_id,
                shortcut_id: shortcut.id,
            });
            runtime
                .session
                .set_selected(selected, runtime.visible_indices.len());
        }
        (swallow, action)
    });
    if !swallow {
        return None;
    }

    match action {
        Some(CatalogKeyAction::ToggleFavorite) => toggle_catalog_favorite(),
        Some(CatalogKeyAction::RequestRestore) => {
            if with_runtime(|runtime| runtime.pending_catalog_restore.is_some()) {
                ui::set_status(crate::lang::t(
                    "Ripristinare i tasti predefiniti? Invio conferma · Esc annulla",
                ));
            }
        }
        Some(CatalogKeyAction::ConfirmRestore) => restore_catalog_default_keys(),
        Some(CatalogKeyAction::CancelRestore) => cancel_catalog_restore(),
        None => {}
    }
    Some(true)
}

fn catalog_key_decision(
    consumed_keys: &mut HashSet<u32>,
    vk: u32,
    down: bool,
    catalog_active: bool,
    confirming_restore: bool,
) -> (bool, Option<CatalogKeyAction>) {
    if !down {
        return (consumed_keys.remove(&vk), None);
    }
    if consumed_keys.contains(&vk) {
        return (true, None);
    }
    if !catalog_active {
        return (false, None);
    }
    if confirming_restore {
        if is_modifier_key(vk) {
            return (false, None);
        }
        consumed_keys.insert(vk);
        return (
            true,
            match vk {
                value if value == VK_RETURN.0 as u32 => Some(CatalogKeyAction::ConfirmRestore),
                value if value == VK_ESCAPE.0 as u32 => Some(CatalogKeyAction::CancelRestore),
                _ => None,
            },
        );
    }
    let action = match vk {
        value if value == VK_F2.0 as u32 => Some(CatalogKeyAction::ToggleFavorite),
        value if value == VK_F3.0 as u32 => Some(CatalogKeyAction::RequestRestore),
        _ => None,
    };
    if action.is_some() {
        consumed_keys.insert(vk);
    }
    (action.is_some(), action)
}

fn is_modifier_key(vk: u32) -> bool {
    matches!(
        vk,
        0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5
    )
}

fn navigate_shortcut_grid(vk: u32) -> bool {
    let (handled, selected) = with_runtime(|runtime| {
        if !runtime.session.is_visible() {
            return (false, None);
        }
        let count = runtime.visible_indices.len();
        let current = runtime.session.selected().unwrap_or(0);
        let favorite_count = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| visible_catalog_favorite_count(catalog, &runtime.visible_indices))
            .unwrap_or(0);
        let selected = grid_neighbor(current, count, favorite_count, vk).unwrap_or(current);
        (true, runtime.session.set_selected(selected, count))
    });
    if let Some(selected) = selected {
        ui::set_current(selected);
    }
    handled
}

fn grid_neighbor(current: usize, count: usize, favorite_count: usize, key: u32) -> Option<usize> {
    if count == 0 || current >= count {
        return None;
    }
    let favorite_count = favorite_count.min(5).min(count);
    if current < favorite_count {
        return match key {
            value if value == VK_LEFT.0 as u32 => current.checked_sub(1),
            value if value == VK_RIGHT.0 as u32 => {
                (current + 1 < favorite_count).then_some(current + 1)
            }
            value if value == VK_DOWN.0 as u32 => {
                let grid_count = count - favorite_count;
                if grid_count > 0 {
                    Some(favorite_count + current.min(2).min(grid_count - 1))
                } else {
                    None
                }
            }
            _ => None,
        };
    }

    let grid_index = current - favorite_count;
    let column = grid_index % 3;
    let row_start = favorite_count + grid_index / 3 * 3;
    let row_end = (row_start + 3).min(count);
    match key {
        value if value == VK_LEFT.0 as u32 => (current > row_start).then(|| current - 1),
        value if value == VK_RIGHT.0 as u32 => (current + 1 < row_end).then_some(current + 1),
        value if value == VK_UP.0 as u32 => {
            if grid_index < 3 {
                if favorite_count > 0 {
                    Some(column.min(favorite_count - 1))
                } else {
                    None
                }
            } else {
                Some(current - 3)
            }
        }
        value if value == VK_DOWN.0 as u32 => {
            let next_row_start = row_start + 3;
            let next_row_count = count.saturating_sub(next_row_start).min(3);
            if next_row_count > 0 {
                Some(next_row_start + column.min(next_row_count - 1))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn selected_catalog_shortcut(runtime: &Runtime) -> Option<(i64, CatalogShortcut, usize)> {
    let catalog = runtime.active_catalog.as_ref()?;
    let selected = runtime.session.selected()?;
    let catalog_index = *runtime.visible_indices.get(selected)?;
    Some((
        catalog.id,
        catalog.shortcuts.get(catalog_index)?.clone(),
        selected,
    ))
}

fn toggle_catalog_favorite() {
    let selected = with_runtime(|runtime| selected_catalog_shortcut(runtime));
    let Some((app_id, shortcut, _)) = selected else {
        return;
    };
    let changed =
        with_runtime(|runtime| runtime.history.toggle_catalog_favorite(app_id, shortcut.id));
    match changed {
        Ok(Some(starred)) => {
            with_runtime(invalidate_catalog_cache);
            refresh_catalog_view(shortcut.id);
            ui::set_status(if starred {
                crate::lang::t("Preferita aggiunta · F2 alterna · F3 ripristina i predefiniti")
            } else {
                crate::lang::t("Preferita rimossa · F2 alterna · F3 ripristina i predefiniti")
            });
        }
        Ok(None) => eprintln!("[catalog] selected shortcut no longer exists"),
        Err(error) => {
            eprintln!("[catalog] could not toggle favorite: {error}");
            ui::set_status(crate::lang::t("Impossibile aggiornare il preferito"));
        }
    }
}

fn restore_catalog_default_keys() {
    let pending = with_runtime(|runtime| runtime.pending_catalog_restore.take());
    let Some(pending) = pending else {
        return;
    };
    let restored = with_runtime(|runtime| {
        runtime
            .history
            .restore_catalog_default_keys(pending.app_id, pending.shortcut_id)
    });
    match restored {
        Ok(Some(changed)) => {
            with_runtime(invalidate_catalog_cache);
            refresh_catalog_view(pending.shortcut_id);
            ui::set_status(if changed {
                crate::lang::t("Tasti predefiniti ripristinati · F2 preferita · F3 ripristina")
            } else {
                crate::lang::t(
                    "La scorciatoia usa già i tasti predefiniti · F2 preferita · F3 ripristina",
                )
            });
        }
        Ok(None) => {
            eprintln!("[catalog] selected shortcut no longer exists");
            ui::set_status(crate::lang::t("La scorciatoia non esiste più"));
        }
        Err(error) => {
            eprintln!("[catalog] could not restore default keys: {error}");
            ui::set_status(crate::lang::t(
                "Impossibile ripristinare i tasti predefiniti",
            ));
        }
    }
}

fn cancel_catalog_restore() {
    let name = with_runtime(|runtime| {
        runtime.pending_catalog_restore = None;
        runtime
            .active_catalog
            .as_ref()
            .map(|catalog| catalog.name.clone())
    });
    if let Some(name) = name {
        ui::set_status(&catalog_action_status(&name));
    }
}

fn refresh_catalog_view(selected_shortcut_id: i64) {
    let refreshed: rusqlite::Result<RefreshedCatalogView> = with_runtime(|runtime| {
        let Some(app_id) = runtime.active_catalog.as_ref().map(|catalog| catalog.id) else {
            return Ok(None);
        };
        let Some(profile) = runtime.history.catalog_profile_by_id(app_id)? else {
            runtime.active_catalog = None;
            runtime.visible_indices.clear();
            return Ok(None);
        };
        let query = runtime.search_query.clone();
        let indices = matching_catalog_indices(&profile, &query);
        let selected = catalog_selection_for_id(&profile, &indices, selected_shortcut_id);
        let selected = runtime
            .session
            .set_selected(selected, indices.len())
            .unwrap_or(0);
        let (labels, favorites, favorite_count) = visible_catalog_view(&profile, &indices);
        runtime.visible_indices = indices;
        runtime.active_catalog = Some(profile);
        Ok(Some((
            labels,
            favorites,
            favorite_count,
            selected,
            query,
            runtime.session.is_searching(),
        )))
    });
    match refreshed {
        Ok(Some((labels, favorites, _favorite_count, selected, query, searching))) => {
            ui::set_entry_labels(&labels, &favorites);
            ui::set_search(&query, searching);
            ui::set_current(selected);
        }
        Ok(None) => ui::set_entry_labels(&[], &[]),
        Err(error) => eprintln!("[catalog] could not refresh shortcuts: {error}"),
    }
}

fn catalog_action_status(name: &str) -> String {
    crate::lang::tf(
        "{} · F2 preferita · F3 ripristina i predefiniti",
        &[name.to_owned()],
    )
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
        v if v == VK_UP.0 as u32
            || v == VK_DOWN.0 as u32
            || v == VK_LEFT.0 as u32
            || v == VK_RIGHT.0 as u32 =>
        {
            let _ = navigate_shortcut_grid(v);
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
        let indices = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| matching_catalog_indices(catalog, ""))
            .unwrap_or_else(|| shortcuts::matching_indices(profile, ""));
        let labels = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| visible_catalog_view(catalog, &indices));
        runtime.visible_indices = indices.clone();
        Some((profile, indices, labels))
    });
    let Some((profile, indices, labels)) = started else {
        return false;
    };
    if let Some((labels, favorites, _)) = labels {
        ui::set_entry_labels(&labels, &favorites);
    } else {
        ui::set_entries(shortcuts::profile(profile), &indices);
    }
    ui::set_search("", true);
    ui::set_current(0);
    let status = with_runtime(|runtime| {
        runtime
            .active_catalog
            .as_ref()
            .map(|catalog| catalog_action_status(&catalog.name))
            .unwrap_or_else(|| {
                crate::lang::tf(
                    "{} · ricerca · Invio seleziona · Esc pulisce/annulla",
                    &[crate::lang::t(shortcuts::profile(profile).name).to_owned()],
                )
            })
    });
    ui::set_status(&status);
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
        let indices = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| matching_catalog_indices(catalog, &query))
            .unwrap_or_else(|| shortcuts::matching_indices(profile, &query));
        let labels = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| visible_catalog_view(catalog, &indices));
        runtime.visible_indices = indices.clone();
        Some((profile, query, indices, labels))
    });
    if let Some((profile, query, indices, labels)) = updated {
        if let Some((labels, favorites, _)) = labels {
            ui::set_entry_labels(&labels, &favorites);
        } else {
            ui::set_entries(shortcuts::profile(profile), &indices);
        }
        ui::set_search(&query, true);
        ui::set_current(0);
    }
}

fn clear_search_or_cancel() {
    let (closed_search, action, hwnd) = with_runtime(|runtime| {
        if runtime.session.stop_search() {
            runtime.search_query.clear();
            let Some(profile) = runtime.session.profile() else {
                return (None, None, runtime.overlay_hwnd);
            };
            let indices = runtime
                .active_catalog
                .as_ref()
                .map(|catalog| matching_catalog_indices(catalog, ""))
                .unwrap_or_else(|| shortcuts::matching_indices(profile, ""));
            let labels = runtime
                .active_catalog
                .as_ref()
                .map(|catalog| visible_catalog_view(catalog, &indices));
            runtime.visible_indices = indices.clone();
            runtime.session.set_selected(0, indices.len());
            (Some((profile, indices, labels)), None, runtime.overlay_hwnd)
        } else {
            (None, runtime.session.cancel(), runtime.overlay_hwnd)
        }
    });
    if let Some((profile, indices, labels)) = closed_search {
        if let Some((labels, favorites, _)) = labels {
            ui::set_entry_labels(&labels, &favorites);
        } else {
            ui::set_entries(shortcuts::profile(profile), &indices);
        }
        ui::set_search("", false);
        ui::set_current(0);
        let status = with_runtime(|runtime| {
            runtime
                .active_catalog
                .as_ref()
                .map(|catalog| catalog_action_status(&catalog.name))
                .unwrap_or_else(|| {
                    crate::lang::tf(
                        "{} · Spazio per cercare · rilascia Ctrl per annullare",
                        &[crate::lang::t(shortcuts::profile(profile).name).to_owned()],
                    )
                })
        });
        ui::set_status(&status);
    } else {
        dispatch(action, hwnd);
    }
}

fn confirm_selection(search_only: bool) -> bool {
    let target_exists =
        with_runtime(|runtime| runtime.session.destination()).is_some_and(app_window_exists);
    let foreground = app_foreground();
    let (action, hwnd) = with_runtime(|runtime| {
        if search_only && runtime.visible_indices.is_empty() {
            return (None, runtime.overlay_hwnd);
        }
        let action =
            runtime
                .session
                .confirm(foreground, target_exists)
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
    let window = if app_is_virtual() {
        None
    } else {
        Some(HWND(destination.0 as *mut _))
    };
    translate_search_key_for_window(window, vk, scan_code)
}

fn translate_search_key_for_window(
    window: Option<HWND>,
    vk: u32,
    scan_code: u32,
) -> Option<String> {
    let thread_id = match window {
        Some(window) => unsafe { GetWindowThreadProcessId(window, None) },
        None => 0,
    };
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
        if app_key_down(modifier as u32) {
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

fn catalog_labels(catalog: &CatalogProfile) -> Vec<String> {
    catalog.shortcuts.iter().map(catalog_label).collect()
}

fn visible_catalog_labels(labels: &[String], indices: &[usize]) -> Vec<String> {
    indices
        .iter()
        .filter_map(|index| labels.get(*index).cloned())
        .collect()
}

fn visible_catalog_view(
    catalog: &CatalogProfile,
    indices: &[usize],
) -> (Vec<String>, Vec<bool>, usize) {
    let labels = catalog_labels(catalog);
    (
        visible_catalog_labels(&labels, indices),
        indices
            .iter()
            .filter_map(|index| catalog.shortcuts.get(*index))
            .map(|shortcut| shortcut.starred)
            .collect::<Vec<_>>(),
        visible_catalog_favorite_count(catalog, indices),
    )
}

fn visible_catalog_favorite_count(catalog: &CatalogProfile, indices: &[usize]) -> usize {
    indices
        .iter()
        .take_while(|index| {
            catalog
                .shortcuts
                .get(**index)
                .is_some_and(|shortcut| shortcut.starred)
        })
        .take(5)
        .count()
}

fn catalog_label(shortcut: &CatalogShortcut) -> String {
    let keys = serde_json::from_str::<Vec<String>>(&shortcut.keys_storage)
        .unwrap_or_default()
        .into_iter()
        .map(|key| {
            key.chars()
                .map(|character| {
                    if character.is_control() {
                        ' '
                    } else {
                        character
                    }
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("+");
    let favorite = if shortcut.starred { "★ " } else { "" };
    if keys.is_empty() {
        format!("{favorite}{}", shortcut.description)
    } else {
        format!("{favorite}{keys} — {}", shortcut.description)
    }
}

fn matching_catalog_indices(catalog: &CatalogProfile, query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    catalog
        .shortcuts
        .iter()
        .enumerate()
        .filter_map(|(index, shortcut)| {
            catalog_label(shortcut)
                .to_lowercase()
                .contains(&query)
                .then_some(index)
        })
        .collect()
}

fn catalog_selection_for_id(
    catalog: &CatalogProfile,
    visible_indices: &[usize],
    shortcut_id: i64,
) -> usize {
    visible_indices
        .iter()
        .position(|index| catalog.shortcuts[*index].id == shortcut_id)
        .unwrap_or(0)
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
    if event == EVENT_SYSTEM_FOREGROUND {
        let history_window = ui::history_hwnd();
        let buddybar_window = ui::buddybar_hwnd();
        // Foreground events can arrive late; check the current window, not the event's stale HWND.
        let foreground = app_foreground().map(|id| id.0);
        let (history_activating, buddybar_activating, buddybar_visible) = with_runtime(|runtime| {
            (
                runtime.history_activating,
                runtime.buddybar_activating,
                runtime.buddybar_visible,
            )
        });
        let close = history_foreground_closes(
            history_activating,
            history_is_open(),
            history_window,
            foreground,
        );
        if close {
            close_history();
        }
        if buddybar_foreground_closes(
            buddybar_activating,
            buddybar_visible,
            buddybar_window,
            foreground,
        ) {
            close_buddybar();
        }
        if tray_menu_foreground_closes(
            TRAY_MENU_SHOWN_AT.with(Cell::get),
            Instant::now(),
            ui::tray_menu_hwnd(),
            foreground,
        ) {
            close_tray_menu();
        }
    }
    let foreground = if event == EVENT_SYSTEM_FOREGROUND {
        window_id(hwnd)
    } else {
        app_foreground()
    };
    apply_foreground_to_session(foreground);
}

fn history_should_close(
    history_visible: bool,
    history_window: Option<isize>,
    foreground_window: Option<isize>,
) -> bool {
    history_visible && foreground_window != history_window
}

fn history_foreground_closes(
    activating: bool,
    history_open: bool,
    history_window: Option<isize>,
    foreground_window: Option<isize>,
) -> bool {
    !activating && history_should_close(history_open, history_window, foreground_window)
}

fn buddybar_foreground_closes(
    activating: bool,
    buddybar_visible: bool,
    buddybar_window: Option<isize>,
    foreground_window: Option<isize>,
) -> bool {
    !activating && buddybar_visible && foreground_window != buddybar_window
}

fn timer_fired() {
    let destination = with_runtime(|runtime| runtime.session.destination());
    let profile = destination
        .map(profile_for_window)
        .unwrap_or(shortcuts::ProfileId::Generic);
    let foreground = app_foreground();
    let target_exists =
        with_runtime(|runtime| runtime.session.destination()).is_some_and(app_window_exists);
    let (action, hwnd) = with_runtime(|runtime| {
        runtime.timer_active = false;
        (
            runtime.session.timer_with_delay(
                runtime.started.elapsed(),
                foreground,
                target_exists,
                profile,
                Duration::from_millis(u64::from(runtime.settings.hold_delay_ms())),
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

fn start_preview_timer(delay_ms: u32) {
    PREVIEW_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(u64::from(delay_ms)),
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
            let executable_path = app_window_executable(destination);
            let catalog = executable_path
                .as_deref()
                .and_then(|path| path.rsplit(['\\', '/']).next())
                .and_then(|executable| {
                    with_runtime(|runtime| catalog_profile_cached(runtime, executable))
                });
            let overlay_icon = catalog.as_ref().and_then(|catalog| {
                catalog.icon_revision.and_then(|revision| {
                    with_runtime(|runtime| {
                        ui::profile_icon_image(catalog.id, revision, || {
                            runtime
                                .history
                                .effective_icon(catalog.id)
                                .ok()
                                .flatten()
                                .map(|icon| icon.png)
                        })
                    })
                })
            });
            let auto_icon_request = catalog
                .as_ref()
                .zip(executable_path.as_ref())
                .map(|(catalog, path)| (catalog.id, PathBuf::from(path)));
            let indices = catalog
                .as_ref()
                .map(|catalog| matching_catalog_indices(catalog, ""))
                .unwrap_or_else(|| (0..selected_profile.shortcuts.len()).collect());
            let labels = catalog
                .as_ref()
                .map(|catalog| visible_catalog_view(catalog, &indices));
            let profile_name = catalog
                .as_ref()
                .map(|catalog| catalog.name.as_str())
                .unwrap_or(selected_profile.name)
                .to_owned();
            let is_catalog = catalog.is_some();
            with_runtime(|runtime| {
                runtime.search_query.clear();
                runtime.visible_indices = indices.clone();
                runtime.active_catalog = catalog;
                runtime.pending_catalog_restore = None;
            });
            if let Some((labels, favorites, _)) = labels {
                ui::set_entry_labels(&labels, &favorites);
            } else {
                ui::set_entries(selected_profile, &indices);
            }
            ui::set_search("", false);
            ui::set_current(0);
            ui::set_overlay_icon(overlay_icon);
            ui::set_status(&if is_catalog {
                catalog_action_status(&profile_name)
            } else {
                crate::lang::tf(
                    "{} · Spazio per cercare · rilascia Ctrl per annullare",
                    std::slice::from_ref(&profile_name),
                )
            });
            show_overlay(hwnd, destination);
            if let Some((profile_id, path)) = auto_icon_request {
                schedule_auto_icon_extraction(profile_id, path);
            }
            eprintln!(
                "[session] preview ready; destination HWND={:#x}",
                destination.0
            );
        }
        Action::Hide => {
            with_runtime(|runtime| {
                runtime.active_catalog = None;
                runtime.pending_catalog_restore = None;
            });
            hide_overlay(hwnd);
            eprintln!("[session] cancelled");
        }
        Action::Confirm {
            destination,
            profile,
            selected,
        } => {
            hide_overlay(hwnd);
            with_runtime(|runtime| runtime.pending_catalog_restore = None);
            let catalog_choice = with_runtime(|runtime| {
                runtime
                    .active_catalog
                    .as_ref()
                    .map(|catalog| (catalog.id, catalog.shortcuts.get(selected).cloned()))
            });
            match catalog_choice {
                Some((app_id, Some(shortcut))) => {
                    match shortcuts::catalog_key_events(&shortcut.keys_storage) {
                        Ok(events) => {
                            with_runtime(|runtime| {
                                runtime.pending_catalog_delivery = Some(CatalogDelivery {
                                    destination,
                                    app_id,
                                    shortcut_id: shortcut.id,
                                    events,
                                    label: catalog_label(&shortcut),
                                });
                                runtime.active_catalog = None;
                            });
                            attempt_catalog_delivery();
                        }
                        Err(error) => {
                            with_runtime(|runtime| runtime.active_catalog = None);
                            eprintln!("[delivery] catalog shortcut is not executable: {error}");
                        }
                    }
                    return;
                }
                Some((_, None)) => {
                    with_runtime(|runtime| runtime.active_catalog = None);
                    eprintln!("[delivery] catalog selection no longer exists");
                    return;
                }
                None => {}
            }
            with_runtime(|runtime| {
                runtime.active_catalog = None;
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
    let control_down = app_key_down(VK_CONTROL.0 as u32);
    let foreground = app_foreground();
    let target_exists = app_window_exists(destination);
    if foreground != Some(destination) || !target_exists {
        with_runtime(|runtime| runtime.pending_delivery = None);
        eprintln!("[delivery] cancelled; original window is no longer foreground");
        return;
    }
    if !app::delivery_is_ready(destination, foreground, target_exists, control_down) {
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
    match app_send_events(&events) {
        Ok(()) => {
            record_delivery(
                Some(destination),
                &events,
                ui::selected_entry(profile, selected),
            );
            eprintln!(
                "[delivery] sent {:?} to foreground HWND={:#x}",
                ui::selected_entry(profile, selected),
                destination.0
            );
        }
        Err(error) => eprintln!("[delivery] failed: {error}"),
    }
}

fn attempt_catalog_delivery() {
    let delivery = with_runtime(|runtime| {
        runtime.pending_catalog_delivery.as_ref().map(|delivery| {
            (
                delivery.destination,
                delivery.app_id,
                delivery.shortcut_id,
                delivery.events.clone(),
                delivery.label.clone(),
            )
        })
    });
    let Some((destination, app_id, shortcut_id, events, label)) = delivery else {
        return;
    };
    let foreground = app_foreground();
    let target_exists = app_window_exists(destination);
    if foreground != Some(destination) || !target_exists {
        with_runtime(|runtime| runtime.pending_catalog_delivery = None);
        eprintln!("[delivery] cancelled; original window is no longer foreground");
        return;
    }
    let control_down = app_key_down(VK_CONTROL.0 as u32);
    if !app::delivery_is_ready(destination, foreground, target_exists, control_down) {
        DELIVERY_TIMER.with(|timer| {
            timer.borrow_mut().start(
                slint::TimerMode::SingleShot,
                std::time::Duration::from_millis(10),
                attempt_catalog_delivery,
            );
        });
        return;
    }
    with_runtime(|runtime| runtime.pending_catalog_delivery = None);
    match app_send_events(&events) {
        Ok(()) => {
            record_delivery(Some(destination), &events, &label);
            let queued = with_runtime(|runtime| {
                runtime.writer.as_ref().is_some_and(|writer| {
                    writer.enqueue(move |history| {
                        if let Err(error) = history.record_catalog_usage(app_id, shortcut_id) {
                            eprintln!("[catalog] could not record shortcut use: {error}");
                        } else {
                            queue_writer_completion(|| {
                                with_runtime(invalidate_catalog_cache);
                            });
                        }
                    })
                })
            });
            if !queued {
                eprintln!("[catalog] could not enqueue shortcut use");
            }
            eprintln!(
                "[delivery] sent {label:?} to foreground HWND={:#x}",
                destination.0
            );
        }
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
    let mut flags = Default::default();
    if !event.pressed {
        flags |= KEYEVENTF_KEYUP;
    }
    if matches!(
        event.key,
        ShortcutKey::Windows
            | ShortcutKey::Named(
                NamedKey::Delete
                    | NamedKey::Insert
                    | NamedKey::Home
                    | NamedKey::End
                    | NamedKey::PageUp
                    | NamedKey::PageDown
                    | NamedKey::Left
                    | NamedKey::Up
                    | NamedKey::Right
                    | NamedKey::Down
                    | NamedKey::NumpadDivide
            )
    ) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    Ok(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: flags,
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
        ShortcutKey::Alt => 0x12,
        ShortcutKey::Windows => 0x5B,
        ShortcutKey::Letter(letter @ b'A'..=b'Z') => u16::from(letter),
        ShortcutKey::Digit(number @ 0..=9) => 0x30 + u16::from(number),
        ShortcutKey::Function(number @ 1..=24) => 0x70 + u16::from(number - 1),
        ShortcutKey::Named(key) => match key {
            NamedKey::Backspace => 0x08,
            NamedKey::Tab => 0x09,
            NamedKey::Enter => 0x0D,
            NamedKey::Escape => 0x1B,
            NamedKey::Space => 0x20,
            NamedKey::Delete => 0x2E,
            NamedKey::Insert => 0x2D,
            NamedKey::Home => 0x24,
            NamedKey::End => 0x23,
            NamedKey::PageUp => 0x21,
            NamedKey::PageDown => 0x22,
            NamedKey::Left => 0x25,
            NamedKey::Up => 0x26,
            NamedKey::Right => 0x27,
            NamedKey::Down => 0x28,
            NamedKey::NumpadAdd => 0x6B,
            NamedKey::NumpadSubtract => 0x6D,
            NamedKey::NumpadDivide => 0x6F,
        },
        ShortcutKey::Symbol(symbol) => match symbol {
            '+' | '=' => 0xBB,
            ',' => 0xBC,
            '-' => 0xBD,
            '.' => 0xBE,
            '/' => 0xBF,
            '`' => 0xC0,
            '[' => 0xDB,
            '\\' => 0xDC,
            ']' => 0xDD,
            ';' => 0xBA,
            '\'' => 0xDE,
            _ => return Err(format!("unsupported key in catalog: {key:?}")),
        },
        key => return Err(format!("unsupported key in catalog: {key:?}")),
    };
    Ok(vk)
}

fn profile_for_window(id: WindowId) -> shortcuts::ProfileId {
    app_window_executable(id)
        .map(|path| shortcuts::profile_for_executable(Some(&path)).id)
        .unwrap_or(shortcuts::ProfileId::Generic)
}

fn executable_for_window(hwnd: HWND) -> Option<String> {
    let mut process_id = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut process_id));
    }
    if process_id == 0 {
        return None;
    }
    let Ok(process) =
        (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) })
    else {
        return None;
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
        return None;
    }
    Some(String::from_utf16_lossy(&image_path[..length as usize]))
}

fn show_overlay(hwnd: isize, destination: WindowId) {
    if ui::is_headless() {
        ui::set_overlay_open(true);
        return;
    }
    let hwnd = HWND(hwnd as *mut _);
    let scale = with_runtime(|runtime| runtime.settings.overlay_scale_percent());
    let bounds = shortcut_overlay_bounds_for_window(HWND(destination.0 as *mut _), scale);
    unsafe {
        if let Some(bounds) = bounds {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOACTIVATE,
            );
        } else {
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
        ui::set_overlay_open(true);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

fn shortcut_overlay_bounds_for_window(destination: HWND, scale_percent: u32) -> Option<RECT> {
    let monitor = unsafe { MonitorFromWindow(destination, MONITOR_DEFAULTTONEAREST) };
    if monitor.0.is_null() {
        return None;
    }

    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return None;
    }

    Some(shortcut_overlay_bounds(info.rcWork, scale_percent))
}

fn shortcut_overlay_bounds(work_area: RECT, scale_percent: u32) -> RECT {
    let work_width = (work_area.right - work_area.left).max(1);
    let work_height = (work_area.bottom - work_area.top).max(1);
    let scale = i64::from(scale_percent);
    let width =
        ((i64::from(work_width) * 68 * scale) / 10_000).clamp(1, i64::from(work_width)) as i32;
    let height =
        ((i64::from(work_height) * 70 * scale) / 10_000).clamp(1, i64::from(work_height)) as i32;
    let left = work_area.left + (work_width - width) / 2;
    let top = work_area.top + (work_height - height) / 2;
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn hide_overlay(hwnd: isize) {
    if !ui::is_headless() {
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_HIDE);
        }
    }
    ui::set_overlay_open(false);
}

fn window_id(hwnd: HWND) -> Option<WindowId> {
    (!hwnd.0.is_null()).then_some(WindowId(hwnd.0 as isize))
}

fn app_is_virtual() -> bool {
    #[cfg(debug_assertions)]
    {
        with_runtime(|runtime| runtime.debug.as_ref().is_some_and(|debug| !debug.real_io))
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

fn app_foreground() -> Option<WindowId> {
    #[cfg(debug_assertions)]
    {
        let virtual_foreground = with_runtime(|runtime| {
            runtime
                .debug
                .as_ref()
                .filter(|debug| !debug.real_io)
                .map(|debug| debug.foreground)
        });
        if let Some(foreground) = virtual_foreground {
            return foreground;
        }
    }
    window_id(unsafe { GetForegroundWindow() })
}

fn app_window_exists(id: WindowId) -> bool {
    #[cfg(debug_assertions)]
    {
        let virtual_exists = with_runtime(|runtime| {
            runtime
                .debug
                .as_ref()
                .filter(|debug| !debug.real_io)
                .map(|debug| debug.windows.contains_key(&id.0))
        });
        if let Some(exists) = virtual_exists {
            return exists;
        }
    }
    unsafe { IsWindow(Some(HWND(id.0 as *mut _))).as_bool() }
}

fn app_window_executable(id: WindowId) -> Option<String> {
    #[cfg(debug_assertions)]
    {
        let mapped = with_runtime(|runtime| {
            runtime
                .debug
                .as_ref()
                .and_then(|debug| debug.windows.get(&id.0).cloned())
        });
        if let Some(executable) = mapped {
            return Some(executable);
        }
    }
    executable_for_window(HWND(id.0 as *mut _))
}

fn app_key_down(vk: u32) -> bool {
    #[cfg(debug_assertions)]
    {
        let simulated =
            with_runtime(|runtime| runtime.debug.as_ref().map(|debug| debug.key_down(vk)));
        if let Some(down) = simulated {
            return down;
        }
    }
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

fn app_set_foreground(id: WindowId) {
    if app_is_virtual() {
        return;
    }
    let _ = unsafe { SetForegroundWindow(HWND(id.0 as *mut _)) };
}

fn app_send_events(events: &[KeyEvent]) -> Result<(), String> {
    if app_is_virtual() {
        return Ok(());
    }
    send_shortcut(events)
}

fn record_delivery(destination: Option<WindowId>, events: &[KeyEvent], label: &str) {
    #[cfg(debug_assertions)]
    with_runtime(|runtime| {
        if let Some(debug) = runtime.debug.as_mut() {
            debug.record_delivery(destination, events, label);
        }
    });
    #[cfg(not(debug_assertions))]
    let _ = (destination, events, label);
}

fn app_clipboard_write(text: &str) -> Result<(), ()> {
    if app_is_virtual() {
        #[cfg(debug_assertions)]
        with_runtime(|runtime| {
            if let Some(debug) = runtime.debug.as_mut() {
                debug.clipboard = debug::MockClipboard::Text(text.to_owned());
            }
        });
        return Ok(());
    }
    set_clipboard_text(text)
}

fn app_clipboard_write_image(png: &[u8], width: u32, height: u32) -> Result<(), ()> {
    if app_is_virtual() {
        #[cfg(debug_assertions)]
        with_runtime(|runtime| {
            if let Some(debug) = runtime.debug.as_mut() {
                debug.clipboard = debug::MockClipboard::Image {
                    png: png.to_vec(),
                    width,
                    height,
                };
            }
        });
        return Ok(());
    }
    #[cfg(not(debug_assertions))]
    let _ = (width, height);
    set_clipboard_image(png)
}

#[cfg(debug_assertions)]
fn app_clipboard_read() -> Option<String> {
    let virtual_read = with_runtime(|runtime| {
        runtime
            .debug
            .as_ref()
            .filter(|debug| !debug.real_io)
            .map(|debug| debug.clipboard.as_text())
    });
    if let Some(text) = virtual_read {
        return text;
    }
    read_clipboard_text(None)
}

fn on_ui_thread(f: impl FnOnce() + Send + 'static) {
    #[cfg(debug_assertions)]
    if debug::in_request() {
        f();
        return;
    }
    let _ = slint::invoke_from_event_loop(f);
}

fn apply_foreground_to_session(foreground: Option<WindowId>) {
    let target_exists =
        with_runtime(|runtime| runtime.session.destination()).is_some_and(app_window_exists);
    let (action, stop_timer, overlay_hwnd) = with_runtime(|runtime| {
        let action = runtime
            .session
            .foreground_changed(foreground, target_exists);
        let stop_timer = !runtime.session.has_pending() && runtime.timer_active;
        if stop_timer {
            runtime.timer_active = false;
        }
        (action, stop_timer, runtime.overlay_hwnd)
    });
    if stop_timer {
        stop_preview_timer();
    }
    dispatch(action, overlay_hwnd);
}

fn with_runtime<T>(f: impl FnOnce(&mut Runtime) -> T) -> T {
    let runtime = RUNTIME.get().expect("runtime initialized");
    let mut runtime = runtime
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&mut runtime)
}

fn hotkey_edge(state: &mut HotkeyState, down: bool, chord_down: bool) -> (bool, bool) {
    if down {
        if !state.key_down {
            state.key_down = true;
            state.triggered = chord_down;
            (state.triggered, state.triggered)
        } else {
            (state.triggered, false)
        }
    } else {
        let was_latched = state.triggered;
        *state = HotkeyState::default();
        (was_latched, false)
    }
}

fn history_tab_edge(state: &mut HotkeyState, down: bool, manager_visible: bool) -> (bool, bool) {
    let (swallow, toggle) = hotkey_edge(state, down, manager_visible);
    (swallow, toggle && manager_visible)
}

fn snippet_save_target(mode: SnippetEditorMode) -> Option<SnippetSaveTarget> {
    match mode {
        SnippetEditorMode::Closed | SnippetEditorMode::Clipboard(_) => None,
        SnippetEditorMode::New => Some(SnippetSaveTarget::Create),
        SnippetEditorMode::Edit(id) => Some(SnippetSaveTarget::Update(id)),
    }
}

fn hotkey_label(tokens: &[String]) -> String {
    tokens.join("+")
}

fn global_hotkey_step(
    action: HotkeyAction,
    vk: u32,
    scan_code: u32,
    down: bool,
) -> Option<(bool, bool)> {
    let (primary, wants_ctrl, wants_shift, wants_alt) = with_runtime(|runtime| {
        let tokens = runtime.settings.hotkey(action);
        let token = tokens.last()?;
        let wants = |name: &str| tokens.iter().any(|token| token == name);
        Some((
            (token_virtual_key(token)?, token == "\\"),
            wants("Ctrl"),
            wants("Shift"),
            wants("Alt"),
        ))
    })?;
    if !hotkey_primary_matches(primary, vk, scan_code) {
        return None;
    }
    let chord_down = global_hotkey_modifiers_match(wants_ctrl, wants_shift, wants_alt);
    Some(with_runtime(|runtime| {
        let state = match action {
            HotkeyAction::Pause => &mut runtime.pause_hotkey,
            HotkeyAction::History => &mut runtime.history_hotkey,
            HotkeyAction::Capture => &mut runtime.capture_toggle,
            HotkeyAction::Buddybar => &mut runtime.buddybar_hotkey,
        };
        hotkey_edge(state, down, chord_down)
    }))
}

fn hotkey_primary_matches(primary: (u32, bool), vk: u32, scan_code: u32) -> bool {
    primary.0 == vk || (primary.1 && scan_code == 0x2B)
}

fn token_virtual_key(token: &str) -> Option<u32> {
    let mut chars = token.chars();
    if token.len() == 1 {
        let character = chars.next()?;
        if character.is_ascii_uppercase() {
            return Some(character as u32);
        }
        if character.is_ascii_digit() {
            return Some(0x30 + character as u32 - '0' as u32);
        }
    }
    if let Some(number) = token
        .strip_prefix('F')
        .and_then(|value| value.parse::<u8>().ok())
        && (1..=24).contains(&number)
    {
        return Some(0x70 + u32::from(number - 1));
    }
    let vk = match token {
        "Backspace" => 0x08,
        "Tab" => 0x09,
        "Enter" => 0x0D,
        "Escape" => 0x1B,
        "Space" => 0x20,
        "Delete" => 0x2E,
        "Insert" => 0x2D,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "NumpadAdd" => 0x6B,
        "NumpadSubtract" => 0x6D,
        "NumpadDivide" => 0x6F,
        "\\" => 0xDC,
        _ => return None,
    };
    Some(vk)
}

fn global_hotkey_modifiers_match(wants_ctrl: bool, wants_shift: bool, wants_alt: bool) -> bool {
    let ctrl = app_key_down(VK_CONTROL.0 as u32);
    let shift = app_key_down(VK_SHIFT.0 as u32);
    let alt = app_key_down(0x12);
    ctrl == wants_ctrl
        && shift == wants_shift
        && alt == wants_alt
        && !app_key_down(0x5B)
        && !app_key_down(0x5C)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_cache_loads_scripts_expansions_keys_and_token_state() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "shortcutbuddy-metadata-test-{}-{unique}.sqlite",
            std::process::id()
        ));
        let history =
            History::open(&path, Cipher::from_key(&[9; crate::crypto::KEY_BYTES])).unwrap();
        history
            .save_typed_script(
                None,
                "demo",
                "",
                "export function main() { return 0; }",
                ScriptLanguage::JavaScript,
                Some(".dm"),
            )
            .unwrap();
        history.save_text_expansion(None, "sig", "ciao").unwrap();
        history
            .set_ai_api_key(crate::ai::AiProvider::OpenAi, Some("k"))
            .unwrap();
        history.set_ha_token(Some("t")).unwrap();

        let metadata = MetadataCache::load(&history);
        let demo = metadata
            .scripts
            .unwrap()
            .into_iter()
            .find(|script| script.name == "demo")
            .unwrap();
        assert_eq!(demo.alias.as_deref(), Some(".dm"));
        assert!(
            metadata
                .expansions
                .unwrap()
                .iter()
                .any(|item| item.name == "sig" && item.content == "ciao")
        );
        assert!(metadata.ai_keys.contains(&crate::ai::AiProvider::OpenAi));
        assert!(!metadata.ai_keys.contains(&crate::ai::AiProvider::Claude));
        assert!(metadata.ha_token_set);
        drop(history);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
    }

    #[test]
    fn timed_out_update_check_ignores_late_results() {
        assert!(update_check_is_current(true, 4, 4));
        assert!(!update_check_is_current(false, 4, 4));
        assert!(!update_check_is_current(true, 5, 4));
    }

    #[test]
    fn snippet_pick_returns_only_the_selected_content() {
        let snippet =
            |id, title: &str, content: &str, tag: &str, updated_at| crate::storage::Snippet {
                id,
                title: title.into(),
                content: content.into(),
                kind: crate::clipboard::ContentKind::PlainText,
                created_at: updated_at,
                updated_at,
                tags: vec![crate::snippets::Tag {
                    name: tag.into(),
                    normalized: tag.to_lowercase(),
                }],
            };
        let cache = HistoryCache::new(
            vec![],
            vec![
                snippet(1, "Firma", "Testo della firma", "Lavoro", 2),
                snippet(2, "Indirizzo", "Via Roma", "Casa", 1),
            ],
        );
        assert_eq!(
            picked_snippet_content(&cache, "", 0),
            Some("Testo della firma".into())
        );
        assert_eq!(
            picked_snippet_content(&cache, "", 1),
            Some("Via Roma".into())
        );
        assert_eq!(
            picked_snippet_content(&cache, "#casa", 0),
            Some("Via Roma".into())
        );
        assert_eq!(
            picked_snippet_content(&cache, "firma", 0),
            Some("Testo della firma".into())
        );
        assert_eq!(picked_snippet_content(&cache, "nessuno", 0), None);
        assert_eq!(picked_snippet_content(&cache, "", 2), None);
        assert_eq!(validate_snippet_query(None).unwrap(), "");
        assert_eq!(validate_snippet_query(Some("firma")).unwrap(), "firma");
        assert!(validate_snippet_query(Some("x\ny")).is_err());
        assert!(validate_snippet_query(Some(&"x".repeat(201))).is_err());
    }

    #[test]
    fn atomic_export_replaces_target_and_cleans_partial_files() {
        use std::io::Write as _;

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "shortcutbuddy-exporttest-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("snippet.json");
        std::fs::write(&target, b"old").unwrap();

        write_file_atomically(&target, |file| {
            file.write_all(b"new")
                .map_err(|_| TransferError::WriteFailed)
        })
        .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");

        let result = write_file_atomically(&target, |file| {
            file.write_all(b"partial")
                .map_err(|_| TransferError::WriteFailed)?;
            Err(TransferError::ArchiveFailed)
        });
        assert_eq!(result, Err(TransferError::ArchiveFailed));
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        assert_eq!(read_file_limited(&target, 2), Err(TransferError::TooLarge));
        assert_eq!(read_file_limited(&target, 3).unwrap(), b"new");
        assert_eq!(
            read_file_limited(&dir.join("missing.json"), 3),
            Err(TransferError::ReadFailed)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dpapi_wraps_and_unwraps_the_database_key() {
        let key = Cipher::generate_key().unwrap();
        let wrapped = protect_key(&key).unwrap();
        assert!(wrapped.starts_with(KEY_FILE_MAGIC));
        assert!(!wrapped.windows(key.len()).any(|bytes| bytes == key));
        assert_eq!(unprotect_key(&wrapped).unwrap(), key);

        let mut tampered = wrapped.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(unprotect_key(&tampered).is_err());
        assert!(unprotect_key(b"not a key").is_err());
    }

    #[test]
    fn key_store_creates_reuses_and_rejects_missing_key_for_encrypted_database() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "shortcutbuddy-keytest-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let database_path = dir.join("history.sqlite");
        let key_path = database_path.with_file_name(KEY_FILE_NAME);

        let cipher = load_or_create_cipher(&database_path).unwrap();
        assert!(key_path.exists());
        let reloaded = load_or_create_cipher(&database_path).unwrap();
        let sealed = cipher
            .seal("secret", crate::crypto::CLIPBOARD_TEXT)
            .unwrap();
        assert_eq!(
            reloaded
                .open(&sealed, crate::crypto::CLIPBOARD_TEXT)
                .unwrap(),
            "secret"
        );

        let history = History::open(&database_path, cipher).unwrap();
        drop(history);
        std::fs::remove_file(&key_path).unwrap();
        assert!(load_or_create_cipher(&database_path).is_err());
        assert!(!key_path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_ignores_stale_foreground_events_after_activation() {
        assert!(!history_should_close(true, Some(10), Some(10)));
        assert!(history_should_close(true, Some(10), Some(20)));
        assert!(!history_should_close(false, Some(10), Some(20)));
        assert!(!history_foreground_closes(true, true, Some(10), Some(20)));
        assert!(!history_foreground_closes(true, true, Some(10), Some(10)));
        assert!(history_foreground_closes(false, true, Some(10), Some(20)));
        assert!(!history_foreground_closes(false, true, Some(10), Some(10)));
        assert!(!history_foreground_closes(false, false, Some(10), Some(20)));
    }

    #[test]
    fn buddybar_closes_when_foreground_leaves_it() {
        assert!(!buddybar_foreground_closes(true, true, Some(10), Some(20)));
        assert!(!buddybar_foreground_closes(false, true, Some(10), Some(10)));
        assert!(!buddybar_foreground_closes(
            false,
            false,
            Some(10),
            Some(20)
        ));
        assert!(buddybar_foreground_closes(false, true, Some(10), Some(20)));
        assert!(buddybar_foreground_closes(false, true, Some(10), None));
    }

    #[test]
    fn notification_theme_colors_mix_toward_white_or_black() {
        assert_eq!(
            mix_theme_color([0x00, 0x80, 0xff], [0xff, 0xff, 0xff], 0.5),
            [128, 192, 255]
        );
        assert_eq!(theme_colorref([0x11, 0x14, 0x1d]).0, 0x001d1411);
    }

    #[test]
    fn shortcut_overlay_uses_two_thirds_of_negative_origin_work_area() {
        let work_area = RECT {
            left: -1920,
            top: 40,
            right: 0,
            bottom: 1040,
        };
        let bounds = shortcut_overlay_bounds(work_area, 100);
        assert_eq!(
            (bounds.left, bounds.top, bounds.right, bounds.bottom),
            (-1613, 190, -308, 890)
        );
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

    #[test]
    fn shortcut_overlay_bounds_scale_to_small_work_area() {
        let work_area = RECT {
            left: 100,
            top: 50,
            right: 900,
            bottom: 650,
        };
        let bounds = shortcut_overlay_bounds(work_area, 100);
        assert_eq!(
            (bounds.left, bounds.top, bounds.right, bounds.bottom),
            (228, 140, 772, 560)
        );
    }

    #[test]
    fn shortcut_overlay_bounds_follow_the_configured_scale() {
        let work_area = RECT {
            left: 100,
            top: 50,
            right: 900,
            bottom: 650,
        };
        let bounds = shortcut_overlay_bounds(work_area, 125);
        assert_eq!(
            (bounds.left, bounds.top, bounds.right, bounds.bottom),
            (160, 87, 840, 612)
        );
        let small = shortcut_overlay_bounds(work_area, 75);
        assert_eq!(
            (small.right - small.left, small.bottom - small.top),
            (408, 315)
        );
    }

    #[test]
    fn global_hotkey_tokens_map_to_virtual_keys() {
        assert_eq!(token_virtual_key("V"), Some(0x56));
        assert_eq!(token_virtual_key("5"), Some(0x35));
        assert_eq!(token_virtual_key("F12"), Some(0x7B));
        assert_eq!(token_virtual_key("\\"), Some(0xDC));
        assert_eq!(token_virtual_key("Backspace"), Some(0x08));
        assert_eq!(token_virtual_key("NumpadDivide"), Some(0x6F));
        assert_eq!(token_virtual_key("?"), None);
    }

    #[test]
    fn backslash_hotkey_accepts_italian_and_us_keycodes_at_the_same_key_position() {
        assert!(hotkey_primary_matches((0xDC, true), 0xDC, 0x2B));
        assert!(hotkey_primary_matches((0xDC, true), 0xBF, 0x2B));
        assert!(!hotkey_primary_matches((0xDC, true), 0xBF, 0x35));
        assert!(!hotkey_primary_matches((0xDC, false), 0xBF, 0x2B));
    }

    #[test]
    fn shortcut_grid_navigation_uses_five_favorites_and_three_columns() {
        assert_eq!(grid_neighbor(0, 14, 5, VK_LEFT.0 as u32), None);
        assert_eq!(grid_neighbor(0, 14, 5, VK_RIGHT.0 as u32), Some(1));
        assert_eq!(grid_neighbor(4, 14, 5, VK_DOWN.0 as u32), Some(7));
        assert_eq!(grid_neighbor(6, 14, 5, VK_UP.0 as u32), Some(1));
        assert_eq!(grid_neighbor(6, 14, 5, VK_DOWN.0 as u32), Some(9));
        assert_eq!(grid_neighbor(5, 14, 5, VK_LEFT.0 as u32), None);
        assert_eq!(grid_neighbor(7, 14, 5, VK_RIGHT.0 as u32), None);
        assert_eq!(grid_neighbor(13, 14, 5, VK_DOWN.0 as u32), None);
    }

    #[test]
    fn shortcut_grid_navigation_handles_no_favorites_and_incomplete_rows() {
        assert_eq!(grid_neighbor(0, 8, 0, VK_UP.0 as u32), None);
        assert_eq!(grid_neighbor(0, 8, 0, VK_DOWN.0 as u32), Some(3));
        assert_eq!(grid_neighbor(4, 8, 0, VK_DOWN.0 as u32), Some(7));
        assert_eq!(grid_neighbor(5, 8, 0, VK_DOWN.0 as u32), Some(7));
        assert_eq!(grid_neighbor(7, 8, 0, VK_DOWN.0 as u32), None);
        assert_eq!(grid_neighbor(0, 0, 0, VK_RIGHT.0 as u32), None);
    }

    #[test]
    fn favorites_row_caps_at_five_and_keeps_non_favorites_out_of_it() {
        let catalog = CatalogProfile {
            id: 1,
            app_name: "test.exe".into(),
            name: "Test".into(),
            user_defined: false,
            icon_revision: None,
            shortcuts: (0..7)
                .map(|id| CatalogShortcut {
                    id,
                    keys_storage: "[]".into(),
                    description: String::new(),
                    starred: true,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                })
                .chain([CatalogShortcut {
                    id: 8,
                    keys_storage: "[]".into(),
                    description: String::new(),
                    starred: false,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                }])
                .collect(),
        };
        assert_eq!(
            visible_catalog_favorite_count(&catalog, &(0..8).collect::<Vec<_>>()),
            5
        );
        assert_eq!(visible_catalog_favorite_count(&catalog, &[7]), 0);
    }

    #[test]
    fn extracts_and_normalizes_an_icon_from_a_windows_executable() {
        let path = Path::new(r"C:\Windows\System32\notepad.exe");
        if !path.is_file() {
            return;
        }
        let (rgba, width, height) =
            extract_executable_icon(path).expect("notepad should expose an icon");
        assert!(width > 0 && height > 0);
        assert_eq!(rgba.len(), width as usize * height as usize * 4);
        let png = icons::normalize_rgba(rgba, width, height).unwrap();
        let (_, normalized_width, normalized_height) = icons::decode_icon_png(&png).unwrap();
        assert!(normalized_width <= 128 && normalized_height <= 128);
    }

    #[test]
    fn virtual_key_translation_matches_profile_keys() {
        assert_eq!(virtual_key(ShortcutKey::Control), Ok(0x11));
        assert_eq!(virtual_key(ShortcutKey::Shift), Ok(0x10));
        assert_eq!(virtual_key(ShortcutKey::Alt), Ok(0x12));
        assert_eq!(virtual_key(ShortcutKey::Letter(b'F')), Ok(0x46));
        assert_eq!(virtual_key(ShortcutKey::Digit(9)), Ok(0x39));
        assert_eq!(virtual_key(ShortcutKey::Function(5)), Ok(0x74));
        assert_eq!(virtual_key(ShortcutKey::Named(NamedKey::Left)), Ok(0x25));
        assert!(virtual_key(ShortcutKey::Letter(b'f')).is_err());
        assert!(virtual_key(ShortcutKey::Function(0)).is_err());
    }

    #[test]
    fn editor_key_capture_normalizes_slint_key_names_and_symbols() {
        assert_eq!(normalize_capture_token("Control").as_deref(), Some("Ctrl"));
        assert_eq!(normalize_capture_token("Return").as_deref(), Some("Enter"));
        assert_eq!(normalize_capture_token("F12").as_deref(), Some("F12"));
        assert_eq!(normalize_capture_token("k").as_deref(), Some("K"));
        assert_eq!(normalize_capture_token("?").as_deref(), Some("?"));
        assert_eq!(normalize_capture_token("MouseWheel"), None);
    }

    #[test]
    fn editor_key_capture_records_modifiers_and_cancels_only_unmodified_escape() {
        let mut capture = ShortcutCapture::default();
        assert_eq!(
            update_shortcut_capture(&mut capture, "Ctrl", true),
            ShortcutCaptureUpdate::Continue
        );
        assert_eq!(
            update_shortcut_capture(&mut capture, "Shift", true),
            ShortcutCaptureUpdate::Continue
        );
        assert_eq!(
            update_shortcut_capture(&mut capture, "K", true),
            ShortcutCaptureUpdate::Continue
        );
        assert_eq!(
            update_shortcut_capture(&mut capture, "K", false),
            ShortcutCaptureUpdate::Continue
        );
        assert_eq!(
            update_shortcut_capture(&mut capture, "Shift", false),
            ShortcutCaptureUpdate::Continue
        );
        assert_eq!(
            update_shortcut_capture(&mut capture, "Ctrl", false),
            ShortcutCaptureUpdate::Complete(vec!["Ctrl".into(), "Shift".into(), "K".into()])
        );

        assert_eq!(
            update_shortcut_capture(&mut ShortcutCapture::default(), "Escape", true),
            ShortcutCaptureUpdate::Cancel
        );

        let mut modified_escape = ShortcutCapture::default();
        update_shortcut_capture(&mut modified_escape, "Ctrl", true);
        assert_eq!(
            update_shortcut_capture(&mut modified_escape, "Escape", true),
            ShortcutCaptureUpdate::Continue
        );
    }

    #[test]
    fn chrome_catalog_labels_and_search_use_persisted_shortcuts() {
        let profile = CatalogProfile {
            id: 1,
            app_name: "chrome.exe".into(),
            name: "Google Chrome".into(),
            user_defined: false,
            icon_revision: None,
            shortcuts: vec![CatalogShortcut {
                id: 1,
                keys_storage: r#"["Ctrl","T"]"#.into(),
                description: "Open a new tab".into(),
                starred: false,
                user_defined: false,
                default_keys: "[]".into(),
                usage_count: 0,
            }],
        };
        assert_eq!(catalog_labels(&profile), ["Ctrl+T — Open a new tab"]);
        assert_eq!(matching_catalog_indices(&profile, "new tab"), vec![0]);
        assert_eq!(
            visible_catalog_labels(&["first".into(), "second".into()], &[1]),
            ["second"]
        );
    }

    #[test]
    fn favorite_reordering_keeps_the_same_catalog_shortcut_selected() {
        let profile = CatalogProfile {
            id: 1,
            app_name: "chrome.exe".into(),
            name: "Google Chrome".into(),
            user_defined: false,
            icon_revision: None,
            shortcuts: vec![
                CatalogShortcut {
                    id: 22,
                    keys_storage: r#"["Ctrl","N"]"#.into(),
                    description: "New window".into(),
                    starred: true,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                },
                CatalogShortcut {
                    id: 11,
                    keys_storage: r#"["Ctrl","T"]"#.into(),
                    description: "New tab".into(),
                    starred: false,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                },
            ],
        };
        assert_eq!(catalog_selection_for_id(&profile, &[0, 1], 11), 1);
        assert_eq!(catalog_selection_for_id(&profile, &[1, 0], 11), 0);
        assert_eq!(catalog_selection_for_id(&profile, &[0], 11), 0);
    }

    #[test]
    fn filtered_selection_maps_back_to_its_profile_index() {
        assert_eq!(catalog_index(&[0, 3, 4], 1), Some(3));
        assert_eq!(catalog_index(&[0, 3, 4], 3), None);
    }

    #[test]
    fn pin_reordering_keeps_the_same_filtered_history_item_selected() {
        let mut cache = HistoryCache::new(
            vec![
                crate::storage::Entry {
                    id: 1,
                    text: "pinned".into(),
                    kind: clipboard::ContentKind::PlainText,
                    image: None,
                    pinned: true,
                    captured_at: 0,
                },
                crate::storage::Entry {
                    id: 2,
                    text: "selected".into(),
                    kind: clipboard::ContentKind::PlainText,
                    image: None,
                    pinned: false,
                    captured_at: 0,
                },
            ],
            Vec::new(),
        );
        cache.set_pinned(2, true);
        let indices = cache.filter_entries("");
        assert_eq!(cache.position_of_entry(&indices, 2, 0), 0);
        let filtered = cache.filter_entries("selected");
        assert_eq!(cache.position_of_entry(&filtered, 2, 0), 0);
        assert_eq!(
            cache.position_of_entry(&[], 2, 0),
            0,
            "missing filtered results stay clamped to zero"
        );
    }

    #[test]
    fn clipboard_history_initially_selects_the_first_recent_entry() {
        let pinned = crate::storage::Entry {
            id: 1,
            text: "favorite".into(),
            kind: clipboard::ContentKind::PlainText,
            image: None,
            pinned: true,
            captured_at: 0,
        };
        let recent = crate::storage::Entry {
            id: 2,
            text: "recent".into(),
            kind: clipboard::ContentKind::PlainText,
            image: None,
            pinned: false,
            captured_at: 0,
        };
        assert_eq!(
            HistoryCache::new(vec![pinned.clone(), recent], Vec::new()).first_unpinned_entry(),
            1
        );
        assert_eq!(
            HistoryCache::new(vec![pinned], Vec::new()).first_unpinned_entry(),
            0
        );
        assert_eq!(HistoryCache::default().first_unpinned_entry(), 0);
    }

    #[test]
    fn up_from_first_result_focuses_search_and_down_returns_to_results() {
        let mut selected = 0;
        let mut search_focused = false;
        navigate_history(&mut selected, true, &mut search_focused, 3, false);
        assert!(search_focused);
        assert_eq!(selected, 0);

        navigate_history(&mut selected, true, &mut search_focused, 3, true);
        assert!(!search_focused);
        assert_eq!(selected, 0);

        selected = 2;
        navigate_history(&mut selected, true, &mut search_focused, 3, false);
        assert_eq!(selected, 1);
        navigate_history(&mut selected, true, &mut search_focused, 0, true);
        assert_eq!(selected, 1);
    }

    #[test]
    fn up_does_not_open_the_hidden_search() {
        let mut selected = 0;
        let mut search_focused = false;
        navigate_history(&mut selected, false, &mut search_focused, 3, false);
        assert_eq!(selected, 0);
        assert!(!search_focused);
    }

    #[test]
    fn arrow_navigation_crosses_from_recent_entries_to_pinned_entries() {
        let mut selected = 2;
        let mut search_focused = false;
        navigate_history(&mut selected, false, &mut search_focused, 4, false);
        assert_eq!(selected, 1);
        navigate_history(&mut selected, false, &mut search_focused, 4, true);
        assert_eq!(selected, 2);
    }

    #[test]
    fn history_preview_replaces_controls_and_limits_display_length() {
        assert_eq!(history_preview("one\ntwo"), "one two");
        let long = "x".repeat(120);
        assert_eq!(history_preview(&long), format!("{}…", "x".repeat(100)));
    }

    #[test]
    fn preview_format_is_empty_without_selection_and_monospace_for_structured_text() {
        assert_eq!(preview_format(None), ("", false));
        assert_eq!(
            preview_format(Some(clipboard::ContentKind::Json)),
            ("JSON", true)
        );
        assert_eq!(
            preview_format(Some(clipboard::ContentKind::Xml)),
            ("XML/HTML", true)
        );
        assert_eq!(
            preview_format(Some(clipboard::ContentKind::Code)),
            (crate::lang::t("Codice"), true)
        );
        assert_eq!(
            preview_format(Some(clipboard::ContentKind::PlainText)),
            (crate::lang::t("Testo"), false)
        );
    }

    #[test]
    fn hotkey_triggers_once_per_chord_press_and_swallows_matching_release() {
        let mut state = HotkeyState::default();
        assert_eq!(hotkey_edge(&mut state, true, true), (true, true));
        assert_eq!(hotkey_edge(&mut state, true, true), (true, false));
        assert_eq!(hotkey_edge(&mut state, false, false), (true, false));
        assert_eq!(hotkey_edge(&mut state, false, false), (false, false));
        assert_eq!(hotkey_edge(&mut state, true, false), (false, false));
        assert_eq!(hotkey_edge(&mut state, true, true), (false, false));
        assert_eq!(hotkey_edge(&mut state, false, false), (false, false));
    }

    #[test]
    fn history_tab_switches_once_per_press_and_passes_through_outside_manager() {
        let mut state = HotkeyState::default();
        assert_eq!(history_tab_edge(&mut state, true, true), (true, true));
        assert_eq!(history_tab_edge(&mut state, true, true), (true, false));
        assert_eq!(history_tab_edge(&mut state, false, true), (true, false));
        assert_eq!(history_tab_edge(&mut state, true, false), (false, false));
        assert_eq!(history_tab_edge(&mut state, false, false), (false, false));
    }

    #[test]
    fn new_and_edit_snippet_modes_use_distinct_save_targets() {
        assert_eq!(
            snippet_save_target(SnippetEditorMode::New),
            Some(SnippetSaveTarget::Create)
        );
        assert_eq!(
            snippet_save_target(SnippetEditorMode::Edit(12)),
            Some(SnippetSaveTarget::Update(12))
        );
        assert_eq!(snippet_save_target(SnippetEditorMode::Closed), None);
        assert_eq!(snippet_save_target(SnippetEditorMode::Clipboard(9)), None);
    }

    #[test]
    fn catalog_commands_are_scoped_consumed_and_confirmed_before_reset() {
        let mut consumed = HashSet::new();
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F2.0 as u32, true, false, false),
            (false, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F2.0 as u32, true, true, false),
            (true, Some(CatalogKeyAction::ToggleFavorite))
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F2.0 as u32, true, true, false),
            (true, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F2.0 as u32, false, false, false),
            (true, None)
        );

        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F3.0 as u32, true, true, false),
            (true, Some(CatalogKeyAction::RequestRestore))
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_RETURN.0 as u32, true, true, true),
            (true, Some(CatalogKeyAction::ConfirmRestore))
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_RETURN.0 as u32, false, true, false),
            (true, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_ESCAPE.0 as u32, true, true, true),
            (true, Some(CatalogKeyAction::CancelRestore))
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, 0x41, true, true, true),
            (true, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, 0x41, false, false, false),
            (true, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_CONTROL.0 as u32, true, true, true),
            (false, None)
        );
    }

    #[test]
    fn catalog_profile_validation_rejects_empty_paths_and_duplicate_executables() {
        let profiles = vec![CatalogProfile {
            id: 1,
            app_name: "chrome.exe".into(),
            name: "Google Chrome".into(),
            user_defined: false,
            icon_revision: None,
            shortcuts: Vec::new(),
        }];
        assert_eq!(
            validate_editor_profile_fields("", "", &profiles, None),
            (
                crate::lang::t("Inserisci un nome visualizzato.").into(),
                crate::lang::t("Inserisci il nome del file eseguibile.").into()
            )
        );
        let (name_error, app_error) =
            validate_editor_profile_fields("cartella/app.exe", "App", &profiles, None);
        assert!(name_error.is_empty());
        assert_eq!(
            app_error,
            crate::lang::t("Usa solo il nome del file, senza cartelle.")
        );
        let (name_error, app_error) =
            validate_editor_profile_fields("CHROME.EXE", "Altro", &profiles, None);
        assert!(name_error.is_empty());
        assert_eq!(
            app_error,
            crate::lang::t("Esiste già un profilo con questo eseguibile.")
        );
        assert_eq!(
            validate_editor_profile_fields("chrome.exe", "Google Chrome", &profiles, Some(1)),
            (String::new(), String::new())
        );
    }

    #[test]
    fn catalog_shortcut_filter_matches_descriptions_and_key_tokens() {
        let profile = CatalogProfile {
            id: 1,
            app_name: "chrome.exe".into(),
            name: "Google Chrome".into(),
            user_defined: false,
            icon_revision: None,
            shortcuts: vec![
                CatalogShortcut {
                    id: 1,
                    keys_storage: r#"["Ctrl","Shift","T"]"#.into(),
                    description: "Reopen closed tab".into(),
                    starred: false,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                },
                CatalogShortcut {
                    id: 2,
                    keys_storage: r#"["Ctrl","L"]"#.into(),
                    description: "Focus address bar".into(),
                    starred: false,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                },
            ],
        };
        assert_eq!(editor_matching_shortcuts(&profile, ""), vec![0, 1]);
        assert_eq!(editor_matching_shortcuts(&profile, "REOPEN"), vec![0]);
        assert_eq!(editor_matching_shortcuts(&profile, "ctrl shift"), vec![0]);
        assert_eq!(editor_matching_shortcuts(&profile, "ctrl+l"), vec![1]);
        assert!(editor_matching_shortcuts(&profile, "missing").is_empty());
    }

    #[test]
    fn catalog_shortcut_dirty_state_tracks_only_editor_drafts() {
        let shortcut = CatalogShortcut {
            id: 1,
            keys_storage: r#"["Ctrl","T"]"#.into(),
            description: "New tab".into(),
            starred: false,
            user_defined: false,
            default_keys: r#"["Ctrl","T"]"#.into(),
            usage_count: 0,
        };
        assert!(!editor_shortcut_dirty_state(
            false,
            None,
            &shortcut.keys_storage,
            Some(&shortcut)
        ));
        assert!(editor_shortcut_dirty_state(
            false,
            Some("Changed"),
            &shortcut.keys_storage,
            Some(&shortcut)
        ));
        assert!(editor_shortcut_dirty_state(
            false,
            None,
            r#"["Ctrl","Y"]"#,
            Some(&shortcut)
        ));
        assert!(!editor_shortcut_dirty_state(true, Some(""), "", None));
        assert!(editor_shortcut_dirty_state(true, Some("New"), "", None));
        assert!(editor_shortcut_dirty_state(
            true,
            Some(""),
            r#"["Ctrl","K"]"#,
            None
        ));
    }

    #[test]
    fn history_window_moves_only_at_page_edges_and_clamps_the_last_page() {
        let initial = plan_history_window(HistoryWindowState::default(), true, false, 0, 100, 0);
        assert_eq!(
            (
                initial.result_count,
                initial.entries_start,
                initial.entries_len
            ),
            (100, 0, HISTORY_WINDOW_ROWS)
        );

        let still_inside = plan_history_window(initial, true, false, 39, 100, 0);
        assert_eq!(
            still_inside, initial,
            "selection inside the window reuses rows"
        );

        let forward = plan_history_window(initial, true, false, 40, 100, 0);
        assert_eq!(forward.entries_start, 20);
        assert_eq!(
            plan_history_window(forward, true, false, 59, 100, 0),
            forward
        );

        let backward = plan_history_window(forward, true, false, 19, 100, 0);
        assert_eq!(backward.entries_start, 0);

        let last = plan_history_window(initial, true, false, 99, 100, 0);
        assert_eq!(last.entries_start, 60);
    }

    #[test]
    fn history_window_handles_short_lists_pinning_and_snippet_mode() {
        let short = plan_history_window(HistoryWindowState::default(), true, false, 4, 5, 0);
        assert_eq!((short.entries_start, short.entries_len), (0, 5));
        assert_eq!(
            plan_history_window(short, false, false, 0, 5, 0),
            HistoryWindowState::default()
        );

        let pinned = plan_history_window(HistoryWindowState::default(), true, false, 0, 100, 50);
        assert_eq!(
            (
                pinned.pinned_start,
                pinned.pinned_len,
                pinned.entries_start,
                pinned.entries_len
            ),
            (0, PINNED_WINDOW_ROWS, 0, HISTORY_WINDOW_ROWS)
        );
        let deep_pin = plan_history_window(pinned, true, false, 49, 100, 50);
        assert_eq!(deep_pin.pinned_start, 38);
        assert_eq!(history_local_currents(&deep_pin, 49), (11, -1));

        let first_recent = plan_history_window(deep_pin, true, false, 50, 100, 50);
        assert_eq!(
            (first_recent.pinned_start, first_recent.entries_start),
            (0, 0),
            "returning to the first recent row resets both windows"
        );
        assert_eq!(history_local_currents(&first_recent, 50), (-1, 0));

        let snippets = plan_history_window(HistoryWindowState::default(), true, true, 5, 30, 10);
        assert_eq!(
            (
                snippets.pinned_count,
                snippets.pinned_len,
                snippets.entries_start,
                snippets.entries_len
            ),
            (0, 0, 0, 30)
        );
        assert_eq!(history_local_currents(&snippets, 5), (-1, 5));
    }

    #[test]
    fn kill_prefix_lists_only_after_a_separator() {
        assert_eq!(buddybar_kill_tail(".kill", ".kill"), None);
        assert_eq!(buddybar_kill_tail(".kill ", ".kill"), Some(" "));
        assert_eq!(buddybar_kill_tail(".KILL note", ".kill"), Some(" note"));
        assert_eq!(buddybar_kill_tail(".killnote", ".kill"), None);
    }

    #[test]
    fn tray_menu_ignores_foreground_changes_during_activation() {
        let opened = Instant::now();
        assert!(!tray_menu_foreground_closes(
            Some(opened),
            opened + Duration::from_millis(200),
            Some(10),
            Some(20),
        ));
        assert!(tray_menu_foreground_closes(
            Some(opened),
            opened + Duration::from_millis(250),
            Some(10),
            Some(20),
        ));
        assert!(!tray_menu_foreground_closes(
            Some(opened),
            opened + Duration::from_secs(1),
            Some(10),
            Some(10),
        ));
        assert!(!tray_menu_foreground_closes(
            None,
            opened,
            Some(10),
            Some(20)
        ));
    }
}
