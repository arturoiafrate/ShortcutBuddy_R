use super::*;

pub(super) fn handle_catalog_key(vk: u32, down: bool) -> Option<bool> {
    let (swallow, action) = with_runtime(|runtime| {
        let catalog_active = runtime.monitor == MonitorState::Running
            && runtime.session.is_visible()
            && runtime.active_catalog.is_some();
        let (swallow, action) = catalog_key_decision(
            &mut runtime.catalog_consumed_keys,
            vk,
            down,
            catalog_active,
            runtime.pending_catalog_restore.is_some(),
        );
        if action == Some(CatalogKeyAction::RequestRestore)
            && let Some((app_id, shortcut, selected)) = selected_catalog_shortcut(runtime)
        {
            runtime.pending_catalog_restore = Some(PendingCatalogRestore {
                app_id,
                shortcut_id: shortcut.id,
            });
            runtime
                .session
                .set_selected(selected, runtime.visible_indices.len());
        }
        (swallow, action)
    });
    if !swallow {
        return None;
    }

    match action {
        Some(CatalogKeyAction::ToggleFavorite) => toggle_catalog_favorite(),
        Some(CatalogKeyAction::RequestRestore) => {
            if with_runtime(|runtime| runtime.pending_catalog_restore.is_some()) {
                ui::set_status(crate::lang::t(
                    "Ripristinare i tasti predefiniti? Invio conferma · Esc annulla",
                ));
            }
        }
        Some(CatalogKeyAction::ConfirmRestore) => restore_catalog_default_keys(),
        Some(CatalogKeyAction::CancelRestore) => cancel_catalog_restore(),
        None => {}
    }
    Some(true)
}

pub(super) fn catalog_key_decision(
    consumed_keys: &mut HashSet<u32>,
    vk: u32,
    down: bool,
    catalog_active: bool,
    confirming_restore: bool,
) -> (bool, Option<CatalogKeyAction>) {
    if !down {
        return (consumed_keys.remove(&vk), None);
    }
    if consumed_keys.contains(&vk) {
        return (true, None);
    }
    if !catalog_active {
        return (false, None);
    }
    if confirming_restore {
        if is_modifier_key(vk) {
            return (false, None);
        }
        consumed_keys.insert(vk);
        return (
            true,
            match vk {
                value if value == VK_RETURN.0 as u32 => Some(CatalogKeyAction::ConfirmRestore),
                value if value == VK_ESCAPE.0 as u32 => Some(CatalogKeyAction::CancelRestore),
                _ => None,
            },
        );
    }
    let action = match vk {
        value if value == VK_F2.0 as u32 => Some(CatalogKeyAction::ToggleFavorite),
        value if value == VK_F3.0 as u32 => Some(CatalogKeyAction::RequestRestore),
        _ => None,
    };
    if action.is_some() {
        consumed_keys.insert(vk);
    }
    (action.is_some(), action)
}

pub(super) fn is_modifier_key(vk: u32) -> bool {
    matches!(
        vk,
        0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5
    )
}

pub(super) fn navigate_shortcut_grid(vk: u32) -> bool {
    let (handled, selected) = with_runtime(|runtime| {
        if !runtime.session.is_visible() {
            return (false, None);
        }
        let count = runtime.visible_indices.len();
        let current = runtime.session.selected().unwrap_or(0);
        let favorite_count = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| visible_catalog_favorite_count(catalog, &runtime.visible_indices))
            .unwrap_or(0);
        let selected = grid_neighbor(current, count, favorite_count, vk).unwrap_or(current);
        (true, runtime.session.set_selected(selected, count))
    });
    if let Some(selected) = selected {
        ui::set_current(selected);
        refresh_search_completion();
    }
    handled
}

