use super::*;

pub(super) fn open_history() {
    capture_history_destination(app_foreground());
    let (action, overlay_hwnd) = with_runtime(|runtime| {
        ensure_history_cache(runtime);
        if let Ok(now) = crate::storage::unix_time_seconds() {
            let retention = runtime.settings.clipboard_rules().retention_seconds;
            runtime
                .cache
                .prune_expired(clipboard::expiration_cutoff(now, retention));
        }
        runtime.history_query.clear();
        runtime.history_kind_filter = crate::history_cache::KindFilter::All;
        runtime.snippet_query.clear();
        runtime.history_selected = if runtime.cache_loaded {
            runtime.cache.first_unpinned_entry()
        } else {
            0
        };
        runtime.snippet_selected = 0;
        runtime.snippet_mode = false;
        runtime.history_search_open = false;
        runtime.history_search_focused = false;
        runtime.history_tab = HotkeyState::default();
        runtime.history_key_up_to_swallow = None;
        runtime.snippet_editor_visible = false;
        runtime.snippet_editor_mode = SnippetEditorMode::Closed;
        runtime.delete_confirmation = false;
        runtime.pending_snippet_delete = None;
        runtime.clear_history_confirmation = false;
        reset_quick_state(runtime);
        runtime.history_visible = true;
        runtime.history_activating = true;
        refresh_history_filters(runtime);
        (runtime.session.cancel(), runtime.overlay_hwnd)
    });
    dispatch(action, overlay_hwnd);
    ui::set_snippet_editor(false, false, "", "", "", "");
    update_history_view();
    if !ui::show_history() {
        with_runtime(|runtime| {
            runtime.history_visible = false;
            runtime.history_activating = false;
        });
        eprintln!("[clipboard] could not open history window");
    } else if let Some(hwnd) = ui::history_hwnd() {
        let hwnd = HWND(hwnd as *mut _);
        focus_history_window();
        ui::focus_history_manager();
        set_window_icon(hwnd);
        ui::set_history_native_backdrop(set_acrylic_backdrop(hwnd));
        schedule_history_focus();
    } else {
        with_runtime(|runtime| runtime.history_activating = false);
    }
}

pub(super) fn refresh_history_filters(runtime: &mut Runtime) {
    runtime.history_matches = runtime
        .cache
        .filter_entries_by_kind(&runtime.history_query, runtime.history_kind_filter);
    runtime.snippet_matches = runtime.cache.filter_snippets(&runtime.snippet_query);
}

pub(super) fn history_cache_snapshot(
    history: &History,
) -> rusqlite::Result<(Vec<crate::storage::Entry>, Vec<Snippet>)> {
    Ok((history.entries()?, history.snippets()?))
}

pub(super) fn ensure_history_cache(runtime: &mut Runtime) {
    if runtime.cache_loaded || runtime.cache_loading {
        return;
    }
    #[cfg(debug_assertions)]
    if runtime.debug.is_some() {
        if let Ok((entries, snippets)) = history_cache_snapshot(&runtime.history) {
            runtime.cache = HistoryCache::new(entries, snippets);
            runtime.cache_loaded = true;
            refresh_history_filters(runtime);
        }
        return;
    }
    let Some(writer) = runtime.writer.as_ref() else {
        return;
    };
    runtime.cache_load_seq = runtime.cache_load_seq.wrapping_add(1);
    let seq = runtime.cache_load_seq;
    let queued = writer.try_enqueue(move |history| {
        let result = history_cache_snapshot(history);
        queue_writer_completion(move || finish_history_cache_load(seq, result));
    });
    if queued {
        runtime.cache_loading = true;
        schedule_writer_drain();
    }
}

pub(super) fn finish_history_cache_load(
    seq: u64,
    result: rusqlite::Result<(Vec<crate::storage::Entry>, Vec<Snippet>)>,
) {
    let installed = with_runtime(|runtime| {
        if runtime.cache_load_seq != seq || !runtime.cache_loading {
            return false;
        }
        runtime.cache_loading = false;
        if runtime.cache_reload_after_load {
            runtime.cache_reload_after_load = false;
            ensure_history_cache(runtime);
            return false;
        }
        match result {
            Ok((entries, snippets)) => {
                runtime.cache = HistoryCache::new(entries, snippets);
                runtime.cache_loaded = true;
                refresh_history_filters(runtime);
                if runtime.history_visible
                    && runtime.history_query.is_empty()
                    && !runtime.snippet_mode
                {
                    runtime.history_selected = runtime.cache.first_unpinned_entry();
                } else {
                    runtime.history_selected = runtime
                        .history_selected
                        .min(runtime.history_matches.len().saturating_sub(1));
                }
                runtime.snippet_selected = runtime
                    .snippet_selected
                    .min(runtime.snippet_matches.len().saturating_sub(1));
                true
            }
            Err(_) => {
                eprintln!("[clipboard] could not load manager entries");
                false
            }
        }
    });
    if !installed {
        return;
    }
    let (history_visible, buddybar_visible) =
        with_runtime(|runtime| (runtime.history_visible, runtime.buddybar_visible));
    if history_visible {
        update_history_view();
    }
    if buddybar_visible {
        refresh_buddybar_view();
    }
}

pub(super) fn mark_history_cache_stale(runtime: &mut Runtime) {
    if runtime.cache_loading {
        runtime.cache_reload_after_load = true;
    } else if runtime.cache_loaded && reload_history_cache(runtime).is_err() {
        runtime.cache_loaded = false;
    }
}

pub(super) fn reload_history_cache(runtime: &mut Runtime) -> rusqlite::Result<()> {
    let selected_entry_id = if runtime.history_visible && !runtime.snippet_mode {
        selected_entry_in(runtime).map(|entry| entry.id)
    } else {
        None
    };
    let selected_snippet_id = if runtime.history_visible && runtime.snippet_mode {
        selected_snippet_in(runtime).map(|snippet| snippet.id)
    } else {
        None
    };
    let entries = runtime.history.entries()?;
    let snippets = runtime.history.snippets()?;
    runtime.cache = HistoryCache::new(entries, snippets);
    runtime.cache_loaded = true;
    refresh_history_filters(runtime);
    runtime.history_selected = runtime
        .history_selected
        .min(runtime.history_matches.len().saturating_sub(1));
    runtime.snippet_selected = runtime
        .snippet_selected
        .min(runtime.snippet_matches.len().saturating_sub(1));
    if let Some(id) = selected_entry_id {
        runtime.history_selected =
            runtime
                .cache
                .position_of_entry(&runtime.history_matches, id, runtime.history_selected);
    }
    if let Some(id) = selected_snippet_id {
        runtime.snippet_selected = runtime.cache.position_of_snippet(
            &runtime.snippet_matches,
            id,
            runtime.snippet_selected,
        );
        runtime.snippet_selected = runtime
            .snippet_selected
            .min(runtime.snippet_matches.len().saturating_sub(1));
    }
    Ok(())
}

pub(super) fn complete_write_failure(message: &'static str) {
    let reloaded = with_runtime(|runtime| {
        if !runtime.cache_loaded {
            return true;
        }
        reload_history_cache(runtime).is_ok()
    });
    if !reloaded {
        eprintln!("[clipboard] could not reload manager snapshot");
    }
    let visible = with_runtime(|runtime| {
        runtime.quick_status = message.to_owned();
        runtime.quick_status_error = true;
        runtime.history_visible
    });
    if visible {
        update_history_view();
    }
}

pub(super) fn selected_snippet_in(runtime: &Runtime) -> Option<&Snippet> {
    runtime
        .snippet_matches
        .get(runtime.snippet_selected)
        .and_then(|&index| runtime.cache.snippet(index))
}

pub(super) fn selected_entry_in(runtime: &Runtime) -> Option<&crate::storage::Entry> {
    runtime
        .history_matches
        .get(runtime.history_selected)
        .and_then(|&index| runtime.cache.entry(index))
}

pub(super) fn selected_snippet() -> Option<Snippet> {
    with_runtime(|runtime| selected_snippet_in(runtime).cloned())
}

pub(super) fn history_completion(runtime: &Runtime) -> String {
    if !runtime.history_visible || !runtime.history_search_open {
        return String::new();
    }
    if runtime.snippet_mode {
        selected_snippet_in(runtime)
            .map(|snippet| history_preview(&snippet.title))
            .and_then(|label| crate::command::completion_suffix(&runtime.snippet_query, &label))
            .unwrap_or_default()
    } else {
        selected_entry_in(runtime)
            .map(entry_row_label)
            .and_then(|label| crate::command::completion_suffix(&runtime.history_query, &label))
            .unwrap_or_default()
    }
}

pub(super) enum QuickSelection {
    None,
    Unavailable(bool),
    Ready(quick_actions::Action, String),
}

pub(super) fn reset_quick_state(runtime: &mut Runtime) {
    runtime.quick_status.clear();
    runtime.quick_status_error = false;
    runtime.quick_menu_open = false;
    runtime.quick_menu_selected = 0;
    runtime.quick_pending_text = None;
}

pub(super) fn clear_quick_state() {
    with_runtime(reset_quick_state);
}

pub(super) fn no_quick_action_message(snippet: bool) -> String {
    if snippet {
        crate::lang::t("Nessuna azione rapida disponibile per questo snippet.").into()
    } else {
        crate::lang::t("Nessuna azione rapida disponibile per questo testo.").into()
    }
}

pub(super) fn current_quick_selection() -> QuickSelection {
    let (visible, snippet_mode, blocked) = with_runtime(|runtime| {
        (
            runtime.history_visible,
            runtime.snippet_mode,
            runtime.delete_confirmation || runtime.snippet_editor_visible,
        )
    });
    if !visible || blocked {
        return QuickSelection::None;
    }
    if snippet_mode {
        let Some(snippet) = selected_snippet() else {
            return QuickSelection::None;
        };
        match quick_actions::primary_for(snippet.kind) {
            Some(action) => QuickSelection::Ready(action, snippet.content),
            None => QuickSelection::Unavailable(true),
        }
    } else {
        with_runtime(|runtime| {
            let Some(entry) = selected_entry_in(runtime) else {
                return QuickSelection::None;
            };
            match quick_actions::primary_for(entry.kind) {
                Some(action) => QuickSelection::Ready(action, entry.text.clone()),
                None => QuickSelection::Unavailable(false),
            }
        })
    }
}

