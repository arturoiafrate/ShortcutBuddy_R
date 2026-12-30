use std::collections::HashMap;

use crate::clipboard::{ClipboardRules, LimitKind};

pub(crate) const HOLD_DELAY_KEY: &str = "reminder_hold_delay_ms";
pub(crate) const OVERLAY_SCALE_KEY: &str = "reminder_overlay_scale_percent";
pub(crate) const RETENTION_DAYS_KEY: &str = "clipboard_retention_days";
pub(crate) const MAX_ENTRIES_KEY: &str = "clipboard_max_entries";
pub(crate) const MAX_HISTORY_MIB_KEY: &str = "clipboard_max_history_mib";
pub(crate) const PAUSE_HOTKEY_KEY: &str = "hotkey_pause_reminder";
pub(crate) const HISTORY_HOTKEY_KEY: &str = "hotkey_open_manager";
pub(crate) const CAPTURE_HOTKEY_KEY: &str = "hotkey_toggle_capture";
pub(crate) const BUDDYBAR_HOTKEY_KEY: &str = "hotkey_open_buddybar";
pub(crate) const BUDDYBAR_ENABLED_KEY: &str = "buddybar_enabled";
pub(crate) const BUDDYBAR_MODE_KEY: &str = "buddybar_mode";
pub(crate) const BUDDYBAR_SEARCH_CONTENT_KEY: &str = "buddybar_search_content";
pub(crate) const BUDDYBAR_SEARCH_APPS_KEY: &str = "buddybar_search_apps";
pub(crate) const BUDDYBAR_CLOSE_AFTER_EXECUTION_KEY: &str = "buddybar_close_after_execution";
pub(crate) const BUDDYBAR_SHELL_ENABLED_KEY: &str = "buddybar_shell_enabled";
pub(crate) const BUDDYBAR_SHELL_TERMINAL_KEY: &str = "buddybar_shell_terminal";
pub(crate) const BUDDYBAR_SCRIPTS_ENABLED_KEY: &str = "buddybar_scripts_enabled";
pub(crate) const BUDDYBAR_SCRIPT_PREFIX_KEY: &str = "buddybar_script_prefix";
pub(crate) const BUDDYBAR_AI_ENABLED_KEY: &str = "buddybar_ai_enabled";
pub(crate) const BUDDYBAR_AI_PREFIX_KEY: &str = "buddybar_ai_prefix";
pub(crate) const BUDDYBAR_WEB_SEARCH_ENABLED_KEY: &str = "buddybar_web_search_enabled";
pub(crate) const BUDDYBAR_WEB_SEARCH_ENGINE_KEY: &str = "buddybar_web_search_engine";
pub(crate) const BUDDYBAR_WEB_SEARCH_PREFIX_KEY: &str = "buddybar_web_search_prefix";
pub(crate) const BUDDYBAR_WEB_SEARCH_QUICK_PREFIX_KEY: &str = "buddybar_web_search_quick_prefix";
pub(crate) const BUDDYBAR_FILE_SEARCH_ENABLED_KEY: &str = "buddybar_file_search_enabled";
pub(crate) const BUDDYBAR_FILE_SEARCH_BACKEND_KEY: &str = "buddybar_file_search_backend";
pub(crate) const BUDDYBAR_FILE_SEARCH_PREFIX_KEY: &str = "buddybar_file_search_prefix";
pub(crate) const BUDDYBAR_KILL_ENABLED_KEY: &str = "buddybar_kill_enabled";
pub(crate) const BUDDYBAR_KILL_PREFIX_KEY: &str = "buddybar_kill_prefix";
pub(crate) const FILE_SEARCH_ROOTS_KEY: &str = "file_search_roots";
pub(crate) const BUDDYBAR_HA_ENABLED_KEY: &str = "buddybar_ha_enabled";
pub(crate) const BUDDYBAR_HA_PREFIX_KEY: &str = "buddybar_ha_prefix";
pub(crate) const BUDDYBAR_HA_URL_INTERNAL_KEY: &str = "buddybar_ha_url_internal";
pub(crate) const BUDDYBAR_HA_URL_EXTERNAL_KEY: &str = "buddybar_ha_url_external";
pub(crate) const BUDDYBAR_HA_RECENT_KEY: &str = "buddybar_ha_recent";
pub(crate) const BUDDYBAR_HA_KEEP_OPEN_KEY: &str = "buddybar_ha_keep_open";
pub(crate) const HA_TOKEN_KEY: &str = "ha_token";
pub(crate) const BUDDYBAR_AI_MODEL_KEY: &str = "buddybar_ai_model";
pub(crate) const AI_PROVIDER_KEY: &str = "ai_provider";
pub(crate) const AI_OPENCODE_MODEL_KEY: &str = "ai_opencode_model";
pub(crate) const AI_CLAUDE_MODEL_KEY: &str = "ai_claude_model";
pub(crate) const AI_GEMINI_MODEL_KEY: &str = "ai_gemini_model";
pub(crate) const AI_OPENAI_API_KEY_KEY: &str = "ai_openai_api_key";
pub(crate) const AI_OPENCODE_API_KEY_KEY: &str = "ai_opencode_api_key";
pub(crate) const AI_CLAUDE_API_KEY_KEY: &str = "ai_claude_api_key";
pub(crate) const AI_GEMINI_API_KEY_KEY: &str = "ai_gemini_api_key";
pub(crate) const AI_OPENCODE_SESSION_KEY: &str = "ai_opencode_session";
pub(crate) const EXPANSION_DATE_FORMAT_KEY: &str = "expansion_date_format";
pub(crate) const EXPANSION_TIME_FORMAT_KEY: &str = "expansion_time_format";
pub(crate) const EXPANSION_ENABLED_KEY: &str = "expansion_enabled";
const BUDDYBAR_SHELL_INLINE_PREFIX_KEY: &str = "buddybar_shell_inline_prefix";
const BUDDYBAR_SHELL_TERMINAL_PREFIX_KEY: &str = "buddybar_shell_terminal_prefix";
pub(crate) const SHORTCUT_EXCLUSIONS_KEY: &str = "reminder_excluded_apps";
pub(crate) const CLIPBOARD_EXCLUSIONS_KEY: &str = "clipboard_excluded_apps";
pub(crate) const ANIMATIONS_KEY: &str = "ui_animations";
pub(crate) const CAPTURE_IMAGES_KEY: &str = "clipboard_capture_images";
pub(crate) const LANGUAGE_KEY: &str = "ui_language";
pub(crate) const THEME_KEY: &str = "ui_theme";
pub(crate) const ACCENT_KEY: &str = "ui_accent";
pub(crate) const AUTO_UPDATE_CHECK_KEY: &str = "update_check_automatically";

const PORTABLE_PREFERENCE_KEYS: &[&str] = &[
    HOLD_DELAY_KEY,
    OVERLAY_SCALE_KEY,
    RETENTION_DAYS_KEY,
    MAX_ENTRIES_KEY,
    MAX_HISTORY_MIB_KEY,
    PAUSE_HOTKEY_KEY,
    HISTORY_HOTKEY_KEY,
    CAPTURE_HOTKEY_KEY,
    BUDDYBAR_HOTKEY_KEY,
    BUDDYBAR_ENABLED_KEY,
    BUDDYBAR_MODE_KEY,
    BUDDYBAR_SEARCH_CONTENT_KEY,
    BUDDYBAR_SEARCH_APPS_KEY,
    BUDDYBAR_CLOSE_AFTER_EXECUTION_KEY,
    BUDDYBAR_SHELL_ENABLED_KEY,
    BUDDYBAR_SHELL_TERMINAL_KEY,
    BUDDYBAR_SHELL_INLINE_PREFIX_KEY,
    BUDDYBAR_SHELL_TERMINAL_PREFIX_KEY,
    BUDDYBAR_SCRIPTS_ENABLED_KEY,
    BUDDYBAR_SCRIPT_PREFIX_KEY,
    BUDDYBAR_AI_ENABLED_KEY,
    BUDDYBAR_AI_PREFIX_KEY,
    BUDDYBAR_WEB_SEARCH_ENABLED_KEY,
    BUDDYBAR_WEB_SEARCH_ENGINE_KEY,
    BUDDYBAR_WEB_SEARCH_PREFIX_KEY,
    BUDDYBAR_WEB_SEARCH_QUICK_PREFIX_KEY,
    BUDDYBAR_FILE_SEARCH_ENABLED_KEY,
    BUDDYBAR_FILE_SEARCH_BACKEND_KEY,
    BUDDYBAR_FILE_SEARCH_PREFIX_KEY,
    FILE_SEARCH_ROOTS_KEY,
    BUDDYBAR_KILL_ENABLED_KEY,
    BUDDYBAR_KILL_PREFIX_KEY,
    BUDDYBAR_HA_ENABLED_KEY,
    BUDDYBAR_HA_PREFIX_KEY,
    BUDDYBAR_HA_URL_INTERNAL_KEY,
    BUDDYBAR_HA_URL_EXTERNAL_KEY,
    BUDDYBAR_HA_RECENT_KEY,
    BUDDYBAR_HA_KEEP_OPEN_KEY,
    BUDDYBAR_AI_MODEL_KEY,
    AI_PROVIDER_KEY,
    AI_OPENCODE_MODEL_KEY,
    AI_CLAUDE_MODEL_KEY,
    AI_GEMINI_MODEL_KEY,
    EXPANSION_DATE_FORMAT_KEY,
    EXPANSION_TIME_FORMAT_KEY,
    EXPANSION_ENABLED_KEY,
    SHORTCUT_EXCLUSIONS_KEY,
    CLIPBOARD_EXCLUSIONS_KEY,
    ANIMATIONS_KEY,
    CAPTURE_IMAGES_KEY,
    LANGUAGE_KEY,
    THEME_KEY,
    ACCENT_KEY,
    AUTO_UPDATE_CHECK_KEY,
];

pub(crate) fn is_portable_preference(key: &str) -> bool {
    PORTABLE_PREFERENCE_KEYS.contains(&key)
}

pub(crate) const HOLD_DELAY_MIN_MS: u32 = 200;
pub(crate) const HOLD_DELAY_MAX_MS: u32 = 1000;
pub(crate) const HOLD_DELAY_STEP_MS: u32 = 50;
pub(crate) const HOLD_DELAY_DEFAULT_MS: u32 = 300;

pub(crate) const OVERLAY_SCALE_MIN: u32 = 75;
pub(crate) const OVERLAY_SCALE_MAX: u32 = 125;
pub(crate) const OVERLAY_SCALE_STEP: u32 = 5;
pub(crate) const OVERLAY_SCALE_DEFAULT: u32 = 100;

pub(crate) const RETENTION_DAYS_MIN: u32 = 1;
pub(crate) const RETENTION_DAYS_MAX: u32 = 365;
pub(crate) const RETENTION_DAYS_DEFAULT: u32 = 30;

pub(crate) const MAX_ENTRIES_MIN: u32 = 50;
pub(crate) const MAX_ENTRIES_MAX: u32 = 2000;
pub(crate) const MAX_ENTRIES_STEP: u32 = 50;
pub(crate) const MAX_ENTRIES_DEFAULT: u32 = 500;

pub(crate) const MAX_HISTORY_MIB_MIN: u32 = 1;
pub(crate) const MAX_HISTORY_MIB_MAX: u32 = 50;
pub(crate) const MAX_HISTORY_MIB_STEP: u32 = 1;
pub(crate) const MAX_HISTORY_MIB_DEFAULT: u32 = 10;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum HotkeyAction {
    Pause,
    History,
    Capture,
    Buddybar,
}

