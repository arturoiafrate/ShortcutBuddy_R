#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Key {
    Control,
    Shift,
    Alt,
    Windows,
    Letter(u8),
    Digit(u8),
    Function(u8),
    Named(NamedKey),
    Symbol(char),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NamedKey {
    Backspace,
    Tab,
    Enter,
    Escape,
    Space,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Up,
    Right,
    Down,
    NumpadAdd,
    NumpadSubtract,
    NumpadDivide,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct KeyEvent {
    pub(crate) key: Key,
    pub(crate) pressed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Shortcut {
    pub(crate) label: &'static str,
    keys: &'static [Key],
}

impl Shortcut {
    pub(crate) fn events(self) -> Vec<KeyEvent> {
        key_events(self.keys)
    }
}

fn key_events(keys: &[Key]) -> Vec<KeyEvent> {
    let mut events = Vec::with_capacity(keys.len() * 2);
    events.extend(
        keys.iter()
            .copied()
            .map(|key| KeyEvent { key, pressed: true }),
    );
    events.extend(keys.iter().rev().copied().map(|key| KeyEvent {
        key,
        pressed: false,
    }));
    events
}

pub(crate) fn catalog_key_events(json: &str) -> Result<Vec<KeyEvent>, String> {
    let tokens: Vec<String> =
        serde_json::from_str(json).map_err(|error| format!("invalid shortcut keys: {error}"))?;
    if tokens.is_empty() {
        return Err("shortcut has no keys".into());
    }
    let parsed = tokens
        .iter()
        .map(|token| catalog_key(token))
        .collect::<Result<Vec<_>, _>>()?;
    let keys = parsed
        .into_iter()
        .flat_map(expand_catalog_key)
        .collect::<Vec<_>>();
    Ok(key_events(&keys))
}

fn expand_catalog_key(key: Key) -> Vec<Key> {
    match key {
        Key::Symbol('+') => vec![Key::Shift, Key::Symbol('=')],
        key => vec![key],
    }
}

fn catalog_key(token: &str) -> Result<Key, String> {
    let key = match token {
        "Ctrl" | "Control" => Key::Control,
        "Shift" => Key::Shift,
        "Alt" => Key::Alt,
        "Win" | "Windows" => Key::Windows,
        "Backspace" => Key::Named(NamedKey::Backspace),
        "Tab" => Key::Named(NamedKey::Tab),
        "Enter" => Key::Named(NamedKey::Enter),
        "Esc" | "Escape" => Key::Named(NamedKey::Escape),
        "Space" => Key::Named(NamedKey::Space),
        "Del" | "Delete" => Key::Named(NamedKey::Delete),
        "Insert" => Key::Named(NamedKey::Insert),
        "Home" => Key::Named(NamedKey::Home),
        "End" => Key::Named(NamedKey::End),
        "PageUp" => Key::Named(NamedKey::PageUp),
        "PageDown" => Key::Named(NamedKey::PageDown),
        "Left" => Key::Named(NamedKey::Left),
        "Up" => Key::Named(NamedKey::Up),
        "Right" => Key::Named(NamedKey::Right),
        "Down" => Key::Named(NamedKey::Down),
        "NumpadAdd" => Key::Named(NamedKey::NumpadAdd),
        "NumpadSubtract" => Key::Named(NamedKey::NumpadSubtract),
        "NumpadDivide" => Key::Named(NamedKey::NumpadDivide),
        value if value.len() == 1 && value.as_bytes()[0].is_ascii_uppercase() => {
            Key::Letter(value.as_bytes()[0])
        }
        value if value.len() == 1 && value.as_bytes()[0].is_ascii_digit() => {
            Key::Digit(value.as_bytes()[0] - b'0')
        }
        value if value.starts_with('F') => match value[1..].parse::<u8>() {
            Ok(number @ 1..=24) => Key::Function(number),
            _ => return Err(format!("unsupported key in catalog: {token}")),
        },
        value if value.chars().count() == 1 => Key::Symbol(value.chars().next().unwrap()),
        _ => return Err(format!("unsupported key in catalog: {token}")),
    };
    Ok(key)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProfileId {
    Generic,
    Chrome,
    Notepad,
}

pub(crate) struct Profile {
    pub(crate) id: ProfileId,
    pub(crate) name: &'static str,
    executables: &'static [&'static str],
    pub(crate) shortcuts: &'static [Shortcut],
}

const CTRL_C: &[Key] = &[Key::Control, Key::Letter(b'C')];
const CTRL_X: &[Key] = &[Key::Control, Key::Letter(b'X')];
const CTRL_V: &[Key] = &[Key::Control, Key::Letter(b'V')];
const CTRL_Z: &[Key] = &[Key::Control, Key::Letter(b'Z')];
const CTRL_A: &[Key] = &[Key::Control, Key::Letter(b'A')];
const CTRL_T: &[Key] = &[Key::Control, Key::Letter(b'T')];
const CTRL_SHIFT_T: &[Key] = &[Key::Control, Key::Shift, Key::Letter(b'T')];
const CTRL_L: &[Key] = &[Key::Control, Key::Letter(b'L')];
const CTRL_F: &[Key] = &[Key::Control, Key::Letter(b'F')];
const CTRL_N: &[Key] = &[Key::Control, Key::Letter(b'N')];
const CTRL_O: &[Key] = &[Key::Control, Key::Letter(b'O')];
const CTRL_S: &[Key] = &[Key::Control, Key::Letter(b'S')];
const F5: &[Key] = &[Key::Function(5)];
const F11: &[Key] = &[Key::Function(11)];

const PASTE_SHORTCUT: Shortcut = Shortcut {
    label: "Ctrl+V — Incolla",
    keys: CTRL_V,
};

const GENERIC_SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        label: "Ctrl+C — Copia",
        keys: CTRL_C,
    },
    Shortcut {
        label: "Ctrl+X — Taglia",
        keys: CTRL_X,
    },
    PASTE_SHORTCUT,
    Shortcut {
        label: "Ctrl+Z — Annulla",
        keys: CTRL_Z,
    },
    Shortcut {
        label: "Ctrl+A — Seleziona tutto",
        keys: CTRL_A,
    },
];