pub(super) fn handle_quick_action(code: i32, index: i32) {
    match code {
        0 => execute_quick_primary(),
        1 => toggle_quick_menu(),
        2 => close_quick_menu(),
        3 => {
            if index >= 0 {
                with_runtime(|runtime| runtime.quick_menu_selected = index as usize);
            }
            execute_quick_primary();
        }
        4 => move_quick_menu(-1),
        5 => move_quick_menu(1),
        _ => {}
    }
}

pub(super) fn toggle_quick_menu() {
    match current_quick_selection() {
        QuickSelection::Ready(..) => {
            with_runtime(|runtime| {
                runtime.quick_menu_open = !runtime.quick_menu_open;
                runtime.quick_menu_selected = 0;
                if runtime.quick_menu_open {
                    runtime.quick_status.clear();
                    runtime.quick_status_error = false;
                }
            });
            update_history_view();
        }
        QuickSelection::Unavailable(snippet) => {
            with_runtime(|runtime| {
                runtime.quick_menu_open = false;
                runtime.quick_menu_selected = 0;
                runtime.quick_status = no_quick_action_message(snippet);
                runtime.quick_status_error = false;
            });
            update_history_view();
        }
        QuickSelection::None => {}
    }
}

pub(super) fn close_quick_menu() {
    let changed =
        with_runtime(|runtime| runtime.quick_menu_open || runtime.quick_menu_selected != 0);
    if !changed {
        return;
    }
    with_runtime(|runtime| {
        runtime.quick_menu_open = false;
        runtime.quick_menu_selected = 0;
    });
    update_history_view();
}

pub(super) fn move_quick_menu(_delta: i32) {
    // The menu currently has one primary action; arrow navigation starts when more actions exist.
}

pub(super) fn execute_quick_primary() {
    match current_quick_selection() {
        QuickSelection::None => {}
        QuickSelection::Unavailable(snippet) => {
            with_runtime(|runtime| {
                runtime.quick_menu_open = false;
                runtime.quick_menu_selected = 0;
                runtime.quick_pending_text = None;
                runtime.quick_status = no_quick_action_message(snippet);
                runtime.quick_status_error = false;
            });
            update_history_view();
        }
        QuickSelection::Ready(action, content) => {
            with_runtime(|runtime| {
                runtime.quick_menu_open = false;
                runtime.quick_menu_selected = 0;
            });
            match quick_actions::apply(action, &content) {
                Ok(quick_actions::Outcome::ExternalUri(uri)) => match app_open_uri(&uri) {
                    Ok(()) => close_history(),
                    Err(()) => {
                        with_runtime(|runtime| {
                            runtime.quick_pending_text = None;
                            runtime.quick_status =
                                crate::lang::t("Impossibile aprire il collegamento.").into();
                            runtime.quick_status_error = true;
                        });
                        update_history_view();
                    }
                },
                Ok(quick_actions::Outcome::Copied(text)) => match app_clipboard_write(&text) {
                    Ok(()) => {
                        with_runtime(|runtime| {
                            runtime.quick_pending_text = Some(text);
                            runtime.quick_status = crate::lang::tf(
                                "{} · copiato negli appunti · Invio incolla",
                                &[action.label().to_owned()],
                            );
                            runtime.quick_status_error = false;
                        });
                        update_history_view();
                    }
                    Err(()) => {
                        with_runtime(|runtime| {
                            runtime.quick_pending_text = None;
                            runtime.quick_status =
                                crate::lang::t("Impossibile scrivere negli appunti.").into();
                            runtime.quick_status_error = true;
                        });
                        update_history_view();
                    }
                },
                Err(quick_actions::Error::InvalidContent) => {
                    with_runtime(|runtime| {
                        runtime.quick_pending_text = None;
                        runtime.quick_status =
                            crate::lang::t("Contenuto non valido per questa azione.").into();
                        runtime.quick_status_error = true;
                    });
                    update_history_view();
                }
                Err(quick_actions::Error::TooLarge) => {
                    with_runtime(|runtime| {
                        runtime.quick_pending_text = None;
                        runtime.quick_status =
                            crate::lang::t("Risultato troppo grande per gli appunti.").into();
                        runtime.quick_status_error = true;
                    });
                    update_history_view();
                }
            }
        }
    }
}

pub(super) fn app_open_uri(uri: &str) -> Result<(), ()> {
    #[cfg(debug_assertions)]
    let simulated = with_runtime(|runtime| {
        let Some(debug) = runtime.debug.as_mut() else {
            return false;
        };
        debug.record_opened(uri);
        true
    });
    #[cfg(debug_assertions)]
    if simulated {
        return Ok(());
    }
    let operation: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            windows::core::PCWSTR(operation.as_ptr()),
            windows::core::PCWSTR(target.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(())
    }
}

pub(super) fn handle_history_action(
    action: i32,
    index: i32,
    title: slint::SharedString,
    content: slint::SharedString,
    tags: slint::SharedString,
) {
    if index >= 0 {
        with_runtime(|runtime| runtime.snippet_selected = index as usize);
    }
    match action {
        0 | 1 => {
            with_runtime(|runtime| {
                runtime.snippet_mode = action == 1;
                runtime.history_search_open = false;
                runtime.history_search_focused = false;
                runtime.delete_confirmation = false;
                runtime.pending_snippet_delete = None;
                runtime.delete_title.clear();
                reset_quick_state(runtime);
            });
            update_history_view();
        }
        2 => {
            with_runtime(|runtime| {
                runtime.snippet_mode = true;
                runtime.snippet_editor_visible = true;
                runtime.snippet_editor_mode = SnippetEditorMode::New;
                runtime.delete_confirmation = false;
                runtime.pending_snippet_delete = None;
                runtime.delete_title.clear();
                reset_quick_state(runtime);
            });
            ui::set_snippet_editor(true, true, "", "", "", "");
            update_history_view();
        }
        3 => {
            let Some(snippet) = selected_snippet() else {
                return;
            };
            with_runtime(|runtime| {
                runtime.snippet_mode = true;
                runtime.snippet_editor_visible = true;
                runtime.snippet_editor_mode = SnippetEditorMode::Edit(snippet.id);
                runtime.delete_confirmation = false;
                reset_quick_state(runtime);
            });
            let tags = snippet
                .tags
                .iter()
                .map(|tag| format!("#{}", tag.name))
                .collect::<Vec<_>>()
                .join(", ");
            ui::set_snippet_editor(true, false, &snippet.title, &snippet.content, &tags, "");
            update_history_view();
        }
        4 => begin_snippet_delete(),
        5 => match with_runtime(|runtime| runtime.snippet_editor_mode) {
            SnippetEditorMode::Clipboard(_) => save_clipboard_edit(&content),
            _ => save_snippet(&title, &content, &tags),
        },
        6 => {
            let mode = with_runtime(|runtime| {
                let mode = runtime.snippet_editor_mode;
                runtime.snippet_editor_visible = false;
                runtime.snippet_editor_mode = SnippetEditorMode::Closed;
                mode
            });
            if matches!(mode, SnippetEditorMode::Clipboard(_)) {
                ui::set_clipboard_editor(false, "", "");
            } else {
                ui::set_snippet_editor(false, false, "", "", "", "");
            }
            update_history_view();
        }
        7 => confirm_snippet_delete(),
        8 => {
            with_runtime(|runtime| {
                runtime.delete_confirmation = false;
                runtime.pending_snippet_delete = None;
                runtime.delete_title.clear();
            });
            update_history_view();
        }
        9 => close_history(),
        10 => navigate_history_selection(false),
        11 => navigate_history_selection(true),
        12 => {
            if with_runtime(|runtime| runtime.delete_confirmation) {
                confirm_snippet_delete();
            } else if with_runtime(|runtime| runtime.snippet_mode) {
                paste_snippet_selection();
            } else {
                restore_history_selection();
            }
        }
        13 => {
            if !with_runtime(|runtime| runtime.delete_confirmation) {
                if with_runtime(|runtime| runtime.snippet_mode) {
                    handle_history_action(3, -1, "".into(), "".into(), "".into());
                } else {
                    begin_clipboard_edit();
                }
            }
        }
        20 => {
            if !with_runtime(|runtime| runtime.delete_confirmation || runtime.snippet_mode) {
                toggle_history_pin();
            }
        }
        14 => {
            if !with_runtime(|runtime| runtime.delete_confirmation) {
                if with_runtime(|runtime| runtime.snippet_mode) {
                    begin_snippet_delete();
                } else {
                    delete_history_selection();
                }
            }
        }
        15 => {
            with_runtime(|runtime| {
                if runtime.delete_confirmation || !runtime.history_search_open {
                    return;
                }
                reset_quick_state(runtime);
                if runtime.snippet_mode {
                    runtime.snippet_query.pop();
                    runtime.snippet_selected = 0;
                } else {
                    runtime.history_query.pop();
                    runtime.history_selected = 0;
                }
                runtime.history_search_focused = true;
            });
            update_history_view();
        }
        16 => {
            let control_down = title == "ctrl";
            let changed = with_runtime(|runtime| {
                if runtime.delete_confirmation {
                    return false;
                }
                reset_quick_state(runtime);
                if !runtime.history_search_open || control_down {
                    runtime.history_search_open = true;
                    runtime.history_search_focused = true;
                } else if runtime.snippet_mode {
                    runtime.snippet_query.push(' ');
                } else {
                    runtime.history_query.push(' ');
                }
                true
            });
            if changed {
                update_history_view();
            }
        }
        18 => {
            let changed = with_runtime(|runtime| {
                if runtime.delete_confirmation || !runtime.history_search_open {
                    return false;
                }
                reset_quick_state(runtime);
                if runtime.snippet_mode {
                    runtime.snippet_query.push_str(&title);
                } else {
                    runtime.history_query.push_str(&title);
                }
                runtime.history_search_focused = true;
                true
            });
            if changed {
                update_history_view();
            }
        }
        21 => copy_history_selection(),
        22 => toggle_history_kind_filter(),
        23 => begin_clear_history_confirmation(),
        24 => confirm_clear_history(),
        25 => cancel_clear_history_confirmation(),
        19 => {
            with_runtime(|runtime| {
                if runtime.history_search_open {
                    reset_quick_state(runtime);
                    runtime.history_search_open = false;
                    runtime.history_search_focused = false;
                    if runtime.snippet_mode {
                        runtime.snippet_query.clear();
                    } else {
                        runtime.history_query.clear();
                    }
                }
            });
            update_history_view();
        }
        _ => {}
    }
}