pub(super) fn grid_neighbor(
    current: usize,
    count: usize,
    favorite_count: usize,
    key: u32,
) -> Option<usize> {
    if count == 0 || current >= count {
        return None;
    }
    let favorite_count = favorite_count.min(5).min(count);
    if current < favorite_count {
        return match key {
            value if value == VK_LEFT.0 as u32 => current.checked_sub(1),
            value if value == VK_RIGHT.0 as u32 => {
                (current + 1 < favorite_count).then_some(current + 1)
            }
            value if value == VK_DOWN.0 as u32 => {
                let grid_count = count - favorite_count;
                if grid_count > 0 {
                    Some(favorite_count + current.min(2).min(grid_count - 1))
                } else {
                    None
                }
            }
            _ => None,
        };
    }

    let grid_index = current - favorite_count;
    let column = grid_index % 3;
    let row_start = favorite_count + grid_index / 3 * 3;
    let row_end = (row_start + 3).min(count);
    match key {
        value if value == VK_LEFT.0 as u32 => (current > row_start).then(|| current - 1),
        value if value == VK_RIGHT.0 as u32 => (current + 1 < row_end).then_some(current + 1),
        value if value == VK_UP.0 as u32 => {
            if grid_index < 3 {
                if favorite_count > 0 {
                    Some(column.min(favorite_count - 1))
                } else {
                    None
                }
            } else {
                Some(current - 3)
            }
        }
        value if value == VK_DOWN.0 as u32 => {
            let next_row_start = row_start + 3;
            let next_row_count = count.saturating_sub(next_row_start).min(3);
            if next_row_count > 0 {
                Some(next_row_start + column.min(next_row_count - 1))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn selected_catalog_shortcut(
    runtime: &Runtime,
) -> Option<(i64, CatalogShortcut, usize)> {
    let catalog = runtime.active_catalog.as_ref()?;
    let selected = runtime.session.selected()?;
    let catalog_index = *runtime.visible_indices.get(selected)?;
    Some((
        catalog.id,
        catalog.shortcuts.get(catalog_index)?.clone(),
        selected,
    ))
}

pub(super) fn toggle_catalog_favorite() {
    let selected = with_runtime(|runtime| selected_catalog_shortcut(runtime));
    let Some((app_id, shortcut, _)) = selected else {
        return;
    };
    let changed =
        with_runtime(|runtime| runtime.history.toggle_catalog_favorite(app_id, shortcut.id));
    match changed {
        Ok(Some(starred)) => {
            with_runtime(invalidate_catalog_cache);
            refresh_catalog_view(shortcut.id);
            ui::set_status(if starred {
                crate::lang::t("Preferita aggiunta · F2 alterna · F3 ripristina i predefiniti")
            } else {
                crate::lang::t("Preferita rimossa · F2 alterna · F3 ripristina i predefiniti")
            });
        }
        Ok(None) => eprintln!("[catalog] selected shortcut no longer exists"),
        Err(error) => {
            eprintln!("[catalog] could not toggle favorite: {error}");
            ui::set_status(crate::lang::t("Impossibile aggiornare il preferito"));
        }
    }
}

pub(super) fn restore_catalog_default_keys() {
    let pending = with_runtime(|runtime| runtime.pending_catalog_restore.take());
    let Some(pending) = pending else {
        return;
    };
    let restored = with_runtime(|runtime| {
        runtime
            .history
            .restore_catalog_default_keys(pending.app_id, pending.shortcut_id)
    });
    match restored {
        Ok(Some(changed)) => {
            with_runtime(invalidate_catalog_cache);
            refresh_catalog_view(pending.shortcut_id);
            ui::set_status(if changed {
                crate::lang::t("Tasti predefiniti ripristinati · F2 preferita · F3 ripristina")
            } else {
                crate::lang::t(
                    "La scorciatoia usa già i tasti predefiniti · F2 preferita · F3 ripristina",
                )
            });
        }
        Ok(None) => {
            eprintln!("[catalog] selected shortcut no longer exists");
            ui::set_status(crate::lang::t("La scorciatoia non esiste più"));
        }
        Err(error) => {
            eprintln!("[catalog] could not restore default keys: {error}");
            ui::set_status(crate::lang::t(
                "Impossibile ripristinare i tasti predefiniti",
            ));
        }
    }
}

pub(super) fn cancel_catalog_restore() {
    let name = with_runtime(|runtime| {
        runtime.pending_catalog_restore = None;
        runtime
            .active_catalog
            .as_ref()
            .map(|catalog| catalog.name.clone())
    });
    if let Some(name) = name {
        ui::set_status(&catalog_action_status(&name));
    }
}

pub(super) fn refresh_catalog_view(selected_shortcut_id: i64) {
    let refreshed: rusqlite::Result<RefreshedCatalogView> = with_runtime(|runtime| {
        let Some(app_id) = runtime.active_catalog.as_ref().map(|catalog| catalog.id) else {
            return Ok(None);
        };
        let Some(profile) = runtime.history.catalog_profile_by_id(app_id)? else {
            runtime.active_catalog = None;
            runtime.visible_indices.clear();
            return Ok(None);
        };
        let query = runtime.search_query.clone();
        let indices = matching_catalog_indices(&profile, &query);
        let selected = catalog_selection_for_id(&profile, &indices, selected_shortcut_id);
        let selected = runtime
            .session
            .set_selected(selected, indices.len())
            .unwrap_or(0);
        let (labels, favorites, favorite_count) = visible_catalog_view(&profile, &indices);
        runtime.visible_indices = indices;
        runtime.active_catalog = Some(profile);
        Ok(Some((
            labels,
            favorites,
            favorite_count,
            selected,
            query,
            runtime.session.is_searching(),
        )))
    });
    match refreshed {
        Ok(Some((labels, favorites, _favorite_count, selected, query, searching))) => {
            ui::set_entry_labels(&labels, &favorites);
            ui::set_search(&query, searching);
            ui::set_current(selected);
        }
        Ok(None) => ui::set_entry_labels(&[], &[]),
        Err(error) => eprintln!("[catalog] could not refresh shortcuts: {error}"),
    }
    refresh_search_completion();
}

pub(super) fn catalog_action_status(name: &str) -> String {
    crate::lang::tf(
        "{} · F2 preferita · F3 ripristina i predefiniti",
        &[name.to_owned()],
    )
}

pub(super) fn handle_search_key(vk: u32, scan_code: u32, down: bool) -> Option<bool> {
    if !with_runtime(|runtime| runtime.session.is_searching()) {
        return None;
    }

    if matches!(vk, 0x11 | 0xA2 | 0xA3) {
        return None;
    }
    if !down {
        return Some(true);
    }

    if vk == VK_TAB.0 as u32 {
        let completion = with_runtime(|runtime| search_completion(runtime));
        if !completion.is_empty() {
            change_search_query(|query| query.push_str(&completion));
        }
        return Some(true);
    }

    match vk {
        v if v == VK_UP.0 as u32
            || v == VK_DOWN.0 as u32
            || v == VK_LEFT.0 as u32
            || v == VK_RIGHT.0 as u32 =>
        {
            let _ = navigate_shortcut_grid(v);
        }
        v if v == VK_RETURN.0 as u32 => {
            let _ = confirm_selection(true);
        }
        v if v == VK_ESCAPE.0 as u32 => clear_search_or_cancel(),
        v if v == VK_BACK.0 as u32 => change_search_query(|query| {
            query.pop();
        }),
        v if v == VK_SPACE.0 as u32 => change_search_query(|query| query.push(' ')),
        _ => {
            if let Some(text) = translate_search_key(vk, scan_code) {
                change_search_query(|query| query.push_str(&text));
            }
        }
    }
    Some(true)
}

pub(super) fn start_search() -> bool {
    let started = with_runtime(|runtime| {
        if !runtime.session.start_search() {
            return None;
        }
        runtime.search_query.clear();
        let profile = runtime.session.profile()?;
        let indices = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| matching_catalog_indices(catalog, ""))
            .unwrap_or_else(|| shortcuts::matching_indices(profile, ""));
        let labels = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| visible_catalog_view(catalog, &indices));
        runtime.visible_indices = indices.clone();
        Some((profile, indices, labels))
    });
    let Some((profile, indices, labels)) = started else {
        return false;
    };
    if let Some((labels, favorites, _)) = labels {
        ui::set_entry_labels(&labels, &favorites);
    } else {
        ui::set_entries(shortcuts::profile(profile), &indices);
    }
    ui::set_search("", true);
    ui::set_current(0);
    let status = with_runtime(|runtime| {
        runtime
            .active_catalog
            .as_ref()
            .map(|catalog| catalog_action_status(&catalog.name))
            .unwrap_or_else(|| {
                crate::lang::tf(
                    "{} · ricerca · Invio seleziona · Esc pulisce/annulla",
                    &[crate::lang::t(shortcuts::profile(profile).name).to_owned()],
                )
            })
    });
    ui::set_status(&status);
    true
}

pub(super) fn change_search_query(change: impl FnOnce(&mut String)) {
    let updated = with_runtime(|runtime| {
        if !runtime.session.is_searching() {
            return None;
        }
        change(&mut runtime.search_query);
        runtime.session.reset_selection();
        let profile = runtime.session.profile()?;
        let query = runtime.search_query.clone();
        let indices = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| matching_catalog_indices(catalog, &query))
            .unwrap_or_else(|| shortcuts::matching_indices(profile, &query));
        let labels = runtime
            .active_catalog
            .as_ref()
            .map(|catalog| visible_catalog_view(catalog, &indices));
        runtime.visible_indices = indices.clone();
        Some((profile, query, indices, labels))
    });
    if let Some((profile, query, indices, labels)) = updated {
        if let Some((labels, favorites, _)) = labels {
            ui::set_entry_labels(&labels, &favorites);
        } else {
            ui::set_entries(shortcuts::profile(profile), &indices);
        }
        ui::set_search(&query, true);
        ui::set_current(0);
    }
    refresh_search_completion();
}

pub(super) fn clear_search_or_cancel() {
    let (closed_search, action, hwnd) = with_runtime(|runtime| {
        if runtime.session.stop_search() {
            runtime.search_query.clear();
            let Some(profile) = runtime.session.profile() else {
                return (None, None, runtime.overlay_hwnd);
            };
            let indices = runtime
                .active_catalog
                .as_ref()
                .map(|catalog| matching_catalog_indices(catalog, ""))
                .unwrap_or_else(|| shortcuts::matching_indices(profile, ""));
            let labels = runtime
                .active_catalog
                .as_ref()
                .map(|catalog| visible_catalog_view(catalog, &indices));
            runtime.visible_indices = indices.clone();
            runtime.session.set_selected(0, indices.len());
            (Some((profile, indices, labels)), None, runtime.overlay_hwnd)
        } else {
            (None, runtime.session.cancel(), runtime.overlay_hwnd)
        }
    });
    if let Some((profile, indices, labels)) = closed_search {
        if let Some((labels, favorites, _)) = labels {
            ui::set_entry_labels(&labels, &favorites);
        } else {
            ui::set_entries(shortcuts::profile(profile), &indices);
        }
        ui::set_search("", false);
        ui::set_current(0);
        let status = with_runtime(|runtime| {
            runtime
                .active_catalog
                .as_ref()
                .map(|catalog| catalog_action_status(&catalog.name))
                .unwrap_or_else(|| {
                    crate::lang::tf(
                        "{} · Spazio per cercare · rilascia Ctrl per annullare",
                        &[crate::lang::t(shortcuts::profile(profile).name).to_owned()],
                    )
                })
        });
        ui::set_status(&status);
    } else {
        dispatch(action, hwnd);
    }
}

pub(super) fn confirm_selection(search_only: bool) -> bool {
    let target_exists =
        with_runtime(|runtime| runtime.session.destination()).is_some_and(app_window_exists);
    let foreground = app_foreground();
    let (action, hwnd) = with_runtime(|runtime| {
        if search_only && runtime.visible_indices.is_empty() {
            return (None, runtime.overlay_hwnd);
        }
        let action =
            runtime
                .session
                .confirm(foreground, target_exists)
                .map(|action| match action {
                    Action::Confirm {
                        destination,
                        profile,
                        selected,
                    } => match catalog_index(&runtime.visible_indices, selected) {
                        Some(selected) => Action::Confirm {
                            destination,
                            profile,
                            selected,
                        },
                        None => Action::Hide,
                    },
                    action => action,
                });
        (action, runtime.overlay_hwnd)
    });
    dispatch(action, hwnd);
    action.is_some() || search_only
}

pub(super) fn translate_search_key(vk: u32, scan_code: u32) -> Option<String> {
    let destination = with_runtime(|runtime| runtime.session.destination())?;
    let window = if app_is_virtual() {
        None
    } else {
        Some(HWND(destination.0 as *mut _))
    };
    translate_search_key_for_window(window, vk, scan_code)
}

pub(super) fn translate_search_key_for_window(
    window: Option<HWND>,
    vk: u32,
    scan_code: u32,
) -> Option<String> {
    let thread_id = match window {
        Some(window) => unsafe { GetWindowThreadProcessId(window, None) },
        None => 0,
    };
    let layout = unsafe { GetKeyboardLayout(thread_id) };
    let mut state = [0u8; 256];
    unsafe { GetKeyboardState(&mut state) }.ok()?;
    for modifier in [
        VK_CONTROL.0,
        VK_SHIFT.0,
        0x12, // VK_MENU
        0xA2, // VK_LCONTROL
        0xA3, // VK_RCONTROL
        0xA0, // VK_LSHIFT
        0xA1, // VK_RSHIFT
        0xA4, // VK_LMENU
        0xA5, // VK_RMENU
    ] {
        if app_key_down(modifier as u32) {
            state[modifier as usize] |= 0x80;
        } else {
            state[modifier as usize] &= 0x7f;
        }
    }
    let mut output = [0u16; 8];
    // Keep dead-key state from leaking into the foreground app after captured input.
    let count = unsafe {
        ToUnicodeEx(
            vk,
            scan_code,
            &state,
            &mut output,
            TO_UNICODE_NO_STATE_CHANGE,
            Some(layout),
        )
    };
    (count > 0).then(|| {
        String::from_utf16_lossy(&output[..(count as usize).min(output.len())])
            .chars()
            .filter(|character| !character.is_control())
            .collect::<String>()
            .to_lowercase()
    })
}

pub(super) fn catalog_index(visible_indices: &[usize], selected: usize) -> Option<usize> {
    visible_indices.get(selected).copied()
}

pub(super) fn catalog_labels(catalog: &CatalogProfile) -> Vec<String> {
    catalog.shortcuts.iter().map(catalog_label).collect()
}

pub(super) fn visible_catalog_labels(labels: &[String], indices: &[usize]) -> Vec<String> {
    indices
        .iter()
        .filter_map(|index| labels.get(*index).cloned())
        .collect()
}

pub(super) fn visible_catalog_view(
    catalog: &CatalogProfile,
    indices: &[usize],
) -> (Vec<String>, Vec<bool>, usize) {
    let labels = catalog_labels(catalog);
    (
        visible_catalog_labels(&labels, indices),
        indices
            .iter()
            .filter_map(|index| catalog.shortcuts.get(*index))
            .map(|shortcut| shortcut.starred)
            .collect::<Vec<_>>(),
        visible_catalog_favorite_count(catalog, indices),
    )
}

pub(super) fn visible_catalog_favorite_count(catalog: &CatalogProfile, indices: &[usize]) -> usize {
    indices
        .iter()
        .take_while(|index| {
            catalog
                .shortcuts
                .get(**index)
                .is_some_and(|shortcut| shortcut.starred)
        })
        .take(5)
        .count()
}

pub(super) fn catalog_shortcut_label(shortcut: &CatalogShortcut) -> String {
    let keys = serde_json::from_str::<Vec<String>>(&shortcut.keys_storage)
        .unwrap_or_default()
        .into_iter()
        .map(|key| {
            key.chars()
                .map(|character| {
                    if character.is_control() {
                        ' '
                    } else {
                        character
                    }
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("+");
    if keys.is_empty() {
        shortcut.description.clone()
    } else {
        format!("{keys} — {}", shortcut.description)
    }
}

pub(super) fn catalog_label(shortcut: &CatalogShortcut) -> String {
    let favorite = if shortcut.starred { "★ " } else { "" };
    format!("{favorite}{}", catalog_shortcut_label(shortcut))
}

fn selected_search_candidates(runtime: &Runtime) -> Vec<String> {
    if !runtime.session.is_searching() {
        return Vec::new();
    }
    let Some(selected) = runtime.session.selected() else {
        return Vec::new();
    };
    let Some(index) = runtime.visible_indices.get(selected).copied() else {
        return Vec::new();
    };
    if let Some(catalog) = runtime.active_catalog.as_ref() {
        let Some(shortcut) = catalog.shortcuts.get(index) else {
            return Vec::new();
        };
        return vec![
            catalog_shortcut_label(shortcut),
            shortcut.description.clone(),
        ];
    }
    let Some(profile) = runtime.session.profile() else {
        return Vec::new();
    };
    let Some(shortcut) = shortcuts::profile(profile).shortcuts.get(index) else {
        return Vec::new();
    };
    let label = shortcut.label.to_owned();
    let description = label
        .split_once('—')
        .or_else(|| label.split_once('-'))
        .map(|(_, description)| description.trim().to_owned());
    let mut candidates = vec![label];
    if let Some(description) = description {
        candidates.push(description);
    }
    candidates
}

pub(super) fn search_completion(runtime: &Runtime) -> String {
    selected_search_candidates(runtime)
        .iter()
        .find_map(|candidate| crate::command::completion_suffix(&runtime.search_query, candidate))
        .unwrap_or_default()
}

fn refresh_search_completion() {
    let completion = with_runtime(|runtime| search_completion(runtime));
    ui::set_search_completion(&completion);
}

pub(super) fn matching_catalog_indices(catalog: &CatalogProfile, query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    catalog
        .shortcuts
        .iter()
        .enumerate()
        .filter_map(|(index, shortcut)| {
            catalog_label(shortcut)
                .to_lowercase()
                .contains(&query)
                .then_some(index)
        })
        .collect()
}

pub(super) fn catalog_selection_for_id(
    catalog: &CatalogProfile,
    visible_indices: &[usize],
    shortcut_id: i64,
) -> usize {
    visible_indices
        .iter()
        .position(|index| catalog.shortcuts[*index].id == shortcut_id)
        .unwrap_or(0)
}

pub(super) unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_OBJECT_DESTROY && (object != OBJID_WINDOW.0 || child != 0) {
        return;
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        let history_window = ui::history_hwnd();
        let buddybar_window = ui::buddybar_hwnd();
        // Foreground events can arrive late; check the current window, not the event's stale HWND.
        let foreground = app_foreground().map(|id| id.0);
        let (history_activating, buddybar_activating, buddybar_visible) = with_runtime(|runtime| {
            (
                runtime.history_activating,
                runtime.buddybar_activating,
                runtime.buddybar_visible,
            )
        });
        let close = history_foreground_closes(
            history_activating,
            history_is_open(),
            history_window,
            foreground,
        );
        if close {
            close_history();
        }
        if buddybar_foreground_closes(
            buddybar_activating,
            buddybar_visible,
            buddybar_window,
            foreground,
        ) {
            close_buddybar();
        }
        if tray_menu_foreground_closes(
            TRAY_MENU_SHOWN_AT.with(Cell::get),
            Instant::now(),
            ui::tray_menu_hwnd(),
            foreground,
        ) {
            close_tray_menu();
        }
    }
    let foreground = if event == EVENT_SYSTEM_FOREGROUND {
        window_id(hwnd)
    } else {
        app_foreground()
    };
    apply_foreground_to_session(foreground);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_grid_navigation_uses_five_favorites_and_three_columns() {
        assert_eq!(grid_neighbor(0, 14, 5, VK_LEFT.0 as u32), None);
        assert_eq!(grid_neighbor(0, 14, 5, VK_RIGHT.0 as u32), Some(1));
        assert_eq!(grid_neighbor(4, 14, 5, VK_DOWN.0 as u32), Some(7));
        assert_eq!(grid_neighbor(6, 14, 5, VK_UP.0 as u32), Some(1));
        assert_eq!(grid_neighbor(6, 14, 5, VK_DOWN.0 as u32), Some(9));
        assert_eq!(grid_neighbor(5, 14, 5, VK_LEFT.0 as u32), None);
        assert_eq!(grid_neighbor(7, 14, 5, VK_RIGHT.0 as u32), None);
        assert_eq!(grid_neighbor(13, 14, 5, VK_DOWN.0 as u32), None);
    }

    #[test]
    fn shortcut_grid_navigation_handles_no_favorites_and_incomplete_rows() {
        assert_eq!(grid_neighbor(0, 8, 0, VK_UP.0 as u32), None);
        assert_eq!(grid_neighbor(0, 8, 0, VK_DOWN.0 as u32), Some(3));
        assert_eq!(grid_neighbor(4, 8, 0, VK_DOWN.0 as u32), Some(7));
        assert_eq!(grid_neighbor(5, 8, 0, VK_DOWN.0 as u32), Some(7));
        assert_eq!(grid_neighbor(7, 8, 0, VK_DOWN.0 as u32), None);
        assert_eq!(grid_neighbor(0, 0, 0, VK_RIGHT.0 as u32), None);
    }

    #[test]
    fn favorites_row_caps_at_five_and_keeps_non_favorites_out_of_it() {
        let catalog = CatalogProfile {
            id: 1,
            app_name: "test.exe".into(),
            name: "Test".into(),
            user_defined: false,
            icon_revision: None,
            shortcuts: (0..7)
                .map(|id| CatalogShortcut {
                    id,
                    keys_storage: "[]".into(),
                    description: String::new(),
                    starred: true,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                })
                .chain([CatalogShortcut {
                    id: 8,
                    keys_storage: "[]".into(),
                    description: String::new(),
                    starred: false,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                }])
                .collect(),
        };
        assert_eq!(
            visible_catalog_favorite_count(&catalog, &(0..8).collect::<Vec<_>>()),
            5
        );
        assert_eq!(visible_catalog_favorite_count(&catalog, &[7]), 0);
    }

    #[test]
    fn chrome_catalog_labels_and_search_use_persisted_shortcuts() {
        let profile = CatalogProfile {
            id: 1,
            app_name: "chrome.exe".into(),
            name: "Google Chrome".into(),
            user_defined: false,
            icon_revision: None,
            shortcuts: vec![CatalogShortcut {
                id: 1,
                keys_storage: r#"["Ctrl","T"]"#.into(),
                description: "Open a new tab".into(),
                starred: false,
                user_defined: false,
                default_keys: "[]".into(),
                usage_count: 0,
            }],
        };
        assert_eq!(catalog_labels(&profile), ["Ctrl+T — Open a new tab"]);
        assert_eq!(matching_catalog_indices(&profile, "new tab"), vec![0]);
        assert_eq!(
            visible_catalog_labels(&["first".into(), "second".into()], &[1]),
            ["second"]
        );
    }

    #[test]
    fn favorite_reordering_keeps_the_same_catalog_shortcut_selected() {
        let profile = CatalogProfile {
            id: 1,
            app_name: "chrome.exe".into(),
            name: "Google Chrome".into(),
            user_defined: false,
            icon_revision: None,
            shortcuts: vec![
                CatalogShortcut {
                    id: 22,
                    keys_storage: r#"["Ctrl","N"]"#.into(),
                    description: "New window".into(),
                    starred: true,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                },
                CatalogShortcut {
                    id: 11,
                    keys_storage: r#"["Ctrl","T"]"#.into(),
                    description: "New tab".into(),
                    starred: false,
                    user_defined: false,
                    default_keys: "[]".into(),
                    usage_count: 0,
                },
            ],
        };
        assert_eq!(catalog_selection_for_id(&profile, &[0, 1], 11), 1);
        assert_eq!(catalog_selection_for_id(&profile, &[1, 0], 11), 0);
        assert_eq!(catalog_selection_for_id(&profile, &[0], 11), 0);
    }

    #[test]
    fn filtered_selection_maps_back_to_its_profile_index() {
        assert_eq!(catalog_index(&[0, 3, 4], 1), Some(3));
        assert_eq!(catalog_index(&[0, 3, 4], 3), None);
    }

    #[test]
    fn catalog_commands_are_scoped_consumed_and_confirmed_before_reset() {
        let mut consumed = HashSet::new();
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F2.0 as u32, true, false, false),
            (false, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F2.0 as u32, true, true, false),
            (true, Some(CatalogKeyAction::ToggleFavorite))
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F2.0 as u32, true, true, false),
            (true, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F2.0 as u32, false, false, false),
            (true, None)
        );

        assert_eq!(
            catalog_key_decision(&mut consumed, VK_F3.0 as u32, true, true, false),
            (true, Some(CatalogKeyAction::RequestRestore))
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_RETURN.0 as u32, true, true, true),
            (true, Some(CatalogKeyAction::ConfirmRestore))
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_RETURN.0 as u32, false, true, false),
            (true, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_ESCAPE.0 as u32, true, true, true),
            (true, Some(CatalogKeyAction::CancelRestore))
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, 0x41, true, true, true),
            (true, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, 0x41, false, false, false),
            (true, None)
        );
        assert_eq!(
            catalog_key_decision(&mut consumed, VK_CONTROL.0 as u32, true, true, true),
            (false, None)
        );
    }
}
