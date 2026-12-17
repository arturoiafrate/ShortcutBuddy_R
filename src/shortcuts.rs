#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Key {
    Control,
    Shift,
    Alt,
    Windows,
    C,
    Escape,
    V,
    T,
    F11,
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
        let mut events = Vec::with_capacity(self.keys.len() * 2);
        events.extend(
            self.keys
                .iter()
                .copied()
                .map(|key| KeyEvent { key, pressed: true }),
        );
        events.extend(self.keys.iter().rev().copied().map(|key| KeyEvent {
            key,
            pressed: false,
        }));
        events
    }
}

const CTRL_C: &[Key] = &[Key::Control, Key::C];
const CTRL_SHIFT_ESCAPE: &[Key] = &[Key::Control, Key::Shift, Key::Escape];
const WIN_V: &[Key] = &[Key::Windows, Key::V];
const CTRL_ALT_T: &[Key] = &[Key::Control, Key::Alt, Key::T];
const F11: &[Key] = &[Key::F11];

pub(crate) const SHORTCUTS: [Shortcut; 5] = [
    Shortcut {
        label: "Ctrl+C — Copy",
        keys: CTRL_C,
    },
    Shortcut {
        label: "Ctrl+Shift+Esc — Task Manager",
        keys: CTRL_SHIFT_ESCAPE,
    },
    Shortcut {
        label: "Win+V — Clipboard history",
        keys: WIN_V,
    },
    Shortcut {
        label: "Ctrl+Alt+T — Terminal",
        keys: CTRL_ALT_T,
    },
    Shortcut {
        label: "F11 — Fullscreen",
        keys: F11,
    },
];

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
    fn shortcut_events_release_keys_in_reverse_order() {
        assert_eq!(
            SHORTCUTS[1].events(),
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
                    key: Key::Escape,
                    pressed: true
                },
                KeyEvent {
                    key: Key::Escape,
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
    }

    #[test]
    fn partial_send_cleanup_releases_only_keys_still_down() {
        let events = SHORTCUTS[1].events();
        assert_eq!(
            release_unbalanced(&events, 3),
            [
                KeyEvent {
                    key: Key::Escape,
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