pub(super) fn copy_history_selection() {
    enum CopySource {
        Text(String),
        Image(Vec<u8>),
    }
    let source = with_runtime(|runtime| -> Option<CopySource> {
        if runtime.snippet_mode {
            return selected_snippet_in(runtime)
                .map(|snippet| CopySource::Text(snippet.content.clone()));
        }
        let entry = selected_entry_in(runtime)?;
        if entry.image.is_some() {
            runtime
                .history
                .image_png(entry.id)
                .ok()
                .flatten()
                .map(CopySource::Image)
        } else {
            Some(CopySource::Text(entry.text.clone()))
        }
    });
    let copied = match source {
        Some(CopySource::Text(text)) => set_clipboard_text(&text).is_ok(),
        Some(CopySource::Image(png)) => set_clipboard_image(&png).is_ok(),
        None => false,
    };
    with_runtime(|runtime| {
        reset_quick_state(runtime);
        runtime.quick_status = if copied {
            crate::lang::t("Copiato negli appunti").to_owned()
        } else {
            crate::lang::t("Impossibile copiare l'elemento.").to_owned()
        };
        runtime.quick_status_error = !copied;
    });
    update_history_view();
}

pub(super) fn begin_clipboard_edit() {
    let Some(entry) = with_runtime(|runtime| selected_entry_in(runtime).cloned()) else {
        return;
    };
    if entry.image.is_some() {
        return;
    }
    with_runtime(|runtime| {
        runtime.snippet_editor_visible = true;
        runtime.snippet_editor_mode = SnippetEditorMode::Clipboard(entry.id);
        runtime.delete_confirmation = false;
        runtime.pending_snippet_delete = None;
        runtime.delete_title.clear();
        reset_quick_state(runtime);
    });
    ui::set_clipboard_editor(true, &entry.text, "");
    update_history_view();
}

pub(super) fn edit_text_error_message(error: clipboard::EditTextError) -> &'static str {
    match error {
        clipboard::EditTextError::Empty => crate::lang::t("Il testo non può essere vuoto."),
        clipboard::EditTextError::TooLarge => crate::lang::t("Testo troppo grande: massimo 1 MiB."),
    }
}

pub(super) fn save_clipboard_edit(content: &str) {
    let editor_mode = with_runtime(|runtime| runtime.snippet_editor_mode);
    let SnippetEditorMode::Clipboard(id) = editor_mode else {
        return;
    };
    if with_runtime(|runtime| runtime.snippet_saving) {
        return;
    }
    if let Err(error) = clipboard::validate_edit_text(content) {
        ui::set_clipboard_editor(true, content, edit_text_error_message(error));
        return;
    }
    let text = content.to_owned();
    let queued = with_runtime(|runtime| {
        let Some(writer) = runtime.writer.as_ref() else {
            return false;
        };
        runtime.snippet_saving = true;
        let rules = runtime.settings.clipboard_rules();
        let queued = writer.enqueue(move |history| {
            history.set_rules(rules);
            let result = history.update_entry_text(id, &text).map_err(|_| ());
            queue_writer_completion(move || finish_clipboard_edit(result, &text));
        });
        if !queued {
            runtime.snippet_saving = false;
        }
        queued
    });
    if queued {
        schedule_writer_drain();
    } else {
        eprintln!("[clipboard] could not enqueue history update");
        ui::set_clipboard_editor(
            true,
            content,
            crate::lang::t("Impossibile salvare l'elemento."),
        );
    }
}

pub(super) fn finish_clipboard_edit(result: Result<UpdateEntryOutcome, ()>, text: &str) {
    with_runtime(|runtime| runtime.snippet_saving = false);
    match result {
        Ok(UpdateEntryOutcome::Updated(entry)) => {
            let id = entry.id;
            with_runtime(|runtime| {
                runtime.cache.replace_entry(entry);
                refresh_history_filters(runtime);
                reset_quick_state(runtime);
                runtime.history_selected = runtime.cache.position_of_entry(
                    &runtime.history_matches,
                    id,
                    runtime.history_selected,
                );
                runtime.snippet_editor_visible = false;
                runtime.snippet_editor_mode = SnippetEditorMode::Closed;
                runtime.history_tab = HotkeyState::default();
                runtime.history_key_up_to_swallow = None;
            });
            ui::set_clipboard_editor(false, "", "");
            update_history_view();
        }
        Ok(outcome) => {
            let message: String = match outcome {
                UpdateEntryOutcome::NotFound => crate::lang::t("Elemento non trovato.").into(),
                UpdateEntryOutcome::Duplicate => {
                    crate::lang::t("Esiste già un elemento con questo testo.").into()
                }
                UpdateEntryOutcome::Invalid => {
                    crate::lang::t("Il testo non può essere vuoto.").into()
                }
                UpdateEntryOutcome::TooLarge => {
                    crate::lang::t("Testo troppo grande: massimo 1 MiB.").into()
                }
                UpdateEntryOutcome::HistoryFull => crate::lang::tf(
                    "La cronologia supererebbe il limite di {} MiB.",
                    &[with_runtime(|runtime| runtime.settings.max_history_mib()).to_string()],
                ),
                UpdateEntryOutcome::Updated(_) => unreachable!(),
            };
            ui::set_clipboard_editor(true, text, &message);
        }
        Err(()) => {
            eprintln!("[clipboard] could not update history entry");
            ui::set_clipboard_editor(
                true,
                text,
                crate::lang::t("Impossibile salvare l'elemento."),
            );
        }
    }
}

pub(super) fn save_snippet(title: &str, content: &str, tags: &str) {
    let editor_mode = with_runtime(|runtime| runtime.snippet_editor_mode);
    let Some(save_target) = snippet_save_target(editor_mode) else {
        return;
    };
    if with_runtime(|runtime| runtime.snippet_saving) {
        return;
    }
    let Some(draft) = snippets::draft(title, content, tags) else {
        ui::set_snippet_editor(
            true,
            editor_mode == SnippetEditorMode::New,
            title,
            content,
            tags,
            crate::lang::t(
                "Nome e testo sono obbligatori; testo max 1 MiB, max 32 tag da 64 byte.",
            ),
        );
        return;
    };
    let tags_input = tags.to_owned();
    let queued = with_runtime(|runtime| {
        let Some(writer) = runtime.writer.as_ref() else {
            return false;
        };
        runtime.snippet_saving = true;
        let queued = writer.enqueue(move |history| {
            let result = match save_target {
                SnippetSaveTarget::Create => history.create_snippet(&draft).map(Some),
                SnippetSaveTarget::Update(id) => history.update_snippet(id, &draft),
            }
            .map_err(|_| ());
            let title = draft.title;
            let content = draft.content;
            queue_writer_completion(move || {
                finish_snippet_save(result, editor_mode, title, content, tags_input);
            });
        });
        if !queued {
            runtime.snippet_saving = false;
        }
        queued
    });
    if queued {
        schedule_writer_drain();
    } else {
        eprintln!("[snippets] could not enqueue snippet save");
        ui::set_snippet_editor(
            true,
            editor_mode == SnippetEditorMode::New,
            title,
            content,
            tags,
            crate::lang::t("Impossibile salvare lo snippet."),
        );
    }
}

pub(super) fn finish_snippet_save(
    result: Result<Option<Snippet>, ()>,
    editor_mode: SnippetEditorMode,
    title: String,
    content: String,
    tags: String,
) {
    with_runtime(|runtime| runtime.snippet_saving = false);
    match result {
        Ok(Some(snippet)) => {
            let saved_id = snippet.id;
            with_runtime(|runtime| {
                runtime.cache.upsert_snippet(snippet);
                runtime.snippet_query.clear();
                refresh_history_filters(runtime);
                reset_quick_state(runtime);
                runtime.snippet_selected =
                    runtime
                        .cache
                        .position_of_snippet(&runtime.snippet_matches, saved_id, 0);
                runtime.snippet_mode = true;
                runtime.snippet_editor_visible = false;
                runtime.snippet_editor_mode = SnippetEditorMode::Closed;
                runtime.history_tab = HotkeyState::default();
                runtime.history_key_up_to_swallow = None;
            });
            ui::set_snippet_editor(false, false, "", "", "", "");
            update_history_view();
        }
        Ok(None) => {
            ui::set_snippet_editor(
                true,
                editor_mode == SnippetEditorMode::New,
                &title,
                &content,
                &tags,
                crate::lang::t("Snippet non trovato."),
            );
        }
        Err(()) => {
            eprintln!("[snippets] could not save snippet");
            ui::set_snippet_editor(
                true,
                editor_mode == SnippetEditorMode::New,
                &title,
                &content,
                &tags,
                crate::lang::t("Impossibile salvare lo snippet."),
            );
        }
    }
}

pub(super) fn focus_history_window() {
    if let Some(hwnd) = ui::history_hwnd() {
        activate_window(HWND(hwnd as *mut _), true);
    }
}

pub(super) fn schedule_history_focus() {
    HISTORY_FOCUS_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(100),
            || {
                if history_is_open() {
                    if app_foreground().map(|id| id.0) != ui::history_hwnd() {
                        focus_history_window();
                    }
                    ui::focus_history_manager();
                }
                with_runtime(|runtime| runtime.history_activating = false);
            },
        );
    });
}

