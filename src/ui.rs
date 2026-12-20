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
    static PICKER_PROMPT: RefCell<Option<WindowPickerPrompt>> =
        const { RefCell::new(None) };
    static ICON_CACHE: RefCell<HashMap<(i64, i64), slint::Image>> =
        RefCell::new(HashMap::new());
    static DRAFT_ICON_CACHE: RefCell<Option<(u64, slint::Image)>> =
        const { RefCell::new(None) };
    static PREVIEW_IMAGE_CACHE: RefCell<Option<(i64, slint::Image)>> = const { RefCell::new(None) };
}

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

pub(crate) fn forget_preview_image() {
    PREVIEW_IMAGE_CACHE.with(|cache| *cache.borrow_mut() = None);
}

fn slint_image_from_png(png: &[u8]) -> Option<slint::Image> {
    let (rgba, width, height) = crate::icons::decode_icon_png(png).ok()?;
    let buffer =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, width, height);
    Some(slint::Image::from_rgba8(buffer))
}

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

slint::slint! {
    #[edition = "1.19"]
    import { Button, ScrollView } from "std-widgets.slint";

    export global Motion {
        in-out property<bool> enabled: true;
        out property<duration> fast: enabled ? 90ms : 0ms;
        out property<duration> enter: enabled ? 150ms : 0ms;
        out property<duration> exit: enabled ? 100ms : 0ms;
        out property<duration> structural: enabled ? 200ms : 0ms;
        out property<duration> structural-exit: enabled ? 140ms : 0ms;
        out property<duration> stagger: enabled ? 12ms : 0ms;
    }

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

    export struct CatalogProfileRow {
        name: string,
        exe: string,
        meta: string,
        initial: string,
        icon: image,
        has-icon: bool,
        custom: bool,
        selected: bool,
    }

    export struct CatalogShortcutRow {
        keys: [string],
        description: string,
        detail: string,
        starred: bool,
        selected: bool,
    }

    component ManagerButton inherits Rectangle {
        in property<string> label;
        in property<bool> selected;
        in property<bool> primary;
        in property<bool> danger;
        in property<bool> quiet;
        in property<bool> enabled: true;
        callback clicked();

        height: 30px;
        opacity: root.enabled ? 1 : 0.4;
        transform-scale: area.pressed && root.enabled ? 0.97 : 1;
        background: root.danger
            ? rgba(244, 63, 94, 0.102)
            : ((root.selected || root.primary)
                ? #778afa18
                : (root.quiet ? transparent : #ffffff05));
        border-width: 1px;
        border-color: root.danger
            ? rgba(244, 63, 94, 0.333)
            : ((root.selected || root.primary) ? rgba(158, 175, 255, 0.208) : #292e3d);
        border-radius: 8px;
        animate background, border-color, opacity, transform-scale {
            duration: Motion.fast;
            easing: ease-out;
        }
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
        area := TouchArea {
            clicked => { if (root.enabled) { root.clicked(); } }
        }
    }

    component ManagerIconButton inherits Rectangle {
        in property<string> icon;
        in property<bool> danger;
        callback clicked();

        width: 30px;
        height: 30px;
        transform-scale: area.pressed ? 0.94 : 1;
        background: area.has-hover ? (root.danger ? rgba(244, 63, 94, 0.102) : #ffffff12) : transparent;
        border-radius: 7px;
        animate background, transform-scale { duration: Motion.fast; easing: ease-out; }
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
        in property<image> icon-image;
        in property<bool> has-icon-image;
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
                clip: true;
                background: #778afa18;
                border-width: 1px;
                border-color: rgba(158, 175, 255, 0.133);
                border-radius: 12px;
                if root.has-icon-image: Image {
                    width: 100%;
                    height: 100%;
                    source: root.icon-image;
                    image-fit: contain;
                }
                if !root.has-icon-image: Text {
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
        animate border-color { duration: Motion.fast; easing: ease-out; }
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

    component CatalogSearchInput inherits Rectangle {
        in-out property<string> text;
        in property<string> placeholder;
        in property<string> hint;
        callback edited(string);

        public function focus-input() {
            input.focus();
        }

        height: 36px;
        background: rgb(11, 14, 21);
        border-width: 1px;
        border-color: input.has-focus ? #8296ff88 : #292e3d;
        border-radius: 10px;
        animate border-color { duration: Motion.fast; easing: ease-out; }
        HorizontalLayout {
            padding-left: 10px;
            padding-right: 9px;
            spacing: 8px;
            Text {
                text: "⌕";
                color: #60687c;
                font-size: 16px;
                vertical-alignment: center;
            }
            Rectangle {
                horizontal-stretch: 1;
                height: 100%;
                Text {
                    x: 0px;
                    y: 0px;
                    width: 100%;
                    height: 100%;
                    text: root.text == "" ? root.placeholder : "";
                    color: #60687c;
                    font-size: 12px;
                    vertical-alignment: center;
                    overflow: elide;
                }
                input := TextInput {
                    x: 0px;
                    y: 0px;
                    width: 100%;
                    height: 100%;
                    text <=> root.text;
                    color: #f0f2f8;
                    font-size: 12px;
                    single-line: true;
                    vertical-alignment: center;
                    selection-background-color: #3d3d5c;
                    selection-foreground-color: #ffffff;
                    edited => { root.edited(self.text); }
                }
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

    component CatalogInput inherits Rectangle {
        in-out property<string> text;
        in property<bool> invalid;
        callback edited(string);

        public function focus-input() {
            input.focus();
        }

        height: 34px;
        background: rgb(11, 14, 21);
        border-width: 1px;
        border-color: input.has-focus ? #8296ff88 : (root.invalid ? rgba(244, 63, 94, 0.533) : #292e3d);
        border-radius: 8px;
        animate border-color { duration: Motion.fast; easing: ease-out; }
        input := TextInput {
            x: 9px;
            width: parent.width - 18px;
            height: 100%;
            text <=> root.text;
            color: #f0f2f8;
            font-size: 12px;
            single-line: true;
            vertical-alignment: center;
            selection-background-color: #3d3d5c;
            selection-foreground-color: #ffffff;
            edited => { root.edited(self.text); }
        }
    }

    component CatalogIconButton inherits Rectangle {
        in property<string> icon;
        in property<bool> danger;
        in property<bool> enabled: true;
        callback clicked();

        width: 28px;
        height: 28px;
        opacity: root.enabled ? 1 : 0.35;
        transform-scale: area.pressed && root.enabled ? 0.94 : 1;
        background: area.has-hover && root.enabled
            ? (root.danger ? rgba(244, 63, 94, 0.102) : #ffffff10)
            : #ffffff05;
        border-width: 1px;
        border-color: area.has-hover && root.enabled && root.danger ? rgba(244, 63, 94, 0.333) : #292e3d;
        border-radius: 8px;
        animate background, border-color, opacity, transform-scale {
            duration: Motion.fast;
            easing: ease-out;
        }
        Text {
            width: 100%;
            height: 100%;
            text: root.icon;
            color: root.danger && area.has-hover && root.enabled ? #fda4af : #8c93a8;
            font-family: "Segoe UI Symbol";
            font-size: 12px;
            horizontal-alignment: center;
            vertical-alignment: center;
        }
        area := TouchArea {
            clicked => { if (root.enabled) { root.clicked(); } }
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
            animate background, border-color { duration: Motion.fast; easing: ease-out; }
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
        in property<bool> shown;
        in property<duration> enter-delay: 0ms;

        opacity: root.shown ? 1 : 0;
        background: root.selected
            ? @linear-gradient(90deg, #7188fa22 0%, #7188fa0b 100%)
            : (root.favorite ? #f5cb7908 : #ffffff05);
        border-width: 1px;
        border-color: root.selected ? #94a6ff45 : transparent;
        border-radius: 10px;
        animate background, border-color {
            duration: Motion.fast;
            easing: ease-out;
        }
        animate opacity {
            duration: Motion.enter;
            delay: root.enter-delay;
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
        in property<image> app-icon;
        in property<bool> has-app-icon;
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
        property<float> search-reveal: root.searching ? 1 : 0;
        animate search-reveal {
            duration: root.searching ? Motion.enter : Motion.exit;
            easing: root.searching ? ease-out : ease-in;
        }

        Rectangle {
            width: 100%;
            height: 100%;
            background: transparent;
            opacity: root.overlay-open ? 1 : 0;
            y: root.overlay-open ? 0px : 4px;
            animate opacity, y {
                duration: root.overlay-open ? Motion.enter : Motion.exit;
                easing: root.overlay-open ? ease-out : ease-in;
            }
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
                icon-image: root.app-icon;
                has-icon-image: root.has-app-icon;
                title: "Shortcuts";
                subtitle: root.status;
                pill: "LIVE";
                pill-accent: true;
            }
            Rectangle {
                width: 100%;
                height: 39px * root.search-reveal;
                clip: true;
                SearchField {
                    width: 100%;
                    height: 39px;
                    opacity: root.search-reveal;
                    query: root.query;
                    placeholder: "Search shortcuts…";
                    focused: root.searching;
                    hint: "ESC";
                }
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
                        shown: root.overlay-open;
                        enter-delay: min(idx, 4) * Motion.stagger;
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
                        - 49px * root.search-reveal
                ));
                content-height: ((root.entries.length + 2) / 3) * 102px;
                content-y: min(0px, 90px - root.scroll-row * 102px);
                animate content-y { duration: Motion.enter; easing: ease-out; }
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
                            shown: root.overlay-open;
                            enter-delay: min(row * 3 + column, 5) * Motion.stagger;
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
        in property<int> entry-count;
        in property<int> entry-offset;
        in property<int> pinned-offset;
        in property<int> pinned-current;
        in property<int> entry-current;
        in property<string> preview-title;
        in property<string> preview-content;
        in property<string> preview-kind;
        in property<bool> preview-monospace;
        in property<image> preview-image;
        in property<bool> has-preview-image;
        in property<bool> snippet-editor-open;
        in property<bool> snippet-editor-new;
        in property<bool> clipboard-editor-mode;
        in property<int> clipboard-cursor-end;
        in-out property<string> snippet-title;
        in-out property<string> snippet-content;
        in-out property<string> snippet-tags;
        in property<string> snippet-editor-error;
        in property<bool> delete-confirmation;
        in property<string> delete-title;
        in property<string> quick-primary-label;
        in property<string> quick-status;
        in property<bool> quick-status-error;
        in property<bool> quick-menu-open;
        in property<[string]> quick-actions;
        in property<int> quick-menu-selected;
        callback action(int, int, string, string, string);
        callback quick-action(int, int);

        property<float> search-reveal: root.snippet-mode || root.search-open ? 1 : 0;
        property<bool> quick-visible: root.quick-primary-label != "" || root.quick-status != "" || root.quick-menu-open;
        property<float> preview-progress: root.preview-content == "" ? 0 : 1;
        property<color> preview-kind-accent: root.preview-kind == "JSON" ? #fcd34d
            : root.preview-kind == "XML/HTML" ? #fda4af
            : root.preview-kind == "Codice" ? #84d9b2
            : root.preview-kind == "Link" ? #c7cff5
            : root.preview-kind == "Email" ? #7dd3fc
            : #b7bfd6;
        property<color> preview-kind-border: root.preview-kind == "JSON" ? #f59e0b55
            : root.preview-kind == "XML/HTML" ? #f43f5e55
            : root.preview-kind == "Codice" ? #84d9b233
            : root.preview-kind == "Link" ? rgba(158, 175, 255, 0.271)
            : root.preview-kind == "Email" ? rgba(14, 165, 233, 0.333)
            : #34394a;
        property<color> preview-kind-background: root.preview-kind == "JSON" ? #f59e0b1a
            : root.preview-kind == "XML/HTML" ? #f43f5e1a
            : root.preview-kind == "Codice" ? #84d9b210
            : root.preview-kind == "Link" ? #778afa1a
            : root.preview-kind == "Email" ? rgba(14, 165, 233, 0.102)
            : #ffffff08;
        property<float> snippet-editor-progress: root.snippet-editor-open ? 1 : 0;
        property<float> delete-progress: root.delete-confirmation ? 1 : 0;
        property<float> empty-progress: pinned-entries.length + entries.length == 0 ? 1 : 0;
        property<float> snippet-error-progress: root.snippet-editor-error == "" ? 0 : 1;
        animate search-reveal {
            duration: root.snippet-mode || root.search-open ? Motion.enter : Motion.exit;
            easing: root.snippet-mode || root.search-open ? ease-out : ease-in;
        }
        animate preview-progress {
            duration: root.preview-content == "" ? Motion.exit : Motion.enter;
            easing: root.preview-content == "" ? ease-in : ease-out;
        }
        animate snippet-editor-progress {
            duration: root.snippet-editor-open ? Motion.structural : Motion.structural-exit;
            easing: root.snippet-editor-open ? ease-out : ease-in;
        }
        animate delete-progress {
            duration: root.delete-confirmation ? Motion.structural : Motion.structural-exit;
            easing: root.delete-confirmation ? ease-out : ease-in;
        }
        animate empty-progress {
            duration: pinned-entries.length + entries.length == 0 ? Motion.enter : Motion.exit;
            easing: ease-out;
        }
        animate snippet-error-progress {
            duration: Motion.enter;
            easing: ease-out;
        }

        changed snippet-editor-open => {
            if (snippet-editor-open) {
                if (clipboard-editor-mode) {
                    snippet-content-input.focus();
                    snippet-content-input.set-selection-offsets(root.clipboard-cursor-end, root.clipboard-cursor-end);
                } else {
                    snippet-title-input.focus();
                }
            } else {
                manager-key-scope.focus();
            }
        }

        public function focus-history-manager() {
            manager-key-scope.focus();
        }

        public function focus-snippet-editor() {
            if (root.clipboard-editor-mode) {
                snippet-content-input.focus();
                snippet-content-input.set-selection-offsets(root.clipboard-cursor-end, root.clipboard-cursor-end);
            } else {
                snippet-title-input.focus();
            }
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
                } else if (!root.delete-confirmation && event.modifiers.control
                    && !event.modifiers.alt && (event.text == "k" || event.text == "K")) {
                    if (!event.repeat) {
                        root.quick-action(1, -1);
                    }
                    accept
                } else if (!root.delete-confirmation && event.modifiers.control
                    && !event.modifiers.alt && event.text == Key.Return) {
                    if (!event.repeat) {
                        root.quick-action(0, -1);
                    }
                    accept
                } else if (root.quick-menu-open) {
                    if (event.text == Key.UpArrow) {
                        if (!event.repeat) {
                            root.quick-action(4, -1);
                        }
                        accept
                    } else if (event.text == Key.DownArrow) {
                        if (!event.repeat) {
                            root.quick-action(5, -1);
                        }
                        accept
                    } else if (event.text == Key.Return) {
                        if (!event.repeat) {
                            root.quick-action(3, -1);
                        }
                        accept
                    } else if (event.text == Key.Escape) {
                        if (!event.repeat) {
                            root.quick-action(2, -1);
                        }
                        accept
                    } else if (event.text == Key.Tab) {
                        if (!event.repeat) {
                            root.quick-action(2, -1);
                        }
                        accept
                    } else {
                        accept
                    }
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
                } else if (event.text == Key.F3) {
                    if (!event.repeat && !root.snippet-mode) {
                        root.action(20, -1, "", "", "");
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
                    height: 39px * root.search-reveal;
                    clip: true;
                    HorizontalLayout {
                        width: 100%;
                        height: 39px;
                        spacing: 8px;
                        Rectangle {
                            horizontal-stretch: 1;
                            height: 39px;
                            opacity: root.search-open ? 1 : 0;
                            clip: true;
                            animate opacity { duration: Motion.enter; easing: ease-out; }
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
                    width: root.width - 40px - 264px * root.preview-progress;
                    alignment: start;
                    spacing: 5px;
                    SectionLabel { label: "FISSATI"; }
                    ScrollView {
                        width: 100%;
                        height: min(pinned-entries.length * 53px, 120px);
                        content-height: pinned-entries.length * 53px;
                        content-y: min(0px, self.height - (root.pinned-current + 1) * 53px);
                        animate content-y { duration: Motion.enter; easing: ease-out; }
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
                                animate background, border-color { duration: Motion.fast; easing: ease-out; }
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
                    width: root.width - 40px - 264px * root.preview-progress;
                    alignment: start;
                    vertical-stretch: 1;
                    spacing: 5px;
                    SectionLabel {
                        label: root.snippet-mode ? "SNIPPET" : "RECENTI";
                        count: "· " + root.entry-count + (root.entry-count == 1 ? " elemento" : " elementi");
                    }
                    ScrollView {
                        width: 100%;
                        height: max(
                            80px,
                            root.height - 189px
                                - 39px * root.search-reveal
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
                        animate content-y { duration: Motion.enter; easing: ease-out; }
                        VerticalLayout {
                            width: 100%;
                            height: entries.length * (root.snippet-mode ? 77px : 53px);
                            alignment: start;
                            spacing: 5px;
                            for entry[idx] in entries: Rectangle {
                                width: 100%;
                                height: root.snippet-mode ? 72px : 48px;
                                background: idx == root.entry-current
                                    ? @linear-gradient(90deg, #7188fa22 0%, #7188fa0b 100%)
                                    : #ffffff04;
                                border-width: 1px;
                                border-color: idx == root.entry-current ? #94a6ff45 : #ffffff00;
                                border-radius: 10px;
                                opacity: idx == root.entry-current ? 1 : 0.92;
                                animate background, border-color, opacity { duration: Motion.fast; easing: ease-out; }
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
                                            color: idx == root.entry-current ? #f0f2f8 : #c5cada;
                                            font-size: 12px;
                                            font-weight: idx == root.entry-current ? 650 : 550;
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
                                        clicked => { root.action(3, root.entry-offset + idx, "", "", ""); }
                                    }
                                    ManagerIconButton {
                                        icon: "✕";
                                        danger: true;
                                        clicked => { root.action(4, root.entry-offset + idx, "", "", ""); }
                                    }
                                }
                            }
                        }
                    }
                }

                EmptyState {
                    visible: pinned-entries.length + entries.length == 0;
                    opacity: root.empty-progress;
                    width: root.width - 40px - 264px * root.preview-progress;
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
                x: root.width - 264px * root.preview-progress;
                y: 137px + 39px * root.search-reveal;
                width: 250px;
                height: root.height - 56px - 137px - 39px * root.search-reveal;
                opacity: root.preview-progress;
                background: #1b2030f5;
                border-width: 1px;
                border-color: #8799dc55;
                border-radius: 12px;
                drop-shadow-color: #00000080;
                drop-shadow-blur: 24px;
                drop-shadow-offset-y: 10px;
                VerticalLayout {
                    x: 14px;
                    y: 14px;
                    width: parent.width - 28px;
                    height: parent.height - 28px;
                    spacing: 9px;
                    HorizontalLayout {
                        height: 20px;
                        spacing: 7px;
                        alignment: start;
                        Text {
                            text: root.preview-title;
                            color: #dce2ff;
                            font-size: 12px;
                            font-weight: 650;
                            overflow: elide;
                            horizontal-stretch: 1;
                            vertical-alignment: center;
                        }
                        Rectangle {
                            visible: root.preview-kind != "";
                            width: kind-badge-layout.preferred-width + 12px;
                            height: 18px;
                            background: root.preview-kind-background;
                            border-width: 1px;
                            border-color: root.preview-kind-border;
                            border-radius: 5px;
                            kind-badge-layout := HorizontalLayout {
                                padding-left: 6px;
                                padding-right: 6px;
                                Text {
                                    text: root.preview-kind;
                                    color: root.preview-kind-accent;
                                    font-size: 9px;
                                    font-weight: 700;
                                    vertical-alignment: center;
                                }
                            }
                        }
                    }
                    if root.has-preview-image: Image {
                        vertical-stretch: 1;
                        width: 100%;
                        source: root.preview-image;
                        image-fit: contain;
                    }
                    if root.has-preview-image: Text {
                        text: root.preview-content;
                        color: #8c93a8;
                        font-size: 10px;
                        horizontal-alignment: center;
                        overflow: elide;
                    }
                    if !root.has-preview-image: ScrollView {
                        vertical-stretch: 1;
                        Text {
                            y: 0px;
                            width: 100%;
                            text: root.preview-content;
                            color: #e2e5ef;
                            font-family: root.preview-monospace ? "Consolas" : "Segoe UI";
                            font-size: root.preview-monospace ? 10.5px : 11px;
                            wrap: word-wrap;
                            horizontal-alignment: left;
                            vertical-alignment: top;
                        }
                    }
                    if root.quick-visible: Rectangle {
                        height: root.quick-status != "" && root.quick-primary-label != "" ? 75px
                            : root.quick-status != "" ? 36px
                            : 32px;
                        background: transparent;
                        quick-bar-layout := VerticalLayout {
                            width: 100%;
                            height: 100%;
                            spacing: 7px;
                            if root.quick-status != "": Rectangle {
                                height: 36px;
                                background: root.quick-status-error
                                    ? rgba(244, 63, 94, 0.078)
                                    : #17241f99;
                                border-width: 1px;
                                border-color: root.quick-status-error ? #f43f5e55 : #84d9b22b;
                                border-radius: 7px;
                                Text {
                                    x: 8px;
                                    y: 6px;
                                    width: parent.width - 16px;
                                    height: parent.height - 12px;
                                    text: root.quick-status;
                                    color: root.quick-status-error ? #fda4af : #84d9b2;
                                    font-size: 10px;
                                    wrap: word-wrap;
                                    overflow: elide;
                                    vertical-alignment: center;
                                }
                            }
                            if root.quick-primary-label != "": HorizontalLayout {
                                height: 32px;
                                spacing: 5px;
                                Rectangle {
                                    horizontal-stretch: 1;
                                    height: 32px;
                                    background: quick-primary-touch.has-hover
                                        ? rgba(113, 136, 250, 0.24)
                                        : rgba(113, 136, 250, 0.12);
                                    border-width: 1px;
                                    border-color: rgba(158, 175, 255, 0.208);
                                    border-radius: 8px;
                                    HorizontalLayout {
                                        padding-left: 8px;
                                        padding-right: 8px;
                                        spacing: 6px;
                                        Text {
                                            horizontal-stretch: 1;
                                            text: root.quick-primary-label;
                                            color: #dce2ff;
                                            font-size: 10px;
                                            font-weight: 650;
                                            vertical-alignment: center;
                                            overflow: elide;
                                        }
                                        Text {
                                            text: "Ctrl+Invio";
                                            color: #aeb6cc;
                                            font-size: 8px;
                                            vertical-alignment: center;
                                        }
                                    }
                                    quick-primary-touch := TouchArea {
                                        clicked => { root.quick-action(0, -1); }
                                    }
                                }
                                Rectangle {
                                    width: 32px;
                                    height: 32px;
                                    background: quick-more-touch.has-hover ? #ffffff0d : #ffffff05;
                                    border-width: 1px;
                                    border-color: #292e3d;
                                    border-radius: 8px;
                                    Text {
                                        width: 100%;
                                        height: 100%;
                                        text: "⋯";
                                        color: #8c93a8;
                                        font-family: "Segoe UI Symbol";
                                        font-size: 14px;
                                        horizontal-alignment: center;
                                        vertical-alignment: center;
                                    }
                                    quick-more-touch := TouchArea {
                                        clicked => { root.quick-action(1, -1); }
                                    }
                                }
                            }
                        }
                        if root.quick-menu-open && root.quick-actions.length > 0: Rectangle {
                            x: 0px;
                            y: -self.height - 6px;
                            width: parent.width;
                            height: 36px + root.quick-actions.length * 34px;
                            background: #11141df2;
                            border-width: 1px;
                            border-color: #8799dc55;
                            border-radius: 10px;
                            drop-shadow-color: #00000080;
                            drop-shadow-blur: 20px;
                            drop-shadow-offset-y: 6px;
                            VerticalLayout {
                                x: 6px;
                                y: 6px;
                                width: parent.width - 12px;
                                height: parent.height - 12px;
                                spacing: 4px;
                                Text {
                                    height: 14px;
                                    text: "AZIONI RAPIDE";
                                    color: #60687c;
                                    font-size: 8px;
                                    font-weight: 750;
                                    letter-spacing: 1px;
                                    vertical-alignment: center;
                                }
                                for action[idx] in root.quick-actions: Rectangle {
                                    height: 30px;
                                    background: idx == root.quick-menu-selected
                                        ? @linear-gradient(90deg, #7188fa22 0%, #7188fa0b 100%)
                                        : transparent;
                                    border-width: 1px;
                                    border-color: idx == root.quick-menu-selected ? #94a6ff45 : transparent;
                                    border-radius: 7px;
                                    HorizontalLayout {
                                        padding-left: 7px;
                                        padding-right: 7px;
                                        spacing: 7px;
                                        Text {
                                            horizontal-stretch: 1;
                                            text: action;
                                            color: idx == root.quick-menu-selected ? #f0f2f8 : #c5cada;
                                            font-size: 10px;
                                            vertical-alignment: center;
                                            overflow: elide;
                                        }
                                        Text {
                                            text: "Invio";
                                            color: #aeb6cc;
                                            font-size: 8px;
                                            vertical-alignment: center;
                                        }
                                    }
                                    TouchArea {
                                        clicked => { root.quick-action(3, idx); }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        WindowFooter {
            x: 0px;
            y: root.height - 32px;
            width: 100%;
            keys: root.snippet-mode
                ? (root.delete-confirmation ? ["Invio", "Esc"] : ["↑ ↓", "Invio", "F2", "Ins", "Del", "Ctrl+Invio", "Ctrl+K", "Tab"])
                : ["↑ ↓", "F2", "F3", "Invio", "Del", "Spazio", "Ctrl+Invio", "Ctrl+K", "Tab", "Esc"];
            labels: root.snippet-mode
                ? (root.delete-confirmation ? ["conferma eliminazione", "annulla"] : ["naviga", "incolla", "modifica", "nuovo", "elimina", "azione", "menu", "Clipboard"])
                : ["naviga", "modifica", "fissa", "ripristina", "elimina", "cerca", "azione", "menu", "Snippet", "ricerca/chiudi"];
        }

        snippet-editor-overlay := Rectangle {
            visible: root.snippet-editor-open || root.snippet-editor-progress > 0;
            opacity: root.snippet-editor-progress;
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            background: #05070bcc;

            Rectangle {
                x: (root.width - self.width) / 2;
                y: (root.height - self.height) / 2 + (1 - root.snippet-editor-progress) * 8px;
                width: min(520px, root.width - 28px);
                height: min(480px, root.height - 56px);
                transform-scale: 0.98 + 0.02 * root.snippet-editor-progress;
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
                            text: root.clipboard-editor-mode ? "Modifica elemento" : (root.snippet-title == "" ? "Nuovo snippet" : "Modifica snippet");
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: root.clipboard-editor-mode
                                ? "Modifica il testo salvato. L'elemento resta nella posizione attuale e conserva il fissaggio."
                                : "Aggiungi un testo e, se vuoi, uno o più hashtag.";
                            color: #8c93a8;
                            font-size: 12px;
                            wrap: word-wrap;
                        }
                        if root.snippet-editor-error != "": Text {
                            opacity: root.snippet-error-progress;
                            text: root.snippet-editor-error;
                            color: #fda4af;
                            font-size: 11px;
                            wrap: word-wrap;
                        }
                        Text { visible: !root.clipboard-editor-mode; text: "Nome"; color: #8c93a8; font-size: 11px; }
                        Rectangle {
                            visible: !root.clipboard-editor-mode;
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
                        Text {
                            text: root.clipboard-editor-mode ? "Testo dell'elemento" : "Testo da incollare";
                            color: #8c93a8;
                            font-size: 11px;
                        }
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
                        Text {
                            visible: !root.clipboard-editor-mode;
                            text: "Tag separati da virgola (es. #lavoro, #email)";
                            color: #8c93a8;
                            font-size: 11px;
                        }
                        Rectangle {
                            visible: !root.clipboard-editor-mode;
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
                                label: !root.clipboard-editor-mode && root.snippet-editor-new
                                    ? "Aggiungi snippet (Ctrl+S)"
                                    : "Salva modifiche (Ctrl+S)";
                                primary: true;
                                clicked => { root.action(5, -1, root.snippet-title, root.snippet-content, root.snippet-tags); }
                            }
                        }
                    }
                }
            }
        }

        Rectangle {
            visible: root.delete-confirmation || root.delete-progress > 0;
            opacity: root.delete-progress;
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            background: #05070bcc;
            Rectangle {
                x: (root.width - self.width) / 2;
                y: (root.height - self.height) / 2 + (1 - root.delete-progress) * 8px;
                width: min(520px, root.width - 28px);
                height: 196px;
                transform-scale: 0.98 + 0.02 * root.delete-progress;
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

    component CatalogProfileItem inherits Rectangle {
        in property<CatalogProfileRow> item;
        callback clicked();

        width: 100%;
        height: 44px;
        background: root.item.selected
            ? @linear-gradient(90deg, #7188fa22 0%, #7188fa0b 100%)
            : (area.has-hover ? #ffffff09 : #ffffff04);
        border-width: 1px;
        border-color: root.item.selected ? #94a6ff45 : #ffffff00;
        border-radius: 9px;
        animate background, border-color { duration: Motion.fast; easing: ease-out; }
        HorizontalLayout {
            x: 8px;
            y: 7px;
            width: parent.width - 16px;
            height: 30px;
            spacing: 9px;
            Rectangle {
                width: 29px;
                height: 29px;
                clip: true;
                background: #778afa18;
                border-width: 1px;
                border-color: rgba(158, 175, 255, 0.133);
                border-radius: 8px;
                if root.item.has-icon: Image {
                    width: 100%;
                    height: 100%;
                    source: root.item.icon;
                    image-fit: contain;
                }
                if !root.item.has-icon: Text {
                    width: 100%;
                    height: 100%;
                    text: root.item.initial;
                    color: rgb(158, 175, 255);
                    font-size: 12px;
                    font-weight: 700;
                    horizontal-alignment: center;
                    vertical-alignment: center;
                }
            }
            VerticalLayout {
                horizontal-stretch: 1;
                alignment: center;
                cross-axis-alignment: stretch;
                spacing: 2px;
                HorizontalLayout {
                    spacing: 5px;
                    alignment: stretch;
                    Text {
                        horizontal-stretch: 1;
                        text: root.item.name;
                        color: root.item.selected ? #f0f2f8 : #c5cada;
                        font-size: 12px;
                        font-weight: root.item.selected ? 650 : 550;
                        vertical-alignment: center;
                        overflow: elide;
                    }
                    if root.item.custom: Rectangle {
                        width: custom-label.preferred-width + 8px;
                        height: 13px;
                        background: #84d9b210;
                        border-width: 1px;
                        border-color: #84d9b233;
                        border-radius: 4px;
                        custom-label := HorizontalLayout {
                            padding-left: 4px;
                            padding-right: 4px;
                            Text {
                                text: "Personale";
                                color: #84d9b2;
                                font-size: 8px;
                                font-weight: 700;
                                vertical-alignment: center;
                            }
                        }
                    }
                }
                Text {
                    text: root.item.meta;
                    color: #60687c;
                    font-size: 10px;
                    overflow: elide;
                }
            }
        }
        area := TouchArea {
            clicked => { root.clicked(); }
        }
    }

    component CatalogShortcutItem inherits Rectangle {
        in property<CatalogShortcutRow> item;
        callback clicked();
        callback favorite-clicked();

        width: 100%;
        height: 46px;
        background: root.item.selected
            ? @linear-gradient(90deg, #7188fa22 0%, #7188fa0b 100%)
            : (area.has-hover ? #ffffff09 : #ffffff04);
        border-width: 1px;
        border-color: root.item.selected ? #94a6ff45 : #ffffff00;
        border-radius: 10px;
        animate background, border-color { duration: Motion.fast; easing: ease-out; }
        area := TouchArea {
            clicked => { root.clicked(); }
        }
        HorizontalLayout {
            x: 9px;
            y: 0px;
            width: parent.width - 16px;
            height: 46px;
            spacing: 10px;
            alignment: stretch;
            VerticalLayout {
                horizontal-stretch: 0;
                alignment: center;
                cross-axis-alignment: start;
                HorizontalLayout {
                    spacing: 4px;
                    alignment: start;
                    for key in root.item.keys: ShortcutKeycap {
                        label: key;
                    }
                }
            }
            VerticalLayout {
                horizontal-stretch: 1;
                alignment: center;
                cross-axis-alignment: stretch;
                spacing: 2px;
                Text {
                    text: root.item.description;
                    color: root.item.selected ? #f0f2f8 : #c5cada;
                    font-size: 12px;
                    font-weight: root.item.selected ? 650 : 550;
                    horizontal-alignment: left;
                    overflow: elide;
                }
                Text {
                    text: root.item.detail;
                    color: #60687c;
                    font-size: 10px;
                    horizontal-alignment: left;
                    overflow: elide;
                }
            }
            VerticalLayout {
                horizontal-stretch: 0;
                alignment: center;
                width: 28px;
                Rectangle {
                    width: 28px;
                    height: 28px;
                    background: fav-area.has-hover || root.item.starred ? #f5cb7912 : transparent;
                    border-radius: 7px;
                    animate background { duration: Motion.fast; easing: ease-out; }
                    Text {
                        width: 100%;
                        height: 100%;
                        text: root.item.starred ? "★" : "☆";
                        color: root.item.starred || fav-area.has-hover ? #f5cb79 : #7d8499;
                        transform-scale: root.item.starred ? 1.08 : 1;
                        font-family: "Segoe UI Symbol";
                        font-size: 14px;
                        horizontal-alignment: center;
                        vertical-alignment: center;
                        animate color, transform-scale { duration: Motion.fast; easing: ease-out; }
                    }
                    fav-area := TouchArea {
                        clicked => { root.favorite-clicked(); }
                    }
                }
            }
        }
    }

    export component CatalogEditor inherits Window {
        title: "ShortcutBuddy — Catalogo";
        default-font-family: "Segoe UI";
        no-frame: true;
        always-on-top: true;
        preferred-width: 1060px;
        preferred-height: 760px;
        min-width: 900px;
        min-height: 600px;
        background: #11141d;

        in-out property<string> app-name;
        in-out property<string> display-name;
        in-out property<string> description;
        in-out property<string> filter;
        in-out property<string> profile-filter;
        in property<string> keys;
        in property<[string]> key-tokens;
        in property<[string]> capture-tokens;
        in property<[string]> default-key-tokens;
        in property<string> subtitle;
        in property<string> status;
        in property<int> status-tone;
        in property<[CatalogProfileRow]> profiles;
        in property<string> profile-count;
        in property<int> current-profile;
        in property<string> profile-name;
        in property<string> profile-exe;
        in property<image> profile-icon;
        in property<bool> profile-has-icon;
        in property<string> profile-initial;
        in property<string> profile-kind;
        in property<bool> profile-custom;
        in property<bool> profile-deletable;
        in property<bool> has-profile;
        in property<string> shortcut-count;
        in property<[CatalogShortcutRow]> shortcuts;
        in property<bool> has-shortcuts;
        in property<string> empty-title;
        in property<string> empty-hint;
        in property<int> current-shortcut;
        in property<bool> has-editor;
        in property<string> editor-title;
        in property<string> editor-save-label;
        in property<string> editor-kind;
        in property<bool> editor-custom;
        in property<bool> editor-existing;
        in property<bool> editor-starred;
        in property<string> editor-uses;
        in property<string> description-error;
        in property<string> keys-error;
        in property<bool> capture-active;
        in property<string> capture-hint;
        in property<bool> capture-warn;
        in property<bool> has-defaults;
        in property<bool> restore-enabled;
        in property<string> default-hint;
        in property<bool> shortcut-selected;
        in property<bool> shortcut-deletable;
        in property<bool> dirty;
        in property<string> editor-note;
        in property<bool> profile-dialog-open;
        in property<string> profile-dialog-title;
        in property<string> profile-name-error;
        in property<string> profile-app-error;
        in property<image> profile-icon-draft;
        in property<bool> profile-icon-draft-has;
        in property<string> profile-icon-initial;
        in property<string> profile-icon-status;
        in property<string> profile-icon-error;
        in property<bool> profile-icon-reset-enabled;
        in property<bool> delete-profile-open;
        in property<string> delete-profile-name;
        in property<string> delete-profile-detail;
        in property<bool> delete-shortcut-open;
        in property<string> delete-shortcut-name;

        callback action(int, int, string, string);

        property<float> editor-progress: root.has-editor ? 1 : 0;
        property<float> status-visible: root.status == "" ? 0 : 1;
        property<float> profile-dialog-progress: root.profile-dialog-open ? 1 : 0;
        property<float> delete-profile-progress: root.delete-profile-open ? 1 : 0;
        property<float> delete-shortcut-progress: root.delete-shortcut-open ? 1 : 0;
        property<float> description-error-progress: root.description-error == "" ? 0 : 1;
        property<float> keys-error-progress: root.keys-error == "" ? 0 : 1;
        property<float> profile-name-error-progress: root.profile-name-error == "" ? 0 : 1;
        property<float> profile-app-error-progress: root.profile-app-error == "" ? 0 : 1;
        animate editor-progress {
            duration: root.has-editor ? Motion.structural : Motion.structural-exit;
            easing: root.has-editor ? ease-out : ease-in;
        }
        animate status-visible {
            duration: root.status == "" ? Motion.exit : Motion.enter;
            easing: root.status == "" ? ease-in : ease-out;
        }
        animate profile-dialog-progress {
            duration: root.profile-dialog-open ? Motion.structural : Motion.structural-exit;
            easing: root.profile-dialog-open ? ease-out : ease-in;
        }
        animate delete-profile-progress {
            duration: root.delete-profile-open ? Motion.structural : Motion.structural-exit;
            easing: root.delete-profile-open ? ease-out : ease-in;
        }
        animate delete-shortcut-progress {
            duration: root.delete-shortcut-open ? Motion.structural : Motion.structural-exit;
            easing: root.delete-shortcut-open ? ease-out : ease-in;
        }
        animate description-error-progress {
            duration: Motion.enter;
            easing: ease-out;
        }
        animate keys-error-progress {
            duration: Motion.enter;
            easing: ease-out;
        }
        animate profile-name-error-progress {
            duration: Motion.enter;
            easing: ease-out;
        }
        animate profile-app-error-progress {
            duration: Motion.enter;
            easing: ease-out;
        }

        changed profile-dialog-open => {
            if (root.profile-dialog-open) {
                profile-name-input.focus-input();
            } else if (!root.delete-profile-open && !root.delete-shortcut-open) {
                catalog-key-scope.focus();
            }
        }

        changed delete-profile-open => {
            if (root.delete-profile-open) {
                delete-profile-scope.focus();
            } else if (!root.profile-dialog-open && !root.delete-shortcut-open) {
                catalog-key-scope.focus();
            }
        }

        changed delete-shortcut-open => {
            if (root.delete-shortcut-open) {
                delete-shortcut-scope.focus();
            } else if (!root.profile-dialog-open && !root.delete-profile-open) {
                catalog-key-scope.focus();
            }
        }

        public function focus-capture-scope() {
            catalog-key-scope.focus();
        }

        public function focus-profile-app-input() {
            profile-app-input.focus-input();
        }

        public function focus-profile-display-input() {
            profile-name-input.focus-input();
        }

        public function focus-shortcut-filter-input() {
            shortcut-filter-input.focus-input();
        }

        public function focus-profile-filter-input() {
            profile-filter-input.focus-input();
        }

        public function focus-description-input() {
            editor-description-input.focus-input();
        }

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

        catalog-key-scope := FocusScope {
            x: 0px;
            y: 0px;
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
                if (root.profile-dialog-open || root.delete-profile-open || root.delete-shortcut-open) {
                    reject
                } else if (root.capture-active) {
                    reject
                } else if (event.text == Key.Escape) {
                    if (!event.repeat) { root.action(30, 0, "", ""); }
                    accept
                } else if (event.modifiers.control && !event.modifiers.alt
                    && (event.text == "s" || event.text == "S")) {
                    if (!event.repeat) {
                        root.action(16, 0, root.keys, root.description);
                    }
                    accept
                } else if (event.text == Key.F2) {
                    if (!event.repeat) { root.action(31, 0, "", ""); }
                    accept
                } else if (event.text == Key.UpArrow) {
                    root.action(27, -1, "", "");
                    accept
                } else if (event.text == Key.DownArrow) {
                    root.action(27, 1, "", "");
                    accept
                } else if (event.text == Key.Tab) {
                    if (!event.repeat) { root.action(28, 0, "", ""); }
                    accept
                } else if (event.text == Key.Return) {
                    if (!event.repeat) { root.action(29, 0, "", ""); }
                    accept
                } else {
                    reject
                }
            }

        VerticalLayout {
            x: 0px;
            y: 0px;
            width: 100%;
            height: root.height - 32px;
            spacing: 0px;
            alignment: start;
            Rectangle {
                height: 72px;
                width: 100%;
                WindowMoveArea {
                    x: 0px;
                    y: 0px;
                    width: parent.width - 48px;
                    height: 100%;
                }
                WindowHeader {
                    x: 20px;
                    y: 19px;
                    width: parent.width - 40px;
                    height: 38px;
                    icon: "▤";
                    title: "Catalogo";
                    subtitle: root.subtitle;
                    pill: "";
                }
                ManagerIconButton {
                    x: parent.width - 38px;
                    y: 16px;
                    width: 28px;
                    height: 28px;
                    icon: "×";
                    danger: true;
                    clicked => { root.action(11, 0, "", ""); }
                }
            }
            body := Rectangle {
                height: root.height - 132px + (1 - root.status-visible) * 28px;
                width: 100%;
                background: transparent;
                clip: true;
                Rectangle {
                    y: 0px;
                    width: 100%;
                    height: 1px;
                    background: #ffffff0b;
                }
                Rectangle {
                    x: 0px;
                    y: 1px;
                    width: 212px;
                    height: body.height - 1px;
                    background: #0d1017aa;
                }
                Rectangle {
                    x: 211px;
                    y: 1px;
                    width: 1px;
                    height: body.height - 1px;
                    background: #ffffff0b;
                }
                VerticalLayout {
                    x: 11px;
                    y: 14px;
                    width: 190px;
                    height: body.height - 28px;
                    spacing: 8px;
                    alignment: start;
                    profile-filter-input := CatalogSearchInput {
                        width: 100%;
                        height: 34px;
                        text <=> root.profile-filter;
                        placeholder: "Cerca profilo…";
                        hint: "";
                        edited(value) => { root.action(17, 0, value, ""); }
                    }
                    SectionLabel {
                        label: "PROFILI";
                        count: root.profile-count;
                    }
                    ScrollView {
                        width: 100%;
                        height: max(40px, root.height - 282px + (1 - root.status-visible) * 28px);
                        content-width: self.visible-width;
                        content-height: max(self.visible-height, root.profiles.length * 48px);
                        VerticalLayout {
                            width: 100%;
                            height: root.profiles.length * 48px;
                            spacing: 4px;
                            alignment: start;
                            for profile[idx] in root.profiles: CatalogProfileItem {
                                item: profile;
                                clicked => { root.action(0, idx, "", ""); }
                            }
                        }
                    }
                    ManagerButton {
                        width: 100%;
                        height: 34px;
                        label: "+  Nuovo profilo";
                        primary: true;
                        clicked => { root.action(5, 0, "", ""); }
                    }
                }
                Rectangle {
                    x: 212px;
                    y: 1px;
                    width: body.width - 212px - 318px * root.editor-progress;
                    height: body.height - 1px;
                    VerticalLayout {
                        visible: root.has-profile;
                        x: 14px;
                        y: 13px;
                        width: parent.width - 28px;
                        height: parent.height - 13px;
                        spacing: 10px;
                        alignment: start;
                        HorizontalLayout {
                            height: 30px;
                            width: 100%;
                            spacing: 8px;
                            alignment: stretch;
                            Rectangle {
                                width: 30px;
                                height: 30px;
                                clip: true;
                                background: #778afa18;
                                border-width: 1px;
                                border-color: rgba(158, 175, 255, 0.133);
                                border-radius: 9px;
                                if root.profile-has-icon: Image {
                                    width: 100%;
                                    height: 100%;
                                    source: root.profile-icon;
                                    image-fit: contain;
                                }
                                if !root.profile-has-icon: Text {
                                    width: 100%;
                                    height: 100%;
                                    text: root.profile-initial;
                                    color: rgb(158, 175, 255);
                                    font-size: 12px;
                                    font-weight: 700;
                                    horizontal-alignment: center;
                                    vertical-alignment: center;
                                }
                            }
                            Text {
                                horizontal-stretch: 1;
                                text: root.profile-name;
                                color: #f0f2f8;
                                font-size: 14px;
                                font-weight: 650;
                                vertical-alignment: center;
                                overflow: elide;
                            }
                            Rectangle {
                                width: exe-chip-layout.preferred-width;
                                height: 20px;
                                background: #ffffff05;
                                border-width: 1px;
                                border-color: #292e3d;
                                border-radius: 6px;
                                exe-chip-layout := HorizontalLayout {
                                    padding-left: 6px;
                                    padding-right: 6px;
                                    Text {
                                        text: root.profile-exe;
                                        color: #8c93a8;
                                        font-family: "Consolas";
                                        font-size: 10px;
                                        vertical-alignment: center;
                                    }
                                }
                            }
                            Rectangle {
                                width: kind-label.preferred-width + 12px;
                                height: 20px;
                                background: root.profile-custom ? #84d9b210 : #778afa14;
                                border-width: 1px;
                                border-color: root.profile-custom ? #84d9b233 : rgba(158, 175, 255, 0.169);
                                border-radius: 5px;
                                kind-label := HorizontalLayout {
                                    padding-left: 6px;
                                    padding-right: 6px;
                                    Text {
                                        text: root.profile-kind;
                                        color: root.profile-custom ? #84d9b2 : #c7cff5;
                                        font-size: 9px;
                                        font-weight: 650;
                                        vertical-alignment: center;
                                    }
                                }
                            }
                            CatalogIconButton {
                                icon: "✎";
                                clicked => { root.action(26, 0, "", ""); }
                            }
                        }
                        HorizontalLayout {
                            width: 100%;
                            height: 36px;
                            spacing: 8px;
                            alignment: stretch;
                            Rectangle {
                                width: parent.width - 156px;
                                height: 36px;
                                shortcut-filter-input := CatalogSearchInput {
                                    width: parent.width;
                                    height: 36px;
                                    text <=> root.filter;
                                    placeholder: "Cerca scorciatoie…";
                                    hint: "";
                                    edited(value) => { root.action(2, 0, value, ""); }
                                }
                            }
                            ManagerButton {
                                width: 148px;
                                height: 36px;
                                label: "+  Nuova scorciatoia";
                                primary: true;
                                clicked => { root.action(7, 0, "", ""); }
                            }
                        }
                        SectionLabel {
                            label: "SCORCIATOIE";
                            count: root.shortcut-count;
                        }
                        if root.has-shortcuts: ScrollView {
                            width: 100%;
                            height: max(80px, root.height - 254px + (1 - root.status-visible) * 28px);
                            content-width: self.visible-width;
                            content-height: root.shortcuts.length * 51px;
                            content-y: min(0px, self.height - (root.current-shortcut + 1) * 51px);
                            animate content-y { duration: Motion.enter; easing: ease-out; }
                            VerticalLayout {
                                width: 100%;
                                height: root.shortcuts.length * 51px;
                                spacing: 5px;
                                alignment: start;
                                for shortcut[idx] in root.shortcuts: CatalogShortcutItem {
                                    item: shortcut;
                                    clicked => { root.action(1, idx, "", ""); }
                                    favorite-clicked => { root.action(20, idx, "", ""); }
                                }
                            }
                        }
                        if !root.has-shortcuts: EmptyState {
                            height: max(80px, root.height - 254px + (1 - root.status-visible) * 28px);
                            title: root.empty-title;
                            hint: root.empty-hint;
                        }
                    }
                    if !root.has-profile: EmptyState {
                        title: "Nessun profilo";
                        hint: "Crea un profilo per aggiungere scorciatoie.";
                    }
                }
                Rectangle {
                    visible: root.has-editor || root.editor-progress > 0;
                    x: body.width - 307px + (1 - root.editor-progress) * 14px;
                    y: 11px;
                    width: 296px;
                    height: body.height - 22px;
                    opacity: root.editor-progress;
                    background: #1b2030;
                    border-width: 1px;
                    border-color: #8799dc55;
                    border-radius: 12px;
                    drop-shadow-color: #00000080;
                    drop-shadow-blur: 24px;
                    drop-shadow-offset-y: 10px;
                    editor-content := VerticalLayout {
                        x: 14px;
                        y: 14px;
                        width: parent.width - 28px;
                        height: parent.height - 28px;
                        spacing: 10px;
                        alignment: start;
                            HorizontalLayout {
                                width: 100%;
                                spacing: 6px;
                                alignment: stretch;
                                Text {
                                    horizontal-stretch: 1;
                                    text: root.editor-title;
                                    color: #dce2ff;
                                    font-size: 13px;
                                    font-weight: 650;
                                    vertical-alignment: center;
                                    overflow: elide;
                                }
                                if root.editor-existing: Rectangle {
                                    width: 82px;
                                    height: 22px;
                                    background: root.editor-starred ? #f5cb7912 : #ffffff05;
                                    border-width: 1px;
                                    border-color: root.editor-starred ? #f5cb7944 : #292e3d;
                                    border-radius: 6px;
                                    animate background, border-color { duration: Motion.fast; easing: ease-out; }
                                    Text {
                                        width: 100%;
                                        height: 100%;
                                        text: root.editor-starred ? "★ Preferita" : "☆ Preferita";
                                        color: root.editor-starred ? #f5cb79 : #8c93a8;
                                        font-size: 10px;
                                        horizontal-alignment: center;
                                        vertical-alignment: center;
                                        animate color { duration: Motion.fast; easing: ease-out; }
                                    }
                                    TouchArea {
                                        clicked => { root.action(19, 0, "", ""); }
                                    }
                                }
                                ManagerIconButton {
                                    width: 25px;
                                    height: 25px;
                                    icon: "×";
                                    clicked => { root.action(18, 0, "", ""); }
                                }
                            }
                            HorizontalLayout {
                                width: 100%;
                                height: 18px;
                                spacing: 6px;
                                alignment: stretch;
                                Rectangle {
                                    width: editor-kind.preferred-width + 12px;
                                    height: 18px;
                                    background: root.editor-custom ? #84d9b210 : #778afa14;
                                    border-width: 1px;
                                    border-color: root.editor-custom ? #84d9b233 : rgba(158, 175, 255, 0.169);
                                    border-radius: 5px;
                                    editor-kind := HorizontalLayout {
                                        padding-left: 6px;
                                        padding-right: 6px;
                                        Text {
                                            text: root.editor-kind;
                                            color: root.editor-custom ? #84d9b2 : #c7cff5;
                                            font-size: 9px;
                                            font-weight: 650;
                                            vertical-alignment: center;
                                        }
                                    }
                                }
                                Text {
                                    visible: root.editor-uses != "";
                                    text: root.editor-uses;
                                    color: #60687c;
                                    font-size: 10px;
                                    vertical-alignment: center;
                                }
                                Rectangle { horizontal-stretch: 1; }
                                Text {
                                    visible: root.dirty;
                                    text: "● Non salvata";
                                    color: #f5cb79;
                                    font-size: 9px;
                                    font-weight: 650;
                                    vertical-alignment: center;
                                }
                            }
                            VerticalLayout {
                                width: 100%;
                                spacing: 5px;
                                Text {
                                    text: "DESCRIZIONE";
                                    color: #8c93a8;
                                    font-size: 10px;
                                    font-weight: 650;
                                    letter-spacing: 0.6px;
                                }
                                editor-description-input := CatalogInput {
                                    width: 100%;
                                    height: 34px;
                                    text <=> root.description;
                                    invalid: root.description-error != "";
                                    edited(value) => { root.action(14, 0, value, ""); }
                                }
                                if root.description-error != "": Text {
                                    opacity: root.description-error-progress;
                                    text: root.description-error;
                                    color: #fda4af;
                                    font-size: 10px;
                                    wrap: word-wrap;
                                }
                            }
                            VerticalLayout {
                                width: 100%;
                                spacing: 5px;
                                Text {
                                    text: "COMBINAZIONE DI TASTI";
                                    color: #8c93a8;
                                    font-size: 10px;
                                    font-weight: 650;
                                    letter-spacing: 0.6px;
                                }
                                Rectangle {
                                    width: 100%;
                                    height: 42px;
                                    background: rgb(11, 14, 21);
                                    border-width: 1px;
                                    border-color: root.capture-active
                                        ? #8296ffaa
                                        : (root.keys-error != "" ? rgba(244, 63, 94, 0.533) : #292e3d);
                                    border-radius: 9px;
                                    animate border-color { duration: Motion.fast; easing: ease-out; }
                                    if !root.capture-active: HorizontalLayout {
                                        x: 9px;
                                        y: 9px;
                                        width: parent.width - 18px;
                                        height: 24px;
                                        spacing: 4px;
                                        alignment: start;
                                        for key in root.key-tokens: ShortcutKeycap {
                                            label: key;
                                        }
                                        if root.key-tokens.length == 0: Text {
                                            text: "Nessuna combinazione registrata";
                                            color: #60687c;
                                            font-size: 11px;
                                            vertical-alignment: center;
                                        }
                                    }
                                    if root.capture-active: HorizontalLayout {
                                        x: 9px;
                                        y: 9px;
                                        width: parent.width - 18px;
                                        height: 24px;
                                        spacing: 4px;
                                        alignment: start;
                                        for key in root.capture-tokens: ShortcutKeycap {
                                            label: key;
                                            selected: true;
                                        }
                                        if root.capture-tokens.length == 0: Text {
                                            text: "In ascolto…";
                                            color: #8c93a8;
                                            font-size: 11px;
                                            vertical-alignment: center;
                                        }
                                    }
                                }
                                if root.keys-error != "": Text {
                                    opacity: root.keys-error-progress;
                                    text: root.keys-error;
                                    color: #fda4af;
                                    font-size: 10px;
                                    wrap: word-wrap;
                                }
                                HorizontalLayout {
                                    width: 100%;
                                    spacing: 7px;
                                    alignment: stretch;
                                    ManagerButton {
                                        width: 96px;
                                        height: 28px;
                                        label: root.capture-active ? "In ascolto…" : "Premi tasti…";
                                        primary: true;
                                        clicked => { root.action(10, 0, "", ""); }
                                    }
                                    if root.capture-hint != "": Text {
                                        horizontal-stretch: 1;
                                        text: root.capture-hint;
                                        color: root.capture-warn ? #f5cb79 : #8c93a8;
                                        font-size: 10px;
                                        vertical-alignment: center;
                                        wrap: word-wrap;
                                    }
                                }
                            }
                            if root.has-defaults: VerticalLayout {
                                width: 100%;
                                spacing: 5px;
                                Text {
                                    text: "PREDEFINITI";
                                    color: #8c93a8;
                                    font-size: 10px;
                                    font-weight: 650;
                                    letter-spacing: 0.6px;
                                }
                                HorizontalLayout {
                                    width: 100%;
                                    height: 24px;
                                    spacing: 4px;
                                    alignment: start;
                                    for key in root.default-key-tokens: ShortcutKeycap {
                                        label: key;
                                    }
                                }
                                ManagerButton {
                                    width: 100%;
                                    height: 28px;
                                    label: "Ripristina predefiniti";
                                    enabled: root.restore-enabled;
                                    clicked => { root.action(9, 0, "", ""); }
                                }
                                Text {
                                    text: root.default-hint;
                                    color: #60687c;
                                    font-size: 10px;
                                }
                            }
                            HorizontalLayout {
                                width: 100%;
                                spacing: 7px;
                                alignment: start;
                                ManagerButton {
                                    width: 126px;
                                    height: 28px;
                                    label: root.editor-save-label;
                                    primary: true;
                                    clicked => { root.action(6, 0, root.keys, root.description); }
                                }
                                if root.editor-existing: ManagerButton {
                                    width: 126px;
                                    height: 28px;
                                    label: "Elimina scorciatoia";
                                    danger: true;
                                    enabled: root.shortcut-deletable;
                                    clicked => { root.action(8, 0, "", ""); }
                                }
                            }
                            if root.editor-note != "": Text {
                                width: 100%;
                                text: root.editor-note;
                                color: #60687c;
                                font-size: 10px;
                                wrap: word-wrap;
                            }
                        }
                    }
                }
            Rectangle {
                width: 100%;
                height: 28px * root.status-visible;
                clip: true;
                background: #ffffff02;
                Rectangle {
                    y: 0px;
                    width: 100%;
                    height: 1px;
                    background: #ffffff0b;
                }
                Text {
                    x: 18px;
                    y: 0px;
                    width: parent.width - 36px;
                    height: 28px;
                    text: root.status;
                    color: root.status-tone == 1
                        ? #f5cb79
                        : (root.status-tone == 2 ? #fda4af : (root.status-tone == 3 ? #84d9b2 : #8c93a8));
                    font-size: 10px;
                    vertical-alignment: center;
                    overflow: elide;
                    animate color { duration: Motion.fast; easing: ease-out; }
                }
            }
        }

        WindowFooter {
            x: 0px;
            y: root.height - 32px;
            width: 100%;
            keys: ["↑ ↓", "Tab", "Invio", "F2", "Ctrl+S", "Esc"];
            labels: ["naviga", "cambia elenco", "modifica", "preferita", "salva", "annulla"];
        }

        Rectangle {
            visible: root.profile-dialog-open || root.profile-dialog-progress > 0;
            opacity: root.profile-dialog-progress;
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            background: #05070bcc;
            Rectangle {
                x: (root.width - self.width) / 2;
                y: (root.height - self.height) / 2 + (1 - root.profile-dialog-progress) * 8px;
                width: min(440px, root.width - 28px);
                height: min(root.height - 40px, 454px
                    + (root.profile-name-error != "" ? 24px : 0px)
                    + (root.profile-app-error != "" ? 24px : 0px)
                    + (root.profile-icon-error != "" ? 24px : 0px));
                transform-scale: 0.98 + 0.02 * root.profile-dialog-progress;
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
                            root.action(21, 0, "", "");
                            accept
                        } else if (event.text == Key.Return) {
                            root.action(3, 0, root.app-name, root.display-name);
                            accept
                        } else {
                            reject
                        }
                    }
                    VerticalLayout {
                        padding: 22px;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: root.profile-dialog-title;
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Associa un nome leggibile al file eseguibile dell'applicazione.";
                            color: #8c93a8;
                            font-size: 12px;
                            wrap: word-wrap;
                        }
                        Text { text: "Nome visualizzato"; color: #8c93a8; font-size: 11px; }
                        profile-name-input := CatalogInput {
                            width: 100%;
                            height: 36px;
                            text <=> root.display-name;
                            invalid: root.profile-name-error != "";
                            edited(value) => { root.action(13, 0, value, ""); }
                        }
                        if root.profile-name-error != "": Text {
                            opacity: root.profile-name-error-progress;
                            text: root.profile-name-error;
                            color: #fda4af;
                            font-size: 10px;
                        }
                        Text { text: "Nome eseguibile"; color: #8c93a8; font-size: 11px; }
                        profile-app-input := CatalogInput {
                            width: 100%;
                            height: 36px;
                            text <=> root.app-name;
                            invalid: root.profile-app-error != "";
                            edited(value) => { root.action(12, 0, value, ""); }
                        }
                        Text {
                            text: "Nome univoco del file eseguibile, senza cartelle.";
                            color: #60687c;
                            font-size: 10px;
                        }
                        if root.profile-app-error != "": Text {
                            opacity: root.profile-app-error-progress;
                            text: root.profile-app-error;
                            color: #fda4af;
                            font-size: 10px;
                        }
                        Rectangle {
                            width: 100%;
                            height: 74px;
                            background: #ffffff05;
                            border-width: 1px;
                            border-color: #292e3d;
                            border-radius: 10px;
                            HorizontalLayout {
                                padding: 10px;
                                spacing: 12px;
                                Rectangle {
                                    width: 54px;
                                    height: 54px;
                                    clip: true;
                                    background: #778afa18;
                                    border-width: 1px;
                                    border-color: rgba(158, 175, 255, 0.133);
                                    border-radius: 13px;
                                    if root.profile-icon-draft-has: Image {
                                        width: 100%;
                                        height: 100%;
                                        source: root.profile-icon-draft;
                                        image-fit: contain;
                                    }
                                    if !root.profile-icon-draft-has: Text {
                                        width: 100%;
                                        height: 100%;
                                        text: root.profile-icon-initial;
                                        color: rgb(158, 175, 255);
                                        font-size: 18px;
                                        font-weight: 700;
                                        horizontal-alignment: center;
                                        vertical-alignment: center;
                                    }
                                }
                                VerticalLayout {
                                    horizontal-stretch: 1;
                                    alignment: center;
                                    spacing: 2px;
                                    Text {
                                        text: "Icona app";
                                        color: #c5cada;
                                        font-size: 11px;
                                        font-weight: 600;
                                    }
                                    Text {
                                        text: root.profile-icon-status;
                                        color: #60687c;
                                        font-size: 10px;
                                        wrap: word-wrap;
                                    }
                                }
                            }
                        }
                        HorizontalLayout {
                            width: 100%;
                            spacing: 6px;
                            alignment: start;
                            ManagerButton {
                                width: 112px;
                                label: "Carica icona…";
                                primary: true;
                                clicked => { root.action(32, 0, "", ""); }
                            }
                            ManagerButton {
                                width: 120px;
                                label: "Da eseguibile…";
                                clicked => { root.action(33, 0, "", ""); }
                            }
                            ManagerButton {
                                width: 82px;
                                label: "Ripristina";
                                enabled: root.profile-icon-reset-enabled;
                                clicked => { root.action(34, 0, "", ""); }
                            }
                        }
                        if root.profile-icon-error != "": Text {
                            text: root.profile-icon-error;
                            color: #fda4af;
                            font-size: 10px;
                            wrap: word-wrap;
                        }
                        Rectangle { vertical-stretch: 1; }
                        HorizontalLayout {
                            width: 100%;
                            alignment: stretch;
                            spacing: 8px;
                            if root.profile-deletable && root.profile-dialog-title == "Modifica profilo": ManagerButton {
                                width: 136px;
                                label: "Elimina profilo";
                                danger: true;
                                clicked => { root.action(4, 0, "", ""); }
                            }
                            Rectangle { horizontal-stretch: 1; }
                            ManagerButton {
                                width: 84px;
                                label: "Annulla";
                                quiet: true;
                                clicked => { root.action(21, 0, "", ""); }
                            }
                            ManagerButton {
                                width: 128px;
                                label: "Salva profilo";
                                primary: true;
                                clicked => { root.action(3, 0, root.app-name, root.display-name); }
                            }
                        }
                    }
                }
            }
        }

        Rectangle {
            visible: root.delete-profile-open || root.delete-profile-progress > 0;
            opacity: root.delete-profile-progress;
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            background: #05070bcc;
            Rectangle {
                x: (root.width - self.width) / 2;
                y: (root.height - self.height) / 2 + (1 - root.delete-profile-progress) * 8px;
                width: min(440px, root.width - 28px);
                height: 196px;
                transform-scale: 0.98 + 0.02 * root.delete-profile-progress;
                background: #141720;
                border-width: 1px;
                border-color: #ffffff20;
                border-radius: 16px;
                drop-shadow-color: #000000b0;
                drop-shadow-blur: 30px;
                drop-shadow-offset-y: 12px;
                delete-profile-scope := FocusScope {
                    width: 100%;
                    height: 100%;
                    key-pressed(event) => {
                        if (event.text == Key.Escape) {
                            root.action(23, 0, "", "");
                            accept
                        } else if (event.text == Key.Return) {
                            root.action(22, 0, "", "");
                            accept
                        } else {
                            reject
                        }
                    }
                    VerticalLayout {
                        padding: 22px;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: "Eliminare il profilo?";
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Vuoi eliminare \"" + root.delete-profile-name + "\"? "
                                + root.delete-profile-detail
                                + " Questa azione non può essere annullata.";
                            color: #8c93a8;
                            font-size: 12px;
                            wrap: word-wrap;
                        }
                        Rectangle { vertical-stretch: 1; }
                        HorizontalLayout {
                            width: 100%;
                            alignment: end;
                            spacing: 8px;
                            ManagerButton {
                                width: 84px;
                                label: "Annulla";
                                quiet: true;
                                clicked => { root.action(23, 0, "", ""); }
                            }
                            ManagerButton {
                                width: 116px;
                                label: "Elimina profilo";
                                danger: true;
                                clicked => { root.action(22, 0, "", ""); }
                            }
                        }
                    }
                }
            }
        }

        Rectangle {
            visible: root.delete-shortcut-open || root.delete-shortcut-progress > 0;
            opacity: root.delete-shortcut-progress;
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            background: #05070bcc;
            Rectangle {
                x: (root.width - self.width) / 2;
                y: (root.height - self.height) / 2 + (1 - root.delete-shortcut-progress) * 8px;
                width: min(440px, root.width - 28px);
                height: 176px;
                transform-scale: 0.98 + 0.02 * root.delete-shortcut-progress;
                background: #141720;
                border-width: 1px;
                border-color: #ffffff20;
                border-radius: 16px;
                drop-shadow-color: #000000b0;
                drop-shadow-blur: 30px;
                drop-shadow-offset-y: 12px;
                delete-shortcut-scope := FocusScope {
                    width: 100%;
                    height: 100%;
                    key-pressed(event) => {
                        if (event.text == Key.Escape) {
                            root.action(25, 0, "", "");
                            accept
                        } else if (event.text == Key.Return) {
                            root.action(24, 0, "", "");
                            accept
                        } else {
                            reject
                        }
                    }
                    VerticalLayout {
                        padding: 22px;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: "Eliminare la scorciatoia?";
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Vuoi eliminare \"" + root.delete-shortcut-name
                                + "\"? Questa azione non può essere annullata.";
                            color: #8c93a8;
                            font-size: 12px;
                            wrap: word-wrap;
                        }
                        Rectangle { vertical-stretch: 1; }
                        HorizontalLayout {
                            width: 100%;
                            alignment: end;
                            spacing: 8px;
                            ManagerButton {
                                width: 84px;
                                label: "Annulla";
                                quiet: true;
                                clicked => { root.action(25, 0, "", ""); }
                            }
                            ManagerButton {
                                width: 132px;
                                label: "Elimina scorciatoia";
                                danger: true;
                                clicked => { root.action(24, 0, "", ""); }
                            }
                        }
                    }
                }
            }
        }
        }
    }

    component SettingsTabButton inherits Rectangle {
        in property<string> icon-glyph;
        in property<string> title;
        in property<string> subtitle;
        in property<bool> active;
        callback clicked();

        height: 50px;
        border-width: 1px;
        border-radius: 10px;
        background: area.has-hover && !root.active ? #ffffff08 : (root.active ? #778afa22 : transparent);
        border-color: root.active ? rgba(148, 166, 255, 0.27) : transparent;
        animate background, border-color { duration: Motion.fast; easing: ease-out; }
        HorizontalLayout {
            padding-left: 10px;
            padding-right: 8px;
            spacing: 10px;
            alignment: start;
            Text {
                width: 20px;
                text: root.icon-glyph;
                color: root.active ? rgb(158, 175, 255) : rgb(127, 137, 166);
                font-family: "Segoe UI Symbol";
                font-size: 15px;
                horizontal-alignment: center;
                vertical-alignment: center;
            }
            VerticalLayout {
                vertical-stretch: 1;
                alignment: center;
                spacing: 1px;
                Text {
                    width: 100%;
                    text: root.title;
                    color: root.active ? #dce2ff : #8c93a8;
                    font-size: 12px;
                    font-weight: 650;
                }
                Text {
                    width: 100%;
                    text: root.subtitle;
                    color: root.active ? #9da8c8 : #60687c;
                    font-size: 9.5px;
                }
            }
        }
        area := TouchArea {
            clicked => { root.clicked(); }
        }
    }

    component SettingsSlider inherits Rectangle {
        in property<int> value;
        in property<int> minimum;
        in property<int> maximum;
        callback changed(int);

        height: 22px;
        property<float> ratio: clamp(
            (root.value - root.minimum) / max(1, root.maximum - root.minimum),
            0.0,
            1.0
        );
        Rectangle {
            x: 0px;
            y: 9px;
            width: 100%;
            height: 4px;
            border-radius: 2px;
            background: #292e3d;
        }
        Rectangle {
            x: 0px;
            y: 9px;
            width: root.width * root.ratio;
            height: 4px;
            border-radius: 2px;
            background: #8296ff;
        }
        Rectangle {
            x: (root.width - 16px) * root.ratio;
            y: 3px;
            width: 16px;
            height: 16px;
            border-radius: 8px;
            background: #dce2ff;
            border-width: 1px;
            border-color: #8296ff;
        }
        area := TouchArea {
            mouse-cursor: pointer;
            clicked => {
                root.changed(round(root.minimum
                    + clamp(self.mouse-x / root.width, 0.0, 1.0)
                        * (root.maximum - root.minimum)));
            }
            moved => {
                if (self.pressed) {
                    root.changed(round(root.minimum
                        + clamp(self.mouse-x / root.width, 0.0, 1.0)
                            * (root.maximum - root.minimum)));
                }
            }
        }
    }

    component SettingsStepper inherits Rectangle {
        in property<string> text;
        callback decrement();
        callback increment();

        width: 154px;
        height: 32px;
        background: rgb(11, 14, 21);
        border-width: 1px;
        border-color: #34394a;
        border-radius: 8px;
        Rectangle {
            x: 30px;
            y: 0px;
            width: 1px;
            height: 100%;
            background: #34394a;
        }
        Rectangle {
            x: parent.width - 31px;
            y: 0px;
            width: 1px;
            height: 100%;
            background: #34394a;
        }
        left-area := TouchArea {
            x: 0px;
            y: 0px;
            width: 30px;
            height: 100%;
            mouse-cursor: pointer;
            clicked => { root.decrement(); }
            Text {
                width: 100%;
                height: 100%;
                text: "−";
                color: left-area.has-hover ? #f0f2f8 : #8c93a8;
                font-size: 14px;
                horizontal-alignment: center;
                vertical-alignment: center;
            }
        }
        right-area := TouchArea {
            x: parent.width - 30px;
            y: 0px;
            width: 30px;
            height: 100%;
            mouse-cursor: pointer;
            clicked => { root.increment(); }
            Text {
                width: 100%;
                height: 100%;
                text: "+";
                color: right-area.has-hover ? #f0f2f8 : #8c93a8;
                font-size: 14px;
                horizontal-alignment: center;
                vertical-alignment: center;
            }
        }
        Text {
            x: 31px;
            width: parent.width - 62px;
            height: 100%;
            text: root.text;
            color: #dce2ff;
            font-size: 11px;
            font-weight: 600;
            horizontal-alignment: center;
            vertical-alignment: center;
        }
    }

    component SettingsSwitch inherits Rectangle {
        in property<bool> checked;
        callback toggled();

        width: 42px;
        height: 24px;
        border-width: 1px;
        border-radius: 12px;
        background: root.checked ? #7188fa44 : rgb(11, 14, 21);
        border-color: root.checked ? rgba(158, 175, 255, 0.4) : #34394a;
        animate background, border-color { duration: Motion.fast; easing: ease-out; }
        Rectangle {
            x: root.checked ? 19px : 2px;
            y: 2px;
            width: 18px;
            height: 18px;
            border-radius: 9px;
            background: root.checked ? #dce2ff : #7d8499;
            animate x, background { duration: Motion.fast; easing: ease-out; }
        }
        area := TouchArea {
            mouse-cursor: pointer;
            clicked => { root.toggled(); }
        }
    }

    component SettingsHotkeyRow inherits Rectangle {
        in property<string> title;
        in property<string> description;
        in property<[string]> keys;
        in property<bool> recording;
        in property<[string]> capture-tokens;
        in property<string> feedback;
        in property<bool> feedback-error;
        callback record();

        height: 94px;
        HorizontalLayout {
            padding-left: 14px;
            padding-right: 14px;
            spacing: 12px;
            VerticalLayout {
                horizontal-stretch: 1;
                alignment: center;
                spacing: 3px;
                Text {
                    width: 100%;
                    text: root.title;
                    color: #dce2ff;
                    font-size: 12px;
                    font-weight: 600;
                    overflow: elide;
                }
                Text {
                    width: 100%;
                    text: root.description;
                    color: #8c93a8;
                    font-size: 10.5px;
                    wrap: word-wrap;
                }
                if root.feedback != "": Text {
                    width: 100%;
                    text: root.feedback;
                    color: root.feedback-error ? #fda4af : #8c93a8;
                    font-size: 10px;
                    wrap: word-wrap;
                }
            }
            VerticalLayout {
                width: 330px;
                alignment: center;
                HorizontalLayout {
                    width: 100%;
                    spacing: 12px;
                    alignment: end;
                    Rectangle {
                        width: 240px;
                        height: 34px;
                        background: rgb(11, 14, 21);
                        border-width: 1px;
                        border-color: root.recording ? #8296ffaa : (root.feedback-error && root.feedback != "" ? #f43f5e88 : #34394a);
                        border-radius: 8px;
                        VerticalLayout {
                            width: 100%;
                            height: 100%;
                            padding-left: 6px;
                            padding-right: 6px;
                            alignment: center;
                            HorizontalLayout {
                                width: 100%;
                                height: 24px;
                                spacing: 5px;
                                alignment: center;
                                if root.recording && root.capture-tokens.length == 0: Text {
                                    text: "Premi i tasti…";
                                    color: #60687c;
                                    font-size: 10px;
                                    vertical-alignment: center;
                                }
                                if root.recording: HorizontalLayout {
                                    spacing: 5px;
                                    alignment: center;
                                    for key in root.capture-tokens: ShortcutKeycap {
                                        label: key;
                                        selected: true;
                                    }
                                }
                                if !root.recording: HorizontalLayout {
                                    spacing: 5px;
                                    alignment: center;
                                    for key in root.keys: ShortcutKeycap {
                                        label: key;
                                        selected: false;
                                    }
                                }
                            }
                        }
                    }
                    VerticalLayout {
                        width: 78px;
                        alignment: center;
                        ManagerButton {
                            width: 78px;
                            height: 34px;
                            label: root.recording ? "Annulla" : "Modifica";
                            clicked => { root.record(); }
                        }
                    }
                }
            }
        }
    }

    component SettingsExclusionInput inherits Rectangle {
        in-out property<string> text;
        in property<string> placeholder;
        in property<bool> invalid;
        callback edited(string);
        callback submitted(string);

        height: 34px;
        background: rgb(11, 14, 21);
        border-width: 1px;
        border-color: root.invalid ? #f43f5e88 : (input.has-focus ? #8296ff88 : #34394a);
        border-radius: 8px;
        animate border-color { duration: Motion.fast; easing: ease-out; }
        Text {
            x: 10px;
            width: parent.width - 20px;
            height: 100%;
            text: root.text == "" ? root.placeholder : "";
            color: #60687c;
            font-size: 11px;
            vertical-alignment: center;
            overflow: elide;
        }
        input := TextInput {
            x: 10px;
            y: 0px;
            width: parent.width - 20px;
            height: 100%;
            text <=> root.text;
            color: #f0f2f8;
            font-size: 11px;
            single-line: true;
            vertical-alignment: center;
            selection-background-color: #3d3d5c;
            selection-foreground-color: #ffffff;
            edited => { root.edited(self.text); }
            accepted => { root.submitted(self.text); }
        }
    }

    component SettingsExclusionRow inherits Rectangle {
        in property<string> name;
        in property<string> icon-glyph;
        callback remove();

        height: 38px;
        background: #ffffff04;
        border-width: 1px;
        border-color: #ffffff0b;
        border-radius: 9px;
        HorizontalLayout {
            padding-left: 8px;
            padding-right: 4px;
            spacing: 9px;
            Rectangle {
                width: 24px;
                height: 24px;
                background: #778afa18;
                border-width: 1px;
                border-color: rgba(158, 175, 255, 0.169);
                border-radius: 7px;
                Text {
                    width: 100%;
                    height: 100%;
                    text: root.icon-glyph;
                    color: rgb(158, 175, 255);
                    font-family: "Segoe UI Symbol";
                    font-size: 11px;
                    horizontal-alignment: center;
                    vertical-alignment: center;
                }
            }
            Text {
                horizontal-stretch: 1;
                text: root.name;
                color: #dce2ff;
                font-family: "Consolas";
                font-size: 11px;
                font-weight: 600;
                vertical-alignment: center;
                overflow: elide;
            }
            ManagerIconButton {
                width: 28px;
                height: 28px;
                icon: "×";
                danger: true;
                clicked => { root.remove(); }
            }
        }
    }

    component SettingsLink inherits Rectangle {
        in property<string> label;
        callback clicked();

        height: 16px;
        width: link-layout.preferred-width;
        background: transparent;
        link-layout := HorizontalLayout {
            alignment: start;
            Text {
                text: root.label;
                color: rgb(158, 175, 255);
                font-size: 10.5px;
                font-weight: 600;
                vertical-alignment: center;
            }
        }
        area := TouchArea {
            mouse-cursor: pointer;
            clicked => { root.clicked(); }
        }
    }

    export component SettingsWindow inherits Window {
        title: "ShortcutBuddy — Impostazioni";
        default-font-family: "Segoe UI";
        no-frame: true;
        always-on-top: true;
        preferred-width: 960px;
        preferred-height: 680px;
        min-width: 900px;
        min-height: 480px;
        background: #11141d;

        in property<int> tab;
        in property<string> error-text;
        in property<int> hold-delay;
        in property<string> hold-delay-text;
        in property<int> overlay-scale;
        in property<string> overlay-scale-text;
        in property<int> animations-mode;
        in property<bool> capture-enabled;
        in property<string> capture-state;
        in property<bool> capture-images;
        in property<int> retention-days;
        in property<string> retention-text;
        in property<int> max-entries;
        in property<string> max-entries-text;
        in property<int> max-history-mib;
        in property<string> max-history-text;
        in property<string> history-summary;
        in property<[string]> pause-keys;
        in property<[string]> history-keys;
        in property<[string]> capture-keys;
        in property<[string]> shortcut-exclusions;
        in property<[string]> clipboard-exclusions;
        in-out property<string> shortcut-exclusion-draft;
        in-out property<string> clipboard-exclusion-draft;
        in property<string> shortcut-exclusion-error;
        in property<string> clipboard-exclusion-error;
        in property<int> recording;
        in property<[string]> capture-tokens;
        in property<int> feedback-action;
        in property<string> feedback-text;
        in property<bool> feedback-error;
        in property<bool> limit-open;
        in property<string> limit-title;
        in property<string> limit-summary;
        in property<string> limit-value;
        in property<string> limit-removed;
        in property<string> limit-freed;
        in property<string> limit-warning;
        in property<string> limit-confirm-label;
        in property<string> version;
        in property<string> data-dir;
        in property<string> transfer-status;
        in property<bool> transfer-status-error;

        callback action(int, int, string, string);

        property<length> shortcut-group-height: 66px
            + (root.shortcut-exclusion-error != "" ? 24px : 0px)
            + (root.shortcut-exclusions.length == 0
                ? 54px
                : root.shortcut-exclusions.length * 43px - 5px);
        property<length> clipboard-group-height: 66px
            + (root.clipboard-exclusion-error != "" ? 24px : 0px)
            + (root.clipboard-exclusions.length == 0
                ? 54px
                : root.clipboard-exclusions.length * 43px - 5px);
        property<length> exclusions-height: 560px
            + max(0px, root.shortcut-exclusions.length * 43px - 59px)
            + max(0px, root.clipboard-exclusions.length * 43px - 59px)
            + (root.shortcut-exclusion-error != "" ? 24px : 0px)
            + (root.clipboard-exclusion-error != "" ? 24px : 0px);
        property<length> pane-height: root.tab == 0 ? 395px
            : root.tab == 1 ? 503px
            : root.tab == 2 ? 425px
            : root.tab == 4 ? root.exclusions-height
            : root.tab == 5 ? (360px + (root.transfer-status != "" ? 52px : 0px))
            : 315px;

        changed recording => {
            if (root.recording >= 0) {
                settings-key-scope.focus();
            }
        }

        changed limit-open => {
            if (root.limit-open) {
                settings-limit-scope.focus();
            } else {
                settings-key-scope.focus();
            }
        }

        public function focus-settings-scope() {
            settings-key-scope.focus();
        }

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

        settings-key-scope := FocusScope {
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            capture-key-pressed(event) => {
                if (root.recording >= 0) {
                    root.action(8, root.recording, root.capture-token(event), "down");
                    accept
                } else {
                    reject
                }
            }
            capture-key-released(event) => {
                if (root.recording >= 0) {
                    root.action(8, root.recording, root.capture-token(event), "up");
                    accept
                } else {
                    reject
                }
            }
            key-pressed(event) => {
                if (root.limit-open) {
                    reject
                } else if (root.recording >= 0) {
                    reject
                } else if (event.text == Key.Escape) {
                    if (!event.repeat) { root.action(12, 0, "", ""); }
                    accept
                } else {
                    reject
                }
            }
        }

        VerticalLayout {
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            spacing: 0px;
            Rectangle {
                height: 72px;
                width: 100%;
                WindowMoveArea {
                    x: 0px;
                    y: 0px;
                    width: parent.width - 48px;
                    height: 100%;
                }
                HorizontalLayout {
                    x: 20px;
                    y: 19px;
                    width: parent.width - 76px;
                    height: 38px;
                    spacing: 12px;
                    alignment: start;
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
                            text: "⚙";
                            color: rgb(158, 175, 255);
                            font-family: "Segoe UI Symbol";
                            font-size: 20px;
                            horizontal-alignment: center;
                            vertical-alignment: center;
                        }
                    }
                    Text {
                        height: 38px;
                        text: "Impostazioni";
                        color: #f0f2f8;
                        font-size: 15px;
                        font-weight: 680;
                        vertical-alignment: center;
                    }
                }
                ManagerIconButton {
                    x: parent.width - 38px;
                    y: 16px;
                    width: 28px;
                    height: 28px;
                    icon: "×";
                    danger: true;
                    clicked => { root.action(12, 0, "", ""); }
                }
            }
            Rectangle {
                height: 1px;
                width: 100%;
                background: #ffffff0b;
            }
            Rectangle {
                vertical-stretch: 1;
                width: 100%;
                background: transparent;
                clip: true;
                Rectangle {
                    x: 0px;
                    y: 0px;
                    width: 214px;
                    height: 100%;
                    background: #0d1017aa;
                }
                Rectangle {
                    x: 214px;
                    y: 0px;
                    width: 1px;
                    height: 100%;
                    background: #ffffff0b;
                }
                VerticalLayout {
                    x: 11px;
                    y: 13px;
                    width: 192px;
                    spacing: 4px;
                    alignment: start;
                    SettingsTabButton {
                        width: 100%;
                        icon-glyph: "◷";
                        title: "Generale";
                        subtitle: "Ritardo, overlay e animazioni";
                        active: root.tab == 0;
                        clicked => { root.action(0, 0, "", ""); }
                    }
                    SettingsTabButton {
                        width: 100%;
                        icon-glyph: "▣";
                        title: "Appunti";
                        subtitle: "Conservazione e limiti";
                        active: root.tab == 1;
                        clicked => { root.action(0, 1, "", ""); }
                    }
                    SettingsTabButton {
                        width: 100%;
                        icon-glyph: "≡";
                        title: "Snippet";
                        subtitle: "Backup e archivio ZIP";
                        active: root.tab == 5;
                        clicked => { root.action(0, 5, "", ""); }
                    }
                    SettingsTabButton {
                        width: 100%;
                        icon-glyph: "⊘";
                        title: "Esclusioni";
                        subtitle: "Scorciatoie e appunti";
                        active: root.tab == 4;
                        clicked => { root.action(0, 4, "", ""); }
                    }
                    SettingsTabButton {
                        width: 100%;
                        icon-glyph: "⌨";
                        title: "Tasti globali";
                        subtitle: "Tre combinazioni";
                        active: root.tab == 2;
                        clicked => { root.action(0, 2, "", ""); }
                    }
                    SettingsTabButton {
                        width: 100%;
                        icon-glyph: "ⓘ";
                        title: "Informazioni";
                        subtitle: "Versione e dati";
                        active: root.tab == 3;
                        clicked => { root.action(0, 3, "", ""); }
                    }
                }
                settings-scroll := ScrollView {
                    x: 238px;
                    y: 16px;
                    width: parent.width - 238px - 14px;
                    height: parent.height - 32px;
                    content-width: self.visible-width;
                    content-height: max(
                        self.visible-height,
                        root.pane-height + (root.error-text != "" ? 52px : 0px)
                    );
                    VerticalLayout {
                        width: 100%;
                        height: max(
                            settings-scroll.visible-height,
                            root.pane-height + (root.error-text != "" ? 52px : 0px)
                        );
                        padding-right: 8px;
                        spacing: 10px;
                        alignment: start;
                        if root.error-text != "": Rectangle {
                        height: 42px;
                        width: 100%;
                        background: rgba(244, 63, 94, 0.078);
                        border-width: 1px;
                        border-color: rgba(244, 63, 94, 0.333);
                        border-radius: 9px;
                        Text {
                            x: 11px;
                            y: 0px;
                            width: parent.width - 22px;
                            height: 100%;
                            text: root.error-text;
                            color: #fda4af;
                            font-size: 10.5px;
                            vertical-alignment: center;
                            wrap: word-wrap;
                        }
                    }

                    if root.tab == 0: VerticalLayout {
                        width: 100%;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: "Generale";
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Ritardo, dimensione dell’overlay e animazioni dell’interfaccia.";
                            color: #8c93a8;
                            font-size: 11px;
                        }
                        Rectangle {
                            width: 100%;
                            height: 330px;
                            background: #ffffff03;
                            border-width: 1px;
                            border-color: #292e3d;
                            border-radius: 12px;
                            VerticalLayout {
                                padding: 0px;
                                spacing: 0px;
                                Rectangle {
                                    height: 88px;
                                    HorizontalLayout {
                                        padding-left: 14px;
                                        padding-right: 14px;
                                        spacing: 22px;
                                        VerticalLayout {
                                            horizontal-stretch: 1;
                                            alignment: center;
                                            spacing: 3px;
                                            Text {
                                                text: "Ritardo attivazione";
                                                color: #dce2ff;
                                                font-size: 12px;
                                                font-weight: 600;
                                            }
                                            Text {
                                                text: "Quanto tenere premuto Ctrl prima di mostrare l’overlay. Vale dal prossimo Ctrl premuto.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                wrap: word-wrap;
                                            }
                                        }
                                        VerticalLayout {
                                            width: 210px;
                                            alignment: center;
                                            spacing: 5px;
                                            Text {
                                                text: root.hold-delay-text;
                                                color: #dce2ff;
                                                font-size: 11px;
                                                font-weight: 600;
                                                horizontal-alignment: right;
                                            }
                                            SettingsSlider {
                                                width: 100%;
                                                value: root.hold-delay;
                                                minimum: 200;
                                                maximum: 1000;
                                                changed(value) => { root.action(1, value, "", ""); }
                                            }
                                            HorizontalLayout {
                                                width: 100%;
                                                Text {
                                                    text: "200 ms";
                                                    color: #60687c;
                                                    font-size: 9px;
                                                }
                                                Rectangle { horizontal-stretch: 1; }
                                                Text {
                                                    text: "1000 ms";
                                                    color: #60687c;
                                                    font-size: 9px;
                                                }
                                            }
                                        }
                                    }
                                }
                                Rectangle { height: 1px; background: #ffffff0b; }
                                Rectangle {
                                    height: 164px;
                                    HorizontalLayout {
                                        padding-left: 14px;
                                        padding-right: 14px;
                                        padding-top: 10px;
                                        padding-bottom: 10px;
                                        spacing: 22px;
                                        VerticalLayout {
                                            horizontal-stretch: 1;
                                            alignment: center;
                                            spacing: 3px;
                                            Text {
                                                text: "Dimensione overlay";
                                                color: #dce2ff;
                                                font-size: 12px;
                                                font-weight: 600;
                                            }
                                            Text {
                                                text: "Scala insieme larghezza e altezza rispetto all’aspetto attuale. 100% mantiene 68% × 70% dello schermo utile.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                wrap: word-wrap;
                                            }
                                        }
                                        VerticalLayout {
                                            width: 210px;
                                            alignment: center;
                                            spacing: 4px;
                                            Text {
                                                text: root.overlay-scale-text;
                                                color: #dce2ff;
                                                font-size: 11px;
                                                font-weight: 600;
                                                horizontal-alignment: right;
                                            }
                                            SettingsSlider {
                                                width: 100%;
                                                value: root.overlay-scale;
                                                minimum: 75;
                                                maximum: 125;
                                                changed(value) => { root.action(2, value, "", ""); }
                                            }
                                            HorizontalLayout {
                                                width: 100%;
                                                Text {
                                                    text: "75%";
                                                    color: #60687c;
                                                    font-size: 9px;
                                                }
                                                Rectangle { horizontal-stretch: 1; }
                                                Text {
                                                    text: "125%";
                                                    color: #60687c;
                                                    font-size: 9px;
                                                }
                                            }
                                            Rectangle {
                                                width: 100%;
                                                height: 84px;
                                                clip: true;
                                                background: rgb(11, 14, 21);
                                                border-width: 1px;
                                                border-color: #34394a;
                                                border-radius: 9px;
                                                Rectangle {
                                                    width: parent.width * (root.overlay-scale * 0.01) * 0.68;
                                                    height: parent.height * (root.overlay-scale * 0.01) * 0.70;
                                                    x: (parent.width - self.width) / 2;
                                                    y: (parent.height - self.height) / 2;
                                                    background: #2b3458e6;
                                                    border-width: 1px;
                                                    border-color: rgba(148, 166, 255, 0.333);
                                                    border-radius: 6px;
                                                    Text {
                                                        text: "Overlay";
                                                        color: #dce2ff;
                                                        font-size: 9px;
                                                        font-weight: 600;
                                                        horizontal-alignment: center;
                                                        vertical-alignment: center;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                Rectangle { height: 1px; background: #ffffff0b; }
                                Rectangle {
                                    height: 76px;
                                    HorizontalLayout {
                                        padding-left: 14px;
                                        padding-right: 14px;
                                        spacing: 22px;
                                        VerticalLayout {
                                            horizontal-stretch: 1;
                                            alignment: center;
                                            spacing: 3px;
                                            Text {
                                                text: "Animazioni";
                                                color: #dce2ff;
                                                font-size: 12px;
                                                font-weight: 600;
                                            }
                                            Text {
                                                text: "Forza le transizioni dell’interfaccia oppure segui l’impostazione «Mostra animazioni» di Windows.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                wrap: word-wrap;
                                            }
                                        }
                                        VerticalLayout {
                                            width: 300px;
                                            alignment: center;
                                            HorizontalLayout {
                                                width: 100%;
                                                spacing: 6px;
                                                alignment: end;
                                                ManagerButton {
                                                    width: 78px;
                                                    height: 34px;
                                                    label: "Attive";
                                                    selected: root.animations-mode == 0;
                                                    clicked => { root.action(23, 0, "", ""); }
                                                }
                                                ManagerButton {
                                                    width: 84px;
                                                    height: 34px;
                                                    label: "Disattive";
                                                    selected: root.animations-mode == 1;
                                                    clicked => { root.action(23, 1, "", ""); }
                                                }
                                                ManagerButton {
                                                    width: 126px;
                                                    height: 34px;
                                                    label: "Segui Windows";
                                                    selected: root.animations-mode == 2;
                                                    clicked => { root.action(23, 2, "", ""); }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    if root.tab == 1: VerticalLayout {
                        width: 100%;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: "Appunti";
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Cattura, conservazione e limiti della cronologia locale.";
                            color: #8c93a8;
                            font-size: 11px;
                        }
                        Rectangle {
                            width: 100%;
                            height: 378px;
                            background: #ffffff03;
                            border-width: 1px;
                            border-color: #292e3d;
                            border-radius: 12px;
                            VerticalLayout {
                                padding: 0px;
                                spacing: 0px;
                                Rectangle {
                                    height: 86px;
                                    HorizontalLayout {
                                        padding-left: 14px;
                                        padding-right: 14px;
                                        spacing: 16px;
                                        VerticalLayout {
                                            horizontal-stretch: 1;
                                            alignment: center;
                                            spacing: 3px;
                                            Text {
                                                text: "Cattura appunti";
                                                color: #dce2ff;
                                                font-size: 12px;
                                                font-weight: 600;
                                            }
                                            Text {
                                                text: "Stesso stato di Ctrl+Shift+F11 e del menu dell’icona. La pausa temporanea resta solo nel menu.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                wrap: word-wrap;
                                            }
                                        }
                                        VerticalLayout {
                                            width: 150px;
                                            alignment: center;
                                            HorizontalLayout {
                                                width: 100%;
                                                spacing: 9px;
                                                alignment: end;
                                                Text {
                                                    text: root.capture-state;
                                                    color: root.capture-enabled ? #84d9b2 : #dce2ff;
                                                    font-size: 11px;
                                                    font-weight: 600;
                                                }
                                                SettingsSwitch {
                                                    checked: root.capture-enabled;
                                                    toggled => { root.action(3, 0, "", ""); }
                                                }
                                            }
                                        }
                                    }
                                }
                                Rectangle { height: 1px; background: #ffffff0b; }
                                Rectangle {
                                    height: 72px;
                                    HorizontalLayout {
                                        padding-left: 14px;
                                        padding-right: 14px;
                                        spacing: 16px;
                                        VerticalLayout {
                                            horizontal-stretch: 1;
                                            alignment: center;
                                            spacing: 3px;
                                            Text {
                                                text: "Cattura immagini";
                                                color: #dce2ff;
                                                font-size: 12px;
                                                font-weight: 600;
                                            }
                                            Text {
                                                text: "Salva nella cronologia le immagini copiate quando gli appunti non contengono testo. Le immagini già salvate restano.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                wrap: word-wrap;
                                            }
                                        }
                                        VerticalLayout {
                                            width: 150px;
                                            alignment: center;
                                            HorizontalLayout {
                                                width: 100%;
                                                spacing: 9px;
                                                alignment: end;
                                                Text {
                                                    text: root.capture-images ? "Attiva" : "Disattivata";
                                                    color: root.capture-images ? #84d9b2 : #dce2ff;
                                                    font-size: 11px;
                                                    font-weight: 600;
                                                }
                                                SettingsSwitch {
                                                    checked: root.capture-images;
                                                    toggled => { root.action(24, 0, "", ""); }
                                                }
                                            }
                                        }
                                    }
                                }
                                Rectangle { height: 1px; background: #ffffff0b; }
                                Rectangle {
                                    height: 72px;
                                    HorizontalLayout {
                                        padding-left: 14px;
                                        padding-right: 14px;
                                        spacing: 16px;
                                        VerticalLayout {
                                            horizontal-stretch: 1;
                                            alignment: center;
                                            spacing: 3px;
                                            Text {
                                                text: "Conservazione voci non fissate";
                                                color: #dce2ff;
                                                font-size: 12px;
                                                font-weight: 600;
                                            }
                                            Text {
                                                text: "Giorni dall’ultima copia prima dell’eliminazione. Le voci fissate non scadono.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                wrap: word-wrap;
                                            }
                                        }
                                        VerticalLayout {
                                            alignment: center;
                                            SettingsStepper {
                                                text: root.retention-text;
                                                decrement => { root.action(4, -1, "", ""); }
                                                increment => { root.action(4, 1, "", ""); }
                                            }
                                        }
                                    }
                                }
                                Rectangle { height: 1px; background: #ffffff0b; }
                                Rectangle {
                                    height: 72px;
                                    HorizontalLayout {
                                        padding-left: 14px;
                                        padding-right: 14px;
                                        spacing: 16px;
                                        VerticalLayout {
                                            horizontal-stretch: 1;
                                            alignment: center;
                                            spacing: 3px;
                                            Text {
                                                text: "Numero massimo di voci";
                                                color: #dce2ff;
                                                font-size: 12px;
                                                font-weight: 600;
                                            }
                                            Text {
                                                text: "Comprende le voci fissate. Se le fissate occupano tutti i posti, le nuove catture vengono ignorate.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                wrap: word-wrap;
                                            }
                                        }
                                        VerticalLayout {
                                            alignment: center;
                                            SettingsStepper {
                                                text: root.max-entries-text;
                                                decrement => { root.action(5, -1, "", ""); }
                                                increment => { root.action(5, 1, "", ""); }
                                            }
                                        }
                                    }
                                }
                                Rectangle { height: 1px; background: #ffffff0b; }
                                Rectangle {
                                    height: 72px;
                                    HorizontalLayout {
                                        padding-left: 14px;
                                        padding-right: 14px;
                                        spacing: 16px;
                                        VerticalLayout {
                                            horizontal-stretch: 1;
                                            alignment: center;
                                            spacing: 3px;
                                            Text {
                                                text: "Dimensione massima cronologia";
                                                color: #dce2ff;
                                                font-size: 12px;
                                                font-weight: 600;
                                            }
                                            Text {
                                                text: "Comprende le voci fissate. Ridurla elimina le voci non fissate più vecchie dopo la conferma.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                wrap: word-wrap;
                                            }
                                        }
                                        VerticalLayout {
                                            alignment: center;
                                            SettingsStepper {
                                                text: root.max-history-text;
                                                decrement => { root.action(6, -1, "", ""); }
                                                increment => { root.action(6, 1, "", ""); }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Rectangle {
                            width: 100%;
                            height: 34px;
                            background: #ffffff02;
                            border-width: 1px;
                            border-color: #ffffff0b;
                            border-radius: 9px;
                            HorizontalLayout {
                                padding-left: 11px;
                                padding-right: 11px;
                                spacing: 8px;
                                alignment: start;
                                Rectangle {
                                    width: 7px;
                                    height: 7px;
                                    border-radius: 3.5px;
                                    background: #84d9b2;
                                }
                                Text {
                                    text: root.history-summary;
                                    color: #8c93a8;
                                    font-size: 10px;
                                    vertical-alignment: center;
                                }
                            }
                        }
                    }

                    if root.tab == 4: VerticalLayout {
                        width: 100%;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: "Esclusioni";
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Scegli le applicazioni da ignorare nel promemoria delle scorciatoie e nella cattura appunti. Le due liste sono indipendenti.";
                            color: #8c93a8;
                            font-size: 11px;
                        }
                        VerticalLayout {
                            width: 100%;
                            spacing: 9px;
                            alignment: start;
                            HorizontalLayout {
                                height: 34px;
                                spacing: 10px;
                                alignment: start;
                                Rectangle {
                                    width: 28px;
                                    height: 28px;
                                    background: #778afa18;
                                    border-width: 1px;
                                    border-color: rgba(158, 175, 255, 0.169);
                                    border-radius: 8px;
                                    Text {
                                        width: 100%;
                                        height: 100%;
                                        text: "⊘";
                                        color: rgb(158, 175, 255);
                                        font-family: "Segoe UI Symbol";
                                        font-size: 13px;
                                        horizontal-alignment: center;
                                        vertical-alignment: center;
                                    }
                                }
                                VerticalLayout {
                                    horizontal-stretch: 1;
                                    alignment: center;
                                    spacing: 1px;
                                    Text {
                                        width: 100%;
                                        text: "Scorciatoie escluse";
                                        color: #dce2ff;
                                        font-size: 13px;
                                        font-weight: 650;
                                        overflow: elide;
                                    }
                                    Text {
                                        width: 100%;
                                        text: "In queste applicazioni tenere premuto Ctrl non mostra il pannello delle scorciatoie.";
                                        color: #8c93a8;
                                        font-size: 10.5px;
                                        overflow: elide;
                                    }
                                }
                            }
                            Rectangle {
                                width: 100%;
                                height: root.shortcut-group-height;
                                background: #ffffff03;
                                border-width: 1px;
                                border-color: #292e3d;
                                border-radius: 12px;
                                VerticalLayout {
                                    padding-left: 14px;
                                    padding-right: 14px;
                                    padding-top: 12px;
                                    padding-bottom: 12px;
                                    spacing: 8px;
                                    alignment: start;
                                    HorizontalLayout {
                                        width: 100%;
                                        height: 34px;
                                        spacing: 8px;
                                        alignment: start;
                                        SettingsExclusionInput {
                                            horizontal-stretch: 1;
                                            height: 34px;
                                            text <=> root.shortcut-exclusion-draft;
                                            placeholder: "Nome eseguibile (es. app.exe)";
                                            invalid: root.shortcut-exclusion-error != "";
                                            edited(value) => { root.action(13, 0, value, ""); }
                                            submitted(value) => { root.action(14, 0, value, ""); }
                                        }
                                        ManagerButton {
                                            width: 74px;
                                            height: 34px;
                                            label: "Aggiungi";
                                            primary: true;
                                            clicked => { root.action(14, 0, root.shortcut-exclusion-draft, ""); }
                                        }
                                        ManagerButton {
                                            width: 138px;
                                            height: 34px;
                                            label: "Scegli finestra…";
                                            clicked => { root.action(25, 0, "", ""); }
                                        }
                                        ManagerButton {
                                            width: 142px;
                                            height: 34px;
                                            label: "Scegli eseguibile…";
                                            clicked => { root.action(15, 0, "", ""); }
                                        }
                                    }
                                    if root.shortcut-exclusion-error != "": Text {
                                        width: 100%;
                                        height: 16px;
                                        text: root.shortcut-exclusion-error;
                                        color: #fda4af;
                                        font-size: 10px;
                                        vertical-alignment: center;
                                        overflow: elide;
                                    }
                                    if root.shortcut-exclusions.length == 0: Rectangle {
                                        width: 100%;
                                        height: 54px;
                                        background: #ffffff02;
                                        border-width: 1px;
                                        border-color: #34394a;
                                        border-radius: 10px;
                                        VerticalLayout {
                                            alignment: center;
                                            spacing: 1px;
                                            Text {
                                                text: "Nessuna applicazione esclusa";
                                                color: #c6cce0;
                                                font-size: 11px;
                                                font-weight: 600;
                                                horizontal-alignment: center;
                                            }
                                            Text {
                                                text: "Le scorciatoie continuano a comparire in tutte le app.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                horizontal-alignment: center;
                                            }
                                        }
                                    }
                                    if root.shortcut-exclusions.length > 0: VerticalLayout {
                                        width: 100%;
                                        spacing: 5px;
                                        alignment: start;
                                        for app[index] in root.shortcut-exclusions: SettingsExclusionRow {
                                            height: 38px;
                                            name: app;
                                            icon-glyph: "⊘";
                                            remove => { root.action(16, index, "", ""); }
                                        }
                                    }
                                }
                            }
                            Rectangle {
                                width: 100%;
                                height: 52px;
                                background: #ffffff03;
                                border-width: 1px;
                                border-color: #ffffff0b;
                                border-radius: 10px;
                                VerticalLayout {
                                    padding-left: 12px;
                                    padding-right: 12px;
                                    alignment: center;
                                    spacing: 2px;
                                    Text {
                                        text: "Confronto per nome eseguibile";
                                        color: #c6cce0;
                                        font-size: 10px;
                                        font-weight: 600;
                                    }
                                    Text {
                                        text: "Il confronto non distingue maiuscole e minuscole e vale per tutte le app, compreso il profilo generico. Se l’eseguibile non è riconoscibile, il pannello continua a comportarsi come oggi. Sono accettati solo nomi di file che terminano con .exe, senza percorso.";
                                        color: #8c93a8;
                                        font-size: 9.5px;
                                        wrap: word-wrap;
                                    }
                                }
                            }
                        }
                        VerticalLayout {
                            width: 100%;
                            spacing: 9px;
                            alignment: start;
                            HorizontalLayout {
                                height: 34px;
                                spacing: 10px;
                                alignment: start;
                                Rectangle {
                                    width: 28px;
                                    height: 28px;
                                    background: #778afa18;
                                    border-width: 1px;
                                    border-color: rgba(158, 175, 255, 0.169);
                                    border-radius: 8px;
                                    Text {
                                        width: 100%;
                                        height: 100%;
                                        text: "▧";
                                        color: rgb(158, 175, 255);
                                        font-family: "Segoe UI Symbol";
                                        font-size: 13px;
                                        horizontal-alignment: center;
                                        vertical-alignment: center;
                                    }
                                }
                                VerticalLayout {
                                    horizontal-stretch: 1;
                                    alignment: center;
                                    spacing: 1px;
                                    Text {
                                        width: 100%;
                                        text: "Appunti esclusi";
                                        color: #dce2ff;
                                        font-size: 13px;
                                        font-weight: 650;
                                        overflow: elide;
                                    }
                                    Text {
                                        width: 100%;
                                        text: "Il testo copiato da queste applicazioni non viene salvato nella cronologia.";
                                        color: #8c93a8;
                                        font-size: 10.5px;
                                        overflow: elide;
                                    }
                                }
                            }
                            Rectangle {
                                width: 100%;
                                height: root.clipboard-group-height;
                                background: #ffffff03;
                                border-width: 1px;
                                border-color: #292e3d;
                                border-radius: 12px;
                                VerticalLayout {
                                    padding-left: 14px;
                                    padding-right: 14px;
                                    padding-top: 12px;
                                    padding-bottom: 12px;
                                    spacing: 8px;
                                    alignment: start;
                                    HorizontalLayout {
                                        width: 100%;
                                        height: 34px;
                                        spacing: 8px;
                                        alignment: start;
                                        SettingsExclusionInput {
                                            horizontal-stretch: 1;
                                            height: 34px;
                                            text <=> root.clipboard-exclusion-draft;
                                            placeholder: "Nome eseguibile (es. app.exe)";
                                            invalid: root.clipboard-exclusion-error != "";
                                            edited(value) => { root.action(17, 0, value, ""); }
                                            submitted(value) => { root.action(18, 0, value, ""); }
                                        }
                                        ManagerButton {
                                            width: 74px;
                                            height: 34px;
                                            label: "Aggiungi";
                                            primary: true;
                                            clicked => { root.action(18, 0, root.clipboard-exclusion-draft, ""); }
                                        }
                                        ManagerButton {
                                            width: 138px;
                                            height: 34px;
                                            label: "Scegli finestra…";
                                            clicked => { root.action(26, 0, "", ""); }
                                        }
                                        ManagerButton {
                                            width: 142px;
                                            height: 34px;
                                            label: "Scegli eseguibile…";
                                            clicked => { root.action(19, 0, "", ""); }
                                        }
                                    }
                                    if root.clipboard-exclusion-error != "": Text {
                                        width: 100%;
                                        height: 16px;
                                        text: root.clipboard-exclusion-error;
                                        color: #fda4af;
                                        font-size: 10px;
                                        vertical-alignment: center;
                                        overflow: elide;
                                    }
                                    if root.clipboard-exclusions.length == 0: Rectangle {
                                        width: 100%;
                                        height: 54px;
                                        background: #ffffff02;
                                        border-width: 1px;
                                        border-color: #34394a;
                                        border-radius: 10px;
                                        VerticalLayout {
                                            alignment: center;
                                            spacing: 1px;
                                            Text {
                                                text: "Nessuna applicazione esclusa";
                                                color: #c6cce0;
                                                font-size: 11px;
                                                font-weight: 600;
                                                horizontal-alignment: center;
                                            }
                                            Text {
                                                text: "Il testo copiato viene salvato da tutte le app.";
                                                color: #8c93a8;
                                                font-size: 10.5px;
                                                horizontal-alignment: center;
                                            }
                                        }
                                    }
                                    if root.clipboard-exclusions.length > 0: VerticalLayout {
                                        width: 100%;
                                        spacing: 5px;
                                        alignment: start;
                                        for app[index] in root.clipboard-exclusions: SettingsExclusionRow {
                                            height: 38px;
                                            name: app;
                                            icon-glyph: "▧";
                                            remove => { root.action(20, index, "", ""); }
                                        }
                                    }
                                }
                            }
                            Rectangle {
                                width: 100%;
                                height: 52px;
                                background: #ffffff03;
                                border-width: 1px;
                                border-color: #ffffff0b;
                                border-radius: 10px;
                                VerticalLayout {
                                    padding-left: 12px;
                                    padding-right: 12px;
                                    alignment: center;
                                    spacing: 2px;
                                    Text {
                                        text: "Origine e voci già salvate";
                                        color: #c6cce0;
                                        font-size: 10px;
                                        font-weight: 600;
                                    }
                                    Text {
                                        text: "Il programma di origine viene riconosciuto dall’eseguibile della finestra che ha copiato: alcuni programmi che usano processi di servizio possono non essere esclusi. Il testo copiato da un’app esclusa non entra nella cronologia e non aggiorna i duplicati; le voci già salvate restano. Le due liste sono indipendenti.";
                                        color: #8c93a8;
                                        font-size: 9.5px;
                                        wrap: word-wrap;
                                    }
                                }
                            }
                        }
                    }

                    if root.tab == 5: VerticalLayout {
                        width: 100%;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: "Snippet";
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Esporta e importa gli snippet. I file esportati non sono cifrati: conservali in sicurezza.";
                            color: #8c93a8;
                            font-size: 11px;
                        }
                        Rectangle {
                            width: 100%;
                            height: 126px;
                            background: #ffffff04;
                            border-width: 1px;
                            border-color: #292e3d;
                            border-radius: 12px;
                            VerticalLayout {
                                padding: 14px;
                                spacing: 6px;
                                alignment: start;
                                Text {
                                    text: "BACKUP INTERNO";
                                    color: #60687c;
                                    font-size: 9px;
                                    font-weight: 750;
                                }
                                Text {
                                    text: "Un file JSON con titolo, tag e contenuto. L’import aggiunge gli snippet mancanti e salta quelli identici.";
                                    color: #8c93a8;
                                    font-size: 10.5px;
                                    wrap: word-wrap;
                                }
                                HorizontalLayout {
                                    width: 100%;
                                    spacing: 8px;
                                    alignment: start;
                                    ManagerButton {
                                        width: 156px;
                                        height: 32px;
                                        label: "Esporta backup…";
                                        primary: true;
                                        clicked => { root.action(29, 0, "", ""); }
                                    }
                                    ManagerButton {
                                        width: 156px;
                                        height: 32px;
                                        label: "Importa backup…";
                                        clicked => { root.action(30, 0, "", ""); }
                                    }
                                }
                            }
                        }
                        Rectangle {
                            width: 100%;
                            height: 118px;
                            background: #ffffff04;
                            border-width: 1px;
                            border-color: #292e3d;
                            border-radius: 12px;
                            VerticalLayout {
                                padding: 14px;
                                spacing: 6px;
                                alignment: start;
                                Text {
                                    text: "ARCHIVIO ZIP";
                                    color: #60687c;
                                    font-size: 9px;
                                    font-weight: 750;
                                }
                                Text {
                                    text: "Un file di testo per ogni snippet, chiamato come il titolo. I tag non vengono inclusi.";
                                    color: #8c93a8;
                                    font-size: 10.5px;
                                    wrap: word-wrap;
                                }
                                ManagerButton {
                                    width: 156px;
                                    height: 32px;
                                    label: "Esporta ZIP…";
                                    clicked => { root.action(31, 0, "", ""); }
                                }
                            }
                        }
                        if root.transfer-status != "": Rectangle {
                            width: 100%;
                            height: 42px;
                            background: root.transfer-status-error
                                ? rgba(244, 63, 94, 0.078)
                                : rgba(34, 197, 94, 0.078);
                            border-width: 1px;
                            border-color: root.transfer-status-error
                                ? rgba(244, 63, 94, 0.333)
                                : rgba(34, 197, 94, 0.29);
                            border-radius: 9px;
                            Text {
                                x: 11px;
                                y: 0px;
                                width: parent.width - 22px;
                                height: 100%;
                                text: root.transfer-status;
                                color: root.transfer-status-error ? #fda4af : rgb(134, 239, 172);
                                font-size: 10.5px;
                                vertical-alignment: center;
                                wrap: word-wrap;
                            }
                        }
                    }

                    if root.tab == 2: VerticalLayout {
                        width: 100%;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: "Tasti globali";
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Funzionano in qualsiasi applicazione. Premi Modifica e registra una combinazione; Esc annulla.";
                            color: #8c93a8;
                            font-size: 11px;
                        }
                        Rectangle {
                            width: 100%;
                            height: 284px;
                            background: #ffffff03;
                            border-width: 1px;
                            border-color: #292e3d;
                            border-radius: 12px;
                            VerticalLayout {
                                padding: 0px;
                                spacing: 0px;
                                SettingsHotkeyRow {
                                    title: "Pausa/riprendi promemoria";
                                    description: "Sospende o riattiva il promemoria delle scorciatoie.";
                                    keys: root.pause-keys;
                                    recording: root.recording == 0;
                                    capture-tokens: root.capture-tokens;
                                    feedback: root.feedback-action == 0 ? root.feedback-text : "";
                                    feedback-error: root.feedback-error;
                                    record => { root.action(7, 0, "", ""); }
                                }
                                Rectangle { height: 1px; background: #ffffff0b; }
                                SettingsHotkeyRow {
                                    title: "Apri gestore appunti";
                                    description: "Apre cronologia e snippet. La combinazione viene riservata e non arriva all’app attiva.";
                                    keys: root.history-keys;
                                    recording: root.recording == 1;
                                    capture-tokens: root.capture-tokens;
                                    feedback: root.feedback-action == 1 ? root.feedback-text : "";
                                    feedback-error: root.feedback-error;
                                    record => { root.action(7, 1, "", ""); }
                                }
                                Rectangle { height: 1px; background: #ffffff0b; }
                                SettingsHotkeyRow {
                                    title: "Attiva/disattiva cattura appunti";
                                    description: "Stesso interruttore della sezione Appunti e del menu dell’icona.";
                                    keys: root.capture-keys;
                                    recording: root.recording == 2;
                                    capture-tokens: root.capture-tokens;
                                    feedback: root.feedback-action == 2 ? root.feedback-text : "";
                                    feedback-error: root.feedback-error;
                                    record => { root.action(7, 2, "", ""); }
                                }
                            }
                        }
                        Rectangle {
                            width: 100%;
                            height: 58px;
                            background: #ffffff03;
                            border-width: 1px;
                            border-color: #ffffff0b;
                            border-radius: 10px;
                            VerticalLayout {
                                padding-left: 12px;
                                padding-right: 12px;
                                alignment: center;
                                spacing: 2px;
                                Text {
                                    text: "Conflitti";
                                    color: #c6cce0;
                                    font-size: 10.5px;
                                    font-weight: 600;
                                }
                                Text {
                                    text: "I conflitti vengono controllati solo tra queste tre azioni. I tasti sono letti con un hook globale, quindi non è possibile sapere se un altro programma usa la stessa combinazione. La vecchia combinazione smette di essere intercettata subito.";
                                    color: #8c93a8;
                                    font-size: 10px;
                                    wrap: word-wrap;
                                }
                            }
                        }
                    }

                    if root.tab == 3: VerticalLayout {
                        width: 100%;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: "Informazioni";
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: "Versione installata e dove sono conservati i dati locali.";
                            color: #8c93a8;
                            font-size: 11px;
                        }
                        HorizontalLayout {
                            width: 100%;
                            spacing: 9px;
                            Rectangle {
                                width: 200px;
                                height: 116px;
                                background: #ffffff04;
                                border-width: 1px;
                                border-color: #292e3d;
                                border-radius: 12px;
                                VerticalLayout {
                                    padding: 13px;
                                    spacing: 5px;
                                    alignment: start;
                                    Text {
                                        text: "VERSIONE";
                                        color: #60687c;
                                        font-size: 9px;
                                        font-weight: 750;
                                    }
                                    Text {
                                        text: root.version;
                                        color: #dce2ff;
                                        font-size: 13px;
                                        font-weight: 650;
                                    }
                                    Text {
                                        text: "ShortcutBuddy_R · build di anteprima";
                                        color: #8c93a8;
                                        font-size: 10.5px;
                                        overflow: elide;
                                    }
                                    HorizontalLayout {
                                        width: 100%;
                                        spacing: 12px;
                                        alignment: start;
                                        SettingsLink {
                                            label: "GitHub";
                                            clicked => { root.action(21, 0, "", ""); }
                                        }
                                        SettingsLink {
                                            label: "Arturo Iafrate";
                                            clicked => { root.action(22, 0, "", ""); }
                                        }
                                    }
                                }
                            }
                            Rectangle {
                                width: root.width - 469px;
                                height: 116px;
                                background: #ffffff04;
                                border-width: 1px;
                                border-color: #292e3d;
                                border-radius: 12px;
                                VerticalLayout {
                                    padding: 13px;
                                    spacing: 5px;
                                    alignment: start;
                                    Text {
                                        text: "CARTELLA DATI";
                                        color: #60687c;
                                        font-size: 9px;
                                        font-weight: 750;
                                    }
                                    Text {
                                        text: root.data-dir;
                                        color: #c6cce0;
                                        font-family: "Consolas";
                                        font-size: 10px;
                                        overflow: elide;
                                    }
                                    Text {
                                        text: "Contiene history.sqlite e history.key.";
                                        color: #8c93a8;
                                        font-size: 10.5px;
                                    }
                                    ManagerButton {
                                        width: 106px;
                                        label: "Apri cartella";
                                        clicked => { root.action(11, 0, "", ""); }
                                    }
                                }
                            }
                        }
                        Rectangle {
                            width: 100%;
                            height: 108px;
                            background: #ffffff04;
                            border-width: 1px;
                            border-color: #292e3d;
                            border-radius: 12px;
                            VerticalLayout {
                                padding: 13px;
                                spacing: 5px;
                                alignment: start;
                                Text {
                                    text: "CIFRATURA DEI DATI";
                                    color: #60687c;
                                    font-size: 9px;
                                    font-weight: 750;
                                }
                                Text {
                                    text: "Cronologia e snippet cifrati con AES-256-GCM";
                                    color: #dce2ff;
                                    font-size: 13px;
                                    font-weight: 650;
                                }
                                Text {
                                    text: "La chiave è in history.key, protetta da Windows per l’utente corrente. Se perdi la chiave o il profilo Windows, i dati non sono recuperabili. La cifratura è sempre attiva.";
                                    color: #8c93a8;
                                    font-size: 10.5px;
                                    wrap: word-wrap;
                                }
                            }
                        }
                    }
                }
                }
            }
            WindowFooter {
                width: 100%;
                keys: ["Esc", "Salvataggio"];
                labels: ["chiude", "immediato"];
            }
        }

        Rectangle {
            visible: root.limit-open;
            x: 0px;
            y: 0px;
            width: 100%;
            height: 100%;
            background: #05070bcc;
            TouchArea {
                width: 100%;
                height: 100%;
            }
            Rectangle {
                x: (root.width - self.width) / 2;
                y: (root.height - self.height) / 2;
                width: min(460px, root.width - 28px);
                height: root.limit-warning != "" ? 352px : 304px;
                background: #141720;
                border-width: 1px;
                border-color: #ffffff20;
                border-radius: 16px;
                drop-shadow-color: #000000b0;
                drop-shadow-blur: 30px;
                drop-shadow-offset-y: 12px;
                settings-limit-scope := FocusScope {
                    width: 100%;
                    height: 100%;
                    key-pressed(event) => {
                        if (event.text == Key.Escape) {
                            root.action(10, 0, "", "");
                            accept
                        } else if (event.text == Key.Return) {
                            root.action(9, 0, "", "");
                            accept
                        } else {
                            reject
                        }
                    }
                    VerticalLayout {
                        padding: 22px;
                        spacing: 10px;
                        alignment: start;
                        Text {
                            text: root.limit-title;
                            color: #f0f2f8;
                            font-size: 17px;
                            font-weight: 650;
                        }
                        Text {
                            text: root.limit-summary;
                            color: #8c93a8;
                            font-size: 12px;
                            wrap: word-wrap;
                        }
                        Rectangle {
                            width: 100%;
                            height: 72px;
                            background: #ffffff04;
                            border-width: 1px;
                            border-color: #292e3d;
                            border-radius: 10px;
                            VerticalLayout {
                                padding: 10px;
                                spacing: 5px;
                                alignment: center;
                                HorizontalLayout {
                                    Text { text: "Valore"; color: #8c93a8; font-size: 11px; }
                                    Rectangle { horizontal-stretch: 1; }
                                    Text { text: root.limit-value; color: #dce2ff; font-size: 11px; font-weight: 600; }
                                }
                                HorizontalLayout {
                                    Text { text: "Voci eliminate"; color: #8c93a8; font-size: 11px; }
                                    Rectangle { horizontal-stretch: 1; }
                                    Text { text: root.limit-removed; color: #dce2ff; font-size: 11px; font-weight: 600; }
                                }
                                HorizontalLayout {
                                    Text { text: "Spazio liberato"; color: #8c93a8; font-size: 11px; }
                                    Rectangle { horizontal-stretch: 1; }
                                    Text { text: root.limit-freed; color: #dce2ff; font-size: 11px; font-weight: 600; }
                                }
                            }
                        }
                        if root.limit-warning != "": Rectangle {
                            width: 100%;
                            height: 48px;
                            background: rgba(245, 158, 11, 0.071);
                            border-width: 1px;
                            border-color: rgba(245, 158, 11, 0.333);
                            border-radius: 9px;
                            Text {
                                x: 11px;
                                width: parent.width - 22px;
                                height: 100%;
                                text: root.limit-warning;
                                color: #fcd34d;
                                font-size: 10.5px;
                                vertical-alignment: center;
                                wrap: word-wrap;
                            }
                        }
                        Rectangle { vertical-stretch: 1; }
                        HorizontalLayout {
                            width: 100%;
                            alignment: end;
                            spacing: 8px;
                            ManagerButton {
                                width: 84px;
                                label: "Annulla";
                                quiet: true;
                                clicked => { root.action(10, 0, "", ""); }
                            }
                            ManagerButton {
                                width: 132px;
                                label: root.limit-confirm-label;
                                danger: true;
                                clicked => { root.action(9, 0, "", ""); }
                            }
                        }
                    }
                }
            }
        }
    }

    export component WindowPickerPrompt inherits Window {
        title: "ShortcutBuddy — Scegli finestra";
        default-font-family: "Segoe UI";
        no-frame: true;
        always-on-top: true;
        preferred-width: 580px;
        preferred-height: 92px;
        min-width: 580px;
        min-height: 92px;
        background: #11141d;

        in property<string> destination;

        Rectangle {
            width: 100%;
            height: 100%;
            background: #141824;
            border-width: 1px;
            border-color: #8296ff66;
            HorizontalLayout {
                padding-left: 18px;
                padding-right: 18px;
                padding-top: 14px;
                padding-bottom: 14px;
                spacing: 12px;
                alignment: start;
                Rectangle {
                    width: 36px;
                    height: 36px;
                    background: #778afa18;
                    border-width: 1px;
                    border-color: rgba(158, 175, 255, 0.208);
                    border-radius: 9px;
                    Text {
                        width: 100%;
                        height: 100%;
                        text: "⌖";
                        color: rgb(158, 175, 255);
                        font-family: "Segoe UI Symbol";
                        font-size: 18px;
                        horizontal-alignment: center;
                        vertical-alignment: center;
                    }
                }
                VerticalLayout {
                    horizontal-stretch: 1;
                    alignment: center;
                    spacing: 3px;
                    Text {
                        text: "Scegli una finestra";
                        color: #f0f2f8;
                        font-size: 13px;
                        font-weight: 650;
                    }
                    Text {
                        text: "Fai clic sulla finestra dell’app da escludere per «" + root.destination + "». Esc o clic destro annullano.";
                        color: #9da8c8;
                        font-size: 11px;
                        wrap: word-wrap;
                    }
                }
            }
        }
    }
}

pub(crate) struct SettingsView {
    pub(crate) tab: i32,
    pub(crate) error_text: String,
    pub(crate) hold_delay: u32,
    pub(crate) hold_delay_text: String,
    pub(crate) overlay_scale: u32,
    pub(crate) overlay_scale_text: String,
    pub(crate) animations_mode: i32,
    pub(crate) capture_enabled: bool,
    pub(crate) capture_state: String,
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
    pub(crate) transfer_status: String,
    pub(crate) transfer_status_error: bool,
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
    pub(crate) preview_kind: &'a str,
    pub(crate) preview_monospace: bool,
    pub(crate) preview_image: Option<&'a slint::Image>,
    pub(crate) search_open: bool,
    pub(crate) search_focused: bool,
    pub(crate) snippet_mode: bool,
    pub(crate) delete_confirmation: bool,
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
    pub(crate) current: usize,
    pub(crate) pinned_current: i32,
    pub(crate) entry_current: i32,
    pub(crate) preview_title: &'a str,
    pub(crate) preview_content: &'a str,
    pub(crate) preview_kind: &'a str,
    pub(crate) preview_monospace: bool,
    pub(crate) preview_image: Option<&'a slint::Image>,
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
}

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
        apply_motion_preferences!(component);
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
    on_action: impl FnMut(i32, i32, slint::SharedString, slint::SharedString) + 'static,
    on_close: impl FnMut() -> slint::CloseRequestResponse + 'static,
) -> Result<(), slint::PlatformError> {
    let component = SettingsWindow::new()?;
    apply_motion_preferences!(component);
    component.on_action(on_action);
    component.window().on_close_requested(on_close);
    SETTINGS.with(|settings| *settings.borrow_mut() = Some(component));
    Ok(())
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
            component.set_capture_enabled(view.capture_enabled);
            component.set_capture_state(view.capture_state.into());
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
            component.set_transfer_status(view.transfer_status.into());
            component.set_transfer_status_error(view.transfer_status_error);
        }
    });
}

pub(crate) fn show_settings() -> bool {
    if is_headless() {
        return true;
    }
    SETTINGS.with(|settings| {
        settings.borrow().as_ref().is_some_and(|component| {
            apply_motion_preferences!(component);
            component.window().show().is_ok()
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
        component.window().show().is_ok()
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

pub(crate) fn show_catalog_editor() -> bool {
    if is_headless() {
        return true;
    }
    CATALOG_EDITOR.with(|editor| {
        editor.borrow().as_ref().is_some_and(|component| {
            apply_motion_preferences!(component);
            component.window().show().is_ok()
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
    HISTORY.with(|history| {
        history.borrow().as_ref().is_some_and(|component| {
            apply_motion_preferences!(component);
            component.window().show().is_ok()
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
    component.set_pinned_current(view.pinned_current);
    component.set_entry_current(view.entry_current);
    component.set_current(view.current as i32);
    component.set_preview_title(view.preview_title.into());
    component.set_preview_content(view.preview_content.into());
    component.set_preview_kind(view.preview_kind.into());
    component.set_preview_monospace(view.preview_monospace);
    component.set_has_preview_image(view.preview_image.is_some());
    match view.preview_image {
        Some(image) => component.set_preview_image(image.clone()),
        None => component.set_preview_image(slint::Image::default()),
    }
    component.set_search_focused(view.search_focused);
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
            "delete_title": component.get_delete_title().to_string(),
            "quick_primary_label": component.get_quick_primary_label().to_string(),
            "quick_status": component.get_quick_status().to_string(),
            "quick_status_error": component.get_quick_status_error(),
            "quick_menu_open": component.get_quick_menu_open(),
            "quick_menu_selected": component.get_quick_menu_selected(),
            "quick_actions": model_strings(&component.get_quick_actions()),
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
            "hold_delay": component.get_hold_delay(),
            "hold_delay_text": component.get_hold_delay_text().to_string(),
            "overlay_scale": component.get_overlay_scale(),
            "overlay_scale_text": component.get_overlay_scale_text().to_string(),
            "animations_mode": component.get_animations_mode(),
            "capture_enabled": component.get_capture_enabled(),
            "capture_state": component.get_capture_state().to_string(),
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
            "version": component.get_version().to_string(),
            "data_dir": component.get_data_dir().to_string(),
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
