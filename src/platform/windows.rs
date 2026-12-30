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
    COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, ERROR_CLASS_ALREADY_EXISTS, GetLastError,
    GlobalFree, HINSTANCE, HLOCAL, HWND, LPARAM, LRESULT, LocalFree, POINT, RECT, SetLastError,
    WAIT_OBJECT_0, WIN32_ERROR, WPARAM,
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
    AttachThreadInput, CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentThreadId,
    INFINITE, OpenEventW, OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW, SetEvent, WaitForSingleObject,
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
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HC_ACTION, HHOOK,
    HICON, HWND_MESSAGE, HWND_TOPMOST, ICON_BIG, ICON_SMALL, ICONINFO, IMAGE_ICON, IsWindow,
    IsZoomed, KBDLLHOOKSTRUCT, LR_DEFAULTCOLOR, LR_SHARED, LoadImageW, MA_NOACTIVATE,
    MB_ICONINFORMATION, MB_OK, MSG, MSLLHOOKSTRUCT, MessageBoxW, NCCALCSIZE_PARAMS, OBJID_WINDOW,
    PM_REMOVE, PeekMessageW, PostMessageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    SPI_GETCLIENTAREAANIMATION, STYLESTRUCT, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE,
    SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SYSTEM_METRICS_INDEX, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow,
    SystemParametersInfoW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WINDOW_EX_STYLE, WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
    WM_COPYDATA, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETICON,
    WM_SIZE, WM_STYLECHANGED, WM_STYLECHANGING, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_USER, WNDCLASSW,
    WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, WindowFromPoint,
};

mod buddybar;
mod catalog;
mod catalog_editor;
#[cfg(debug_assertions)]
mod debug;
mod history;
mod notifications;
mod processes;
mod scripts;
mod settings_actions;
mod shell;
use buddybar::*;
use catalog::*;
use catalog_editor::*;
use history::*;
use notifications::*;
use scripts::*;
use settings_actions::*;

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
    settings_tutorial_open: bool,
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
    icon_big: HICON,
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

pub(crate) fn code_font_family() -> &'static str {
    let user_fonts = std::env::var_os("LOCALAPPDATA").map(|dir| {
        std::path::PathBuf::from(dir)
            .join("Microsoft")
            .join("Windows")
            .join("Fonts")
            .join("CascadiaMono.ttf")
    });
    let system_fonts = std::env::var_os("WINDIR").map(|dir| {
        std::path::PathBuf::from(dir)
            .join("Fonts")
            .join("CascadiaMono.ttf")
    });
    if [user_fonts, system_fonts]
        .into_iter()
        .flatten()
        .any(|path| path.is_file())
    {
        "Cascadia Mono"
    } else {
        "Consolas"
    }
}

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
        settings.accent().rgb().unwrap_or_else(windows_accent_color),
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
            // Winit's decoration state can disagree with the actual style after
            // activation, so let DefWindowProc add a native caption again. Keep
            // the whole window as client area ourselves.
            // Windows paints the native caption on activation changes even though
            // the client area covers the whole window; -1 tells DefWindowProc to
            // skip that repaint while winit still receives the focus change.
            WM_NCACTIVATE => {
                return unsafe { DefSubclassProc(hwnd, message, wparam, LPARAM(-1)) };
            }
            WM_NCCALCSIZE if wparam.0 != 0 => {
                let params = unsafe { &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS) };
                if unsafe { IsZoomed(hwnd) }.as_bool() {
                    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                    let mut info = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if !monitor.0.is_null()
                        && unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
                    {
                        params.rgrc[0] = info.rcWork;
                    }
                }
                return LRESULT(0);
            }
            // Winit rewrites GWL_STYLE on resize/focus updates and would restore
            // WS_CAPTION, painting the native title bar over the Slint header.
            WM_STYLECHANGING if wparam.0 as isize == GWL_STYLE.0 as isize => {
                let style = unsafe { &mut *(lparam.0 as *mut STYLESTRUCT) };
                style.styleNew &= !WS_CAPTION.0;
            }
            WM_STYLECHANGED if wparam.0 as isize == GWL_STYLE.0 as isize => {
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
                            SWP_NOMOVE
                                | SWP_NOSIZE
                                | SWP_NOZORDER
                                | SWP_NOACTIVATE
                                | SWP_FRAMECHANGED,
                        );
                    }
                }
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
static ONBOARDING_PENDING: AtomicBool = AtomicBool::new(false);

fn acquire_single_instance()
-> Result<Option<windows::Win32::Foundation::HANDLE>, Box<dyn std::error::Error>> {
    let handle = unsafe {
        CreateMutexW(
            None,
            false,
            windows::core::w!("Local\\ShortcutBuddy_R_SingleInstance"),
        )?
    };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(handle);
        }
        return Ok(None);
    }
    Ok(Some(handle))
}

fn create_show_settings_event()
-> Result<windows::Win32::Foundation::HANDLE, Box<dyn std::error::Error>> {
    let event = unsafe {
        CreateEventW(
            None,
            false,
            false,
            windows::core::w!("Local\\ShortcutBuddy_R_ShowSettings"),
        )?
    };
    Ok(event)
}

fn listen_for_show_settings(event: windows::Win32::Foundation::HANDLE) {
    let raw = event.0 as usize;
    std::thread::spawn(move || {
        loop {
            let event = windows::Win32::Foundation::HANDLE(raw as *mut c_void);
            if unsafe { WaitForSingleObject(event, INFINITE) } != WAIT_OBJECT_0 {
                return;
            }
            let _ = slint::invoke_from_event_loop(open_settings);
        }
    });
}

