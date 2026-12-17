use std::{cell::RefCell, rc::Rc};

use raw_window_handle::HasWindowHandle;
use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel};

thread_local! {
    static OVERLAY: RefCell<Option<slint::Weak<ShortcutOverlay>>> =
        const { RefCell::new(None) };
}

slint::slint! {
    #[edition = "1.19"]
    export component ShortcutOverlay inherits Window {
        title: "ShortcutBuddy";
        no-frame: true;
        always-on-top: true;
        preferred-width: 460px;
        preferred-height: 260px;
        background: #202026;

        in-out property<int> current;
        in-out property<string> status;
        in property<[string]> entries;

        VerticalLayout {
            padding: 12px;
            spacing: 6px;
            Text {
                text: "ShortcutBuddy — " + status;
                color: #8fb8ff;
                font-size: 12px;
            }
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
            Rectangle { height: 100%; }
            Text {
                text: "↑/↓ select · Enter select · Esc cancel";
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
        set_entries_on(
            &component,
            crate::shortcuts::profile(crate::shortcuts::ProfileId::Generic),
        );
        component.set_current(0);
        component.set_status("waiting for Ctrl…".into());
        OVERLAY.with(|overlay| *overlay.borrow_mut() = Some(component.as_weak()));
        Ok(Self(component))
    }

    pub(crate) fn show_to_create_hwnd(&self) -> Result<(), slint::PlatformError> {
        self.0.window().show()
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

pub(crate) fn set_entries(profile: &crate::shortcuts::Profile) {
    OVERLAY.with(|overlay| {
        if let Some(component) = overlay.borrow().as_ref().and_then(slint::Weak::upgrade) {
            set_entries_on(&component, profile);
        }
    });
}

fn set_entries_on(component: &ShortcutOverlay, profile: &crate::shortcuts::Profile) {
    component.set_entries(ModelRc::from(Rc::new(VecModel::from(
        profile
            .shortcuts
            .iter()
            .map(|shortcut| shortcut.label.into())
            .collect::<Vec<_>>(),
    ))));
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