const CHROME_SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        label: "Ctrl+T — Nuova scheda",
        keys: CTRL_T,
    },
    Shortcut {
        label: "Ctrl+Shift+T — Riapri scheda chiusa",
        keys: CTRL_SHIFT_T,
    },
    Shortcut {
        label: "Ctrl+L — Focus barra indirizzi",
        keys: CTRL_L,
    },
    Shortcut {
        label: "Ctrl+F — Trova nella pagina",
        keys: CTRL_F,
    },
    Shortcut {
        label: "F11 — Schermo intero",
        keys: F11,
    },
];

const NOTEPAD_SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        label: "Ctrl+N — Nuova finestra",
        keys: CTRL_N,
    },
    Shortcut {
        label: "Ctrl+O — Apri file",
        keys: CTRL_O,
    },
    Shortcut {
        label: "Ctrl+S — Salva",
        keys: CTRL_S,
    },
    Shortcut {
        label: "Ctrl+F — Trova",
        keys: CTRL_F,
    },
    Shortcut {
        label: "F5 — Inserisci data e ora",
        keys: F5,
    },
];

static PROFILES: [Profile; 3] = [
    Profile {
        id: ProfileId::Generic,
        name: "Scorciatoie comuni",
        executables: &[],
        shortcuts: GENERIC_SHORTCUTS,
    },
    Profile {
        id: ProfileId::Chrome,
        name: "Google Chrome",
        executables: &["chrome.exe"],
        shortcuts: CHROME_SHORTCUTS,
    },
    Profile {
        id: ProfileId::Notepad,
        name: "Notepad",
        executables: &["notepad.exe"],
        shortcuts: NOTEPAD_SHORTCUTS,
    },
];

pub(crate) fn profile(id: ProfileId) -> &'static Profile {
    PROFILES
        .iter()
        .find(|profile| profile.id == id)
        .unwrap_or(&PROFILES[0])
}

pub(crate) fn paste_events() -> Vec<KeyEvent> {
    PASTE_SHORTCUT.events()
}

pub(crate) fn profile_for_executable(executable: Option<&str>) -> &'static Profile {
    let Some(executable) = executable else {
        return profile(ProfileId::Generic);
    };
    let executable = executable.rsplit(['\\', '/']).next().unwrap_or(executable);
    PROFILES
        .iter()
        .skip(1)
        .find(|profile| {
            profile
                .executables
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(executable))
        })
        .unwrap_or_else(|| profile(ProfileId::Generic))
}