impl HotkeyAction {
    pub(crate) const ALL: [Self; 4] = [Self::Pause, Self::History, Self::Capture, Self::Buddybar];

    pub(crate) fn index(self) -> i32 {
        match self {
            Self::Pause => 0,
            Self::History => 1,
            Self::Capture => 2,
            Self::Buddybar => 3,
        }
    }

    pub(crate) fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::Pause),
            1 => Some(Self::History),
            2 => Some(Self::Capture),
            3 => Some(Self::Buddybar),
            _ => None,
        }
    }

    pub(crate) fn preference_key(self) -> &'static str {
        match self {
            Self::Pause => PAUSE_HOTKEY_KEY,
            Self::History => HISTORY_HOTKEY_KEY,
            Self::Capture => CAPTURE_HOTKEY_KEY,
            Self::Buddybar => BUDDYBAR_HOTKEY_KEY,
        }
    }

    fn default_tokens(self) -> Vec<String> {
        let tokens: &[&str] = match self {
            Self::Pause => &["Ctrl", "Shift", "F12"],
            Self::History => &["Ctrl", "Shift", "V"],
            Self::Capture => &["Ctrl", "Shift", "F11"],
            Self::Buddybar => &["Ctrl", "\\"],
        };
        tokens.iter().map(|token| (*token).to_owned()).collect()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum BuddybarMode {
    Compact,
    #[default]
    Expanded,
}

impl BuddybarMode {
    pub(crate) fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::Compact),
            1 => Some(Self::Expanded),
            _ => None,
        }
    }

    fn from_stored(value: &str) -> Option<Self> {
        match value {
            "compact" => Some(Self::Compact),
            "expanded" => Some(Self::Expanded),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Expanded => "expanded",
        }
    }

    pub(crate) fn index(self) -> i32 {
        match self {
            Self::Compact => 0,
            Self::Expanded => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ShellTerminal {
    #[default]
    PowerShell,
    Cmd,
    Wsl,
}

impl ShellTerminal {
    pub(crate) fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::PowerShell),
            1 => Some(Self::Cmd),
            2 => Some(Self::Wsl),
            _ => None,
        }
    }

    pub(crate) fn index(self) -> i32 {
        match self {
            Self::PowerShell => 0,
            Self::Cmd => 1,
            Self::Wsl => 2,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::PowerShell => "powershell",
            Self::Cmd => "cmd",
            Self::Wsl => "wsl",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ShellRoute {
    Inline,
    Terminal,
}

impl ShellRoute {
    pub(crate) fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::Inline),
            1 => Some(Self::Terminal),
            _ => None,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ShellPrefixError {
    Invalid,
    Duplicate,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ShellPrefixes {
    inline: String,
    terminal: String,
}

impl Default for ShellPrefixes {
    fn default() -> Self {
        Self {
            inline: ">".into(),
            terminal: ".shell".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PrefixSlot {
    ShellInline,
    ShellTerminal,
    Script,
    Ai,
    Search,
    SearchQuick,
    FileSearch,
    Kill,
    Ha,
}

impl PrefixSlot {
    pub(crate) const ALL: [Self; 9] = [
        Self::ShellInline,
        Self::ShellTerminal,
        Self::Script,
        Self::Ai,
        Self::Search,
        Self::SearchQuick,
        Self::FileSearch,
        Self::Kill,
        Self::Ha,
    ];

    pub(crate) fn default_prefix(self) -> &'static str {
        match self {
            Self::ShellInline => ">",
            Self::ShellTerminal => ".shell",
            Self::Script => ".exec",
            Self::Ai => ".ask",
            Self::Search => ".search",
            Self::SearchQuick => "?",
            Self::FileSearch => ".find",
            Self::Kill => ".kill",
            Self::Ha => ".ha",
        }
    }

    pub(crate) fn preference_key(self) -> &'static str {
        match self {
            Self::ShellInline => BUDDYBAR_SHELL_INLINE_PREFIX_KEY,
            Self::ShellTerminal => BUDDYBAR_SHELL_TERMINAL_PREFIX_KEY,
            Self::Script => BUDDYBAR_SCRIPT_PREFIX_KEY,
            Self::Ai => BUDDYBAR_AI_PREFIX_KEY,
            Self::Search => BUDDYBAR_WEB_SEARCH_PREFIX_KEY,
            Self::SearchQuick => BUDDYBAR_WEB_SEARCH_QUICK_PREFIX_KEY,
            Self::FileSearch => BUDDYBAR_FILE_SEARCH_PREFIX_KEY,
            Self::Kill => BUDDYBAR_KILL_PREFIX_KEY,
            Self::Ha => BUDDYBAR_HA_PREFIX_KEY,
        }
    }
}

pub(crate) fn valid_buddybar_prefix(prefix: &str) -> bool {
    !prefix.is_empty()
        && !prefix.starts_with(':')
        && !prefix
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\u{feff}')
}

fn load_buddybar_prefixes(values: &HashMap<String, String>) -> [String; 9] {
    let defaults: [String; 9] =
        std::array::from_fn(|index| PrefixSlot::ALL[index].default_prefix().to_owned());
    let mut result: [String; 9] = std::array::from_fn(|index| {
        values
            .get(PrefixSlot::ALL[index].preference_key())
            .filter(|prefix| valid_buddybar_prefix(prefix))
            .cloned()
            .unwrap_or_else(|| defaults[index].clone())
    });
    let mut conflicting = [false; 9];
    for left in 0..result.len() {
        for right in (left + 1)..result.len() {
            if result[left].eq_ignore_ascii_case(&result[right]) {
                conflicting[left] = true;
                conflicting[right] = true;
            }
        }
    }
    for index in 0..result.len() {
        if conflicting[index] {
            result[index] = defaults[index].clone();
        }
    }
    let unique = (0..result.len()).all(|left| {
        ((left + 1)..result.len()).all(|right| !result[left].eq_ignore_ascii_case(&result[right]))
    });
    if unique { result } else { defaults }
}

impl ShellPrefixes {
    pub(crate) fn get(&self, route: ShellRoute) -> &str {
        match route {
            ShellRoute::Inline => &self.inline,
            ShellRoute::Terminal => &self.terminal,
        }
    }

    pub(crate) fn request<'a>(&self, query: &'a str) -> Option<(ShellRoute, Option<&'a str>)> {
        let (prefix, command) = match query.split_once(' ') {
            Some((prefix, command)) => (prefix, Some(command.trim())),
            None => (query, None),
        };
        let prefix = prefix.to_lowercase();
        if prefix == self.inline.to_lowercase() && command.is_some() {
            Some((ShellRoute::Inline, command))
        } else if prefix == self.terminal.to_lowercase() {
            Some((ShellRoute::Terminal, command))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum AccentColor {
    #[default]
    System,
    Blue,
    Indigo,
    Violet,
    Green,
    Orange,
    Rose,
}

impl AccentColor {
    pub(crate) fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::System),
            1 => Some(Self::Blue),
            2 => Some(Self::Indigo),
            3 => Some(Self::Violet),
            4 => Some(Self::Green),
            5 => Some(Self::Orange),
            6 => Some(Self::Rose),
            _ => None,
        }
    }

    pub(crate) fn index(self) -> i32 {
        match self {
            Self::System => 0,
            Self::Blue => 1,
            Self::Indigo => 2,
            Self::Violet => 3,
            Self::Green => 4,
            Self::Orange => 5,
            Self::Rose => 6,
        }
    }

    fn from_stored(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "blue" => Some(Self::Blue),
            "indigo" => Some(Self::Indigo),
            "violet" => Some(Self::Violet),
            "green" => Some(Self::Green),
            "orange" => Some(Self::Orange),
            "rose" => Some(Self::Rose),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Blue => "blue",
            Self::Indigo => "indigo",
            Self::Violet => "violet",
            Self::Green => "green",
            Self::Orange => "orange",
            Self::Rose => "rose",
        }
    }

    pub(crate) fn rgb(self) -> Option<[u8; 3]> {
        match self {
            Self::System => None,
            Self::Blue => Some([0x77, 0x8a, 0xfa]),
            Self::Indigo => Some([0x63, 0x66, 0xf1]),
            Self::Violet => Some([0x8b, 0x5c, 0xf6]),
            Self::Green => Some([0x22, 0xc5, 0x5e]),
            Self::Orange => Some([0xf9, 0x73, 0x16]),
            Self::Rose => Some([0xec, 0x48, 0x99]),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum AnimationMode {
    On,
    Off,
    #[default]
    System,
}

impl AnimationMode {
    pub(crate) fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::On),
            1 => Some(Self::Off),
            2 => Some(Self::System),
            _ => None,
        }
    }

    pub(crate) fn index(self) -> i32 {
        match self {
            Self::On => 0,
            Self::Off => 1,
            Self::System => 2,
        }
    }

    fn from_stored(value: &str) -> Option<Self> {
        match value {
            "on" => Some(Self::On),
            "off" => Some(Self::Off),
            "system" => Some(Self::System),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::System => "system",
        }
    }

    pub(crate) fn enabled(self, windows_enabled: bool) -> bool {
        match self {
            Self::On => true,
            Self::Off => false,
            Self::System => windows_enabled,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub(crate) fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::System),
            1 => Some(Self::Light),
            2 => Some(Self::Dark),
            _ => None,
        }
    }

    pub(crate) fn index(self) -> i32 {
        match self {
            Self::System => 0,
            Self::Light => 1,
            Self::Dark => 2,
        }
    }

    fn from_stored(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub(crate) fn resolves_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum LanguageMode {
    #[default]
    Auto,
    Italian,
    English,
}

impl LanguageMode {
    pub(crate) fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::Auto),
            1 => Some(Self::Italian),
            2 => Some(Self::English),
            _ => None,
        }
    }

    pub(crate) fn index(self) -> i32 {
        match self {
            Self::Auto => 0,
            Self::Italian => 1,
            Self::English => 2,
        }
    }

    fn from_stored(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "it" => Some(Self::Italian),
            "en" => Some(Self::English),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Italian => "it",
            Self::English => "en",
        }
    }

    pub(crate) fn resolve(self, system_is_english: bool) -> crate::lang::Lang {
        match self {
            Self::Auto if system_is_english => crate::lang::Lang::English,
            Self::English => crate::lang::Lang::English,
            _ => crate::lang::Lang::Italian,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HotkeyError {
    Invalid,
    MissingModifier,
    UnsupportedKey,
    Conflict(HotkeyAction),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExclusionError {
    Empty,
    Path,
    Extension,
    TooLong,
    Invalid,
    Duplicate,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ExcludedApps(Vec<String>);

impl ExcludedApps {
    pub(crate) fn from_json(value: Option<&str>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let Ok(entries) = serde_json::from_str::<Vec<String>>(value) else {
            return Self::default();
        };
        let mut apps = Vec::new();
        for entry in entries {
            if let Ok(normalized) = normalize_excluded_app(&entry)
                && !apps.contains(&normalized)
            {
                apps.push(normalized);
            }
        }
        Self(apps)
    }

    pub(crate) fn to_json(&self) -> String {
        serde_json::to_string(&self.0).unwrap_or_else(|_| "[]".to_owned())
    }

    pub(crate) fn names(&self) -> &[String] {
        &self.0
    }

    pub(crate) fn add(&mut self, input: &str) -> Result<(), ExclusionError> {
        let normalized = normalize_excluded_app(input)?;
        if self.0.contains(&normalized) {
            return Err(ExclusionError::Duplicate);
        }
        self.0.push(normalized);
        Ok(())
    }

    pub(crate) fn remove(&mut self, index: usize) -> bool {
        if index >= self.0.len() {
            return false;
        }
        self.0.remove(index);
        true
    }

    pub(crate) fn contains_executable(&self, executable: Option<&str>) -> bool {
        let Some(executable) = executable else {
            return false;
        };
        let base_name = executable
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(executable)
            .trim()
            .to_lowercase();
        self.0.iter().any(|excluded| excluded == &base_name)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FileSearchRoots(Vec<String>);

impl Default for FileSearchRoots {
    fn default() -> Self {
        let Some(profile) = std::env::var_os("USERPROFILE") else {
            return Self(Vec::new());
        };
        let profile = std::path::PathBuf::from(profile);
        Self(
            ["Desktop", "Documents", "Downloads"]
                .iter()
                .map(|folder| normalize_root(&profile.join(folder).to_string_lossy()))
                .collect(),
        )
    }
}

fn normalize_root(input: &str) -> String {
    let trimmed = input.trim().trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        return format!("{trimmed}\\");
    }
    trimmed.to_owned()
}

fn is_nested(child: &str, parent: &str) -> bool {
    let child = normalize_root(child).replace('/', "\\").to_lowercase();
    let parent = normalize_root(parent).replace('/', "\\").to_lowercase();
    let parent = parent.trim_end_matches('\\');
    child
        .strip_prefix(parent)
        .is_some_and(|rest| rest.starts_with('\\'))
}

fn roots_overlap(left: &str, right: &str) -> bool {
    let left = normalize_root(left).to_lowercase();
    let right = normalize_root(right).to_lowercase();
    left == right || is_nested(&left, &right) || is_nested(&right, &left)
}

impl FileSearchRoots {
    pub(crate) fn from_json(value: Option<&str>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let Ok(entries) = serde_json::from_str::<Vec<String>>(value) else {
            return Self::default();
        };
        let mut roots: Vec<String> = Vec::new();
        for entry in entries {
            let normalized = normalize_root(&entry);
            if normalized.is_empty()
                || roots
                    .iter()
                    .any(|existing| roots_overlap(existing, &normalized))
            {
                continue;
            }
            roots.push(normalized);
        }
        Self(roots)
    }

    pub(crate) fn to_json(&self) -> String {
        serde_json::to_string(&self.0).unwrap_or_else(|_| "[]".to_owned())
    }

    pub(crate) fn paths(&self) -> &[String] {
        &self.0
    }

    pub(crate) fn add(&mut self, input: &str) -> Result<(), RootError> {
        let trimmed = input.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return Err(RootError::Invalid);
        }
        if !std::path::Path::new(trimmed).is_dir() {
            return Err(RootError::Missing);
        }
        let normalized = normalize_root(trimmed);
        if self.0.iter().any(|existing| {
            is_nested(&normalized, existing) || existing.eq_ignore_ascii_case(&normalized)
        }) {
            return Err(RootError::Duplicate);
        }
        self.0.retain(|existing| !is_nested(existing, &normalized));
        self.0.push(normalized);
        Ok(())
    }

    pub(crate) fn remove(&mut self, index: usize) -> bool {
        if index >= self.0.len() {
            return false;
        }
        self.0.remove(index);
        true
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RootError {
    Invalid,
    Missing,
    Duplicate,
}

pub(crate) fn valid_ai_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 100
        && !model
            .chars()
            .any(|value| value.is_whitespace() || value.is_control())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Settings {
    hold_delay_ms: u32,
    overlay_scale_percent: u32,
    retention_days: u32,
    max_entries: u32,
    max_history_mib: u32,
    hotkeys: [Vec<String>; 4],
    buddybar_enabled: bool,
    buddybar_mode: BuddybarMode,
    buddybar_search_content: bool,
    buddybar_search_apps: bool,
    buddybar_close_after_execution: bool,
    pub(crate) buddybar_shell_enabled: bool,
    pub(crate) buddybar_shell_terminal: ShellTerminal,
    pub(crate) buddybar_shell_prefixes: ShellPrefixes,
    pub(crate) buddybar_scripts_enabled: bool,
    pub(crate) buddybar_script_prefix: String,
    pub(crate) buddybar_ai_enabled: bool,
    pub(crate) buddybar_ai_prefix: String,
    pub(crate) buddybar_ai_provider: crate::ai::AiProvider,
    pub(crate) buddybar_ai_model: String,
    pub(crate) ai_opencode_model: String,
    pub(crate) ai_claude_model: String,
    pub(crate) ai_gemini_model: String,
    pub(crate) buddybar_web_search_enabled: bool,
    pub(crate) buddybar_web_search_engine: crate::search::SearchEngine,
    pub(crate) buddybar_web_search_prefix: String,
    pub(crate) buddybar_web_search_quick_prefix: String,
    pub(crate) buddybar_file_search_enabled: bool,
    pub(crate) buddybar_file_search_backend: crate::fs_search::SearchBackend,
    pub(crate) buddybar_file_search_prefix: String,
    pub(crate) file_search_roots: FileSearchRoots,
    pub(crate) buddybar_kill_enabled: bool,
    pub(crate) buddybar_kill_prefix: String,
    pub(crate) buddybar_ha_enabled: bool,
    pub(crate) buddybar_ha_prefix: String,
    pub(crate) buddybar_ha_url_internal: String,
    pub(crate) buddybar_ha_url_external: String,
    pub(crate) buddybar_ha_recent: Vec<String>,
    pub(crate) buddybar_ha_keep_open: bool,
    pub(crate) expansion_date_format: String,
    pub(crate) expansion_time_format: String,
    pub(crate) expansion_enabled: bool,
    shortcut_exclusions: ExcludedApps,
    clipboard_exclusions: ExcludedApps,
    animations: AnimationMode,
    capture_images: bool,
    language: LanguageMode,
    theme: ThemeMode,
    accent: AccentColor,
    auto_update_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hold_delay_ms: HOLD_DELAY_DEFAULT_MS,
            overlay_scale_percent: OVERLAY_SCALE_DEFAULT,
            retention_days: RETENTION_DAYS_DEFAULT,
            max_entries: MAX_ENTRIES_DEFAULT,
            max_history_mib: MAX_HISTORY_MIB_DEFAULT,
            hotkeys: [
                HotkeyAction::Pause.default_tokens(),
                HotkeyAction::History.default_tokens(),
                HotkeyAction::Capture.default_tokens(),
                HotkeyAction::Buddybar.default_tokens(),
            ],
            buddybar_enabled: true,
            buddybar_mode: BuddybarMode::Expanded,
            buddybar_search_content: true,
            buddybar_search_apps: true,
            buddybar_close_after_execution: true,
            buddybar_shell_enabled: false,
            buddybar_shell_terminal: ShellTerminal::default(),
            buddybar_shell_prefixes: ShellPrefixes::default(),
            buddybar_scripts_enabled: false,
            buddybar_script_prefix: ".exec".into(),
            buddybar_ai_enabled: false,
            buddybar_ai_prefix: ".ask".into(),
            buddybar_ai_provider: crate::ai::AiProvider::default(),
            buddybar_ai_model: crate::ai::AiProvider::OpenAi.default_model().into(),
            ai_opencode_model: crate::ai::AiProvider::OpenCodeGo.default_model().into(),
            ai_claude_model: crate::ai::AiProvider::Claude.default_model().into(),
            ai_gemini_model: crate::ai::AiProvider::Gemini.default_model().into(),
            buddybar_web_search_enabled: false,
            buddybar_web_search_engine: crate::search::SearchEngine::default(),
            buddybar_web_search_prefix: PrefixSlot::Search.default_prefix().into(),
            buddybar_web_search_quick_prefix: PrefixSlot::SearchQuick.default_prefix().into(),
            buddybar_file_search_enabled: true,
            buddybar_file_search_backend: crate::fs_search::SearchBackend::default(),
            buddybar_file_search_prefix: PrefixSlot::FileSearch.default_prefix().into(),
            file_search_roots: FileSearchRoots::default(),
            buddybar_kill_enabled: false,
            buddybar_kill_prefix: PrefixSlot::Kill.default_prefix().into(),
            buddybar_ha_enabled: false,
            buddybar_ha_prefix: PrefixSlot::Ha.default_prefix().into(),
            buddybar_ha_url_internal: String::new(),
            buddybar_ha_url_external: String::new(),
            buddybar_ha_recent: Vec::new(),
            buddybar_ha_keep_open: false,
            expansion_date_format: "short".into(),
            expansion_time_format: "24".into(),
            expansion_enabled: true,
            shortcut_exclusions: ExcludedApps::default(),
            clipboard_exclusions: ExcludedApps::default(),
            animations: AnimationMode::System,
            capture_images: true,
            language: LanguageMode::Auto,
            theme: ThemeMode::System,
            accent: AccentColor::System,
            auto_update_check: false,
        }
    }
}

impl Settings {
    pub(crate) fn prefix(&self, slot: PrefixSlot) -> &str {
        match slot {
            PrefixSlot::ShellInline => self.buddybar_shell_prefixes.get(ShellRoute::Inline),
            PrefixSlot::ShellTerminal => self.buddybar_shell_prefixes.get(ShellRoute::Terminal),
            PrefixSlot::Script => &self.buddybar_script_prefix,
            PrefixSlot::Ai => &self.buddybar_ai_prefix,
            PrefixSlot::Search => &self.buddybar_web_search_prefix,
            PrefixSlot::SearchQuick => &self.buddybar_web_search_quick_prefix,
            PrefixSlot::FileSearch => &self.buddybar_file_search_prefix,
            PrefixSlot::Kill => &self.buddybar_kill_prefix,
            PrefixSlot::Ha => &self.buddybar_ha_prefix,
        }
    }

    pub(crate) fn set_prefix(
        &mut self,
        slot: PrefixSlot,
        prefix: &str,
    ) -> Result<(), ShellPrefixError> {
        if !valid_buddybar_prefix(prefix) {
            return Err(ShellPrefixError::Invalid);
        }
        if PrefixSlot::ALL
            .into_iter()
            .any(|other| other != slot && self.prefix(other).eq_ignore_ascii_case(prefix))
        {
            return Err(ShellPrefixError::Duplicate);
        }
        match slot {
            PrefixSlot::ShellInline => self.buddybar_shell_prefixes.inline = prefix.to_owned(),
            PrefixSlot::ShellTerminal => self.buddybar_shell_prefixes.terminal = prefix.to_owned(),
            PrefixSlot::Script => self.buddybar_script_prefix = prefix.to_owned(),
            PrefixSlot::Ai => self.buddybar_ai_prefix = prefix.to_owned(),
            PrefixSlot::Search => self.buddybar_web_search_prefix = prefix.to_owned(),
            PrefixSlot::SearchQuick => self.buddybar_web_search_quick_prefix = prefix.to_owned(),
            PrefixSlot::FileSearch => self.buddybar_file_search_prefix = prefix.to_owned(),
            PrefixSlot::Kill => self.buddybar_kill_prefix = prefix.to_owned(),
            PrefixSlot::Ha => self.buddybar_ha_prefix = prefix.to_owned(),
        }
        Ok(())
    }

    pub(crate) fn load(values: &HashMap<String, String>) -> Self {
        let mut loaded_hotkeys = Vec::with_capacity(HotkeyAction::ALL.len());
        let mut invalid_hotkey = false;
        for action in HotkeyAction::ALL {
            match values.get(action.preference_key()) {
                Some(value) => match decode_hotkey(value) {
                    Ok(chord) => loaded_hotkeys.push(chord),
                    Err(_) => invalid_hotkey = true,
                },
                None => loaded_hotkeys.push(action.default_tokens()),
            }
        }
        let unique = !invalid_hotkey
            && loaded_hotkeys.len() == HotkeyAction::ALL.len()
            && loaded_hotkeys.iter().enumerate().all(|(index, chord)| {
                loaded_hotkeys
                    .iter()
                    .enumerate()
                    .all(|(other, candidate)| other == index || candidate != chord)
            });
        let hotkeys = if unique {
            [
                loaded_hotkeys[0].clone(),
                loaded_hotkeys[1].clone(),
                loaded_hotkeys[2].clone(),
                loaded_hotkeys[3].clone(),
            ]
        } else {
            Self::default().hotkeys
        };
        let [
            shell_inline,
            shell_terminal,
            script_prefix,
            ai_prefix,
            search_prefix,
            search_quick,
            file_search_prefix,
            kill_prefix,
            ha_prefix,
        ] = load_buddybar_prefixes(values);
        let shell_prefixes = ShellPrefixes {
            inline: shell_inline,
            terminal: shell_terminal,
        };
        Self {
            hold_delay_ms: values
                .get(HOLD_DELAY_KEY)
                .and_then(|value| parse_bounded(value, HOLD_DELAY_MIN_MS, HOLD_DELAY_MAX_MS))
                .filter(|value| on_step(*value, HOLD_DELAY_MIN_MS, HOLD_DELAY_STEP_MS))
                .unwrap_or(HOLD_DELAY_DEFAULT_MS),
            overlay_scale_percent: values
                .get(OVERLAY_SCALE_KEY)
                .and_then(|value| parse_bounded(value, OVERLAY_SCALE_MIN, OVERLAY_SCALE_MAX))
                .filter(|value| on_step(*value, OVERLAY_SCALE_MIN, OVERLAY_SCALE_STEP))
                .unwrap_or(OVERLAY_SCALE_DEFAULT),
            retention_days: values
                .get(RETENTION_DAYS_KEY)
                .and_then(|value| parse_bounded(value, RETENTION_DAYS_MIN, RETENTION_DAYS_MAX))
                .unwrap_or(RETENTION_DAYS_DEFAULT),
            max_entries: values
                .get(MAX_ENTRIES_KEY)
                .and_then(|value| parse_bounded(value, MAX_ENTRIES_MIN, MAX_ENTRIES_MAX))
                .filter(|value| on_step(*value, MAX_ENTRIES_MIN, MAX_ENTRIES_STEP))
                .unwrap_or(MAX_ENTRIES_DEFAULT),
            max_history_mib: values
                .get(MAX_HISTORY_MIB_KEY)
                .and_then(|value| parse_bounded(value, MAX_HISTORY_MIB_MIN, MAX_HISTORY_MIB_MAX))
                .unwrap_or(MAX_HISTORY_MIB_DEFAULT),
            hotkeys,
            buddybar_enabled: stored_bool(values.get(BUDDYBAR_ENABLED_KEY), true),
            buddybar_mode: values
                .get(BUDDYBAR_MODE_KEY)
                .and_then(|value| BuddybarMode::from_stored(value))
                .unwrap_or_default(),
            buddybar_search_content: stored_bool(values.get(BUDDYBAR_SEARCH_CONTENT_KEY), true),
            buddybar_search_apps: stored_bool(values.get(BUDDYBAR_SEARCH_APPS_KEY), true),
            buddybar_close_after_execution: stored_bool(
                values.get(BUDDYBAR_CLOSE_AFTER_EXECUTION_KEY),
                true,
            ),
            buddybar_shell_enabled: stored_bool(values.get(BUDDYBAR_SHELL_ENABLED_KEY), false),
            buddybar_shell_terminal: match values
                .get(BUDDYBAR_SHELL_TERMINAL_KEY)
                .map(String::as_str)
            {
                Some("cmd") => ShellTerminal::Cmd,
                Some("wsl") => ShellTerminal::Wsl,
                _ => ShellTerminal::PowerShell,
            },
            buddybar_shell_prefixes: shell_prefixes,
            buddybar_scripts_enabled: stored_bool(values.get(BUDDYBAR_SCRIPTS_ENABLED_KEY), false),
            buddybar_script_prefix: script_prefix,
            buddybar_ai_enabled: stored_bool(values.get(BUDDYBAR_AI_ENABLED_KEY), false),
            buddybar_ai_prefix: ai_prefix,
            buddybar_ai_provider: values
                .get(AI_PROVIDER_KEY)
                .and_then(|value| crate::ai::AiProvider::from_stored(value))
                .unwrap_or_default(),
            buddybar_ai_model: values
                .get(BUDDYBAR_AI_MODEL_KEY)
                .filter(|model| valid_ai_model(model))
                .cloned()
                .unwrap_or_else(|| crate::ai::AiProvider::OpenAi.default_model().into()),
            ai_opencode_model: values
                .get(AI_OPENCODE_MODEL_KEY)
                .filter(|model| valid_ai_model(model))
                .cloned()
                .unwrap_or_else(|| crate::ai::AiProvider::OpenCodeGo.default_model().into()),
            ai_claude_model: values
                .get(AI_CLAUDE_MODEL_KEY)
                .filter(|model| valid_ai_model(model))
                .cloned()
                .unwrap_or_else(|| crate::ai::AiProvider::Claude.default_model().into()),
            ai_gemini_model: values
                .get(AI_GEMINI_MODEL_KEY)
                .filter(|model| valid_ai_model(model))
                .cloned()
                .unwrap_or_else(|| crate::ai::AiProvider::Gemini.default_model().into()),
            buddybar_web_search_enabled: stored_bool(
                values.get(BUDDYBAR_WEB_SEARCH_ENABLED_KEY),
                false,
            ),
            buddybar_web_search_engine: values
                .get(BUDDYBAR_WEB_SEARCH_ENGINE_KEY)
                .and_then(|value| crate::search::SearchEngine::from_stored(value))
                .unwrap_or_default(),
            buddybar_web_search_prefix: search_prefix,
            buddybar_web_search_quick_prefix: search_quick,
            buddybar_file_search_enabled: stored_bool(
                values.get(BUDDYBAR_FILE_SEARCH_ENABLED_KEY),
                true,
            ),
            buddybar_file_search_backend: values
                .get(BUDDYBAR_FILE_SEARCH_BACKEND_KEY)
                .and_then(|value| crate::fs_search::SearchBackend::from_stored(value))
                .unwrap_or_default(),
            buddybar_file_search_prefix: file_search_prefix,
            file_search_roots: FileSearchRoots::from_json(
                values.get(FILE_SEARCH_ROOTS_KEY).map(String::as_str),
            ),
            buddybar_kill_enabled: stored_bool(values.get(BUDDYBAR_KILL_ENABLED_KEY), false),
            buddybar_kill_prefix: kill_prefix,
            buddybar_ha_enabled: stored_bool(values.get(BUDDYBAR_HA_ENABLED_KEY), false),
            buddybar_ha_prefix: ha_prefix,
            buddybar_ha_url_internal: load_ha_url(values, BUDDYBAR_HA_URL_INTERNAL_KEY),
            buddybar_ha_url_external: load_ha_url(values, BUDDYBAR_HA_URL_EXTERNAL_KEY),
            buddybar_ha_recent: crate::home_assistant::recent_from_json(
                values.get(BUDDYBAR_HA_RECENT_KEY).map(String::as_str),
            ),
            buddybar_ha_keep_open: stored_bool(values.get(BUDDYBAR_HA_KEEP_OPEN_KEY), false),
            expansion_date_format: values
                .get(EXPANSION_DATE_FORMAT_KEY)
                .filter(|value| matches!(value.as_str(), "short" | "iso" | "long"))
                .cloned()
                .unwrap_or_else(|| "short".into()),
            expansion_time_format: values
                .get(EXPANSION_TIME_FORMAT_KEY)
                .filter(|value| matches!(value.as_str(), "24" | "12"))
                .cloned()
                .unwrap_or_else(|| "24".into()),
            expansion_enabled: stored_bool(values.get(EXPANSION_ENABLED_KEY), true),
            shortcut_exclusions: ExcludedApps::from_json(
                values.get(SHORTCUT_EXCLUSIONS_KEY).map(String::as_str),
            ),
            clipboard_exclusions: ExcludedApps::from_json(
                values.get(CLIPBOARD_EXCLUSIONS_KEY).map(String::as_str),
            ),
            animations: values
                .get(ANIMATIONS_KEY)
                .and_then(|value| AnimationMode::from_stored(value))
                .unwrap_or_default(),
            capture_images: values
                .get(CAPTURE_IMAGES_KEY)
                .and_then(|value| value.parse::<bool>().ok())
                .unwrap_or(true),
            language: values
                .get(LANGUAGE_KEY)
                .and_then(|value| LanguageMode::from_stored(value))
                .unwrap_or_default(),
            theme: values
                .get(THEME_KEY)
                .and_then(|value| ThemeMode::from_stored(value))
                .unwrap_or_default(),
            accent: values
                .get(ACCENT_KEY)
                .and_then(|value| AccentColor::from_stored(value))
                .unwrap_or_default(),
            auto_update_check: values
                .get(AUTO_UPDATE_CHECK_KEY)
                .and_then(|value| value.parse::<bool>().ok())
                .unwrap_or(false),
        }
    }

    pub(crate) fn hold_delay_ms(&self) -> u32 {
        self.hold_delay_ms
    }

    pub(crate) fn overlay_scale_percent(&self) -> u32 {
        self.overlay_scale_percent
    }

    pub(crate) fn retention_days(&self) -> u32 {
        self.retention_days
    }

    pub(crate) fn max_entries(&self) -> u32 {
        self.max_entries
    }

    pub(crate) fn max_history_mib(&self) -> u32 {
        self.max_history_mib
    }

    pub(crate) fn limit_value(&self, kind: LimitKind) -> u32 {
        match kind {
            LimitKind::RetentionDays => self.retention_days,
            LimitKind::MaxEntries => self.max_entries,
            LimitKind::MaxHistoryMib => self.max_history_mib,
        }
    }

    pub(crate) fn limit_step(kind: LimitKind) -> u32 {
        match kind {
            LimitKind::RetentionDays => 1,
            LimitKind::MaxEntries => MAX_ENTRIES_STEP,
            LimitKind::MaxHistoryMib => MAX_HISTORY_MIB_STEP,
        }
    }

    pub(crate) fn limit_min(kind: LimitKind) -> u32 {
        match kind {
            LimitKind::RetentionDays => RETENTION_DAYS_MIN,
            LimitKind::MaxEntries => MAX_ENTRIES_MIN,
            LimitKind::MaxHistoryMib => MAX_HISTORY_MIB_MIN,
        }
    }

    pub(crate) fn limit_max(kind: LimitKind) -> u32 {
        match kind {
            LimitKind::RetentionDays => RETENTION_DAYS_MAX,
            LimitKind::MaxEntries => MAX_ENTRIES_MAX,
            LimitKind::MaxHistoryMib => MAX_HISTORY_MIB_MAX,
        }
    }

    pub(crate) fn clipboard_rules(&self) -> ClipboardRules {
        ClipboardRules {
            max_entries: self.max_entries as usize,
            max_history_bytes: self.max_history_mib as usize * 1024 * 1024,
            retention_seconds: i64::from(self.retention_days) * 24 * 60 * 60,
        }
    }

    pub(crate) fn set_hold_delay_ms(&mut self, value: u32) -> bool {
        if !in_range(value, HOLD_DELAY_MIN_MS, HOLD_DELAY_MAX_MS)
            || !on_step(value, HOLD_DELAY_MIN_MS, HOLD_DELAY_STEP_MS)
        {
            return false;
        }
        self.hold_delay_ms = value;
        true
    }

    pub(crate) fn set_overlay_scale_percent(&mut self, value: u32) -> bool {
        if !in_range(value, OVERLAY_SCALE_MIN, OVERLAY_SCALE_MAX)
            || !on_step(value, OVERLAY_SCALE_MIN, OVERLAY_SCALE_STEP)
        {
            return false;
        }
        self.overlay_scale_percent = value;
        true
    }

    pub(crate) fn set_limit(&mut self, kind: LimitKind, value: u32) -> bool {
        let valid = in_range(value, Self::limit_min(kind), Self::limit_max(kind))
            && on_step(value, Self::limit_min(kind), Self::limit_step(kind));
        if !valid {
            return false;
        }
        match kind {
            LimitKind::RetentionDays => self.retention_days = value,
            LimitKind::MaxEntries => self.max_entries = value,
            LimitKind::MaxHistoryMib => self.max_history_mib = value,
        }
        true
    }

    pub(crate) fn hotkey(&self, action: HotkeyAction) -> &[String] {
        &self.hotkeys[action.index() as usize]
    }

    pub(crate) fn hotkey_json(&self, action: HotkeyAction) -> String {
        serde_json::to_string(self.hotkey(action)).unwrap_or_else(|_| "[]".to_owned())
    }

    pub(crate) fn set_hotkey(
        &mut self,
        action: HotkeyAction,
        tokens: &[String],
    ) -> Result<(), HotkeyError> {
        let normalized = normalize_hotkey(tokens)?;
        for other in HotkeyAction::ALL {
            if other != action && self.hotkey(other) == normalized.as_slice() {
                return Err(HotkeyError::Conflict(other));
            }
        }
        self.hotkeys[action.index() as usize] = normalized;
        Ok(())
    }

    pub(crate) fn buddybar_enabled(&self) -> bool {
        self.buddybar_enabled
    }

    pub(crate) fn set_buddybar_enabled(&mut self, enabled: bool) {
        self.buddybar_enabled = enabled;
    }

    pub(crate) fn buddybar_mode(&self) -> BuddybarMode {
        self.buddybar_mode
    }

    pub(crate) fn set_buddybar_mode(&mut self, mode: BuddybarMode) {
        self.buddybar_mode = mode;
    }

    pub(crate) fn buddybar_search_content(&self) -> bool {
        self.buddybar_search_content
    }

    pub(crate) fn set_buddybar_search_content(&mut self, enabled: bool) {
        self.buddybar_search_content = enabled;
    }

    pub(crate) fn buddybar_search_apps(&self) -> bool {
        self.buddybar_search_apps
    }

    pub(crate) fn set_buddybar_search_apps(&mut self, enabled: bool) {
        self.buddybar_search_apps = enabled;
    }

    pub(crate) fn buddybar_close_after_execution(&self) -> bool {
        self.buddybar_close_after_execution
    }

    pub(crate) fn set_buddybar_close_after_execution(&mut self, enabled: bool) {
        self.buddybar_close_after_execution = enabled;
    }

    pub(crate) fn shortcut_exclusions(&self) -> &ExcludedApps {
        &self.shortcut_exclusions
    }

    pub(crate) fn shortcut_exclusions_mut(&mut self) -> &mut ExcludedApps {
        &mut self.shortcut_exclusions
    }

    pub(crate) fn clipboard_exclusions(&self) -> &ExcludedApps {
        &self.clipboard_exclusions
    }

    pub(crate) fn clipboard_exclusions_mut(&mut self) -> &mut ExcludedApps {
        &mut self.clipboard_exclusions
    }

    pub(crate) fn animations(&self) -> AnimationMode {
        self.animations
    }

    pub(crate) fn set_animations(&mut self, mode: AnimationMode) {
        self.animations = mode;
    }

    pub(crate) fn capture_images(&self) -> bool {
        self.capture_images
    }

    pub(crate) fn set_capture_images(&mut self, enabled: bool) {
        self.capture_images = enabled;
    }

    pub(crate) fn language(&self) -> LanguageMode {
        self.language
    }

    pub(crate) fn set_language(&mut self, mode: LanguageMode) {
        self.language = mode;
    }

    pub(crate) fn theme(&self) -> ThemeMode {
        self.theme
    }

    pub(crate) fn set_theme(&mut self, mode: ThemeMode) {
        self.theme = mode;
    }

    pub(crate) fn accent(&self) -> AccentColor {
        self.accent
    }

    pub(crate) fn set_accent(&mut self, accent: AccentColor) {
        self.accent = accent;
    }

    pub(crate) fn auto_update_check(&self) -> bool {
        self.auto_update_check
    }

    pub(crate) fn set_auto_update_check(&mut self, enabled: bool) {
        self.auto_update_check = enabled;
    }
}

fn normalize_excluded_app(input: &str) -> Result<String, ExclusionError> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(".exe") {
        return Err(ExclusionError::Empty);
    }
    if trimmed.contains(['\\', '/', ':']) {
        return Err(ExclusionError::Path);
    }
    if trimmed.chars().any(char::is_control) {
        return Err(ExclusionError::Invalid);
    }
    if !trimmed.to_lowercase().ends_with(".exe") {
        return Err(ExclusionError::Extension);
    }
    if trimmed.chars().count() > 255 {
        return Err(ExclusionError::TooLong);
    }
    Ok(trimmed.to_lowercase())
}

fn stored_bool(value: Option<&String>, default: bool) -> bool {
    value
        .and_then(|value| value.parse::<bool>().ok())
        .unwrap_or(default)
}

fn load_ha_url(values: &HashMap<String, String>, key: &str) -> String {
    values
        .get(key)
        .and_then(|value| {
            crate::home_assistant::normalize_base_url(value)
                .ok()
                .flatten()
        })
        .unwrap_or_default()
}

fn parse_bounded(value: &str, minimum: u32, maximum: u32) -> Option<u32> {
    value
        .parse::<u32>()
        .ok()
        .filter(|value| in_range(*value, minimum, maximum))
}

fn in_range(value: u32, minimum: u32, maximum: u32) -> bool {
    (minimum..=maximum).contains(&value)
}

fn on_step(value: u32, minimum: u32, step: u32) -> bool {
    (value - minimum).is_multiple_of(step)
}

fn decode_hotkey(value: &str) -> Result<Vec<String>, HotkeyError> {
    let tokens: Vec<String> = serde_json::from_str(value).map_err(|_| HotkeyError::Invalid)?;
    normalize_hotkey(&tokens)
}

fn normalize_hotkey(tokens: &[String]) -> Result<Vec<String>, HotkeyError> {
    if tokens.is_empty() {
        return Err(HotkeyError::Invalid);
    }
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let mut primary: Option<String> = None;
    for token in tokens {
        if token == "Win" {
            return Err(HotkeyError::UnsupportedKey);
        }
        if let Some(flag) = match token.as_str() {
            "Ctrl" => Some(&mut ctrl),
            "Shift" => Some(&mut shift),
            "Alt" => Some(&mut alt),
            _ => None,
        } {
            if *flag {
                return Err(HotkeyError::Invalid);
            }
            *flag = true;
            continue;
        }
        if primary.is_some() || !is_supported_global_key(token) {
            return Err(HotkeyError::UnsupportedKey);
        }
        primary = Some(token.clone());
    }
    if !ctrl && !shift && !alt {
        return Err(HotkeyError::MissingModifier);
    }
    let Some(primary) = primary else {
        return Err(HotkeyError::Invalid);
    };
    let mut normalized = Vec::with_capacity(4);
    if ctrl {
        normalized.push("Ctrl".to_owned());
    }
    if shift {
        normalized.push("Shift".to_owned());
    }
    if alt {
        normalized.push("Alt".to_owned());
    }
    normalized.push(primary);
    Ok(normalized)
}

fn is_supported_global_key(token: &str) -> bool {
    if token == "\\" {
        return true;
    }
    if token.len() == 1 {
        let byte = token.as_bytes()[0];
        return byte.is_ascii_uppercase() || byte.is_ascii_digit();
    }
    if matches!(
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
    ) {
        return true;
    }
    token
        .strip_prefix('F')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preferences(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn chord(tokens: &[&str]) -> Vec<String> {
        tokens.iter().map(|token| (*token).to_owned()).collect()
    }

    #[test]
    fn defaults_match_the_previous_fixed_behaviour() {
        let settings = Settings::default();
        assert_eq!(settings.hold_delay_ms(), 300);
        assert_eq!(settings.overlay_scale_percent(), 100);
        assert_eq!(settings.clipboard_rules(), ClipboardRules::default());
        assert_eq!(settings.animations(), AnimationMode::System);
        assert!(settings.capture_images());
        assert_eq!(
            settings.hotkey(HotkeyAction::Pause),
            chord(&["Ctrl", "Shift", "F12"])
        );
        assert_eq!(
            settings.hotkey(HotkeyAction::History),
            chord(&["Ctrl", "Shift", "V"])
        );
        assert_eq!(
            settings.hotkey(HotkeyAction::Capture),
            chord(&["Ctrl", "Shift", "F11"])
        );
        assert_eq!(
            settings.hotkey(HotkeyAction::Buddybar),
            chord(&["Ctrl", "\\"])
        );
        assert!(settings.buddybar_enabled());
        assert_eq!(settings.buddybar_mode(), BuddybarMode::Expanded);
        assert!(settings.buddybar_search_content());
        assert!(settings.buddybar_search_apps());
        assert!(settings.buddybar_close_after_execution());
    }

    #[test]
    fn missing_and_invalid_preferences_fall_back_to_defaults() {
        let loaded = Settings::load(&preferences(&[
            (HOLD_DELAY_KEY, "350"),
            (OVERLAY_SCALE_KEY, "999"),
            (RETENTION_DAYS_KEY, "not-a-number"),
            (MAX_ENTRIES_KEY, "150"),
            (MAX_HISTORY_MIB_KEY, "0"),
            (PAUSE_HOTKEY_KEY, r#"["Ctrl","Alt","P"]"#),
            (HISTORY_HOTKEY_KEY, r#"["Ctrl","Shift","V"]"#),
            (CAPTURE_HOTKEY_KEY, r#"["Ctrl","Shift","V"]"#),
        ]));
        assert_eq!(loaded.hold_delay_ms(), 350);
        assert_eq!(loaded.overlay_scale_percent(), 100);
        assert_eq!(loaded.retention_days(), 30);
        assert_eq!(loaded.max_entries(), 150);
        assert_eq!(loaded.max_history_mib(), 10);
        assert_eq!(
            loaded.hotkey(HotkeyAction::Pause),
            chord(&["Ctrl", "Shift", "F12"])
        );
        assert_eq!(
            loaded.hotkey(HotkeyAction::History),
            chord(&["Ctrl", "Shift", "V"])
        );
        assert_eq!(
            loaded.hotkey(HotkeyAction::Capture),
            chord(&["Ctrl", "Shift", "F11"])
        );
    }

    #[test]
    fn one_stored_hotkey_keeps_its_value_while_missing_ones_use_defaults() {
        let loaded = Settings::load(&preferences(&[(PAUSE_HOTKEY_KEY, r#"["Ctrl","Alt","P"]"#)]));
        assert_eq!(
            loaded.hotkey(HotkeyAction::Pause),
            chord(&["Ctrl", "Alt", "P"])
        );
        assert_eq!(
            loaded.hotkey(HotkeyAction::History),
            chord(&["Ctrl", "Shift", "V"])
        );
        assert_eq!(
            loaded.hotkey(HotkeyAction::Capture),
            chord(&["Ctrl", "Shift", "F11"])
        );
    }

    #[test]
    fn valid_preferences_and_hotkeys_load_and_survive_out_of_order_modifiers() {
        let loaded = Settings::load(&preferences(&[
            (HOLD_DELAY_KEY, "750"),
            (OVERLAY_SCALE_KEY, "125"),
            (RETENTION_DAYS_KEY, "365"),
            (MAX_ENTRIES_KEY, "150"),
            (MAX_HISTORY_MIB_KEY, "25"),
            (PAUSE_HOTKEY_KEY, r#"["F9","Alt","Ctrl"]"#),
            (HISTORY_HOTKEY_KEY, r#"["Shift","Ctrl","H"]"#),
            (CAPTURE_HOTKEY_KEY, r#"["Ctrl","Shift","F11"]"#),
        ]));
        assert_eq!(loaded.hold_delay_ms(), 750);
        assert_eq!(loaded.overlay_scale_percent(), 125);
        assert_eq!(loaded.retention_days(), 365);
        assert_eq!(loaded.max_entries(), 150);
        assert_eq!(loaded.max_history_mib(), 25);
        assert_eq!(
            loaded.hotkey(HotkeyAction::Pause),
            chord(&["Ctrl", "Alt", "F9"])
        );
        assert_eq!(
            loaded.hotkey(HotkeyAction::History),
            chord(&["Ctrl", "Shift", "H"])
        );
    }

    #[test]
    fn setters_reject_out_of_range_and_off_step_values() {
        let mut settings = Settings::default();
        assert!(settings.set_hold_delay_ms(200));
        assert!(settings.set_hold_delay_ms(1000));
        assert!(!settings.set_hold_delay_ms(199));
        assert!(!settings.set_hold_delay_ms(225));
        assert!(!settings.set_hold_delay_ms(1050));
        assert!(settings.set_overlay_scale_percent(75));
        assert!(settings.set_overlay_scale_percent(125));
        assert!(!settings.set_overlay_scale_percent(80 - 1));
        assert!(!settings.set_overlay_scale_percent(101));
        assert!(settings.set_limit(LimitKind::RetentionDays, 1));
        assert!(settings.set_limit(LimitKind::RetentionDays, 365));
        assert!(!settings.set_limit(LimitKind::RetentionDays, 0));
        assert!(!settings.set_limit(LimitKind::RetentionDays, 366));
        assert!(settings.set_limit(LimitKind::MaxEntries, 50));
        assert!(settings.set_limit(LimitKind::MaxEntries, 2000));
        assert!(!settings.set_limit(LimitKind::MaxEntries, 75));
        assert!(!settings.set_limit(LimitKind::MaxEntries, 2050));
        assert!(settings.set_limit(LimitKind::MaxHistoryMib, 50));
        assert!(!settings.set_limit(LimitKind::MaxHistoryMib, 0));
        assert!(!settings.set_limit(LimitKind::MaxHistoryMib, 51));
        assert_eq!(
            settings.clipboard_rules().max_history_bytes,
            50 * 1024 * 1024
        );
    }

    #[test]
    fn hotkey_validation_requires_a_supported_chord_and_rejects_duplicates() {
        let mut settings = Settings::default();
        assert_eq!(
            settings.set_hotkey(HotkeyAction::Pause, &chord(&["F9"])),
            Err(HotkeyError::MissingModifier)
        );
        assert_eq!(
            settings.set_hotkey(HotkeyAction::Pause, &chord(&["Ctrl"])),
            Err(HotkeyError::Invalid)
        );
        assert_eq!(
            settings.set_hotkey(HotkeyAction::Pause, &chord(&["Ctrl", "Win", "K"])),
            Err(HotkeyError::UnsupportedKey)
        );
        assert_eq!(
            settings.set_hotkey(HotkeyAction::Pause, &chord(&["Ctrl", "?"])),
            Err(HotkeyError::UnsupportedKey)
        );
        assert_eq!(
            settings.set_hotkey(HotkeyAction::Pause, &chord(&["Ctrl", "Shift", "V"])),
            Err(HotkeyError::Conflict(HotkeyAction::History))
        );
        assert_eq!(
            settings.hotkey(HotkeyAction::Pause),
            chord(&["Ctrl", "Shift", "F12"])
        );
        assert_eq!(
            settings.set_hotkey(HotkeyAction::Pause, &chord(&["Alt", "Ctrl", "K"])),
            Ok(())
        );
        assert_eq!(
            settings.hotkey(HotkeyAction::Pause),
            chord(&["Ctrl", "Alt", "K"])
        );
    }

    #[test]
    fn buddybar_settings_load_defaults_and_validate_its_hotkey() {
        let mut settings = Settings::load(&preferences(&[
            (BUDDYBAR_ENABLED_KEY, "false"),
            (BUDDYBAR_MODE_KEY, "compact"),
            (BUDDYBAR_SEARCH_CONTENT_KEY, "false"),
            (BUDDYBAR_SEARCH_APPS_KEY, "true"),
            (BUDDYBAR_CLOSE_AFTER_EXECUTION_KEY, "false"),
        ]));
        assert!(!settings.buddybar_enabled());
        assert_eq!(settings.buddybar_mode(), BuddybarMode::Compact);
        assert!(!settings.buddybar_search_content());
        assert!(settings.buddybar_search_apps());
        assert!(!settings.buddybar_close_after_execution());

        assert_eq!(
            settings.set_hotkey(HotkeyAction::Buddybar, &chord(&["\\", "Ctrl"])),
            Ok(())
        );
        assert_eq!(
            settings.hotkey(HotkeyAction::Buddybar),
            chord(&["Ctrl", "\\"])
        );
        assert_eq!(
            settings.set_hotkey(HotkeyAction::Buddybar, &chord(&["Ctrl", "Shift", "V"])),
            Err(HotkeyError::Conflict(HotkeyAction::History))
        );
    }

    #[test]
    fn shell_prefixes_fall_back_to_defaults_for_invalid_or_colliding_preferences() {
        let values = HashMap::from([
            (
                PrefixSlot::ShellInline.preference_key().into(),
                "due parole".into(),
            ),
            (
                PrefixSlot::ShellTerminal.preference_key().into(),
                ".term".into(),
            ),
        ]);
        let prefixes = Settings::load(&values).buddybar_shell_prefixes;
        assert_eq!(prefixes.get(ShellRoute::Inline), ">");
        assert_eq!(
            prefixes.request(".TERM dir"),
            Some((ShellRoute::Terminal, Some("dir")))
        );
        assert_eq!(
            prefixes.request(".term"),
            Some((ShellRoute::Terminal, None))
        );
        assert_eq!(prefixes.request(".termdir"), None);

        let values = HashMap::from([
            (
                PrefixSlot::ShellInline.preference_key().into(),
                ".term".into(),
            ),
            (
                PrefixSlot::ShellTerminal.preference_key().into(),
                ".TERM".into(),
            ),
        ]);
        let prefixes = Settings::load(&values).buddybar_shell_prefixes;
        assert_eq!(prefixes.get(ShellRoute::Inline), ">");
        assert_eq!(prefixes.get(ShellRoute::Terminal), ".shell");
    }

    #[test]
    fn script_settings_are_independent_and_prefixes_do_not_collide() {
        let mut settings = Settings::default();
        assert!(!settings.buddybar_scripts_enabled);
        assert_eq!(settings.buddybar_script_prefix, ".exec");
        assert_eq!(
            settings.set_prefix(PrefixSlot::Script, ".SHELL"),
            Err(ShellPrefixError::Duplicate)
        );
        assert_eq!(
            settings.set_prefix(PrefixSlot::Script, "two words"),
            Err(ShellPrefixError::Invalid)
        );
        settings.set_prefix(PrefixSlot::Script, ".run").unwrap();
        let values = preferences(&[
            (BUDDYBAR_SCRIPTS_ENABLED_KEY, "true"),
            (BUDDYBAR_SCRIPT_PREFIX_KEY, ".run"),
            (BUDDYBAR_SHELL_TERMINAL_PREFIX_KEY, ".terminal"),
        ]);
        let loaded = Settings::load(&values);
        assert!(loaded.buddybar_scripts_enabled);
        assert_eq!(loaded.buddybar_script_prefix, ".run");
        assert_eq!(
            loaded.buddybar_shell_prefixes.get(ShellRoute::Terminal),
            ".terminal"
        );

        let collision = Settings::load(&preferences(&[(BUDDYBAR_SCRIPT_PREFIX_KEY, ".SHELL")]));
        assert_eq!(collision.buddybar_script_prefix, ".exec");
    }

    #[test]
    fn ai_settings_persist_and_prefixes_do_not_collide() {
        use crate::ai::AiProvider;
        let mut settings = Settings::default();
        assert!(!settings.buddybar_ai_enabled);
        assert_eq!(settings.buddybar_ai_prefix, ".ask");
        assert_eq!(settings.buddybar_ai_provider, AiProvider::OpenAi);
        assert_eq!(settings.buddybar_ai_model, "gpt-4o-mini");
        assert_eq!(settings.ai_opencode_model, "deepseek-v4.1-flash");
        assert_eq!(settings.ai_claude_model, "claude-sonnet-5-6");
        assert_eq!(settings.ai_gemini_model, "gemini-3.8-flash");
        assert_eq!(
            settings.set_prefix(PrefixSlot::Ai, ".EXEC"),
            Err(ShellPrefixError::Duplicate)
        );
        assert_eq!(
            settings.set_prefix(PrefixSlot::Ai, ".SHELL"),
            Err(ShellPrefixError::Duplicate)
        );
        assert_eq!(
            settings.set_prefix(PrefixSlot::Ai, ">"),
            Err(ShellPrefixError::Duplicate)
        );
        assert_eq!(
            settings.set_prefix(PrefixSlot::Ai, "due parole"),
            Err(ShellPrefixError::Invalid)
        );
        assert_eq!(
            settings.set_prefix(PrefixSlot::Script, ".ASK"),
            Err(ShellPrefixError::Duplicate)
        );
        settings.set_prefix(PrefixSlot::Ai, ".chiedi").unwrap();

        let loaded = Settings::load(&preferences(&[
            (BUDDYBAR_AI_ENABLED_KEY, "true"),
            (BUDDYBAR_AI_PREFIX_KEY, ".chiedi"),
            (AI_PROVIDER_KEY, "opencode_go"),
            (BUDDYBAR_AI_MODEL_KEY, "gpt-test"),
            (AI_OPENCODE_MODEL_KEY, "kimi-k3"),
            (AI_CLAUDE_MODEL_KEY, "claude-haiku-5-5"),
            (AI_GEMINI_MODEL_KEY, "gemini-3.6-flash"),
        ]));
        assert!(loaded.buddybar_ai_enabled);
        assert_eq!(loaded.buddybar_ai_prefix, ".chiedi");
        assert_eq!(loaded.buddybar_ai_provider, AiProvider::OpenCodeGo);
        assert_eq!(loaded.buddybar_ai_model, "gpt-test");
        assert_eq!(loaded.ai_opencode_model, "kimi-k3");
        assert_eq!(loaded.ai_claude_model, "claude-haiku-5-5");
        assert_eq!(loaded.ai_gemini_model, "gemini-3.6-flash");

        let collision = Settings::load(&preferences(&[(BUDDYBAR_AI_PREFIX_KEY, ".SHELL")]));
        assert_eq!(collision.buddybar_ai_prefix, ".ask");
        let triple_collision = Settings::load(&preferences(&[
            (BUDDYBAR_SHELL_TERMINAL_PREFIX_KEY, ".ask"),
            (BUDDYBAR_AI_PREFIX_KEY, ".ask"),
        ]));
        assert_eq!(
            triple_collision
                .buddybar_shell_prefixes
                .get(ShellRoute::Inline),
            ">"
        );
        assert_eq!(
            triple_collision
                .buddybar_shell_prefixes
                .get(ShellRoute::Terminal),
            ".shell"
        );
        assert_eq!(triple_collision.buddybar_script_prefix, ".exec");
        assert_eq!(triple_collision.buddybar_ai_prefix, ".ask");

        let invalid_model = Settings::load(&preferences(&[
            (BUDDYBAR_AI_MODEL_KEY, "due parole"),
            (AI_OPENCODE_MODEL_KEY, "due parole"),
            (AI_CLAUDE_MODEL_KEY, "due parole"),
            (AI_GEMINI_MODEL_KEY, "due parole"),
            (AI_PROVIDER_KEY, "unknown"),
        ]));
        assert_eq!(invalid_model.buddybar_ai_model, "gpt-4o-mini");
        assert_eq!(invalid_model.ai_opencode_model, "deepseek-v4.1-flash");
        assert_eq!(invalid_model.ai_claude_model, "claude-sonnet-5-6");
        assert_eq!(invalid_model.ai_gemini_model, "gemini-3.8-flash");
        assert_eq!(invalid_model.buddybar_ai_provider, AiProvider::OpenAi);
    }

    #[test]
    fn shared_prefix_matrix_rejects_every_duplicate_and_invalid_value() {
        let defaults = PrefixSlot::ALL.map(|slot| slot.default_prefix());
        assert_eq!(
            defaults,
            [
                ">", ".shell", ".exec", ".ask", ".search", "?", ".find", ".kill", ".ha"
            ]
        );
        for slot in PrefixSlot::ALL {
            let mut same = Settings::default();
            assert_eq!(same.set_prefix(slot, slot.default_prefix()), Ok(()));
            for other in PrefixSlot::ALL {
                if other == slot {
                    continue;
                }
                let mut settings = Settings::default();
                let duplicate = settings.prefix(slot).to_owned();
                assert_eq!(
                    settings.set_prefix(other, &duplicate),
                    Err(ShellPrefixError::Duplicate)
                );
                assert_eq!(
                    settings.set_prefix(other, &duplicate.to_uppercase()),
                    Err(ShellPrefixError::Duplicate)
                );
                assert_eq!(settings.prefix(other), other.default_prefix());
            }
            for invalid in ["", "due parole", ":", ":x", "a\tb", "a\u{feff}b"] {
                let mut settings = Settings::default();
                assert_eq!(
                    settings.set_prefix(slot, invalid),
                    Err(ShellPrefixError::Invalid)
                );
            }
        }
    }

    #[test]
    fn web_search_settings_persist_and_loaded_collisions_use_the_shared_matrix() {
        use crate::search::SearchEngine;
        let defaults = Settings::default();
        assert!(!defaults.buddybar_web_search_enabled);
        assert_eq!(
            defaults.buddybar_web_search_engine,
            SearchEngine::DuckDuckGo
        );
        assert_eq!(defaults.buddybar_web_search_prefix, ".search");
        assert_eq!(defaults.buddybar_web_search_quick_prefix, "?");

        let loaded = Settings::load(&preferences(&[
            (BUDDYBAR_WEB_SEARCH_ENABLED_KEY, "true"),
            (BUDDYBAR_WEB_SEARCH_ENGINE_KEY, "google"),
            (BUDDYBAR_WEB_SEARCH_PREFIX_KEY, ".cerca"),
            (BUDDYBAR_WEB_SEARCH_QUICK_PREFIX_KEY, "!c"),
        ]));
        assert!(loaded.buddybar_web_search_enabled);
        assert_eq!(loaded.buddybar_web_search_engine, SearchEngine::Google);
        assert_eq!(loaded.buddybar_web_search_prefix, ".cerca");
        assert_eq!(loaded.buddybar_web_search_quick_prefix, "!c");

        let invalid_engine =
            Settings::load(&preferences(&[(BUDDYBAR_WEB_SEARCH_ENGINE_KEY, "bing")]));
        assert_eq!(
            invalid_engine.buddybar_web_search_engine,
            SearchEngine::DuckDuckGo
        );

        let search_collision =
            Settings::load(&preferences(&[(BUDDYBAR_WEB_SEARCH_PREFIX_KEY, ".ASK")]));
        assert_eq!(search_collision.buddybar_web_search_prefix, ".search");
        assert_eq!(search_collision.buddybar_ai_prefix, ".ask");

        let quick_collision = Settings::load(&preferences(&[(
            BUDDYBAR_WEB_SEARCH_QUICK_PREFIX_KEY,
            ".exec",
        )]));
        assert_eq!(quick_collision.buddybar_web_search_quick_prefix, "?");
        assert_eq!(quick_collision.buddybar_script_prefix, ".exec");

        let conflicting_script = Settings::load(&preferences(&[
            (BUDDYBAR_SCRIPT_PREFIX_KEY, "?"),
            (BUDDYBAR_WEB_SEARCH_PREFIX_KEY, ".cerca"),
        ]));
        assert_eq!(conflicting_script.buddybar_script_prefix, ".exec");
        assert_eq!(conflicting_script.buddybar_web_search_prefix, ".cerca");
        assert_eq!(conflicting_script.buddybar_web_search_quick_prefix, "?");

        let full_reset = Settings::load(&preferences(&[
            (PrefixSlot::ShellTerminal.preference_key(), ".ask"),
            (BUDDYBAR_AI_PREFIX_KEY, ".exec"),
        ]));
        assert_eq!(
            full_reset.buddybar_shell_prefixes.get(ShellRoute::Inline),
            ">"
        );
        assert_eq!(
            full_reset.buddybar_shell_prefixes.get(ShellRoute::Terminal),
            ".shell"
        );
        assert_eq!(full_reset.buddybar_script_prefix, ".exec");
        assert_eq!(full_reset.buddybar_ai_prefix, ".ask");
        assert_eq!(full_reset.buddybar_web_search_prefix, ".search");
        assert_eq!(full_reset.buddybar_web_search_quick_prefix, "?");
    }

    #[test]
    fn home_assistant_settings_load_validated_urls_and_recent_entities() {
        let defaults = Settings::default();
        assert!(!defaults.buddybar_ha_enabled);
        assert_eq!(defaults.buddybar_ha_prefix, ".ha");
        assert!(defaults.buddybar_ha_url_internal.is_empty());
        assert!(defaults.buddybar_ha_url_external.is_empty());
        assert!(defaults.buddybar_ha_recent.is_empty());
        assert!(!defaults.buddybar_ha_keep_open);

        let loaded = Settings::load(&preferences(&[
            (BUDDYBAR_HA_ENABLED_KEY, "true"),
            (BUDDYBAR_HA_PREFIX_KEY, ".casa"),
            (BUDDYBAR_HA_URL_INTERNAL_KEY, "http://192.168.1.20:8123/"),
            (BUDDYBAR_HA_URL_EXTERNAL_KEY, "https://casa.example.it"),
            (BUDDYBAR_HA_KEEP_OPEN_KEY, "true"),
            (
                BUDDYBAR_HA_RECENT_KEY,
                r#"["light.lume","light.lume","bad","sensor.temp"]"#,
            ),
        ]));
        assert!(loaded.buddybar_ha_enabled);
        assert!(loaded.buddybar_ha_keep_open);
        assert_eq!(loaded.buddybar_ha_prefix, ".casa");
        assert_eq!(loaded.buddybar_ha_url_internal, "http://192.168.1.20:8123");
        assert_eq!(loaded.buddybar_ha_url_external, "https://casa.example.it");
        assert_eq!(loaded.buddybar_ha_recent, ["light.lume", "sensor.temp"]);

        let invalid = Settings::load(&preferences(&[
            (BUDDYBAR_HA_URL_INTERNAL_KEY, "not a url"),
            (BUDDYBAR_HA_URL_EXTERNAL_KEY, "ftp://example.org"),
            (BUDDYBAR_HA_PREFIX_KEY, ".ask"),
        ]));
        assert!(invalid.buddybar_ha_url_internal.is_empty());
        assert!(invalid.buddybar_ha_url_external.is_empty());
        assert_eq!(invalid.buddybar_ha_prefix, ".ha");

        let mut settings = Settings::default();
        assert_eq!(
            settings.set_prefix(PrefixSlot::Ha, ".EXEC"),
            Err(ShellPrefixError::Duplicate)
        );
        settings.set_prefix(PrefixSlot::Ha, ".casa").unwrap();
        assert_eq!(settings.prefix(PrefixSlot::FileSearch), ".find");
    }

    #[test]
    fn expansion_formats_ignore_invalid_stored_values() {
        let defaults = Settings::load(&HashMap::new());
        assert_eq!(defaults.expansion_date_format, "short");
        assert_eq!(defaults.expansion_time_format, "24");
        assert!(defaults.expansion_enabled);
        let loaded = Settings::load(&preferences(&[
            (EXPANSION_DATE_FORMAT_KEY, "iso"),
            (EXPANSION_TIME_FORMAT_KEY, "12"),
            (EXPANSION_ENABLED_KEY, "false"),
        ]));
        assert_eq!(loaded.expansion_date_format, "iso");
        assert_eq!(loaded.expansion_time_format, "12");
        assert!(!loaded.expansion_enabled);
        let invalid = Settings::load(&preferences(&[
            (EXPANSION_DATE_FORMAT_KEY, "%Y"),
            (EXPANSION_TIME_FORMAT_KEY, "bad"),
        ]));
        assert_eq!(invalid.expansion_date_format, "short");
        assert_eq!(invalid.expansion_time_format, "24");
    }

    #[test]
    fn exclusion_lists_default_empty_and_normalize_valid_entries() {
        let defaults = Settings::default();
        assert!(defaults.shortcut_exclusions().names().is_empty());
        assert!(defaults.clipboard_exclusions().names().is_empty());

        let loaded = Settings::load(&preferences(&[
            (
                SHORTCUT_EXCLUSIONS_KEY,
                r#"["Registrazione-Demo.EXE","banca.exe","banca.exe","C:\\bad\\app.exe"]"#,
            ),
            (CLIPBOARD_EXCLUSIONS_KEY, "not-json"),
        ]));
        assert_eq!(
            loaded.shortcut_exclusions().names(),
            ["registrazione-demo.exe", "banca.exe"]
        );
        assert!(loaded.clipboard_exclusions().names().is_empty());
    }

    #[test]
    fn exclusions_validate_names_remove_and_match_basenames_case_insensitively() {
        let mut apps = ExcludedApps::default();
        assert_eq!(apps.add(" "), Err(ExclusionError::Empty));
        assert_eq!(apps.add(".exe"), Err(ExclusionError::Empty));
        assert_eq!(apps.add(r"C:\Apps\app.exe"), Err(ExclusionError::Path));
        assert_eq!(apps.add("app"), Err(ExclusionError::Extension));
        assert_eq!(apps.add("wor\nst.exe"), Err(ExclusionError::Invalid));
        assert_eq!(
            apps.add(&format!("{}.exe", "a".repeat(252))),
            Err(ExclusionError::TooLong)
        );
        assert_eq!(apps.add("MyApp.EXE"), Ok(()));
        assert_eq!(apps.add("myapp.exe"), Err(ExclusionError::Duplicate));
        assert_eq!(apps.names(), ["myapp.exe"]);
        assert_eq!(apps.to_json(), r#"["myapp.exe"]"#);

        assert!(apps.contains_executable(Some(r"C:\Program Files\My App\MYAPP.exe")));
        assert!(apps.contains_executable(Some("myapp.exe")));
        assert!(!apps.contains_executable(Some(r"C:\Other\myapp-helper.exe")));
        assert!(!apps.contains_executable(None));
        assert!(apps.remove(0));
        assert!(!apps.remove(0));
        assert!(apps.names().is_empty());
    }

    #[test]
    fn theme_loads_stores_and_resolves_system_light_and_dark() {
        assert_eq!(
            Settings::load(&preferences(&[(THEME_KEY, "light")])).theme(),
            ThemeMode::Light
        );
        assert_eq!(
            Settings::load(&preferences(&[(THEME_KEY, "dark")])).theme(),
            ThemeMode::Dark
        );
        assert_eq!(
            Settings::load(&preferences(&[(THEME_KEY, "system")])).theme(),
            ThemeMode::System
        );
        assert_eq!(
            Settings::load(&preferences(&[(THEME_KEY, "bogus")])).theme(),
            ThemeMode::System
        );
        assert_eq!(Settings::default().theme(), ThemeMode::System);
        assert_eq!(ThemeMode::from_index(0), Some(ThemeMode::System));
        assert_eq!(ThemeMode::from_index(1), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::from_index(2), Some(ThemeMode::Dark));
        assert_eq!(ThemeMode::from_index(3), None);
        assert_eq!(ThemeMode::System.index(), 0);
        assert_eq!(ThemeMode::Light.index(), 1);
        assert_eq!(ThemeMode::Dark.index(), 2);
        assert!(!ThemeMode::System.resolves_dark(false));
        assert!(ThemeMode::System.resolves_dark(true));
        assert!(!ThemeMode::Light.resolves_dark(true));
        assert!(ThemeMode::Dark.resolves_dark(false));
    }

    #[test]
    fn portable_preferences_exclude_secrets_and_include_ui_and_hotkeys() {
        assert!(is_portable_preference(ACCENT_KEY));
        assert!(is_portable_preference(PAUSE_HOTKEY_KEY));
        assert!(!is_portable_preference(HA_TOKEN_KEY));
        assert!(!is_portable_preference(AI_OPENAI_API_KEY_KEY));
        assert!(!is_portable_preference(AI_OPENCODE_SESSION_KEY));
    }

    #[test]
    fn accent_loads_stores_and_falls_back_to_system() {
        assert_eq!(
            Settings::load(&preferences(&[(ACCENT_KEY, "orange")])).accent(),
            AccentColor::Orange
        );
        assert_eq!(
            Settings::load(&preferences(&[(ACCENT_KEY, "bogus")])).accent(),
            AccentColor::System
        );
        assert_eq!(Settings::default().accent(), AccentColor::System);
        for index in 0..=6 {
            let accent = AccentColor::from_index(index).expect("valid accent index");
            assert_eq!(accent.index(), index);
            assert_eq!(AccentColor::from_stored(accent.as_str()), Some(accent));
            assert_eq!(accent.rgb().is_some(), index != 0);
        }
        assert_eq!(AccentColor::from_index(7), None);
    }

    #[test]
    fn animations_load_store_and_resolve_explicit_and_windows_modes() {
        assert_eq!(
            Settings::load(&preferences(&[(ANIMATIONS_KEY, "off")])).animations(),
            AnimationMode::Off
        );
        assert_eq!(
            Settings::load(&preferences(&[(ANIMATIONS_KEY, "on")])).animations(),
            AnimationMode::On
        );
        assert_eq!(
            Settings::load(&preferences(&[(ANIMATIONS_KEY, "system")])).animations(),
            AnimationMode::System
        );
        assert_eq!(
            Settings::load(&preferences(&[(ANIMATIONS_KEY, "invalid")])).animations(),
            AnimationMode::System
        );
        assert_eq!(AnimationMode::from_index(0), Some(AnimationMode::On));
        assert_eq!(AnimationMode::from_index(1), Some(AnimationMode::Off));
        assert_eq!(AnimationMode::from_index(2), Some(AnimationMode::System));
        assert_eq!(AnimationMode::from_index(3), None);
        assert_eq!(AnimationMode::On.index(), 0);
        assert_eq!(AnimationMode::Off.index(), 1);
        assert_eq!(AnimationMode::System.index(), 2);
        assert_eq!(AnimationMode::On.as_str(), "on");
        assert_eq!(AnimationMode::Off.as_str(), "off");
        assert_eq!(AnimationMode::System.as_str(), "system");
        assert!(AnimationMode::On.enabled(false));
        assert!(!AnimationMode::Off.enabled(true));
        assert!(AnimationMode::System.enabled(true));
        assert!(!AnimationMode::System.enabled(false));
    }

    #[test]
    fn language_loads_stores_and_resolves_auto_modes() {
        assert_eq!(
            Settings::load(&preferences(&[(LANGUAGE_KEY, "en")])).language(),
            LanguageMode::English
        );
        assert_eq!(
            Settings::load(&preferences(&[(LANGUAGE_KEY, "it")])).language(),
            LanguageMode::Italian
        );
        assert_eq!(
            Settings::load(&preferences(&[(LANGUAGE_KEY, "bogus")])).language(),
            LanguageMode::Auto
        );
        assert_eq!(Settings::default().language(), LanguageMode::Auto);
        assert_eq!(LanguageMode::from_index(2), Some(LanguageMode::English));
        assert_eq!(LanguageMode::from_index(3), None);
        assert_eq!(LanguageMode::English.as_str(), "en");
        assert_eq!(LanguageMode::Auto.resolve(true), crate::lang::Lang::English);
        assert_eq!(
            LanguageMode::Auto.resolve(false),
            crate::lang::Lang::Italian
        );
        assert_eq!(
            LanguageMode::Italian.resolve(true),
            crate::lang::Lang::Italian
        );
        let mut settings = Settings::default();
        settings.set_language(LanguageMode::English);
        assert_eq!(settings.language(), LanguageMode::English);
    }

    #[test]
    fn image_capture_preference_defaults_on_and_parses_booleans() {
        assert!(Settings::load(&preferences(&[])).capture_images());
        assert!(!Settings::load(&preferences(&[(CAPTURE_IMAGES_KEY, "false")])).capture_images());
        assert!(Settings::load(&preferences(&[(CAPTURE_IMAGES_KEY, "true")])).capture_images());
        assert!(Settings::load(&preferences(&[(CAPTURE_IMAGES_KEY, "yes")])).capture_images());
        let mut settings = Settings::default();
        settings.set_capture_images(false);
        settings.set_animations(AnimationMode::Off);
        assert!(!settings.capture_images());
        assert_eq!(settings.animations(), AnimationMode::Off);
    }

    #[test]
    fn automatic_update_check_defaults_off_and_parses_booleans() {
        assert!(!Settings::default().auto_update_check());
        assert!(!Settings::load(&preferences(&[])).auto_update_check());
        assert!(
            !Settings::load(&preferences(&[(AUTO_UPDATE_CHECK_KEY, "false")])).auto_update_check()
        );
        assert!(
            Settings::load(&preferences(&[(AUTO_UPDATE_CHECK_KEY, "true")])).auto_update_check()
        );

        let mut settings = Settings::default();
        settings.set_auto_update_check(true);
        assert!(settings.auto_update_check());
    }

    #[test]
    fn file_search_settings_defaults_and_round_trip() {
        use crate::fs_search::SearchBackend;
        let defaults = Settings::default();
        assert!(defaults.buddybar_file_search_enabled);
        assert_eq!(defaults.buddybar_file_search_backend, SearchBackend::Live);
        assert_eq!(defaults.buddybar_file_search_prefix, ".find");
        assert_eq!(defaults.file_search_roots.paths().len(), 3);

        let values = preferences(&[
            (BUDDYBAR_FILE_SEARCH_ENABLED_KEY, "false"),
            (BUDDYBAR_FILE_SEARCH_BACKEND_KEY, "everything"),
            (BUDDYBAR_FILE_SEARCH_PREFIX_KEY, ".cerca"),
            (
                FILE_SEARCH_ROOTS_KEY,
                r#"["D:\\work","D:\\work\\sub","other"]"#,
            ),
        ]);
        let loaded = Settings::load(&values);
        assert!(!loaded.buddybar_file_search_enabled);
        assert_eq!(
            loaded.buddybar_file_search_backend,
            SearchBackend::Everything
        );
        assert_eq!(loaded.buddybar_file_search_prefix, ".cerca");
        assert_eq!(
            loaded.file_search_roots.paths(),
            ["D:\\work".to_owned(), "other".to_owned()]
        );

        let invalid = Settings::load(&preferences(&[
            (BUDDYBAR_FILE_SEARCH_BACKEND_KEY, "unknown"),
            (BUDDYBAR_FILE_SEARCH_PREFIX_KEY, ".ask"),
            (FILE_SEARCH_ROOTS_KEY, "not json"),
        ]));
        assert_eq!(invalid.buddybar_file_search_backend, SearchBackend::Live);
        assert_eq!(invalid.buddybar_file_search_prefix, ".find");
        assert_eq!(invalid.file_search_roots.paths().len(), 3);
    }

    #[test]
    fn kill_settings_default_off_and_load_custom_prefix() {
        let defaults = Settings::default();
        assert!(!defaults.buddybar_kill_enabled);
        assert_eq!(defaults.buddybar_kill_prefix, ".kill");

        let loaded = Settings::load(&preferences(&[
            (BUDDYBAR_KILL_ENABLED_KEY, "true"),
            (BUDDYBAR_KILL_PREFIX_KEY, ".term"),
        ]));
        assert!(loaded.buddybar_kill_enabled);
        assert_eq!(loaded.buddybar_kill_prefix, ".term");

        let invalid = Settings::load(&preferences(&[
            (BUDDYBAR_KILL_PREFIX_KEY, ".ask"),
            (BUDDYBAR_HA_PREFIX_KEY, ".kill"),
        ]));
        assert_eq!(invalid.buddybar_kill_prefix, ".kill");
        assert_eq!(invalid.buddybar_ha_prefix, ".ha");
    }

    #[test]
    fn file_search_roots_add_collapse_and_remove_paths() {
        let base = std::env::temp_dir().join(format!("shortcutbuddy-roots-{}", std::process::id()));
        let parent = base.join("parent");
        let child = parent.join("child");
        let sibling = base.join("sibling");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&child).unwrap();
        std::fs::create_dir_all(&sibling).unwrap();

        let stored = serde_json::json!([child.to_string_lossy(), sibling.to_string_lossy()]);
        let mut roots = FileSearchRoots::from_json(Some(&stored.to_string()));
        assert_eq!(roots.paths().len(), 2);
        assert_eq!(roots.add(&parent.to_string_lossy()), Ok(()));
        assert_eq!(
            roots.paths(),
            [
                sibling.to_string_lossy().into_owned(),
                parent.to_string_lossy().into_owned()
            ]
        );
        assert_eq!(
            roots.add(&child.to_string_lossy()),
            Err(RootError::Duplicate)
        );
        assert_eq!(
            roots.add(&base.join("missing").to_string_lossy()),
            Err(RootError::Missing)
        );
        assert_eq!(roots.add("   "), Err(RootError::Invalid));
        assert!(roots.remove(1));
        assert!(!roots.remove(5));
        assert_eq!(roots.paths(), [sibling.to_string_lossy().into_owned()]);

        let _ = std::fs::remove_dir_all(&base);
    }
}
