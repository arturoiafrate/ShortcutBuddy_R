use std::{cell::RefCell, rc::Rc};

use raw_window_handle::HasWindowHandle;
use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel};

thread_local! {
    static OVERLAY: RefCell<Option<slint::Weak<ShortcutOverlay>>> =
        const { RefCell::new(None) };
    static SPLASH: RefCell<Option<SplashScreen>> = const { RefCell::new(None) };
    static HISTORY: RefCell<Option<ClipboardHistory>> =
        const { RefCell::new(None) };
    static CATALOG_EDITOR: RefCell<Option<CatalogEditor>> =
        const { RefCell::new(None) };
}

slint::slint! {
    #[edition = "1.19"]
    import { Button, ScrollView } from "std-widgets.slint";

    export component SplashScreen inherits Window {
        title: "ShortcutBuddy";
        no-frame: true;
        always-on-top: true;
        preferred-width: 720px;
        preferred-height: 405px;
        background: #202026;

        Image {
            width: 100%;
            height: 100%;
            source: @image-url("../resources/assets/splashscreen_16_9.jpg");
            image-fit: contain;
        }
    }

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

    component EditorInput inherits Rectangle {
        in-out property<string> text;
        callback edited(string);

        height: 32px;
        background: #292932;
        border-width: 1px;
        border-color: #505064;

        TextInput {
            x: 8px;
            width: parent.width - 16px;
            height: 100%;
            text <=> root.text;
            color: #e8e8ee;
            selection-background-color: #3d3d5c;
            selection-foreground-color: #ffffff;
            vertical-alignment: center;
            edited => { root.edited(self.text); }
        }
    }

    export component CatalogEditor inherits Window {
        title: "ShortcutBuddy — Catalog editor";
        always-on-top: true;
        preferred-width: 760px;
        preferred-height: 600px;
        background: #202026;

        in property<[string]> profiles;
        in property<[string]> shortcuts;
        in-out property<int> current-profile;
        in-out property<int> current-shortcut;
        in-out property<string> app-name;
        in-out property<string> display-name;
        in-out property<string> description;
        in property<string> keys;
        in-out property<string> filter;
        in property<bool> profile-deletable;
        in property<bool> shortcut-selected;
        in property<bool> shortcut-deletable;
        in property<bool> capture-active;
        in property<string> status;

        callback action(int, int, string, string);

        function capture-token(event: KeyEvent) -> string {
            if (event.text == Key.Control) { return "Ctrl"; }
            if (event.text == Key.Shift) { return "Shift"; }
            if (event.text == Key.Alt) { return "Alt"; }
            if (event.text == Key.Meta) { return "Win"; }
            if (event.text == Key.Escape) { return "Escape"; }
            if (event.text == Key.Return) { return "Enter"; }
            if (event.text == Key.Space) { return "Space"; }
            if (event.text == Key.Backspace) { return "Backspace"; }
            if (event.text == Key.Tab) { return "Tab"; }
            if (event.text == Key.Delete) { return "Delete"; }
            if (event.text == Key.Insert) { return "Insert"; }
            if (event.text == Key.Home) { return "Home"; }
            if (event.text == Key.End) { return "End"; }
            if (event.text == Key.PageUp) { return "PageUp"; }
            if (event.text == Key.PageDown) { return "PageDown"; }
            if (event.text == Key.LeftArrow) { return "Left"; }
            if (event.text == Key.UpArrow) { return "Up"; }
            if (event.text == Key.RightArrow) { return "Right"; }
            if (event.text == Key.DownArrow) { return "Down"; }
            if (event.text == Key.F1) { return "F1"; }
            if (event.text == Key.F2) { return "F2"; }
            if (event.text == Key.F3) { return "F3"; }
            if (event.text == Key.F4) { return "F4"; }
            if (event.text == Key.F5) { return "F5"; }
            if (event.text == Key.F6) { return "F6"; }
            if (event.text == Key.F7) { return "F7"; }
            if (event.text == Key.F8) { return "F8"; }
            if (event.text == Key.F9) { return "F9"; }
            if (event.text == Key.F10) { return "F10"; }
            if (event.text == Key.F11) { return "F11"; }
            if (event.text == Key.F12) { return "F12"; }
            if (event.text == Key.F13) { return "F13"; }
            if (event.text == Key.F14) { return "F14"; }
            if (event.text == Key.F15) { return "F15"; }
            if (event.text == Key.F16) { return "F16"; }
            if (event.text == Key.F17) { return "F17"; }
            if (event.text == Key.F18) { return "F18"; }
            if (event.text == Key.F19) { return "F19"; }
            if (event.text == Key.F20) { return "F20"; }
            if (event.text == Key.F21) { return "F21"; }
            if (event.text == Key.F22) { return "F22"; }
            if (event.text == Key.F23) { return "F23"; }
            if (event.text == Key.F24) { return "F24"; }
            return event.text;
        }

        public function focus-capture-scope() {
            capture-scope.focus();
        }

        capture-scope := FocusScope {
            x: 0;
            y: 0;
            width: 100%;
            height: 100%;
            capture-key-pressed(event) => {
                if (root.capture-active) {
                    root.action(15, 0, root.capture-token(event), "down");
                    accept
                } else {
                    reject
                }
            }
            capture-key-released(event) => {
                if (root.capture-active) {
                    root.action(15, 0, root.capture-token(event), "up");
                    accept
                } else {
                    reject
                }
            }

        VerticalLayout {
            padding: 14px;
            spacing: 8px;
            Text {
                text: "Catalog editor — " + root.status;
                color: #8fb8ff;
                font-size: 16px;
            }
            HorizontalLayout {
                spacing: 12px;
                ScrollView {
                    width: 220px;
                    VerticalLayout {
                        spacing: 3px;
                        for profile[idx] in profiles: Button {
                            text: (idx == root.current-profile ? "› " : "") + profile;
                            clicked => { root.action(0, idx, "", ""); }
                        }
                    }
                }
                VerticalLayout {
                    spacing: 5px;
                    Text { text: "Executable file name (unique, e.g. app.exe)"; color: #aaa; }
                    EditorInput {
                        text <=> root.app-name;
                        edited(text) => { root.action(12, 0, text, ""); }
                    }
                    Text { text: "Display name"; color: #aaa; }
                    EditorInput {
                        text <=> root.display-name;
                        edited(text) => { root.action(13, 0, text, ""); }
                    }
                    HorizontalLayout {
                        Button {
                            text: "New profile";
                            clicked => { root.action(5, 0, "", ""); }
                        }
                        Button {
                            text: "Save profile";
                            clicked => { root.action(3, 0, root.app-name, root.display-name); }
                        }
                        Button {
                            text: "Delete profile";
                            enabled: root.profile-deletable;
                            clicked => { root.action(4, 0, "", ""); }
                        }
                    }
                    Text { text: "Filter shortcuts"; color: #aaa; }
                    EditorInput {
                        text <=> root.filter;
                        edited(text) => { root.action(2, 0, text, ""); }
                    }
                    ScrollView {
                        height: 190px;
                        VerticalLayout {
                            spacing: 3px;
                            for shortcut[idx] in shortcuts: Button {
                                text: (idx == root.current-shortcut ? "› " : "") + shortcut;
                                clicked => { root.action(1, idx, "", ""); }
                            }
                        }
                    }
                    Text { text: "Description"; color: #aaa; }
                    EditorInput {
                        text <=> root.description;
                        edited(text) => { root.action(14, 0, text, ""); }
                    }
                    Text { text: "Key combination"; color: #aaa; }
                    HorizontalLayout {
                        Rectangle {
                            height: 28px;
                            background: #292932;
                            Text {
                                x: 8px;
                                text: root.keys == "" ? "No keys recorded" : root.keys;
                                color: #e8e8ee;
                                vertical-alignment: center;
                            }
                        }
                        Button {
                            text: "Press keys…";
                            clicked => { root.action(10, 0, "", ""); }
                        }
                    }
                    HorizontalLayout {
                        Button {
                            text: "New shortcut";
                            clicked => { root.action(7, 0, "", ""); }
                        }
                        Button {
                            text: "Save shortcut";
                            clicked => { root.action(6, 0, root.keys, root.description); }
                        }
                        Button {
                            text: "Delete shortcut";
                            enabled: root.shortcut-deletable;
                            clicked => { root.action(8, 0, "", ""); }
                        }
                        Button {
                            text: "Restore default keys";
                            enabled: root.shortcut-selected;
                            clicked => { root.action(9, 0, "", ""); }
                        }
                        Button {
                            text: "Close";
                            clicked => { root.action(11, 0, "", ""); }
                        }
                    }
                }
            }
        }
        }
    }
}

pub(crate) struct CatalogEditorView {
    pub(crate) profiles: Vec<String>,
    pub(crate) current_profile: i32,
    pub(crate) shortcuts: Vec<String>,
    pub(crate) current_shortcut: i32,
    pub(crate) filter: String,
    pub(crate) app_name: String,
    pub(crate) display_name: String,
    pub(crate) description: String,
    pub(crate) keys: String,
    pub(crate) profile_deletable: bool,
    pub(crate) shortcut_selected: bool,
    pub(crate) shortcut_deletable: bool,
    pub(crate) capture_active: bool,
    pub(crate) status: String,
}

pub(crate) struct Overlay(ShortcutOverlay);

pub(crate) fn show_splash() -> Result<(), slint::PlatformError> {
    let component = SplashScreen::new()?;
    component.window().show()?;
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

pub(crate) fn init_catalog_editor(
    on_action: impl FnMut(i32, i32, slint::SharedString, slint::SharedString) + 'static,
    on_close: impl FnMut() -> slint::CloseRequestResponse + 'static,
) -> Result<(), slint::PlatformError> {
    let component = CatalogEditor::new()?;
    component.on_action(on_action);
    component.window().on_close_requested(on_close);
    CATALOG_EDITOR.with(|editor| *editor.borrow_mut() = Some(component));
    Ok(())
}

pub(crate) fn set_catalog_editor(view: CatalogEditorView) {
    CATALOG_EDITOR.with(|editor| {
        if let Some(editor) = editor.borrow().as_ref() {
            editor.set_profiles(ModelRc::from(Rc::new(VecModel::from(
                view.profiles
                    .iter()
                    .map(Into::into)
                    .collect::<Vec<slint::SharedString>>(),
            ))));
            editor.set_shortcuts(ModelRc::from(Rc::new(VecModel::from(
                view.shortcuts
                    .iter()
                    .map(Into::into)
                    .collect::<Vec<slint::SharedString>>(),
            ))));
            editor.set_current_profile(view.current_profile);
            editor.set_current_shortcut(view.current_shortcut);
            editor.set_app_name(view.app_name.into());
            editor.set_display_name(view.display_name.into());
            editor.set_description(view.description.into());
            editor.set_keys(view.keys.into());
            editor.set_filter(view.filter.into());
            editor.set_profile_deletable(view.profile_deletable);
            editor.set_shortcut_selected(view.shortcut_selected);
            editor.set_shortcut_deletable(view.shortcut_deletable);
            editor.set_capture_active(view.capture_active);
            editor.set_status(view.status.into());
        }
    });
}

pub(crate) fn set_catalog_editor_capture(keys: &str, status: &str, capture_active: bool) {
    CATALOG_EDITOR.with(|editor| {
        if let Some(editor) = editor.borrow().as_ref() {
            editor.set_keys(keys.into());
            editor.set_status(status.into());
            editor.set_capture_active(capture_active);
        }
    });
}

pub(crate) fn show_catalog_editor() -> bool {
    CATALOG_EDITOR.with(|editor| {
        editor
            .borrow()
            .as_ref()
            .is_some_and(|component| component.window().show().is_ok())
    })
}

pub(crate) fn focus_catalog_editor_capture() {
    CATALOG_EDITOR.with(|editor| {
        if let Some(editor) = editor.borrow().as_ref() {
            editor.invoke_focus_capture_scope();
        }
    });
}

pub(crate) fn hide_catalog_editor() {
    CATALOG_EDITOR.with(|editor| {
        if let Some(component) = editor.borrow().as_ref() {
            let _ = component.window().hide();
        }
    });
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

pub(crate) fn catalog_editor_hwnd() -> Option<isize> {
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