fn focus_running_instance() {
    let event_name = windows::core::w!("Local\\ShortcutBuddy_R_ShowSettings");
    if let Ok(event) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, event_name) } {
        let signaled = unsafe { SetEvent(event) }.is_ok();
        unsafe {
            let _ = CloseHandle(event);
        }
        if signaled {
            return;
        }
    }
    for title in ["ShortcutBuddy - Impostazioni", "ShortcutBuddy - Settings"] {
        let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let hwnd =
            unsafe { FindWindowW(None, windows::core::PCWSTR(title.as_ptr())).unwrap_or_default() };
        if !hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                let _ = SetForegroundWindow(hwnd);
            }
            return;
        }
    }
    let (message, caption) = if system_ui_is_english() {
        (
            "ShortcutBuddy is already running. Use its icon in the notification area.",
            "ShortcutBuddy",
        )
    } else {
        (
            "ShortcutBuddy è già in esecuzione. Usa la sua icona nell'area di notifica.",
            "ShortcutBuddy",
        )
    };
    let message: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let caption: Vec<u16> = caption.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            None,
            windows::core::PCWSTR(message.as_ptr()),
            windows::core::PCWSTR(caption.as_ptr()),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

pub(crate) fn run() -> Result<(), Box<dyn std::error::Error>> {
    crate::perf::init();
    #[cfg(debug_assertions)]
    let debug_config = debug::Config::from_args()?;
    #[cfg(not(debug_assertions))]
    let debug_active = false;
    #[cfg(debug_assertions)]
    let debug_active = debug_config.is_some();
    let _instance_guard = if debug_active {
        None
    } else {
        match acquire_single_instance()? {
            Some(handle) => Some(handle),
            None => {
                focus_running_instance();
                return Ok(());
            }
        }
    };
    let show_settings_event = if debug_active {
        None
    } else {
        Some(create_show_settings_event()?)
    };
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
    ONBOARDING_PENDING.store(
        history.onboarding_pending().unwrap_or(false) && !debug_active && !crate::perf::enabled(),
        Ordering::Release,
    );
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
            settings_tutorial_open: false,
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
        if let Some(event) = show_settings_event {
            listen_for_show_settings(event);
        }
    }
    crate::perf::on_trigger(|| {
        let _ = slint::invoke_from_event_loop(perf_trigger_overlay);
    });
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
            let splash = HWND(hwnd as *mut _);
            set_window_icon(splash);
            hide_from_taskbar(splash);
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
        crate::perf::startup_ready();
        if ONBOARDING_PENDING.swap(false, Ordering::AcqRel) {
            settings_actions::show_tutorial();
        }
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
    let icon = match load_app_icon(instance, SM_CXSMICON, SM_CYSMICON) {
        Ok(icon) => icon,
        Err(error) => {
            let _ = unsafe { DestroyWindow(hwnd) };
            return Err(error);
        }
    };
    let icon_big = match load_app_icon(instance, SM_CXICON, SM_CYICON) {
        Ok(icon) => icon,
        Err(error) => {
            let _ = unsafe { DestroyWindow(hwnd) };
            return Err(error);
        }
    };
    let data = tray_data(hwnd, icon, "ShortcutBuddy · active");
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
        let _ = unsafe { RemoveClipboardFormatListener(hwnd) };
        let _ = unsafe { DestroyWindow(hwnd) };
        return Err("Windows could not add the ShortcutBuddy tray icon".into());
    }
    TRAY.with(|tray| {
        *tray.borrow_mut() = Some(Tray {
            hwnd,
            icon,
            icon_big,
        })
    });
    Ok(())
}

fn load_app_icon(
    instance: windows::Win32::Foundation::HMODULE,
    metric_x: SYSTEM_METRICS_INDEX,
    metric_y: SYSTEM_METRICS_INDEX,
) -> Result<HICON, String> {
    // ID 32512 is the application icon embedded by build.rs (tauri-winres default).
    let resource = windows::core::PCWSTR(32512usize as *const u16);
    let (cx, cy) = unsafe { (GetSystemMetrics(metric_x), GetSystemMetrics(metric_y)) };
    unsafe {
        LoadImageW(
            Some(HINSTANCE(instance.0)),
            resource,
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR | LR_SHARED,
        )
    }
    .map(|handle| HICON(handle.0))
    .map_err(|error| error.to_string())
}

pub(super) fn hide_from_taskbar(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_ex = (ex & !(WS_EX_APPWINDOW.0 as isize)) | WS_EX_TOOLWINDOW.0 as isize;
        if new_ex != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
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
}

fn set_window_icon(hwnd: HWND) {
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow().as_ref() {
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_BIG as usize)),
                    Some(LPARAM(tray.icon_big.0 as isize)),
                );
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_SMALL as usize)),
                    Some(LPARAM(tray.icon.0 as isize)),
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
    close_tray_menu();
    match action {
        0 => open_catalog_editor(),
        1 => {
            toggle_capture();
        }
        2 => open_settings(),
        3 => exit_application(),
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

fn perf_trigger_overlay() {
    let destination = app_foreground().unwrap_or(WindowId(0));
    let hwnd = with_runtime(|runtime| runtime.overlay_hwnd);
    dispatch(
        Some(Action::Show {
            destination,
            profile: shortcuts::ProfileId::Generic,
        }),
        hwnd,
    );
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(600));
        let hwnd = with_runtime(|runtime| runtime.overlay_hwnd);
        let _ = slint::invoke_from_event_loop(move || dispatch(Some(Action::Hide), hwnd));
    });
}

fn dispatch(action: Option<Action>, hwnd: isize) {
    let Some(action) = action else { return };
    match action {
        Action::Show {
            destination,
            profile,
        } => {
            crate::perf::overlay_requested();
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
        crate::perf::overlay_shown();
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