pub(crate) fn matching_indices(profile_id: ProfileId, query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    profile(profile_id)
        .shortcuts
        .iter()
        .enumerate()
        .filter_map(|(index, shortcut)| {
            crate::lang::t(shortcut.label)
                .to_lowercase()
                .contains(&query)
                .then_some(index)
        })
        .collect()
}

pub(crate) fn release_unbalanced(events: &[KeyEvent], accepted: usize) -> Vec<KeyEvent> {
    let mut pressed = Vec::new();
    for event in events.iter().take(accepted.min(events.len())) {
        if event.pressed {
            if !pressed.contains(&event.key) {
                pressed.push(event.key);
            }
        } else if let Some(index) = pressed.iter().position(|key| *key == event.key) {
            pressed.remove(index);
        }
    }
    pressed
        .into_iter()
        .rev()
        .map(|key| KeyEvent {
            key,
            pressed: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executable_matching_uses_case_insensitive_basename_and_generic_fallback() {
        assert_eq!(
            profile_for_executable(Some(r"C:\Program Files\Google\Chrome.EXE")).id,
            ProfileId::Chrome
        );
        assert_eq!(
            profile_for_executable(Some("NOTEPAD.exe")).id,
            ProfileId::Notepad
        );
        assert_eq!(
            profile_for_executable(Some("unknown.exe")).id,
            ProfileId::Generic
        );
        assert_eq!(profile_for_executable(None).id, ProfileId::Generic);
    }

    #[test]
    fn each_profile_has_entries_and_chrome_reopen_uses_expected_key_sequence() {
        for id in [ProfileId::Generic, ProfileId::Chrome, ProfileId::Notepad] {
            assert!(!profile(id).shortcuts.is_empty());
        }
        assert_eq!(
            profile(ProfileId::Chrome).shortcuts[1].events(),
            [
                KeyEvent {
                    key: Key::Control,
                    pressed: true
                },
                KeyEvent {
                    key: Key::Shift,
                    pressed: true
                },
                KeyEvent {
                    key: Key::Letter(b'T'),
                    pressed: true
                },
                KeyEvent {
                    key: Key::Letter(b'T'),
                    pressed: false
                },
                KeyEvent {
                    key: Key::Shift,
                    pressed: false
                },
                KeyEvent {
                    key: Key::Control,
                    pressed: false
                }
            ]
        );
        assert_eq!(
            paste_events(),
            profile(ProfileId::Generic).shortcuts[2].events()
        );
    }

    #[test]
    fn catalog_key_json_is_converted_to_key_events_and_rejects_non_keyboard_items() {
        assert_eq!(
            catalog_key_events(r#"["Ctrl","Shift","T"]"#).unwrap(),
            profile(ProfileId::Chrome).shortcuts[1].events()
        );
        assert!(catalog_key_events(r#"["Ctrl","MouseWheel"]"#).is_err());
        assert!(catalog_key_events("not JSON").is_err());
    }

    #[test]
    fn search_is_case_insensitive_scoped_to_profile_and_handles_empty_or_missing_queries() {
        assert_eq!(matching_indices(ProfileId::Generic, "COPIA"), vec![0]);
        assert_eq!(matching_indices(ProfileId::Chrome, "scheda"), vec![0, 1]);
        assert_eq!(
            matching_indices(ProfileId::Chrome, "notepad"),
            Vec::<usize>::new()
        );
        assert_eq!(
            matching_indices(ProfileId::Generic, ""),
            (0..profile(ProfileId::Generic).shortcuts.len()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn partial_send_cleanup_releases_only_keys_still_down() {
        let events = profile(ProfileId::Chrome).shortcuts[1].events();
        assert_eq!(
            release_unbalanced(&events, 3),
            [
                KeyEvent {
                    key: Key::Letter(b'T'),
                    pressed: false
                },
                KeyEvent {
                    key: Key::Shift,
                    pressed: false
                },
                KeyEvent {
                    key: Key::Control,
                    pressed: false
                }
            ]
        );
        assert!(release_unbalanced(&events, events.len()).is_empty());
    }
}