pub(super) fn activate_history_window() {
    if let Some(hwnd) = ui::history_hwnd() {
        activate_window(HWND(hwnd as *mut _), false);
    }
}

pub(super) fn activate_window(hwnd: HWND, focus: bool) {
    let current_thread = unsafe { GetCurrentThreadId() };
    let foreground = unsafe { GetForegroundWindow() };
    let foreground_thread = unsafe { GetWindowThreadProcessId(foreground, None) };
    let attached = foreground_thread != 0
        && foreground_thread != current_thread
        && unsafe { AttachThreadInput(current_thread, foreground_thread, true).as_bool() };
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        if focus {
            let _ = SetFocus(Some(hwnd));
        }
        if attached {
            let _ = AttachThreadInput(current_thread, foreground_thread, false);
        }
    }
}

pub(super) fn begin_snippet_delete() {
    let Some(snippet) = selected_snippet() else {
        return;
    };
    with_runtime(|runtime| {
        reset_quick_state(runtime);
        runtime.delete_confirmation = true;
        runtime.pending_snippet_delete = Some(snippet.id);
        runtime.delete_title = snippet.title;
    });
    update_history_view();
}

pub(super) fn confirm_snippet_delete() {
    let id = with_runtime(|runtime| runtime.pending_snippet_delete);
    let Some(id) = id else {
        return;
    };
    let queued = with_runtime(|runtime| {
        if runtime.writer.is_none() {
            return false;
        }
        runtime.cache.remove_snippet(id);
        refresh_history_filters(runtime);
        reset_quick_state(runtime);
        runtime.snippet_selected = runtime
            .snippet_selected
            .min(runtime.snippet_matches.len().saturating_sub(1));
        runtime.delete_confirmation = false;
        runtime.pending_snippet_delete = None;
        runtime.delete_title.clear();
        runtime.writer.as_ref().is_some_and(|writer| {
            writer.enqueue(move |history| {
                if history.delete_snippet(id).is_err() {
                    queue_writer_completion(|| {
                        eprintln!("[snippets] could not delete snippet");
                        complete_write_failure(crate::lang::t("Impossibile eliminare lo snippet."));
                    });
                }
            })
        })
    });
    if queued {
        schedule_writer_drain();
        update_history_view();
    } else {
        eprintln!("[snippets] could not enqueue snippet delete");
        complete_write_failure(crate::lang::t("Impossibile eliminare lo snippet."));
    }
}

pub(super) fn close_history() {
    HISTORY_FOCUS_TIMER.with(|timer| timer.borrow_mut().stop());
    with_runtime(|runtime| {
        runtime.history_visible = false;
        runtime.history_activating = false;
        runtime.history_destination = None;
        runtime.history_tab = HotkeyState::default();
        runtime.history_hotkey = HotkeyState::default();
        runtime.snippet_editor_visible = false;
        runtime.snippet_editor_mode = SnippetEditorMode::Closed;
        runtime.delete_confirmation = false;
        runtime.pending_snippet_delete = None;
        runtime.clear_history_confirmation = false;
        reset_quick_state(runtime);
        cancel_preview_image(runtime);
    });
    ui::forget_preview_image();
    update_history_view();
    ui::set_snippet_editor(false, false, "", "", "", "");
    ui::hide_history();
}

pub(super) fn capture_history_destination(foreground: Option<WindowId>) {
    let history_hwnd = ui::history_hwnd();
    let overlay_hwnd = ui::hwnd();
    let settings_hwnd = ui::settings_hwnd();
    let tray_hwnd = TRAY.with(|tray| tray.borrow().as_ref().map(|tray| tray.hwnd.0 as isize));
    let foreground = foreground.filter(|window| {
        ![history_hwnd, overlay_hwnd, settings_hwnd, tray_hwnd]
            .into_iter()
            .flatten()
            .any(|hwnd| hwnd == window.0)
    });
    with_runtime(|runtime| {
        if runtime.history_destination.is_none() {
            runtime.history_destination = runtime.session.destination().or(foreground);
        }
    });
}

pub(super) struct HistorySelectionParts {
    selected: usize,
    pinned_count: usize,
    preview_title: String,
    preview_content: String,
    preview_kind: &'static str,
    preview_monospace: bool,
    preview_image: Option<slint::Image>,
    completion: String,
    quick_primary_label: String,
    quick_actions: Vec<String>,
}

pub(super) fn cancel_preview_image(runtime: &mut Runtime) {
    runtime.preview_image_inflight = None;
    runtime.preview_image_seq = runtime.preview_image_seq.wrapping_add(1);
    ui::forget_preview_image();
}

