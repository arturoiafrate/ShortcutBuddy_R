use std::{cell::RefCell, rc::Rc};

use raw_window_handle::HasWindowHandle;
use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel};

thread_local! {
    static OVERLAY: RefCell<Option<slint::Weak<ShortcutOverlay>>> =
        const { RefCell::new(None) };
    static HISTORY: RefCell<Option<ClipboardHistory>> =
        const { RefCell::new(None) };
}

slint::slint! {
    #[edition = "1.19"]
    import { ScrollView } from "std-widgets.slint";

    export component ShortcutOverlay inherits Window {
        title: "ShortcutBuddy";
        no-frame: true;
        always-on-top: true;
        preferred-width: 460px;
        preferred-height: 320px;
        background: #202026;

        in-out property<int> current;
        in-out property<string> status;
        in property<[string]> entries;
        in property<string> query;
        in property<bool> searching;
        in property<bool> has-entries;

        VerticalLayout {
            padding: 12px;
            spacing: 6px;
            Text {
                text: "ShortcutBuddy — " + status;
                color: #8fb8ff;
                font-size: 12px;
            }
            Rectangle {
                visible: root.searching;
                height: 28px;
                background: #292932;
                Text {
                    x: 8px;
                    text: root.query == "" ? "Type to search…" : root.query;
                    color: #e8e8ee;
                    vertical-alignment: center;
                }
            }
            ScrollView {
                height: 170px;
                content-height: entries.length * 34px;
                content-y: min(0px, 136px - root.current * 34px);
                VerticalLayout {
                    height: entries.length * 34px;
                    for entry[idx] in entries: Rectangle {
                        height: 34px;
                        Rectangle {
                            x: 0;
                            y: 0;
                            width: 100%;
                            height: 100%;
                            background: idx == root.current ? #3d3d5c : transparent;
                        }
                        Text {
                            text: entry;
                            color: #e8e8ee;
                            vertical-alignment: center;
                        }
                    }
                }
            }
            Text {
                visible: root.searching && !root.has-entries;
                text: "No shortcuts found";
                color: #aaa;
                vertical-alignment: center;
            }
            Rectangle { height: 100%; }
            Text {
                text: root.searching
                    ? "↑/↓ select · Enter select · Esc clear/cancel"
                    : "Space search · ↑/↓ select · Enter select · Esc cancel";
                color: #777;
                font-size: 10px;
            }
        }
    }

    export component ClipboardHistory inherits Window {
        title: "ShortcutBuddy — Clipboard";
        no-frame: true;
        always-on-top: true;
        preferred-width: 520px;
        preferred-height: 420px;
        background: #202026;

        in property<int> current;
        in property<string> query;
        in property<bool> search-focused;
        in property<[string]> entries;

        VerticalLayout {
            padding: 14px;
            spacing: 8px;
            Text {
                text: "Clipboard history";
                color: #8fb8ff;
                font-size: 16px;
            }
            Rectangle {
                height: 30px;
                background: root.search-focused ? #3d3d5c : #292932;
                Text {
                    x: 8px;
                    text: root.query == "" ? "Type to search…" : root.query;
                    color: #e8e8ee;
                    vertical-alignment: center;
                }
            }
            for entry[idx] in entries: Rectangle {
                height: 42px;
                background: idx == root.current ? #3d3d5c : #292932;
                Text {
                    x: 8px;
                    text: entry;
                    color: #e8e8ee;
                    vertical-alignment: center;
                    overflow: elide;
                }
            }
            if entries.length == 0: Text {
                text: root.query == "" ? "Clipboard history is empty" : "No results";
                color: #aaa;
                vertical-alignment: center;
            }
            Rectangle { height: 100%; }
            Text {
                text: "F2 pin/unpin · ↑/↓ select · Enter restore · Del remove · Esc close";
                color: #777;
                font-size: 10px;
            }
        }
    }
}

pub(crate) struct Overlay(ShortcutOverlay);

impl Overlay {
    pub(crate) fn new() -> Result<Self, slint::PlatformError> {
        let component = ShortcutOverlay::new()?;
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

pub(crate) fn init_history() -> Result<(), slint::PlatformError> {
    let component = ClipboardHistory::new()?;
    HISTORY.with(|history| *history.borrow_mut() = Some(component));
    Ok(())
}

pub(crate) fn show_history() -> bool {
    HISTORY.with(|history| {
        history
            .borrow()
            .as_ref()
            .is_some_and(|component| component.window().show().is_ok())
    })
}

pub(crate) fn hide_history() {
    HISTORY.with(|history| {
        if let Some(component) = history.borrow().as_ref() {
            let _ = component.window().hide();
        }
    });
}

pub(crate) fn set_history(entries: &[String], query: &str, current: usize, search_focused: bool) {
    HISTORY.with(|history| {
        if let Some(component) = history.borrow().as_ref() {
            component.set_entries(ModelRc::from(Rc::new(VecModel::from(
                entries
                    .iter()
                    .map(Into::into)
                    .collect::<Vec<slint::SharedString>>(),
            ))));
            component.set_query(query.into());
            component.set_current(current as i32);
            component.set_search_focused(search_focused);
        }
    });
}

pub(crate) fn history_hwnd() -> Option<isize> {
    HISTORY.with(|history| history.borrow().as_ref().and_then(hwnd_for_history))
}

fn hwnd_for_history(component: &ClipboardHistory) -> Option<isize> {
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

pub(crate) fn set_entry_labels(labels: &[String]) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            component.set_entries(ModelRc::from(Rc::new(VecModel::from(
                labels
                    .iter()
                    .map(Into::into)
                    .collect::<Vec<slint::SharedString>>(),
            ))));
            component.set_has_entries(!labels.is_empty());
        }
    });
}

fn set_entries_on(
    component: &ShortcutOverlay,
    profile: &crate::shortcuts::Profile,
    indices: &[usize],
) {
    component.set_entries(ModelRc::from(Rc::new(VecModel::from(
        indices
            .iter()
            .filter_map(|index| profile.shortcuts.get(*index))
            .map(|shortcut| shortcut.label.into())
            .collect::<Vec<_>>(),
    ))));
    component.set_has_entries(!indices.is_empty());
}

pub(crate) fn set_search(query: &str, searching: bool) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            component.set_query(query.into());
            component.set_searching(searching);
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

pub(crate) fn set_position(x: f32, y: f32) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            component.window().set_position(LogicalPosition::new(x, y));
        }
    });
}

pub(crate) fn scale_factor() -> Option<f32> {
    OVERLAY.with(|overlay| {
        overlay
            .borrow()
            .as_ref()
            .and_then(slint::Weak::upgrade)
            .map(|component| component.window().scale_factor())
    })
}

pub(crate) fn selected_entry(profile: crate::shortcuts::ProfileId, index: usize) -> &'static str {
    let shortcuts = crate::shortcuts::profile(profile).shortcuts;
    shortcuts[index.min(shortcuts.len() - 1)].label
}
