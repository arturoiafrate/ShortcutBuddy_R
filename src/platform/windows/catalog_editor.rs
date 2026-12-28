use super::*;

pub(super) const EDITOR_STATUS_NORMAL: u8 = 0;
pub(super) const EDITOR_STATUS_WARN: u8 = 1;
pub(super) const EDITOR_STATUS_ERROR: u8 = 2;
pub(super) const EDITOR_STATUS_OK: u8 = 3;

pub(super) fn set_editor_status(runtime: &mut Runtime, text: impl Into<String>, tone: u8) {
    runtime.editor_status = text.into();
    runtime.editor_status_tone = tone;
}

pub(super) fn stop_editor_capture(runtime: &mut Runtime) {
    runtime.key_capture = None;
    runtime.editor_capture_hint.clear();
    runtime.editor_capture_warn = false;
}

pub(super) fn catalog_count(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

pub(super) fn open_catalog_editor() {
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

pub(super) fn close_catalog_editor() {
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

pub(super) fn editor_modal_open(runtime: &Runtime) -> bool {
    runtime.editor_profile_dialog.is_some()
        || runtime.editor_delete_profile
        || runtime.editor_delete_shortcut
}

pub(super) fn clear_editor_profile_icon_state(runtime: &mut Runtime) {
    runtime.editor_profile_icon_action = IconDraftAction::Keep;
    runtime.editor_profile_icon_preview = None;
    runtime.editor_profile_icon_source = None;
    runtime.editor_profile_icon_error.clear();
}

pub(super) fn profile_initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map(|character| character.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".into())
}

pub(super) fn read_icon_file(path: &Path) -> Result<Vec<u8>, IconError> {
    let length = std::fs::metadata(path)
        .map_err(|_| IconError::Invalid)?
        .len();
    if length > icons::MAX_ICON_FILE_BYTES as u64 {
        return Err(IconError::TooLarge);
    }
    std::fs::read(path).map_err(|_| IconError::Invalid)
}

pub(super) fn icon_source_fingerprint(path: &Path) -> String {
    let metadata = std::fs::metadata(path).ok();
    let length = metadata.as_ref().map(|meta| meta.len()).unwrap_or(0);
    let modified = metadata
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}|{length}|{modified}", path.to_string_lossy())
}

pub(super) fn choose_editor_profile_icon() {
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

pub(super) fn choose_editor_profile_exe_icon() {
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

pub(super) fn reset_editor_profile_icon() {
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
pub(super) fn debug_inject_editor_profile_icon(extracted: bool) {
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

pub(super) fn handle_catalog_editor_action(action: i32, index: i32, first: &str, second: &str) {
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

pub(super) fn select_editor_profile(index: i32) {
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

pub(super) fn select_editor_profile_in_runtime(runtime: &mut Runtime, id: i64) {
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

pub(super) fn select_editor_shortcut(index: i32) {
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

pub(super) fn select_editor_shortcut_in_runtime(runtime: &mut Runtime, shortcut: &CatalogShortcut) {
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

pub(super) fn set_editor_filter(filter: &str) {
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

pub(super) fn set_editor_profile_filter(filter: &str) {
    with_runtime(|runtime| {
        if !editor_modal_open(runtime) {
            runtime.editor_profile_filter = filter.to_owned();
        }
    });
}

pub(super) fn open_new_editor_profile() {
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

pub(super) fn open_edit_editor_profile() {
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

pub(super) fn update_editor_profile_app_name(app_name: &str) {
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

pub(super) fn update_editor_profile_display_name(display_name: &str) {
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

pub(super) fn validate_editor_profile_fields(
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

pub(super) fn save_editor_profile(app_name: &str, display_name: &str) {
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

pub(super) fn apply_profile_icon_action(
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

pub(super) fn schedule_auto_icon_extraction(profile_id: i64, path: PathBuf) {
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

pub(super) fn finish_auto_icon_extraction(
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

pub(super) fn on_auto_icon_stored(profile_id: i64, revision: i64) {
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

pub(super) fn cancel_editor_profile_dialog() {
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

pub(super) fn request_delete_editor_profile() {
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

pub(super) fn confirm_delete_editor_profile() {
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

pub(super) fn cancel_delete_editor_profile() {
    with_runtime(|runtime| runtime.editor_delete_profile = false);
}

pub(super) fn open_new_editor_shortcut() {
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

pub(super) fn close_editor_shortcut_panel() {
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

pub(super) fn update_editor_description(text: &str) {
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

pub(super) fn editor_shortcut_dirty_state(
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

pub(super) fn update_editor_shortcut_dirty(runtime: &mut Runtime) {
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

pub(super) fn save_editor_shortcut(description: &str) {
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

pub(super) fn request_delete_editor_shortcut() {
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

pub(super) fn confirm_delete_editor_shortcut() {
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

pub(super) fn cancel_delete_editor_shortcut() {
    with_runtime(|runtime| runtime.editor_delete_shortcut = false);
}

pub(super) fn restore_editor_shortcut_keys() {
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

pub(super) fn toggle_editor_favorite(shortcut_id: i64) {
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

pub(super) fn toggle_editor_favorite_selected() {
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

pub(super) fn toggle_editor_favorite_index(index: i32) {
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

pub(super) fn start_or_cancel_editor_capture() {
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

pub(super) fn handle_catalog_editor_key(key: &str, down: bool) {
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

pub(super) fn editor_move_selection(delta: i32) {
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

pub(super) fn editor_toggle_pane() {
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

pub(super) fn editor_enter() {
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

pub(super) fn editor_escape() {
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

pub(super) fn editor_f2() {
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

pub(super) fn editor_matching_shortcuts(profile: &CatalogProfile, query: &str) -> Vec<usize> {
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

pub(super) fn editor_key_tokens(keys_storage: &str) -> Vec<String> {
    serde_json::from_str(keys_storage).unwrap_or_default()
}

pub(super) fn refresh_catalog_editor() {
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

pub(super) fn update_shortcut_capture(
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

pub(super) fn normalize_capture_token(token: &str) -> Option<String> {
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

pub(super) fn is_modifier_token(token: &str) -> bool {
    matches!(token, "Ctrl" | "Shift" | "Alt" | "Win")
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