pub(super) fn start_preview_image_load(runtime: &mut Runtime, entry_id: i64) {
    cancel_preview_image(runtime);
    runtime.preview_image_seq = runtime.preview_image_seq.wrapping_add(1);
    let seq = runtime.preview_image_seq;
    runtime.preview_image_inflight = Some(entry_id);
    #[cfg(debug_assertions)]
    if runtime.debug.is_some() {
        let _ = ui::preview_image(entry_id, || {
            runtime.history.image_png(entry_id).ok().flatten()
        });
        runtime.preview_image_inflight = None;
        return;
    }
    let Ok(handle) = runtime.history.read_handle() else {
        runtime.preview_image_inflight = None;
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("history-preview".into())
        .spawn(move || {
            let result = handle
                .image_png(entry_id)
                .ok()
                .flatten()
                .and_then(|png| crate::images::decode_png_rgba(&png))
                .map(|rgba| {
                    let (width, height) = rgba.dimensions();
                    (rgba.into_raw(), width, height)
                });
            on_ui_thread(move || finish_preview_image_load(seq, entry_id, result));
        });
    if spawned.is_err() {
        runtime.preview_image_inflight = None;
    }
}

pub(super) fn finish_preview_image_load(
    seq: u64,
    entry_id: i64,
    result: Option<(Vec<u8>, u32, u32)>,
) {
    let refreshed = with_runtime(|runtime| {
        if runtime.preview_image_seq != seq || runtime.preview_image_inflight != Some(entry_id) {
            return false;
        }
        runtime.preview_image_inflight = None;
        if !runtime.history_visible
            || runtime.snippet_mode
            || !selected_entry_in(runtime).is_some_and(|entry| entry.id == entry_id)
        {
            return false;
        }
        let Some((rgba, width, height)) = result else {
            return false;
        };
        ui::cache_preview_image(entry_id, rgba, width, height).is_some()
    });
    if refreshed {
        update_history_selection();
    }
}

pub(super) fn history_selection_parts(runtime: &mut Runtime) -> HistorySelectionParts {
    let visible = runtime.history_visible;
    if runtime.snippet_mode {
        cancel_preview_image(runtime);
        let count = if visible {
            runtime.snippet_matches.len()
        } else {
            0
        };
        runtime.snippet_selected = runtime.snippet_selected.min(count.saturating_sub(1));
        let selected_index = runtime.snippet_selected;
        let completion = history_completion(runtime);
        let selected = visible
            .then(|| {
                runtime
                    .snippet_matches
                    .get(selected_index)
                    .and_then(|&index| runtime.cache.snippet(index))
                    .map(|snippet| (snippet.title.clone(), snippet.content.clone(), snippet.kind))
            })
            .flatten();
        let (title, content, kind) = match selected {
            Some((title, content, kind)) => (title, content, Some(kind)),
            None => (String::new(), String::new(), None),
        };
        let (preview_kind, preview_monospace) = preview_format(kind);
        let quick_action = kind.and_then(quick_actions::primary_for);
        return HistorySelectionParts {
            selected: selected_index,
            pinned_count: 0,
            preview_title: title,
            preview_content: content,
            preview_kind,
            preview_monospace,
            preview_image: None,
            completion,
            quick_primary_label: quick_action
                .map(|action| action.label().to_owned())
                .unwrap_or_default(),
            quick_actions: quick_action
                .map(|action| vec![action.label().to_owned()])
                .unwrap_or_default(),
        };
    }
    let count = if visible {
        runtime.history_matches.len()
    } else {
        0
    };
    runtime.history_selected = runtime.history_selected.min(count.saturating_sub(1));
    let selected_index = runtime.history_selected;
    let completion = history_completion(runtime);
    let entry = visible
        .then(|| {
            runtime
                .history_matches
                .get(selected_index)
                .and_then(|&index| runtime.cache.entry(index))
                .cloned()
        })
        .flatten();
    let pinned_count = if visible {
        runtime
            .history_matches
            .iter()
            .take_while(|&&index| runtime.cache.entry(index).is_some_and(|entry| entry.pinned))
            .count()
    } else {
        0
    };
    let preview_title = if entry.is_some() {
        "Anteprima".to_owned()
    } else {
        String::new()
    };
    let preview_content = match &entry {
        Some(entry) if let Some(info) = entry.image => image_caption(info),
        Some(entry) => entry.text.clone(),
        None => String::new(),
    };
    let (preview_kind, preview_monospace) = match &entry {
        Some(entry) if entry.image.is_some() => ("Immagine", false),
        Some(entry) => (entry.kind.label(), entry.kind.is_monospace()),
        None => ("", false),
    };
    let preview_image = match &entry {
        Some(entry) if entry.image.is_some() => {
            if let Some(image) = ui::cached_preview_image(entry.id) {
                Some(image)
            } else {
                if runtime.preview_image_inflight != Some(entry.id) {
                    start_preview_image_load(runtime, entry.id);
                }
                ui::cached_preview_image(entry.id)
            }
        }
        _ => {
            cancel_preview_image(runtime);
            None
        }
    };
    let quick_action = entry
        .as_ref()
        .filter(|entry| entry.image.is_none())
        .and_then(|entry| quick_actions::primary_for(entry.kind));
    HistorySelectionParts {
        selected: selected_index,
        pinned_count,
        preview_title,
        preview_content,
        preview_kind,
        preview_monospace,
        preview_image,
        completion,
        quick_primary_label: quick_action
            .map(|action| action.label().to_owned())
            .unwrap_or_default(),
        quick_actions: quick_action
            .map(|action| vec![action.label().to_owned()])
            .unwrap_or_default(),
    }
}

pub(super) fn next_window_start(
    previous_start: usize,
    selected: Option<usize>,
    total: usize,
    size: usize,
) -> usize {
    if total <= size {
        return 0;
    }
    let max_start = total - size;
    let Some(selected) = selected.filter(|&index| index < total) else {
        return 0;
    };
    let previous_start = previous_start.min(max_start);
    if (previous_start..previous_start + size).contains(&selected) {
        previous_start
    } else {
        selected.saturating_sub(size / 2).min(max_start)
    }
}

pub(super) fn plan_history_window(
    previous: HistoryWindowState,
    visible: bool,
    snippet_mode: bool,
    selected: usize,
    result_count: usize,
    pinned_count: usize,
) -> HistoryWindowState {
    if !visible || result_count == 0 {
        return HistoryWindowState::default();
    }
    let pinned_count = if snippet_mode {
        0
    } else {
        pinned_count.min(result_count)
    };
    let recent_count = result_count - pinned_count;
    let same_mode = previous.visible && previous.snippet_mode == snippet_mode;
    let (previous_pinned, previous_entries) = if same_mode {
        (previous.pinned_start, previous.entries_start)
    } else {
        (0, 0)
    };
    let pinned_selected = (!snippet_mode && selected < pinned_count).then_some(selected);
    let entries_selected = if snippet_mode {
        (selected < result_count).then_some(selected)
    } else if selected >= pinned_count && selected - pinned_count < recent_count {
        Some(selected - pinned_count)
    } else {
        None
    };
    HistoryWindowState {
        visible: true,
        snippet_mode,
        result_count,
        pinned_count,
        pinned_start: next_window_start(
            previous_pinned,
            pinned_selected,
            pinned_count,
            PINNED_WINDOW_ROWS,
        ),
        pinned_len: pinned_count.min(PINNED_WINDOW_ROWS),
        entries_start: next_window_start(
            previous_entries,
            entries_selected,
            recent_count,
            HISTORY_WINDOW_ROWS,
        ),
        entries_len: recent_count.min(HISTORY_WINDOW_ROWS),
    }
}

pub(super) fn runtime_history_window(
    runtime: &Runtime,
    selection: &HistorySelectionParts,
) -> HistoryWindowState {
    let result_count = if runtime.snippet_mode {
        runtime.snippet_matches.len()
    } else {
        runtime.history_matches.len()
    };
    plan_history_window(
        runtime.history_window,
        runtime.history_visible,
        runtime.snippet_mode,
        selection.selected,
        result_count,
        selection.pinned_count,
    )
}

pub(super) fn history_local_currents(window: &HistoryWindowState, selected: usize) -> (i32, i32) {
    let pinned_current = if window.visible
        && !window.snippet_mode
        && selected >= window.pinned_start
        && selected < window.pinned_start + window.pinned_len
        && selected < window.pinned_count
    {
        (selected - window.pinned_start) as i32
    } else {
        -1
    };
    let entries_base = window.pinned_count + window.entries_start;
    let entry_current = if window.visible
        && selected >= entries_base
        && selected < entries_base + window.entries_len
    {
        (selected - entries_base) as i32
    } else {
        -1
    };
    (pinned_current, entry_current)
}

pub(super) fn update_history_selection() {
    let (
        needs_rebuild,
        selection,
        window,
        search_focused,
        quick_status,
        quick_status_error,
        quick_menu_open,
        quick_menu_selected,
        clear_confirmation,
    ) = with_runtime(|runtime| {
        let selection = history_selection_parts(runtime);
        let window = runtime_history_window(runtime, &selection);
        (
            window != runtime.history_window,
            selection,
            window,
            runtime.history_search_focused,
            runtime.quick_status.clone(),
            runtime.quick_status_error,
            runtime.quick_menu_open,
            runtime.quick_menu_selected,
            runtime.clear_history_confirmation,
        )
    });
    if needs_rebuild {
        update_history_view();
        return;
    }
    let (pinned_current, entry_current) = history_local_currents(&window, selection.selected);
    ui::update_history_selection(ui::HistorySelectionView {
        clear_confirmation,
        current: selection.selected,
        pinned_current,
        entry_current,
        preview_title: &selection.preview_title,
        preview_content: &selection.preview_content,
        preview_kind: selection.preview_kind,
        preview_monospace: selection.preview_monospace,
        preview_image: selection.preview_image.as_ref(),
        completion: &selection.completion,
        search_focused,
        quick_primary_label: &selection.quick_primary_label,
        quick_status: &quick_status,
        quick_status_error,
        quick_menu_open,
        quick_menu_selected,
        quick_actions: &selection.quick_actions,
    });
}

pub(super) fn update_history_view() {
    let (
        query,
        selected,
        search_open,
        search_focused,
        entry_count,
        entry_offset,
        pinned_offset,
        pinned_current,
        entry_current,
        pinned_entries,
        entries,
        snippet_mode,
        delete_confirmation,
        clear_confirmation,
        delete_title,
        preview_title,
        preview_content,
        preview_kind,
        preview_monospace,
        preview_image,
        completion,
        quick_status,
        quick_status_error,
        quick_menu_open,
        quick_menu_selected,
        quick_primary_label,
        quick_actions,
    ) = with_runtime(|runtime| {
        refresh_history_filters(runtime);
        let selection = history_selection_parts(runtime);
        let visible = runtime.history_visible;
        let snippet_mode = runtime.snippet_mode;
        let window = runtime_history_window(runtime, &selection);
        runtime.history_window = window;
        let (pinned_current, entry_current) = history_local_currents(&window, selection.selected);
        let pinned = if visible && !snippet_mode && window.pinned_len > 0 {
            let start = window.pinned_start;
            runtime.history_matches[start..start + window.pinned_len]
                .iter()
                .filter_map(|&index| runtime.cache.entry(index))
                .map(|entry| (entry_row_label(entry), entry_row_detail(entry)))
                .collect()
        } else {
            Vec::new()
        };
        let entries = if !visible || window.entries_len == 0 {
            Vec::new()
        } else if snippet_mode {
            let start = window.entries_start;
            runtime.snippet_matches[start..start + window.entries_len]
                .iter()
                .filter_map(|&index| runtime.cache.snippet(index))
                .map(|snippet| ui::HistoryRow {
                    label: history_preview(&snippet.title),
                    detail: history_preview(&snippet.content),
                    tags: snippet.tags.clone(),
                })
                .collect()
        } else {
            let start = window.pinned_count + window.entries_start;
            runtime.history_matches[start..start + window.entries_len]
                .iter()
                .filter_map(|&index| runtime.cache.entry(index))
                .map(|entry| ui::HistoryRow {
                    label: entry_row_label(entry),
                    detail: entry_row_detail(entry),
                    tags: Vec::new(),
                })
                .collect()
        };
        (
            if snippet_mode {
                runtime.snippet_query.clone()
            } else {
                runtime.history_query.clone()
            },
            selection.selected,
            runtime.history_search_open,
            runtime.history_search_focused,
            window.result_count.saturating_sub(window.pinned_count),
            window.entries_start,
            window.pinned_start,
            pinned_current,
            entry_current,
            pinned,
            entries,
            snippet_mode,
            snippet_mode && runtime.delete_confirmation,
            runtime.clear_history_confirmation,
            if snippet_mode {
                runtime.delete_title.clone()
            } else {
                String::new()
            },
            selection.preview_title,
            selection.preview_content,
            selection.preview_kind,
            selection.preview_monospace,
            selection.preview_image,
            selection.completion,
            runtime.quick_status.clone(),
            runtime.quick_status_error,
            runtime.quick_menu_open,
            runtime.quick_menu_selected,
            selection.quick_primary_label,
            selection.quick_actions,
        )
    });
    ui::set_history(ui::HistoryView {
        pinned_entries: &pinned_entries,
        entries: &entries,
        entry_count,
        entry_offset,
        pinned_offset,
        pinned_current,
        entry_current,
        query: &query,
        current: selected,
        preview_title: &preview_title,
        preview_content: &preview_content,
        preview_kind,
        preview_monospace,
        preview_image: preview_image.as_ref(),
        completion: &completion,
        search_open,
        search_focused,
        snippet_mode,
        delete_confirmation,
        clear_confirmation,
        delete_title: &delete_title,
        quick_primary_label: &quick_primary_label,
        quick_status: &quick_status,
        quick_status_error,
        quick_menu_open,
        quick_menu_selected,
        quick_actions: &quick_actions,
    });
}

pub(super) fn navigate_history(
    selected: &mut usize,
    search_open: bool,
    search_focused: &mut bool,
    result_count: usize,
    down: bool,
) {
    if result_count == 0 {
        return;
    }
    if down {
        if *search_focused {
            *search_focused = false;
            *selected = 0;
        } else {
            *selected = (*selected + 1).min(result_count - 1);
        }
    } else if !*search_focused {
        if search_open && *selected == 0 {
            *search_focused = true;
        } else if *selected > 0 {
            *selected -= 1;
        }
    }
}

pub(super) fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0).replace('.', ",")
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0)).replace('.', ",")
    }
}

pub(super) fn image_caption(info: clipboard::ImageInfo) -> String {
    format!(
        "{}×{} · {}",
        info.width,
        info.height,
        format_bytes(info.byte_len)
    )
}

pub(super) fn entry_row_label(entry: &crate::storage::Entry) -> String {
    match entry.image {
        Some(info) => crate::lang::tf(
            "Immagine {}×{}",
            &[info.width.to_string(), info.height.to_string()],
        ),
        None => history_preview(&entry.text),
    }
}

pub(super) fn entry_row_detail(entry: &crate::storage::Entry) -> String {
    match entry.image {
        Some(info) => format_bytes(info.byte_len),
        None => crate::lang::t(entry.kind.label()).to_owned(),
    }
}

