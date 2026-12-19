use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use raw_window_handle::HasWindowHandle;
use slint::{ComponentHandle, ModelRc, VecModel};

static HEADLESS: AtomicBool = AtomicBool::new(false);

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
}

slint::slint! {
    #[edition = "1.19"]
    import { Button, ScrollView } from "std-widgets.slint";

    export struct SnippetTagView {
        label: string,
        tint: color,
        border: color,
        foreground: color,
    }

    export struct HistoryEntryView {
        label: string,
        detail: string,
        tags: [SnippetTagView],
    }

    component ManagerButton inherits Rectangle {
        in property<string> label;
        in property<bool> selected;
        in property<bool> primary;
        in property<bool> danger;
        in property<bool> quiet;
        callback clicked();

        height: 30px;
        background: root.danger
            ? #f43f5e1a
            : ((root.selected || root.primary)
                ? #778afa18
                : (root.quiet ? transparent : #ffffff05));
        border-width: 1px;
        border-color: root.danger
            ? #f43f5e55
            : ((root.selected || root.primary) ? rgba(158, 175, 255, 0.208) : #292e3d);
        border-radius: 8px;
        animate background, border-color { duration: 120ms; easing: ease-out; }
        Text {
            x: 10px;
            width: parent.width - 20px;
            height: 100%;
            text: root.label;
            color: root.danger ? #fda4af : ((root.selected || root.primary) ? #dce2ff : #8c93a8);
            font-size: 12px;
            font-weight: 600;
            horizontal-alignment: center;
            vertical-alignment: center;
            overflow: elide;
        }
        TouchArea {
            clicked => { root.clicked(); }
        }
    }

    component ManagerIconButton inherits Rectangle {
        in property<string> icon;
        in property<bool> danger;
        callback clicked();

        width: 30px;
        height: 30px;
        background: area.has-hover ? (root.danger ? #f43f5e1a : #ffffff12) : transparent;
        border-radius: 7px;
        animate background { duration: 120ms; easing: ease-out; }
        Text {
            width: 100%;
            height: 100%;
            text: root.icon;
            color: root.danger ? #fda4af : #8c93a8;
            font-family: "Segoe UI Symbol";
            font-size: 16px;
            horizontal-alignment: center;
            vertical-alignment: center;
        }
        area := TouchArea {
            clicked => { root.clicked(); }
        }
    }

    component HeaderPill inherits Rectangle {
        in property<string> label;
        in property<bool> accent;

        height: 24px;
        width: pill-layout.preferred-width;
        background: root.accent ? #84d9b214 : #ffffff05;
        border-width: 1px;
        border-color: root.accent ? #84d9b237 : #292e3d;
        border-radius: root.accent ? 12px : 8px;
        pill-layout := HorizontalLayout {
            padding-left: 9px;
            padding-right: 9px;
            Text {
                text: root.label;
                color: root.accent ? #a9baff : #c6cce0;
                font-size: 10px;
                vertical-alignment: center;
                overflow: elide;
            }
        }
    }

    component WindowHeader inherits Rectangle {
        in property<string> icon;
        in property<string> title;
        in property<string> subtitle;
        in property<string> pill;
        in property<bool> pill-accent;

        width: 100%;
        height: 38px;
        HorizontalLayout {
            spacing: 12px;
            Rectangle {
                width: 38px;
                height: 38px;
                background: #778afa18;
                border-width: 1px;
                border-color: rgba(158, 175, 255, 0.133);
                border-radius: 12px;
                Text {
                    width: 100%;
                    height: 100%;
                    text: root.icon;
                    color: rgb(158, 175, 255);
                    font-family: "Segoe UI Symbol";
                    font-size: 20px;
                    horizontal-alignment: center;
                    vertical-alignment: center;
                }
            }
            VerticalLayout {
                horizontal-stretch: 1;
                alignment: center;
                spacing: 2px;
                Text {
                    width: 100%;
                    text: root.title;
                    color: #f0f2f8;
                    font-size: 15px;
                    font-weight: 680;
                    overflow: elide;
                }
                Text {
                    width: 100%;
                    text: root.subtitle;
                    color: #8c93a8;
                    font-size: 11px;
                    overflow: elide;
                }
            }
            if root.pill != "": HeaderPill {
                label: root.pill;
                accent: root.pill-accent;
            }
        }
    }

    component WindowFooter inherits Rectangle {
        in property<[string]> keys;
        in property<[string]> labels;

        height: 32px;
        background: #ffffff03;
        border-width: 1px;
        border-color: #ffffff0b;
        HorizontalLayout {
            padding-left: 20px;
            padding-right: 20px;
            spacing: 15px;
            alignment: start;
            for idx in root.keys.length: HorizontalLayout {
                horizontal-stretch: 0;
                spacing: 5px;
                alignment: start;
                Text {
                    horizontal-stretch: 0;
                    text: root.keys[idx];
                    color: #c2c8da;
                    font-size: 10px;
                    font-weight: 550;
                    vertical-alignment: center;
                }
                Text {
                    horizontal-stretch: 0;
                    text: root.labels[idx];
                    color: #858ca0;
                    font-size: 10px;
                    vertical-alignment: center;
                }
            }
        }
    }

    component SearchField inherits Rectangle {
        in property<string> query;
        in property<string> placeholder;
        in property<bool> focused;
        in property<string> hint;

        height: 39px;
        background: rgb(11, 14, 21);
        border-width: 1px;
        border-color: root.focused ? #8296ff88 : #292e3d;
        border-radius: 10px;
        drop-shadow-color: root.focused ? #7188fa33 : transparent;
        drop-shadow-blur: root.focused ? 6px : 0px;
        drop-shadow-offset-y: 0px;
        animate border-color { duration: 120ms; easing: ease-out; }
        HorizontalLayout {
            padding-left: 11px;
            padding-right: 11px;
            spacing: 9px;
            Text {
                text: "⌕";
                color: #60687c;
                font-size: 17px;
                vertical-alignment: center;
            }
            Text {
                horizontal-stretch: 1;
                text: root.query == "" ? root.placeholder : root.query;
                color: root.query == "" ? #60687c : #f0f2f8;
                vertical-alignment: center;
                overflow: elide;
            }
            if root.hint != "": Rectangle {
                height: 18px;
                width: hint-layout.preferred-width;
                background: transparent;
                border-width: 1px;
                border-color: #34394a;
                border-radius: 5px;
                hint-layout := HorizontalLayout {
                    padding-left: 6px;
                    padding-right: 6px;
                    Text {
                        text: root.hint;
                        color: #8b92a7;
                        font-size: 10px;
                        vertical-alignment: center;
                    }
                }
            }
        }
    }

    component SectionLabel inherits HorizontalLayout {
        in property<string> label;
        in property<string> count;

        height: 14px;
        spacing: 5px;
        alignment: start;
        Text {
            text: root.label;
            color: #60687c;
            font-size: 9px;
            font-weight: 750;
            letter-spacing: 1px;
            vertical-alignment: center;
        }
        if root.count != "": Text {
            text: root.count;
            color: #60687c;
            font-size: 9px;
            font-weight: 750;
            letter-spacing: 1px;
            vertical-alignment: center;
        }
    }

    component EmptyState inherits VerticalLayout {
        in property<string> title;
        in property<string> hint;

        vertical-stretch: 1;
        alignment: center;
        spacing: 5px;
        Text {
            text: root.title;
            color: #f0f2f8;
            font-size: 13px;
            font-weight: 650;
            horizontal-alignment: center;
        }
        Text {
            text: root.hint;
            color: #8c93a8;
            font-size: 11px;
            horizontal-alignment: center;
        }
    }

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

    component ShortcutKeycap inherits Rectangle {
        in property<string> label;
        in property<bool> selected;

        width: label == "Ctrl" ? 42px
            : label == "Shift" ? 48px
            : label == "Alt" ? 36px
            : label == "Backspace" || label == "NumpadSubtract" || label == "NumpadDivide" ? 64px
            : label == "PageUp" || label == "PageDown" || label == "Windows" || label == "NumpadAdd" ? 56px
            : label == "Enter" || label == "Escape" || label == "Delete" || label == "Space" ? 46px
            : label == "Insert" || label == "Home" || label == "End" ? 42px
            : 34px;
        height: 24px;
        background: #111620;
        border-width: 1px;
        border-color: #121620;
        border-radius: 6px;

        Rectangle {
            width: 100%;
            height: 21px;
            background: root.selected ? #343d5d : #252b39;
            border-width: 1px;
            border-color: root.selected ? #8799dc : #454d61;
            border-radius: 5px;
            animate background, border-color { duration: 110ms; easing: ease-out; }
            Text {
                x: 2px;
                width: parent.width - 4px;
                height: 100%;
                text: root.label;
                color: root.selected ? #ffffff : #d1d7e8;
                font-size: 10px;
                font-weight: 600;
                horizontal-alignment: center;
                vertical-alignment: center;
                overflow: elide;
            }
        }
    }

    component ShortcutCard inherits Rectangle {
        in property<string> label;
        in property<[string]> keys;
        in property<bool> selected;
        in property<bool> favorite;

        background: root.selected
            ? @linear-gradient(90deg, #7188fa22 0%, #7188fa0b 100%)
            : (root.favorite ? #f5cb7908 : #ffffff05);
        border-width: 1px;
        border-color: root.selected ? #94a6ff45 : transparent;
        border-radius: 10px;
        animate background, border-color {
            duration: 100ms;
            easing: ease-out;
        }

        VerticalLayout {
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            padding: 11px;
            spacing: 8px;
            Text {
                text: root.label;
                width: root.width - 34px;
                color: root.selected ? #f0f2f8 : #c5cada;
                font-size: 12px;
                font-weight: root.selected ? 650 : 550;
                vertical-alignment: center;
                overflow: elide;
            }
            HorizontalLayout {
                spacing: 5px;
                for key in root.keys: ShortcutKeycap {
                    label: key;
                    selected: root.selected;
                }
            }
        }
        Text {
            visible: root.favorite;
            x: root.width - 26px;
            y: 8px;
            width: 16px;
            height: 18px;
            text: "★";
            color: #f5cb79;
            font-size: 12px;
            horizontal-alignment: center;
            vertical-alignment: center;
        }
    }

    export component ShortcutOverlay inherits Window {
        title: "ShortcutBuddy";
        default-font-family: "Segoe UI";
        no-frame: true;
        always-on-top: true;
        preferred-width: 900px;
        preferred-height: 600px;
        background: root.native-backdrop ? transparent : #11131af5;

        in property<bool> native-backdrop;
        in property<bool> overlay-open;
        in-out property<int> current;
        in-out property<string> status;
        in property<[string]> entries;
        in property<[[string]]> key-combinations;
        in property<[string]> favorites;
        in property<[[string]]> favorite-key-combinations;
        in property<[bool]> remaining-favorites;
        in property<int> favorite-count;
        in property<int> entry-count;
        in property<int> scroll-row;
        in property<string> query;
        in property<bool> searching;
        in property<bool> has-entries;

        Rectangle {
            width: 100%;
            height: 100%;
            background: transparent;
            opacity: 1;
            y: root.overlay-open ? 0px : 4px;
            animate y { duration: 160ms; easing: ease-out; }
            VerticalLayout {
            x: 0px;
            y: 0px;
            width: 100%;
            height: root.height - 32px;
            alignment: start;
            padding: 20px;
            spacing: 10px;
            WindowHeader {
                icon: "⌘";
                title: "Shortcuts";
                subtitle: root.status;
                pill: "LIVE";
                pill-accent: true;
            }
            SearchField {
                visible: root.searching;
                query: root.query;
                placeholder: "Search shortcuts…";
                focused: root.searching;
                hint: "ESC";
            }
            if root.favorite-count > 0: VerticalLayout {
                spacing: 7px;
                SectionLabel { label: "FAVORITES"; }
                HorizontalLayout {
                    height: 92px;
                    spacing: 8px;
                    for entry[idx] in favorites: ShortcutCard {
                        width: 19%;
                        height: 92px;
                        label: entry;
                        keys: favorite-key-combinations[idx];
                        selected: idx == root.current;
                        favorite: true;
                    }
                }
            }
            SectionLabel {
                visible: root.entry-count > 0;
                label: "ALL SHORTCUTS";
            }
            ScrollView {
                visible: root.entry-count > 0;
                height: max(0px, min(
                    (root.favorite-count > 0 ? 4 : 5) * 102px,
                    root.height - 142px
                        - (root.favorite-count > 0 ? 120px : 0px)
                        - (root.searching ? 49px : 0px)
                ));
                content-height: ((root.entries.length + 2) / 3) * 102px;
                content-y: min(0px, 90px - root.scroll-row * 102px);
                animate content-y { duration: 160ms; easing: ease-out; }
                VerticalLayout {
                    height: ((root.entries.length + 2) / 3) * 102px;
                    spacing: 8px;
                    for row in ((root.entries.length + 2) / 3): HorizontalLayout {
                        height: 94px;
                        spacing: 8px;
                        for column in 3: ShortcutCard {
                            width: 31%;
                            height: 94px;
                            visible: row * 3 + column < root.entry-count;
                            label: root.entries[row * 3 + column];
                            keys: root.key-combinations[row * 3 + column];
                            selected: root.favorite-count + row * 3 + column == root.current;
                            favorite: root.remaining-favorites[row * 3 + column];
                        }
                    }
                }
            }
            if !root.has-entries: EmptyState {
                title: "No shortcuts found";
                hint: "Try another word.";
            }
            }
        }
        WindowFooter {
            x: 0px;
            y: root.height - 32px;
            width: 100%;
            keys: ["← → ↑ ↓", "Enter", "Space", "Esc"];
            labels: ["Navigate", "Select", "Search", "Close search / cancel"];
        }
    }

    export component ClipboardHistory inherits Window {
        title: "ShortcutBuddy — Clipboard";
        default-font-family: "Segoe UI";
        no-frame: true;
        always-on-top: true;
        preferred-width: 820px;
        preferred-height: 560px;
        min-width: 820px;
        min-height: 560px;
        background: root.native-backdrop ? transparent : #11141df5;

        in property<bool> native-backdrop;
        in property<bool> snippet-mode;
        in property<int> current;
        in property<string> query;
        in property<bool> search-open;
        in property<bool> search-focused;
        in property<[string]> pinned-entries;
        in property<[string]> pinned-types;
        in property<[HistoryEntryView]> entries;
        in property<int> pinned-current;
        in property<int> entry-current;
        in property<string> preview-title;
        in property<string> preview-content;
        in property<bool> snippet-editor-open;
        in property<bool> snippet-editor-new;
        in-out property<string> snippet-title;
        in-out property<string> snippet-content;
        in-out property<string> snippet-tags;
        in property<string> snippet-editor-error;
        in property<bool> delete-confirmation;
        in property<string> delete-title;
        callback action(int, int, string, string, string);

        changed snippet-editor-open => {
            if (snippet-editor-open) {
                snippet-title-input.focus();
            } else {
                manager-key-scope.focus();
            }
        }

        public function focus-history-manager() {
            manager-key-scope.focus();
        }

        public function focus-snippet-editor() {
            snippet-title-input.focus();
        }

        public function focus-snippet-title-input() {
            snippet-title-input.focus();
        }

        public function focus-snippet-content-input() {
            snippet-content-input.focus();
        }

        public function focus-snippet-tags-input() {
            snippet-tags-input.focus();
        }

        manager-key-scope := FocusScope {
            width: 100%;
            height: 100%;
            key-pressed(event) => {
                if (root.snippet-editor-open) {
                    reject
                } else if (event.text == Key.UpArrow) {
                    root.action(10, -1, "", "", "");
                    accept
                } else if (event.text == Key.DownArrow) {
                    root.action(11, -1, "", "", "");
                    accept
                } else if (event.text == Key.Tab) {
                    if (!event.repeat) {
                        root.action(root.snippet-mode ? 0 : 1, -1, "", "", "");
                    }
                    accept
                } else if (event.text == Key.Return) {
                    if (!event.repeat) {
                        root.action(12, -1, "", "", "");
                    }
                    accept
                } else if (event.text == Key.Escape) {
                    if (!event.repeat) {
                        if (root.delete-confirmation) {
                            root.action(8, -1, "", "", "");
                        } else if (root.search-open) {
                            root.action(19, -1, "", "", "");
                        } else {
                            root.action(9, -1, "", "", "");
                        }
                    }
                    accept
                } else if (event.text == Key.F2) {
                    if (!event.repeat) {
                        root.action(13, -1, "", "", "");
                    }
                    accept
                } else if (event.text == Key.Insert) {
                    if (!event.repeat && root.snippet-mode) {
                        root.action(2, -1, "", "", "");
                    }
                    accept
                } else if (event.text == Key.Delete) {
                    if (!event.repeat) {
                        root.action(14, -1, "", "", "");
                    }
                    accept
                } else if (event.text == Key.Backspace) {
                    root.action(15, -1, "", "", "");
                    accept
                } else if (event.text == Key.Space) {
                    root.action(16, -1, event.modifiers.control ? "ctrl" : "", "", "");
                    accept
                } else if (!root.delete-confirmation && root.search-open
                    && !event.modifiers.control && !event.modifiers.alt && !event.modifiers.meta
                    && event.text != "") {
                    root.action(18, -1, event.text, "", "");
                    accept
                } else {
                    accept
                }
            }
        }

        VerticalLayout {
            y: 0px;
            width: 100%;
            height: root.height - 32px;
            alignment: start;
            padding: 20px;
            spacing: 10px;

                WindowHeader {
                    icon: "▣";
                    title: root.snippet-mode ? "Snippet" : "Clipboard";
                    subtitle: root.snippet-mode ? "Testi pronti da incollare" : "Elementi copiati di recente";
                    pill: "Ctrl + Shift + V · Tab cambia vista";
                    pill-accent: false;
                }

                HorizontalLayout {
                    width: 100%;
                    height: 30px;
                    spacing: 8px;
                    ManagerButton {
                        width: 94px;
                        label: "Clipboard";
                        selected: !root.snippet-mode;
                        clicked => { root.action(0, -1, "", "", ""); }
                    }
                    ManagerButton {
                        width: 86px;
                        label: "Snippet";
                        selected: root.snippet-mode;
                        clicked => { root.action(1, -1, "", "", ""); }
                    }
                }

                Rectangle {
                    width: 100%;
                    height: root.snippet-mode || root.search-open ? 39px : 0px;
                    clip: true;
                    animate height { duration: 140ms; easing: ease-out; }
                    HorizontalLayout {
                        width: 100%;
                        height: 39px;
                        spacing: 8px;
                        Rectangle {
                            horizontal-stretch: 1;
                            height: 39px;
                            opacity: root.search-open ? 1 : 0;
                            clip: true;
                            animate opacity { duration: 140ms; easing: ease-out; }
                            SearchField {
                                width: parent.width;
                                height: 39px;
                                query: root.query;
                                placeholder: root.snippet-mode ? "Cerca snippet…" : "Cerca nella cronologia…";
                                focused: root.search-focused;
                                hint: root.snippet-mode ? "/" : "CTRL F";
                            }
                        }
                        if root.snippet-mode: ManagerButton {
                            width: 126px;
                            height: 39px;
                            label: "+  Nuovo snippet";
                            primary: true;
                            clicked => { root.action(2, -1, "", "", ""); }
                        }
                    }
                }

                if !root.snippet-mode && pinned-entries.length > 0: VerticalLayout {
                    width: root.preview-content == "" ? root.width - 40px : root.width - 304px;
                    alignment: start;
                    spacing: 5px;
                    SectionLabel { label: "FISSATI"; }
                    ScrollView {
                        width: 100%;
                        height: min(pinned-entries.length * 53px, 120px);
                        content-height: pinned-entries.length * 53px;
                        content-y: min(0px, self.height - (root.pinned-current + 1) * 53px);
                        animate content-y { duration: 140ms; easing: ease-out; }
                        VerticalLayout {
                            width: 100%;
                            height: pinned-entries.length * 53px;
                            alignment: start;
                            spacing: 5px;
                            for entry[idx] in pinned-entries: Rectangle {
                                width: 100%;
                                height: 48px;
                                background: idx == root.pinned-current
                                    ? @linear-gradient(90deg, #7188fa22 0%, #7188fa0b 100%)
                                    : #ffffff04;
                                border-width: 1px;
                                border-color: idx == root.pinned-current ? #94a6ff45 : #ffffff00;
                                border-radius: 10px;
                                animate background, border-color { duration: 110ms; easing: ease-out; }
                                HorizontalLayout {
                                    width: 100%;
                                    padding-left: 10px;
                                    padding-right: 10px;
                                    spacing: 10px;
                                    Text {
                                        width: 24px;
                                        text: "★";
                                        color: #f5cb79;
                                        font-size: 16px;
                                        horizontal-alignment: center;
                                        vertical-alignment: center;
                                    }
                                    VerticalLayout {
                                        horizontal-stretch: 1;
                                        alignment: center;
                                        spacing: 2px;
                                        Text {
                                            text: entry;
                                            color: idx == root.pinned-current ? #f0f2f8 : #c5cada;
                                            font-size: 12px;
                                            font-weight: idx == root.pinned-current ? 650 : 550;
                                            overflow: elide;
                                        }
                                        Text {
                                            text: root.pinned-types[idx];
                                            color: #60687c;
                                            font-size: 10px;
                                            overflow: elide;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if entries.length > 0: VerticalLayout {
                    width: root.preview-content == "" ? root.width - 40px : root.width - 304px;
                    alignment: start;
                    vertical-stretch: 1;
                    spacing: 5px;
                    SectionLabel {
                        label: root.snippet-mode ? "SNIPPET" : "RECENTI";
                        count: "· " + root.entries.length + (root.entries.length == 1 ? " elemento" : " elementi");
                    }
                    ScrollView {
                        width: 100%;
                        height: max(
                            80px,
                            root.height - 189px
                                - ((root.snippet-mode || root.search-open) ? 39px : 0px)
                                - (!root.snippet-mode && root.pinned-entries.length > 0
                                    ? 29px + min(root.pinned-entries.length * 53px, 120px)
                                    : 0px)
                        );
                        vertical-stretch: 1;
                        content-height: entries.length * (root.snippet-mode ? 77px : 53px);
                        content-y: min(
                            0px,
                            self.height - (root.entry-current + 1) * (root.snippet-mode ? 77px : 53px)
                        );
                        animate content-y { duration: 140ms; easing: ease-out; }
                        VerticalLayout {
                            width: 100%;
                            height: entries.length * (root.snippet-mode ? 77px : 53px);
                            alignment: start;
                            spacing: 5px;
                            for entry[idx] in entries: Rectangle {
                                width: 100%;
                                height: root.snippet-mode ? 72px : 48px;
                                background: root.pinned-entries.length + idx == root.current
                                    ? @linear-gradient(90deg, #7188fa22 0%, #7188fa0b 100%)
                                    : #ffffff04;
                                border-width: 1px;
                                border-color: root.pinned-entries.length + idx == root.current ? #94a6ff45 : #ffffff00;
                                border-radius: 10px;
                                opacity: root.pinned-entries.length + idx == root.current ? 1 : 0.92;
                                animate background, border-color, opacity { duration: 140ms; easing: ease-out; }
                                HorizontalLayout {
                                    x: 0px;
                                    y: 0px;
                                    width: root.snippet-mode ? parent.width - 128px : parent.width;
                                    padding-left: 10px;
                                    padding-right: 10px;
                                    spacing: 8px;
                                    Text {
                                        visible: !root.snippet-mode;
                                        width: root.snippet-mode ? 0px : 24px;
                                        text: "☆";
                                        color: #7d8499;
                                        font-size: 16px;
                                        horizontal-alignment: center;
                                        vertical-alignment: center;
                                    }
                                    VerticalLayout {
                                        horizontal-stretch: 1;
                                        alignment: center;
                                        spacing: 2px;
                                        Text {
                                            text: entry.label;
                                            color: root.pinned-entries.length + idx == root.current ? #f0f2f8 : #c5cada;
                                            font-size: 12px;
                                            font-weight: root.pinned-entries.length + idx == root.current ? 650 : 550;
                                            overflow: elide;
                                        }
                                        Text {
                                            text: entry.detail;
                                            color: #60687c;
                                            font-size: 10px;
                                            overflow: elide;
                                        }
                                        if root.snippet-mode && entry.tags.length > 0: HorizontalLayout {
                                            width: 100%;
                                            height: 18px;
                                            spacing: 4px;
                                            for tag in entry.tags: Rectangle {
                                                width: 76px;
                                                height: 17px;
                                                background: tag.tint;
                                                border-width: 1px;
                                                border-color: tag.border;
                                                border-radius: 5px;
                                                Text {
                                                    x: 5px;
                                                    width: parent.width - 10px;
                                                    height: 100%;
                                                    text: tag.label;
                                                    color: tag.foreground;
                                                    font-size: 9px;
                                                    font-weight: 650;
                                                    vertical-alignment: center;
                                                    overflow: elide;
                                                }
                                            }
                                        }
                                    }
                                }
                                if root.snippet-mode: HorizontalLayout {
                                    x: parent.width - 68px;
                                    y: (parent.height - 30px) / 2;
                                    width: 64px;
                                    height: 30px;
                                    spacing: 4px;
                                    ManagerIconButton {
                                        icon: "✎";
                                        clicked => { root.action(3, idx, "", "", ""); }
                                    }
                                    ManagerIconButton {
                                        icon: "✕";
                                        danger: true;
                                        clicked => { root.action(4, idx, "", "", ""); }
                                    }
                                }
                            }
                        }
                    }
                }

                if pinned-entries.length + entries.length == 0: EmptyState {
                    width: root.preview-content == "" ? root.width - 40px : root.width - 304px;
                    title: root.snippet-mode
                        ? (root.query == "" ? "Non hai ancora snippet" : "Nessuno snippet trovato")
                        : (root.query == "" ? "La cronologia è vuota" : "Nessun elemento trovato");
                    hint: root.query == ""
                        ? (root.snippet-mode
                            ? "Premi Ins o + Nuovo snippet per crearne uno."
                            : "Copia un testo per ritrovarlo qui.")
                        : "Prova con un'altra parola.";
                }
        }

        // preview-content is empty only when no row is selected; stored text is never empty.
        Rectangle {
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            clip: true;
            Rectangle {
                x: root.preview-content == "" ? root.width : root.width - 264px;
                y: (root.snippet-mode || root.search-open) ? 176px : 137px;
                width: 250px;
                height: root.height - 56px - ((root.snippet-mode || root.search-open) ? 176px : 137px);
                opacity: root.preview-content == "" ? 0 : 1;
                background: #1b2030f5;
                border-width: 1px;
                border-color: #8799dc55;
                border-radius: 12px;
                drop-shadow-color: #00000080;
                drop-shadow-blur: 24px;
                drop-shadow-offset-y: 10px;
                animate x, opacity { duration: 180ms; easing: ease-out; }
                Text {
                    x: 14px;
                    y: 14px;
                    width: parent.width - 28px;
                    text: root.preview-title;
                    color: #dce2ff;
                    font-size: 12px;
                    font-weight: 650;
                    overflow: elide;
                }
                ScrollView {
                    x: 14px;
                    y: 39px;
                    width: parent.width - 28px;
                    height: parent.height - 53px;
                    Text {
                        y: 0px;
                        width: 100%;
                        text: root.preview-content;
                        color: #e2e5ef;
                        font-size: 11px;
                        wrap: word-wrap;
                        horizontal-alignment: left;
                        vertical-alignment: top;
                    }
                }
            }
        }

        WindowFooter {
            x: 0px;
            y: root.height - 32px;
            width: 100%;
            keys: root.snippet-mode
                ? (root.delete-confirmation ? ["Invio", "Esc"] : ["↑ ↓", "Invio", "F2", "Ins", "Del", "Tab"])
                : ["↑ ↓", "F2", "Invio", "Del", "Spazio", "Tab", "Esc"];
            labels: root.snippet-mode
                ? (root.delete-confirmation ? ["conferma eliminazione", "annulla"] : ["naviga", "incolla", "modifica", "nuovo", "elimina", "Clipboard"])
                : ["naviga", "fissa", "ripristina", "elimina", "cerca", "Snippet", "ricerca/chiudi"];
        }

        snippet-editor-overlay := Rectangle {
            visible: root.snippet-editor-open;
            opacity: root.snippet-editor-open ? 1 : 0;
            animate opacity { duration: 160ms; easing: ease-out; }
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            background: #05070bcc;

            Rectangle {
                x: (root.width - self.width) / 2;
                y: (root.height - self.height) / 2;
                width: min(520px, root.width - 28px);
                height: min(480px, root.height - 56px);
                background: #141720;
                border-width: 1px;
                border-color: #ffffff20;
                border-radius: 16px;
                drop-shadow-color: #000000b0;
                drop-shadow-blur: 30px;
                drop-shadow-offset-y: 12px;
                FocusScope {
                    width: 100%;
                    height: 100%;
                    key-pressed(event) => {
                        if (event.text == Key.Escape) {
                            root.action(6, -1, "", "", "");
                            accept
                        } else if (event.modifiers.control && !event.modifiers.alt
                            && (event.text == "s" || event.text == "S")) {
                            if (!event.repeat) {
                                root.action(5, -1, root.snippet-title, root.snippet-content, root.snippet-tags);
                            }
                            accept
                        } else {
                            reject
                        }
                    }
                    VerticalLayout {
                        padding: 22px;
                        spacing: 10px;
                        Text {
                            text: root.snippet-title == "" ? "Nuovo snippet" : "Modifica snippet";
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Aggiungi un testo e, se vuoi, uno o più hashtag.";
                            color: #8c93a8;
                            font-size: 12px;
                        }
                        if root.snippet-editor-error != "": Text {
                            text: root.snippet-editor-error;
                            color: #fda4af;
                            font-size: 11px;
                            wrap: word-wrap;
                        }
                        Text { text: "Nome"; color: #8c93a8; font-size: 11px; }
                        Rectangle {
                            height: 36px;
                            background: rgb(11, 14, 21);
                            border-width: 1px;
                            border-color: snippet-title-input.has-focus ? #8296ff88 : #292e3d;
                            border-radius: 8px;
                            snippet-title-input := TextInput {
                                x: 10px;
                                width: parent.width - 20px;
                                height: 100%;
                                text <=> root.snippet-title;
                                color: #f0f2f8;
                                font-size: 12px;
                                vertical-alignment: center;
                            }
                        }
                        Text { text: "Testo da incollare"; color: #8c93a8; font-size: 11px; }
                        Rectangle {
                            vertical-stretch: 1;
                            background: rgb(11, 14, 21);
                            border-width: 1px;
                            border-color: snippet-content-input.has-focus ? #8296ff88 : #292e3d;
                            border-radius: 8px;
                            snippet-content-scroll := ScrollView {
                                x: 10px;
                                y: 8px;
                                width: parent.width - 20px;
                                height: parent.height - 16px;
                                content-width: self.visible-width;
                                content-height: max(self.visible-height, snippet-content-input.preferred-height);
                                snippet-content-input := TextInput {
                                    single-line: false;
                                    wrap: word-wrap;
                                    page-height: snippet-content-scroll.visible-height;
                                    text <=> root.snippet-content;
                                    color: #f0f2f8;
                                    font-size: 12px;
                                    selection-background-color: #3d3d5c;
                                    selection-foreground-color: #ffffff;
                                }
                            }
                        }
                        Text { text: "Tag separati da virgola (es. #lavoro, #email)"; color: #8c93a8; font-size: 11px; }
                        Rectangle {
                            height: 36px;
                            background: rgb(11, 14, 21);
                            border-width: 1px;
                            border-color: snippet-tags-input.has-focus ? #8296ff88 : #292e3d;
                            border-radius: 8px;
                            snippet-tags-input := TextInput {
                                x: 10px;
                                width: parent.width - 20px;
                                height: 100%;
                                text <=> root.snippet-tags;
                                color: #f0f2f8;
                                font-size: 12px;
                                vertical-alignment: center;
                            }
                        }
                        HorizontalLayout {
                            alignment: end;
                            spacing: 8px;
                            ManagerButton {
                                width: 84px;
                                label: "Annulla";
                                quiet: true;
                                clicked => { root.action(6, -1, "", "", ""); }
                            }
                            ManagerButton {
                                width: 184px;
                                label: root.snippet-editor-new ? "Aggiungi snippet (Ctrl+S)" : "Salva modifiche (Ctrl+S)";
                                primary: true;
                                clicked => { root.action(5, -1, root.snippet-title, root.snippet-content, root.snippet-tags); }
                            }
                        }
                    }
                }
            }
        }

        if root.delete-confirmation: Rectangle {
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            background: #05070bcc;
            Rectangle {
                x: (root.width - self.width) / 2;
                y: (root.height - self.height) / 2;
                width: min(520px, root.width - 28px);
                height: 196px;
                background: #141720;
                border-width: 1px;
                border-color: #ffffff20;
                border-radius: 16px;
                drop-shadow-color: #000000b0;
                drop-shadow-blur: 30px;
                drop-shadow-offset-y: 12px;
                VerticalLayout {
                    padding: 22px;
                    spacing: 10px;
                    Text {
                        text: "Eliminare lo snippet?";
                        color: #f0f2f8;
                        font-size: 17px;
                        font-weight: 650;
                    }
                    Text {
                        text: "Vuoi eliminare \"" + root.delete-title + "\"? Questa azione non può essere annullata.";
                        color: #8c93a8;
                        font-size: 12px;
                        wrap: word-wrap;
                    }
                    Rectangle { vertical-stretch: 1; }
                    HorizontalLayout {
                        alignment: end;
                        spacing: 8px;
                        ManagerButton {
                            width: 84px;
                            label: "Annulla";
                            quiet: true;
                            clicked => { root.action(8, -1, "", "", ""); }
                        }
                        ManagerButton {
                            width: 96px;
                            label: "Elimina";
                            danger: true;
                            clicked => { root.action(7, -1, "", "", ""); }
                        }
                    }
                }
            }
        }
    }

    component EditorInput inherits Rectangle {
        in-out property<string> text;
        callback edited(string);

        public function focus-input() {
            input.focus();
        }

        height: 32px;
        background: #292932;
        border-width: 1px;
        border-color: #505064;

        input := TextInput {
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

        public function focus-app-name-input() {
            app-name-input.focus-input();
        }

        public function focus-display-name-input() {
            display-name-input.focus-input();
        }

        public function focus-filter-input() {
            filter-input.focus-input();
        }

        public function focus-description-input() {
            description-input.focus-input();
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
            key-pressed(event) => {
                if (!root.capture-active
                    && event.modifiers.control && !event.modifiers.alt
                    && (event.text == "s" || event.text == "S")) {
                    root.action(16, 0, root.keys, root.description);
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
                    app-name-input := EditorInput {
                        text <=> root.app-name;
                        edited(text) => { root.action(12, 0, text, ""); }
                    }
                    Text { text: "Display name"; color: #aaa; }
                    display-name-input := EditorInput {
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
                    filter-input := EditorInput {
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
                    description-input := EditorInput {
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
                            text: "Save shortcut (Ctrl+S)";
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

pub(crate) struct HistoryView<'a> {
    pub(crate) pinned_entries: &'a [(String, String)],
    pub(crate) entries: &'a [HistoryRow],
    pub(crate) pinned_count: usize,
    pub(crate) query: &'a str,
    pub(crate) current: usize,
    pub(crate) preview_title: &'a str,
    pub(crate) preview_content: &'a str,
    pub(crate) search_open: bool,
    pub(crate) search_focused: bool,
    pub(crate) snippet_mode: bool,
    pub(crate) delete_confirmation: bool,
    pub(crate) delete_title: &'a str,
}

pub(crate) struct HistoryRow {
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) tags: Vec<crate::snippets::Tag>,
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

pub(crate) fn init_history(
    on_action: impl FnMut(i32, i32, slint::SharedString, slint::SharedString, slint::SharedString)
    + 'static,
) -> Result<(), slint::PlatformError> {
    let component = ClipboardHistory::new()?;
    component.on_action(on_action);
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
    if is_headless() {
        return true;
    }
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
    HISTORY.with(|history| {
        history
            .borrow()
            .as_ref()
            .is_some_and(|component| component.window().show().is_ok())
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
            component.set_pinned_current(if view.current < view.pinned_count {
                view.current as i32
            } else {
                -1
            });
            component.set_entry_current(if view.current >= view.pinned_count {
                (view.current - view.pinned_count) as i32
            } else {
                -1
            });
            component.set_query(view.query.into());
            component.set_current(view.current as i32);
            component.set_preview_title(view.preview_title.into());
            component.set_preview_content(view.preview_content.into());
            component.set_search_open(view.search_open);
            component.set_search_focused(view.search_focused);
            component.set_snippet_mode(view.snippet_mode);
            component.set_delete_confirmation(view.delete_confirmation);
            component.set_delete_title(view.delete_title.into());
        }
    });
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
    match tag_color_index(tag) {
        0 => slint::Color::from_rgb_u8(196, 181, 253),
        1 => slint::Color::from_rgb_u8(125, 211, 252),
        2 => slint::Color::from_rgb_u8(134, 239, 172),
        3 => slint::Color::from_rgb_u8(253, 164, 175),
        4 => slint::Color::from_rgb_u8(252, 211, 77),
        _ => slint::Color::from_rgb_u8(253, 186, 116),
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
            component.set_overlay_open(open);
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
        .map(|shortcut| shortcut.label.to_owned())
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
    shortcuts[index.min(shortcuts.len() - 1)].label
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
pub(crate) fn dispatch_history_key(text: &str, down: bool) {
    HISTORY.with(|slot| {
        if let Some(component) = slot.borrow().as_ref() {
            dispatch_key_to(component.window(), text, down);
        }
    });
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
            "content" | "snippet-content" => component.invoke_focus_snippet_content_input(),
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
            "app-name" | "app_name" => component.invoke_focus_app_name_input(),
            "display-name" | "display_name" => component.invoke_focus_display_name_input(),
            "filter" => component.invoke_focus_filter_input(),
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
            "searching": component.get_searching(),
            "has_entries": component.get_has_entries(),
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
            "pinned_current": component.get_pinned_current(),
            "entry_current": component.get_entry_current(),
            "current": component.get_current(),
            "query": component.get_query().to_string(),
            "preview_title": component.get_preview_title().to_string(),
            "preview_content": component.get_preview_content().to_string(),
            "search_open": component.get_search_open(),
            "search_focused": component.get_search_focused(),
            "snippet_mode": component.get_snippet_mode(),
            "snippet_editor_open": component.get_snippet_editor_open(),
            "snippet_editor_new": component.get_snippet_editor_new(),
            "snippet_title": component.get_snippet_title().to_string(),
            "snippet_content": component.get_snippet_content().to_string(),
            "snippet_tags": component.get_snippet_tags().to_string(),
            "snippet_editor_error": component.get_snippet_editor_error().to_string(),
            "delete_confirmation": component.get_delete_confirmation(),
            "delete_title": component.get_delete_title().to_string(),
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
        serde_json::json!({
            "profiles": model_strings(&component.get_profiles()),
            "shortcuts": model_strings(&component.get_shortcuts()),
            "current_profile": component.get_current_profile(),
            "current_shortcut": component.get_current_shortcut(),
            "app_name": component.get_app_name().to_string(),
            "display_name": component.get_display_name().to_string(),
            "description": component.get_description().to_string(),
            "keys": component.get_keys().to_string(),
            "filter": component.get_filter().to_string(),
            "profile_deletable": component.get_profile_deletable(),
            "shortcut_selected": component.get_shortcut_selected(),
            "shortcut_deletable": component.get_shortcut_deletable(),
            "capture_active": component.get_capture_active(),
            "status": component.get_status().to_string(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{selected_grid_row, split_keycaps, tag_border, tag_color};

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
}