pub(super) fn history_preview(text: &str) -> String {
    let mut characters = text.chars();
    let preview = characters
        .by_ref()
        .take(100)
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    if characters.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

pub(super) fn preview_format(kind: Option<clipboard::ContentKind>) -> (&'static str, bool) {
    kind.map_or(("", false), |kind| (kind.label(), kind.is_monospace()))
}

pub(super) fn history_is_open() -> bool {
    if ui::is_headless() {
        with_runtime(|runtime| runtime.history_visible)
    } else {
        ui::history_window_visible()
    }
}

pub(super) fn handle_history_key(vk: u32, scan_code: u32, down: bool) -> bool {
    if !ui::is_headless()
        && !ui::history_hwnd()
            .is_some_and(|hwnd| app_foreground().is_some_and(|foreground| foreground.0 == hwnd))
    {
        // The manager only reaches this path while focused in headless builds;
        // on a real desktop the Slint window handles its keys and other apps keep theirs.
        return false;
    }
    if vk == VK_TAB.0 as u32 {
        let visible = history_is_open();
        let accepted = with_runtime(|runtime| {
            if !down
                || !visible
                || !runtime.history_search_open
                || runtime.quick_menu_open
                || runtime.delete_confirmation
                || runtime.clear_history_confirmation
            {
                return false;
            }
            let completion = history_completion(runtime);
            if completion.is_empty() {
                return false;
            }
            if runtime.snippet_mode {
                runtime.snippet_query.push_str(&completion);
            } else {
                runtime.history_query.push_str(&completion);
            }
            runtime.history_search_focused = true;
            let _ = history_tab_edge(&mut runtime.history_tab, true, visible);
            true
        });
        if accepted {
            update_history_view();
            return true;
        }
        let (swallow, toggle) = with_runtime(|runtime| {
            let (swallow, toggle) = history_tab_edge(&mut runtime.history_tab, down, visible);
            if toggle {
                runtime.snippet_mode = !runtime.snippet_mode;
                runtime.history_search_open = false;
                runtime.history_search_focused = false;
                runtime.delete_confirmation = false;
                runtime.pending_snippet_delete = None;
                runtime.clear_history_confirmation = false;
                reset_quick_state(runtime);
            }
            (swallow, toggle)
        });
        if toggle {
            update_history_view();
            eprintln!(
                "[input] manager mode={}",
                if with_runtime(|runtime| runtime.snippet_mode) {
                    "snippet"
                } else {
                    "clipboard"
                }
            );
        }
        return visible && swallow;
    }
    if !history_is_open() {
        return false;
    }
    if matches!(
        vk,
        0x10 | 0x11 | 0x12 | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5
    ) {
        return false;
    }
    if !down {
        return true;
    }
    if with_runtime(|runtime| runtime.clear_history_confirmation) {
        if vk == VK_RETURN.0 as u32 {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
            confirm_clear_history();
        } else if vk == VK_ESCAPE.0 as u32 {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
            cancel_clear_history_confirmation();
        }
        return true;
    }
    if with_runtime(|runtime| runtime.delete_confirmation)
        && vk != VK_RETURN.0 as u32
        && vk != VK_ESCAPE.0 as u32
    {
        return true;
    }
    let control_down = app_key_down(VK_CONTROL.0 as u32);
    if control_down && vk == VK_K.0 as u32 {
        handle_quick_action(1, -1);
        return true;
    }
    if control_down && vk == VK_RETURN.0 as u32 {
        with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
        handle_quick_action(0, -1);
        return true;
    }
    if control_down
        && vk == VK_DELETE.0 as u32
        && app_key_down(VK_SHIFT.0 as u32)
        && !with_runtime(|runtime| runtime.snippet_mode)
    {
        begin_clear_history_confirmation();
        return true;
    }
    if control_down
        && vk == 0x54
        && !with_runtime(|runtime| runtime.snippet_mode || runtime.delete_confirmation)
    {
        toggle_history_kind_filter();
        return true;
    }
    if with_runtime(|runtime| runtime.quick_menu_open) {
        if vk == VK_ESCAPE.0 as u32 {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
            handle_quick_action(2, -1);
        } else if vk == VK_UP.0 as u32 {
            handle_quick_action(4, -1);
        } else if vk == VK_DOWN.0 as u32 {
            handle_quick_action(5, -1);
        } else if vk == VK_RETURN.0 as u32 {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(vk));
            handle_quick_action(3, -1);
        } else if vk == VK_TAB.0 as u32 {
            handle_quick_action(2, -1);
        }
        return true;
    }

    match vk {
        value if value == VK_UP.0 as u32 || value == VK_DOWN.0 as u32 => {
            navigate_history_selection(value == VK_DOWN.0 as u32);
        }
        value if value == VK_RETURN.0 as u32 => {
            with_runtime(|runtime| runtime.history_key_up_to_swallow = Some(value));
            if with_runtime(|runtime| runtime.delete_confirmation) {
                confirm_snippet_delete();
            } else if with_runtime(|runtime| runtime.snippet_mode) {
                paste_snippet_selection();
            } else {
                restore_history_selection();
            }
        }
        value if value == VK_ESCAPE.0 as u32 => {
            let (search_open, cancelled_delete) = with_runtime(|runtime| {
                runtime.history_key_up_to_swallow = Some(value);
                if runtime.delete_confirmation {
                    runtime.delete_confirmation = false;
                    runtime.pending_snippet_delete = None;
                    (false, true)
                } else if runtime.history_search_open {
                    reset_quick_state(runtime);
                    runtime.history_search_open = false;
                    runtime.history_search_focused = false;
                    if runtime.snippet_mode {
                        runtime.snippet_query.clear();
                    } else {
                        runtime.history_query.clear();
                    }
                    (true, false)
                } else {
                    (false, false)
                }
            });
            if search_open || cancelled_delete {
                on_ui_thread(update_history_view);
            } else {
                eprintln!("[input] manager closed by Escape");
                on_ui_thread(close_history);
            }
        }
        value if value == VK_F2.0 as u32 => {
            if with_runtime(|runtime| runtime.snippet_mode) {
                activate_history_window();
                on_ui_thread(|| {
                    handle_history_action(3, -1, "".into(), "".into(), "".into());
                });
            } else {
                activate_history_window();
                on_ui_thread(|| {
                    handle_history_action(13, -1, "".into(), "".into(), "".into());
                });
            }
        }
        value if value == VK_F3.0 as u32 => {
            if !with_runtime(|runtime| runtime.snippet_mode) {
                handle_history_action(20, -1, "".into(), "".into(), "".into());
            }
        }
        value if value == VK_INSERT.0 as u32 => {
            if with_runtime(|runtime| runtime.snippet_mode) {
                activate_history_window();
                on_ui_thread(|| {
                    handle_history_action(2, -1, "".into(), "".into(), "".into());
                });
            }
        }
        value if value == VK_DELETE.0 as u32 => {
            if with_runtime(|runtime| runtime.snippet_mode) {
                if !with_runtime(|runtime| runtime.delete_confirmation) {
                    begin_snippet_delete();
                }
            } else {
                delete_history_selection();
            }
        }
        value if value == VK_BACK.0 as u32 => {
            with_runtime(|runtime| {
                if runtime.history_search_open {
                    reset_quick_state(runtime);
                    if runtime.snippet_mode {
                        runtime.snippet_query.pop();
                        runtime.snippet_selected = 0;
                    } else {
                        runtime.history_query.pop();
                        runtime.history_selected = 0;
                    }
                    runtime.history_search_focused = true;
                }
            });
            update_history_view();
        }
        value if value == VK_SPACE.0 as u32 => {
            let control_down = app_key_down(VK_CONTROL.0 as u32);
            with_runtime(|runtime| {
                reset_quick_state(runtime);
                if !runtime.history_search_open || control_down {
                    runtime.history_search_open = true;
                    runtime.history_search_focused = true;
                } else if runtime.snippet_mode {
                    runtime.snippet_query.push(' ');
                } else {
                    runtime.history_query.push(' ');
                }
            });
            update_history_view();
        }
        _ => {
            let control_down = app_key_down(VK_CONTROL.0 as u32);
            let layout_window = if app_is_virtual() {
                None
            } else {
                app_foreground().map(|id| HWND(id.0 as *mut _))
            };
            if !control_down
                && let Some(text) = translate_search_key_for_window(layout_window, vk, scan_code)
            {
                with_runtime(|runtime| {
                    if runtime.history_search_open {
                        reset_quick_state(runtime);
                        if runtime.snippet_mode {
                            runtime.snippet_query.push_str(&text);
                        } else {
                            runtime.history_query.push_str(&text);
                        }
                        runtime.history_search_focused = true;
                    }
                });
                update_history_view();
            }
        }
    }
    true
}

pub(super) fn navigate_history_selection(down: bool) {
    clear_quick_state();
    with_runtime(|runtime| {
        let count = if runtime.snippet_mode {
            runtime.snippet_matches.len()
        } else {
            runtime.history_matches.len()
        };
        if runtime.snippet_mode {
            navigate_history(
                &mut runtime.snippet_selected,
                runtime.history_search_open,
                &mut runtime.history_search_focused,
                count,
                down,
            );
        } else {
            navigate_history(
                &mut runtime.history_selected,
                runtime.history_search_open,
                &mut runtime.history_search_focused,
                count,
                down,
            );
        }
    });
    update_history_selection();
}

pub(super) fn finish_toggle_pin(id: i64, result: Result<crate::storage::TogglePinOutcome, ()>) {
    match result {
        Ok(outcome) => {
            let changed = with_runtime(|runtime| {
                if !runtime.cache_loaded {
                    return false;
                }
                let mut removed = false;
                for removed_id in outcome.removed_ids {
                    removed |= runtime.cache.remove_entry(removed_id);
                }
                if outcome.pinned.is_none() {
                    removed |= runtime.cache.remove_entry(id);
                }
                if removed {
                    refresh_history_filters(runtime);
                    runtime.history_selected = runtime.cache.position_of_entry(
                        &runtime.history_matches,
                        id,
                        runtime.history_selected,
                    );
                }
                removed && runtime.history_visible
            });
            if changed {
                update_history_view();
            }
        }
        Err(()) => {
            eprintln!("[clipboard] could not toggle history pin");
            complete_write_failure(crate::lang::t("Impossibile aggiornare il fissaggio."));
        }
    }
}

pub(super) fn toggle_history_pin() {
    clear_quick_state();
    let queued = with_runtime(|runtime| {
        let Some(entry) = selected_entry_in(runtime) else {
            return true;
        };
        let id = entry.id;
        let pinned = !entry.pinned;
        if runtime.writer.is_none() {
            return false;
        }
        runtime.cache.set_pinned(id, pinned);
        refresh_history_filters(runtime);
        runtime.history_selected =
            runtime
                .cache
                .position_of_entry(&runtime.history_matches, id, runtime.history_selected);
        let rules = runtime.settings.clipboard_rules();
        runtime.writer.as_ref().is_some_and(|writer| {
            writer.enqueue(move |history| {
                history.set_rules(rules);
                let result = history.toggle_pin_tracked(id).map_err(|_| ());
                queue_writer_completion(move || finish_toggle_pin(id, result));
            })
        })
    });
    if queued {
        schedule_writer_drain();
        update_history_view();
    } else {
        eprintln!("[clipboard] could not enqueue history pin");
        complete_write_failure(crate::lang::t("Impossibile aggiornare il fissaggio."));
    }
}

pub(super) fn toggle_history_kind_filter() {
    with_runtime(|runtime| {
        if runtime.snippet_mode || runtime.delete_confirmation || runtime.clear_history_confirmation
        {
            return;
        }
        runtime.history_kind_filter = runtime.history_kind_filter.next();
        reset_quick_state(runtime);
        refresh_history_filters(runtime);
        runtime.history_selected = runtime
            .history_selected
            .min(runtime.history_matches.len().saturating_sub(1));
        runtime.quick_status = runtime.history_kind_filter.label().to_owned();
    });
    update_history_view();
}

pub(super) fn begin_clear_history_confirmation() {
    with_runtime(|runtime| {
        if runtime.snippet_mode || runtime.clear_history_confirmation {
            return;
        }
        reset_quick_state(runtime);
        runtime.clear_history_confirmation = true;
    });
    update_history_view();
}

pub(super) fn cancel_clear_history_confirmation() {
    with_runtime(|runtime| {
        runtime.clear_history_confirmation = false;
        runtime.quick_status.clear();
        runtime.quick_status_error = false;
    });
    update_history_view();
}

pub(super) fn confirm_clear_history() {
    let queued = with_runtime(|runtime| {
        runtime.clear_history_confirmation = false;
        runtime.quick_status.clear();
        if runtime.writer.is_none() {
            return false;
        }
        runtime.cache.remove_unpinned_entries();
        refresh_history_filters(runtime);
        runtime.history_selected = runtime
            .history_selected
            .min(runtime.history_matches.len().saturating_sub(1));
        runtime.writer.as_ref().is_some_and(|writer| {
            writer.enqueue(move |history| {
                if history.clear_unpinned_history().is_err() {
                    queue_writer_completion(|| {
                        complete_write_failure(crate::lang::t(
                            "Impossibile svuotare la cronologia.",
                        ));
                    });
                }
            })
        })
    });
    if queued {
        schedule_writer_drain();
        update_history_view();
    } else {
        complete_write_failure(crate::lang::t("Impossibile svuotare la cronologia."));
    }
}

pub(super) fn delete_history_selection() {
    clear_quick_state();
    let queued = with_runtime(|runtime| {
        let Some(id) = selected_entry_in(runtime).map(|entry| entry.id) else {
            return true;
        };
        if runtime.writer.is_none() {
            return false;
        }
        runtime.cache.remove_entry(id);
        refresh_history_filters(runtime);
        runtime.history_selected = runtime
            .history_selected
            .min(runtime.history_matches.len().saturating_sub(1));
        runtime.writer.as_ref().is_some_and(|writer| {
            writer.enqueue(move |history| {
                if history.remove(id).is_err() {
                    queue_writer_completion(|| {
                        eprintln!("[clipboard] could not remove history entry");
                        complete_write_failure(crate::lang::t("Impossibile rimuovere l'elemento."));
                    });
                }
            })
        })
    });
    if queued {
        schedule_writer_drain();
        update_history_view();
    } else {
        eprintln!("[clipboard] could not enqueue history delete");
        complete_write_failure(crate::lang::t("Impossibile rimuovere l'elemento."));
    }
}

pub(super) fn restore_history_selection() {
    let pending = with_runtime(|runtime| runtime.quick_pending_text.clone());
    if let Some(text) = pending {
        paste_selected_text(&text);
        return;
    }
    let entry = with_runtime(|runtime| selected_entry_in(runtime).cloned());
    let Some(entry) = entry else {
        return;
    };
    if let Some(info) = entry.image {
        let png = with_runtime(|runtime| runtime.history.image_png(entry.id).ok().flatten());
        let Some(png) = png else {
            eprintln!("[clipboard] could not load selected image for paste");
            return;
        };
        paste_selected_image(&png, info.width, info.height);
    } else {
        paste_selected_text(&entry.text);
    }
}

pub(super) fn paste_snippet_selection() {
    let pending = with_runtime(|runtime| runtime.quick_pending_text.clone());
    if let Some(text) = pending {
        paste_selected_text(&text);
        return;
    }
    let Some(snippet) = selected_snippet() else {
        return;
    };
    paste_selected_text(&snippet.content);
}

pub(super) fn paste_selected_text(text: &str) {
    if app_clipboard_write(text).is_err() {
        eprintln!("[clipboard] could not prepare selected text for paste");
        return;
    }
    finish_clipboard_paste();
}

pub(super) fn paste_selected_image(png: &[u8], width: u32, height: u32) {
    if app_clipboard_write_image(png, width, height).is_err() {
        eprintln!("[clipboard] could not prepare selected image for paste");
        return;
    }
    finish_clipboard_paste();
}

pub(super) fn finish_clipboard_paste() {
    let destination = with_runtime(|runtime| runtime.history_destination);
    close_history();
    if let Some(destination) = destination {
        if !app_window_exists(destination) {
            eprintln!("[clipboard] original window is no longer available; content remains copied");
            return;
        }
        app_set_foreground(destination);
        with_runtime(|runtime| {
            runtime.pending_history_paste =
                Some((destination, Instant::now() + Duration::from_secs(1)));
        });
        schedule_history_paste();
    }
}

pub(super) fn schedule_history_paste() {
    HISTORY_PASTE_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(25),
            attempt_history_paste,
        );
    });
}

pub(super) fn attempt_history_paste() {
    let pending = with_runtime(|runtime| runtime.pending_history_paste);
    let Some((destination, deadline)) = pending else {
        return;
    };
    if Instant::now() >= deadline {
        with_runtime(|runtime| runtime.pending_history_paste = None);
        eprintln!("[clipboard] automatic paste timed out; content remains copied");
        return;
    }
    if app_key_down(VK_CONTROL.0 as u32) {
        schedule_history_paste();
        return;
    }
    if app_foreground() != Some(destination) || !app_window_exists(destination) {
        with_runtime(|runtime| runtime.pending_history_paste = None);
        eprintln!("[clipboard] focus changed; content remains copied");
        return;
    }
    with_runtime(|runtime| runtime.pending_history_paste = None);
    let events = shortcuts::paste_events();
    match app_send_events(&events) {
        Ok(()) => record_delivery(Some(destination), &events, "paste"),
        Err(_) => eprintln!("[clipboard] automatic paste failed; text remains copied"),
    }
}

pub(super) fn set_clipboard_text(text: &str) -> Result<(), ()> {
    let owner = TRAY.with(|tray| tray.borrow().as_ref().map(|tray| tray.hwnd));
    let wide = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        let memory =
            GlobalAlloc(GMEM_MOVEABLE, wide.len() * std::mem::size_of::<u16>()).map_err(|_| ())?;
        let pointer = GlobalLock(memory).cast::<u16>();
        if pointer.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), pointer, wide.len());
        let _ = GlobalUnlock(memory);
        if OpenClipboard(owner).is_err() {
            let _ = GlobalFree(Some(memory));
            return Err(());
        }
        let result = EmptyClipboard()
            .and_then(|()| {
                SetClipboardData(
                    CF_UNICODETEXT,
                    Some(windows::Win32::Foundation::HANDLE(memory.0)),
                )
            })
            .map(|_| ());
        if result.is_err() {
            let _ = GlobalFree(Some(memory));
        } else {
            let sequence = GetClipboardSequenceNumber();
            with_runtime(|runtime| runtime.own_clipboard_sequence = Some(sequence));
        }
        let _ = CloseClipboard();
        result.map_err(|_| ())
    }
}

pub(super) fn alloc_global_bytes(bytes: &[u8]) -> Result<windows::Win32::Foundation::HGLOBAL, ()> {
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) }.map_err(|_| ())?;
    let pointer = unsafe { GlobalLock(memory) }.cast::<u8>();
    if pointer.is_null() {
        let _ = unsafe { GlobalFree(Some(memory)) };
        return Err(());
    }
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len()) };
    let _ = unsafe { GlobalUnlock(memory) };
    Ok(memory)
}

pub(super) fn set_clipboard_image(png: &[u8]) -> Result<(), ()> {
    let dib = images::png_to_dib(png).ok_or(())?;
    let png_memory = alloc_global_bytes(png)?;
    let dib_memory = match alloc_global_bytes(&dib) {
        Ok(memory) => memory,
        Err(()) => {
            let _ = unsafe { GlobalFree(Some(png_memory)) };
            return Err(());
        }
    };
    let owner = TRAY.with(|tray| tray.borrow().as_ref().map(|tray| tray.hwnd));
    unsafe {
        if OpenClipboard(owner).is_err() {
            let _ = GlobalFree(Some(png_memory));
            let _ = GlobalFree(Some(dib_memory));
            return Err(());
        }
        if EmptyClipboard().is_err() {
            let _ = GlobalFree(Some(png_memory));
            let _ = GlobalFree(Some(dib_memory));
            let _ = CloseClipboard();
            return Err(());
        }
        let png_result = SetClipboardData(
            clipboard_png_format(),
            Some(windows::Win32::Foundation::HANDLE(png_memory.0)),
        );
        if png_result.is_err() {
            let _ = GlobalFree(Some(png_memory));
        }
        let dib_result = SetClipboardData(
            CF_DIB,
            Some(windows::Win32::Foundation::HANDLE(dib_memory.0)),
        );
        if dib_result.is_err() {
            let _ = GlobalFree(Some(dib_memory));
        }
        let result = if png_result.is_ok() || dib_result.is_ok() {
            let sequence = GetClipboardSequenceNumber();
            with_runtime(|runtime| runtime.own_clipboard_sequence = Some(sequence));
            Ok(())
        } else {
            Err(())
        };
        let _ = CloseClipboard();
        result
    }
}

#[cfg(debug_assertions)]
pub(super) fn write_dib_only_to_clipboard(dib: &[u8]) -> Result<(), ()> {
    let memory = alloc_global_bytes(dib)?;
    let owner = TRAY.with(|tray| tray.borrow().as_ref().map(|tray| tray.hwnd));
    unsafe {
        if OpenClipboard(owner).is_err() {
            let _ = GlobalFree(Some(memory));
            return Err(());
        }
        if EmptyClipboard().is_err() {
            let _ = GlobalFree(Some(memory));
            let _ = CloseClipboard();
            return Err(());
        }
        let result = SetClipboardData(CF_DIB, Some(windows::Win32::Foundation::HANDLE(memory.0)));
        if result.is_err() {
            let _ = GlobalFree(Some(memory));
            let _ = CloseClipboard();
            return Err(());
        }
        let sequence = GetClipboardSequenceNumber();
        with_runtime(|runtime| runtime.own_clipboard_sequence = Some(sequence));
        let _ = CloseClipboard();
        Ok(())
    }
}

pub(super) fn history_should_close(
    history_visible: bool,
    history_window: Option<isize>,
    foreground_window: Option<isize>,
) -> bool {
    history_visible && foreground_window != history_window
}

pub(super) fn history_foreground_closes(
    activating: bool,
    history_open: bool,
    history_window: Option<isize>,
    foreground_window: Option<isize>,
) -> bool {
    !activating && history_should_close(history_open, history_window, foreground_window)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_ignores_stale_foreground_events_after_activation() {
        assert!(!history_should_close(true, Some(10), Some(10)));
        assert!(history_should_close(true, Some(10), Some(20)));
        assert!(!history_should_close(false, Some(10), Some(20)));
        assert!(!history_foreground_closes(true, true, Some(10), Some(20)));
        assert!(!history_foreground_closes(true, true, Some(10), Some(10)));
        assert!(history_foreground_closes(false, true, Some(10), Some(20)));
        assert!(!history_foreground_closes(false, true, Some(10), Some(10)));
        assert!(!history_foreground_closes(false, false, Some(10), Some(20)));
    }

    #[test]
    fn pin_reordering_keeps_the_same_filtered_history_item_selected() {
        let mut cache = HistoryCache::new(
            vec![
                crate::storage::Entry {
                    id: 1,
                    text: "pinned".into(),
                    kind: clipboard::ContentKind::PlainText,
                    image: None,
                    pinned: true,
                    captured_at: 0,
                },
                crate::storage::Entry {
                    id: 2,
                    text: "selected".into(),
                    kind: clipboard::ContentKind::PlainText,
                    image: None,
                    pinned: false,
                    captured_at: 0,
                },
            ],
            Vec::new(),
        );
        cache.set_pinned(2, true);
        let indices = cache.filter_entries("");
        assert_eq!(cache.position_of_entry(&indices, 2, 0), 0);
        let filtered = cache.filter_entries("selected");
        assert_eq!(cache.position_of_entry(&filtered, 2, 0), 0);
        assert_eq!(
            cache.position_of_entry(&[], 2, 0),
            0,
            "missing filtered results stay clamped to zero"
        );
    }

    #[test]
    fn clipboard_history_initially_selects_the_first_recent_entry() {
        let pinned = crate::storage::Entry {
            id: 1,
            text: "favorite".into(),
            kind: clipboard::ContentKind::PlainText,
            image: None,
            pinned: true,
            captured_at: 0,
        };
        let recent = crate::storage::Entry {
            id: 2,
            text: "recent".into(),
            kind: clipboard::ContentKind::PlainText,
            image: None,
            pinned: false,
            captured_at: 0,
        };
        assert_eq!(
            HistoryCache::new(vec![pinned.clone(), recent], Vec::new()).first_unpinned_entry(),
            1
        );
        assert_eq!(
            HistoryCache::new(vec![pinned], Vec::new()).first_unpinned_entry(),
            0
        );
        assert_eq!(HistoryCache::default().first_unpinned_entry(), 0);
    }

    #[test]
    fn up_from_first_result_focuses_search_and_down_returns_to_results() {
        let mut selected = 0;
        let mut search_focused = false;
        navigate_history(&mut selected, true, &mut search_focused, 3, false);
        assert!(search_focused);
        assert_eq!(selected, 0);

        navigate_history(&mut selected, true, &mut search_focused, 3, true);
        assert!(!search_focused);
        assert_eq!(selected, 0);

        selected = 2;
        navigate_history(&mut selected, true, &mut search_focused, 3, false);
        assert_eq!(selected, 1);
        navigate_history(&mut selected, true, &mut search_focused, 0, true);
        assert_eq!(selected, 1);
    }

    #[test]
    fn up_does_not_open_the_hidden_search() {
        let mut selected = 0;
        let mut search_focused = false;
        navigate_history(&mut selected, false, &mut search_focused, 3, false);
        assert_eq!(selected, 0);
        assert!(!search_focused);
    }

    #[test]
    fn arrow_navigation_crosses_from_recent_entries_to_pinned_entries() {
        let mut selected = 2;
        let mut search_focused = false;
        navigate_history(&mut selected, false, &mut search_focused, 4, false);
        assert_eq!(selected, 1);
        navigate_history(&mut selected, false, &mut search_focused, 4, true);
        assert_eq!(selected, 2);
    }

    #[test]
    fn history_preview_replaces_controls_and_limits_display_length() {
        assert_eq!(history_preview("one\ntwo"), "one two");
        let long = "x".repeat(120);
        assert_eq!(history_preview(&long), format!("{}…", "x".repeat(100)));
    }

    #[test]
    fn preview_format_is_empty_without_selection_and_monospace_for_structured_text() {
        assert_eq!(preview_format(None), ("", false));
        assert_eq!(
            preview_format(Some(clipboard::ContentKind::Json)),
            ("JSON", true)
        );
        assert_eq!(
            preview_format(Some(clipboard::ContentKind::Xml)),
            ("XML/HTML", true)
        );
        assert_eq!(
            preview_format(Some(clipboard::ContentKind::Code)),
            (crate::lang::t("Codice"), true)
        );
        assert_eq!(
            preview_format(Some(clipboard::ContentKind::PlainText)),
            (crate::lang::t("Testo"), false)
        );
    }

    #[test]
    fn history_window_moves_only_at_page_edges_and_clamps_the_last_page() {
        let initial = plan_history_window(HistoryWindowState::default(), true, false, 0, 100, 0);
        assert_eq!(
            (
                initial.result_count,
                initial.entries_start,
                initial.entries_len
            ),
            (100, 0, HISTORY_WINDOW_ROWS)
        );

        let still_inside = plan_history_window(initial, true, false, 39, 100, 0);
        assert_eq!(
            still_inside, initial,
            "selection inside the window reuses rows"
        );

        let forward = plan_history_window(initial, true, false, 40, 100, 0);
        assert_eq!(forward.entries_start, 20);
        assert_eq!(
            plan_history_window(forward, true, false, 59, 100, 0),
            forward
        );

        let backward = plan_history_window(forward, true, false, 19, 100, 0);
        assert_eq!(backward.entries_start, 0);

        let last = plan_history_window(initial, true, false, 99, 100, 0);
        assert_eq!(last.entries_start, 60);
    }

    #[test]
    fn history_window_handles_short_lists_pinning_and_snippet_mode() {
        let short = plan_history_window(HistoryWindowState::default(), true, false, 4, 5, 0);
        assert_eq!((short.entries_start, short.entries_len), (0, 5));
        assert_eq!(
            plan_history_window(short, false, false, 0, 5, 0),
            HistoryWindowState::default()
        );

        let pinned = plan_history_window(HistoryWindowState::default(), true, false, 0, 100, 50);
        assert_eq!(
            (
                pinned.pinned_start,
                pinned.pinned_len,
                pinned.entries_start,
                pinned.entries_len
            ),
            (0, PINNED_WINDOW_ROWS, 0, HISTORY_WINDOW_ROWS)
        );
        let deep_pin = plan_history_window(pinned, true, false, 49, 100, 50);
        assert_eq!(deep_pin.pinned_start, 38);
        assert_eq!(history_local_currents(&deep_pin, 49), (11, -1));

        let first_recent = plan_history_window(deep_pin, true, false, 50, 100, 50);
        assert_eq!(
            (first_recent.pinned_start, first_recent.entries_start),
            (0, 0),
            "returning to the first recent row resets both windows"
        );
        assert_eq!(history_local_currents(&first_recent, 50), (-1, 0));

        let snippets = plan_history_window(HistoryWindowState::default(), true, true, 5, 30, 10);
        assert_eq!(
            (
                snippets.pinned_count,
                snippets.pinned_len,
                snippets.entries_start,
                snippets.entries_len
            ),
            (0, 0, 0, 30)
        );
        assert_eq!(history_local_currents(&snippets, 5), (-1, 5));
    }
}
