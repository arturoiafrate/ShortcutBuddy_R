use super::*;

pub(super) fn open_buddybar() {
    if !with_runtime(|runtime| runtime.settings.buddybar_enabled()) {
        return;
    }
    if with_runtime(|runtime| runtime.buddybar_visible) {
        close_buddybar();
        return;
    }
    if with_runtime(|runtime| runtime.history_visible) {
        close_history();
    }
    capture_history_destination(app_foreground());
    if app_is_virtual() && !with_runtime(|runtime| runtime.buddybar_apps_loaded) {
        with_runtime(|runtime| {
            runtime.buddybar_apps = vec![InstalledApp {
                name: "Blocco note".into(),
                launch: "debug-app:notepad".into(),
                source: "App di test".into(),
                icon: None,
            }];
            runtime.buddybar_apps_loaded = true;
        });
    }
    let start_app_scan = with_runtime(|runtime| {
        if runtime.buddybar_apps_loaded || runtime.buddybar_apps_loading {
            false
        } else {
            runtime.buddybar_apps_loading = true;
            true
        }
    });
    if start_app_scan
        && std::thread::Builder::new()
            .name("buddybar-app-discovery".into())
            .spawn(|| {
                let mut apps = installed_apps();
                load_app_icons(&mut apps);
                let _ = slint::invoke_from_event_loop(move || {
                    let visible = with_runtime(|runtime| {
                        runtime.buddybar_apps = apps;
                        runtime.buddybar_apps_loaded = true;
                        runtime.buddybar_apps_loading = false;
                        runtime.buddybar_visible
                    });
                    if visible {
                        refresh_buddybar_view();
                    }
                });
            })
            .is_err()
    {
        with_runtime(|runtime| runtime.buddybar_apps_loading = false);
    }
    let (action, overlay_hwnd) = with_runtime(|runtime| {
        reset_ha_fetch_state(runtime);
        runtime.ha_feedback.clear();
        ensure_history_cache(runtime);
        if let Ok(now) = crate::storage::unix_time_seconds() {
            let retention = runtime.settings.clipboard_rules().retention_seconds;
            runtime
                .cache
                .prune_expired(clipboard::expiration_cutoff(now, retention));
        }
        runtime.buddybar_visible = true;
        runtime.buddybar_activating = true;
        runtime.buddybar_query.clear();
        runtime.buddybar_selected = 0;
        runtime.buddybar_targets.clear();
        reset_kill_processes(runtime);
        let action = runtime.session.cancel();
        (action, runtime.overlay_hwnd)
    });
    dispatch(action, overlay_hwnd);
    refresh_buddybar_view();
    if !ui::show_buddybar() {
        close_buddybar();
        eprintln!("[buddybar] could not open command bar");
    } else if let Some(hwnd) = ui::buddybar_hwnd() {
        let hwnd = HWND(hwnd as *mut _);
        position_buddybar(hwnd, with_runtime(|runtime| runtime.history_destination));
        set_window_icon(hwnd);
        hide_from_taskbar(hwnd);
        activate_window(hwnd, true);
        BUDDYBAR_FOCUS_TIMER.with(|timer| {
            timer.borrow_mut().start(
                slint::TimerMode::SingleShot,
                Duration::from_millis(120),
                || {
                    let (visible, destination) = with_runtime(|runtime| {
                        runtime.buddybar_activating = false;
                        (runtime.buddybar_visible, runtime.history_destination)
                    });
                    if visible {
                        let foreground = app_foreground();
                        let matches = foreground.is_some_and(|foreground| {
                            Some(foreground) == destination
                                || Some(foreground.0) == ui::buddybar_hwnd()
                        });
                        if matches && let Some(hwnd) = ui::buddybar_hwnd() {
                            activate_window(HWND(hwnd as *mut _), true);
                            ui::focus_buddybar_search();
                        } else if foreground.is_some() {
                            close_buddybar();
                        }
                    }
                },
            );
        });
    } else {
        with_runtime(|runtime| runtime.buddybar_activating = false);
    }
}

pub(super) fn position_buddybar(hwnd: HWND, destination: Option<WindowId>) {
    let Some(destination) = destination else {
        return;
    };
    let monitor =
        unsafe { MonitorFromWindow(HWND(destination.0 as *mut _), MONITOR_DEFAULTTONEAREST) };
    if monitor.0.is_null() {
        return;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut rect = RECT::default();
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
        || unsafe { GetWindowRect(hwnd, &mut rect) }.is_err()
    {
        return;
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let work = info.rcWork;
    let x = work.left + ((work.right - work.left) - width) / 2;
    let y = work.top + ((work.bottom - work.top) / 5).max(0);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE,
        );
    }
}

pub(super) fn close_buddybar() {
    with_runtime(|runtime| {
        runtime.buddybar_visible = false;
        runtime.buddybar_activating = false;
        runtime.buddybar_query.clear();
        runtime.buddybar_targets.clear();
        runtime.buddybar_selected = 0;
        runtime.buddybar_shell_launch_failed = false;
        runtime.buddybar_web_search_failed = false;
        runtime.buddybar_file_open_failed = false;
        runtime.buddybar_pending_script = None;
        runtime.ha_feedback.clear();
        cancel_file_search(runtime);
        runtime.file_search_outcome = None;
        reset_kill_processes(runtime);
        cancel_ha_fetch(runtime);
        cancel_inline_shell(runtime);
        runtime.history_destination = None;
    });
    ui::hide_buddybar();
}

pub(super) fn buddybar_script_row(
    script: &crate::storage::BuddybarScript,
    target: i32,
    section_start: bool,
) -> BuddybarRowView {
    let detail = if script.description.is_empty() {
        crate::lang::t(match script.language {
            ScriptLanguage::PowerShell => "Script PowerShell 7",
            ScriptLanguage::JavaScript => "Script JavaScript",
        })
        .to_owned()
    } else {
        script.description.clone()
    };
    BuddybarRowView {
        title: script.name.clone(),
        detail,
        target,
        kind: 4,
        section: crate::lang::t("SCRIPT").into(),
        section_start,
        icon: None,
        glyph: "›_".into(),
    }
}

fn selected_script_completion(
    query: &str,
    prefix: &str,
    scripts: &[crate::storage::BuddybarScript],
    name_query: &str,
    selected: usize,
) -> String {
    scripts
        .iter()
        .filter(|script| {
            script
                .name
                .to_lowercase()
                .starts_with(&name_query.to_lowercase())
        })
        .nth(selected)
        .and_then(|script| {
            buddybar_script::completion(query, prefix, std::iter::once(script.name.as_str()))
        })
        .unwrap_or_default()
}

fn alias_matches<'a>(
    query: &str,
    scripts: &'a [crate::storage::BuddybarScript],
) -> Vec<(&'a crate::storage::BuddybarScript, String)> {
    if query.is_empty() || query.chars().any(char::is_whitespace) {
        return Vec::new();
    }
    scripts
        .iter()
        .filter_map(|script| {
            let alias = script.alias.as_deref().filter(|alias| !alias.is_empty())?;
            crate::command::completion_suffix(query, alias).map(|suffix| (script, suffix))
        })
        .collect()
}

fn completion_from_rows(query: &str, rows: &[BuddybarRowView], selected: usize) -> String {
    let query = query.trim();
    if query.is_empty() {
        return String::new();
    }
    rows.get(selected)
        .and_then(|row| crate::command::completion_suffix(query, &row.title))
        .or_else(|| {
            rows.iter()
                .find_map(|row| crate::command::completion_suffix(query, &row.title))
        })
        .unwrap_or_default()
}

fn command_suggestions(settings: &settings::Settings, query: &str) -> Vec<(String, String)> {
    if query.is_empty() || query.chars().any(char::is_whitespace) {
        return Vec::new();
    }
    let lower_query = query.to_lowercase();
    let mut suggestions = Vec::new();
    let mut push = |prefix: &str, detail: String| {
        if prefix.to_lowercase().starts_with(&lower_query) {
            suggestions.push((prefix.to_owned(), detail));
        }
    };
    if settings.buddybar_scripts_enabled {
        push(
            &settings.buddybar_script_prefix,
            crate::lang::t("Esegui uno script").to_owned(),
        );
    }
    if settings.buddybar_ai_enabled {
        push(
            &settings.buddybar_ai_prefix,
            crate::lang::t("Chiedi all'AI").to_owned(),
        );
    }
    if settings.buddybar_web_search_enabled {
        let detail = crate::lang::t("Cerca sul web").to_owned();
        push(&settings.buddybar_web_search_prefix, detail.clone());
        push(&settings.buddybar_web_search_quick_prefix, detail);
    }
    if settings.buddybar_file_search_enabled {
        push(
            &settings.buddybar_file_search_prefix,
            crate::lang::t("Cerca file e cartelle").to_owned(),
        );
    }
    if settings.buddybar_kill_enabled {
        push(
            &settings.buddybar_kill_prefix,
            crate::lang::t("Termina un processo").to_owned(),
        );
    }
    if settings.buddybar_ha_enabled {
        push(
            &settings.buddybar_ha_prefix,
            crate::lang::t("Controlla Home Assistant").to_owned(),
        );
    }
    if settings.buddybar_shell_enabled {
        push(
            settings
                .buddybar_shell_prefixes
                .get(settings::ShellRoute::Inline),
            crate::lang::t("Shell nella Buddybar").to_owned(),
        );
        push(
            settings
                .buddybar_shell_prefixes
                .get(settings::ShellRoute::Terminal),
            crate::lang::t("Shell nel terminale").to_owned(),
        );
    }
    suggestions
}

pub(super) fn ha_row_kind(tone: crate::home_assistant::GlyphTone) -> i32 {
    match tone {
        crate::home_assistant::GlyphTone::Active => 8,
        crate::home_assistant::GlyphTone::Inactive => 9,
        crate::home_assistant::GlyphTone::Neutral => 10,
    }
}

pub(super) fn push_ha_entity_row(
    entity: &crate::home_assistant::Entity,
    prefix_text: &str,
    targets: &mut Vec<BuddybarTarget>,
    rows: &mut Vec<BuddybarRowView>,
) {
    let hint = crate::home_assistant::action_hint(&entity.entity_id);
    let detail = if hint.is_empty() {
        entity.state_text()
    } else {
        format!("{} · {}", entity.state_text(), hint)
    };
    if hint.is_empty() {
        targets.push(BuddybarTarget::HaDetail(entity.entity_id.clone()));
    } else {
        targets.push(BuddybarTarget::CompleteReference(format!(
            "{} {} ",
            prefix_text, entity.entity_id
        )));
    }
    rows.push(BuddybarRowView {
        title: entity.name.clone(),
        detail,
        target: (targets.len() - 1) as i32,
        kind: ha_row_kind(crate::home_assistant::entity_tone(entity)),
        section: "HOME ASSISTANT".into(),
        section_start: rows.is_empty(),
        icon: None,
        glyph: crate::home_assistant::entity_glyph(entity).into(),
    });
}

pub(super) fn push_ha_action_row(
    entity: &crate::home_assistant::Entity,
    action: crate::home_assistant::ActionVerb,
    targets: &mut Vec<BuddybarTarget>,
    rows: &mut Vec<BuddybarRowView>,
) {
    targets.push(BuddybarTarget::HaAction {
        entity_id: entity.entity_id.clone(),
        verb: action,
    });
    let (glyph, tone) = crate::home_assistant::action_glyph(entity, action);
    rows.push(BuddybarRowView {
        title: entity.name.clone(),
        detail: format!("{} · {}", action.token(), entity.state_text()),
        target: (targets.len() - 1) as i32,
        kind: ha_row_kind(tone),
        section: "HOME ASSISTANT".into(),
        section_start: rows.is_empty(),
        icon: None,
        glyph: glyph.into(),
    });
}

pub(super) fn ha_completion(runtime: &Runtime, tail: &str) -> String {
    use crate::home_assistant::{
        action_completion, actions_for, entity_completion, exact_entity, parse_tail,
    };
    let Some(snapshot) = runtime.ha_snapshot.as_ref() else {
        return String::new();
    };
    let parsed = parse_tail(tail);
    if parsed.action.is_some() {
        return String::new();
    }
    if tail.ends_with(char::is_whitespace) {
        if let Some(entity) = exact_entity(&snapshot.entities, parsed.filter)
            && let Some(action) = actions_for(&entity.entity_id).first()
        {
            return action.token().to_owned();
        }
        return String::new();
    }
    if let Some((before, last)) = tail.trim_end().rsplit_once(char::is_whitespace) {
        let base = before.trim_end();
        if let Some(suffix) = action_completion(&snapshot.entities, base, last) {
            return suffix;
        }
    }
    entity_completion(&snapshot.entities, tail.trim()).unwrap_or_default()
}

pub(super) fn ha_query_results(
    runtime: &mut Runtime,
    query: &str,
    tail: &str,
) -> (Vec<BuddybarRowView>, Vec<BuddybarTarget>, String, String) {
    use crate::home_assistant::{
        MAX_QUERY_CHARS, RESULT_LIMIT, actions_for, exact_entity, filter_entities, parse_tail,
    };
    let mut rows = Vec::new();
    let mut targets = Vec::new();
    let mut message = String::new();
    let mut completion = String::new();
    if !runtime.settings.buddybar_ha_enabled {
        message = crate::lang::t(
            "Attiva Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
        )
        .into();
        return (rows, targets, message, completion);
    }
    let has_url = !runtime.settings.buddybar_ha_url_internal.is_empty()
        || !runtime.settings.buddybar_ha_url_external.is_empty();
    let has_token = runtime.metadata.ha_token_set;
    if !has_url && !has_token {
        message = crate::lang::t(
            "Configura URL e token di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
        )
        .into();
        return (rows, targets, message, completion);
    }
    if !has_url {
        message = crate::lang::t(
            "Inserisci un URL di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
        )
        .into();
        return (rows, targets, message, completion);
    }
    if !has_token {
        message = crate::lang::t(
            "Inserisci il token di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
        )
        .into();
        return (rows, targets, message, completion);
    }
    if tail.chars().count() > MAX_QUERY_CHARS {
        message = crate::lang::tf(
            "Il testo è troppo lungo (massimo {} caratteri).",
            &[MAX_QUERY_CHARS.to_string()],
        );
        return (rows, targets, message, completion);
    }
    let now = Instant::now();
    let stale = runtime
        .ha_snapshot
        .as_ref()
        .is_none_or(|snapshot| now.duration_since(snapshot.fetched_at) >= HA_SNAPSHOT_TTL);
    let can_attempt = runtime
        .ha_last_attempt
        .is_none_or(|attempt| now.duration_since(attempt) >= HA_RETRY_INTERVAL);
    if stale && !runtime.ha_fetch_inflight && can_attempt && !runtime.ha_auth_error {
        runtime.ha_last_attempt = Some(now);
        if ha_debug_simulated(runtime) {
            #[cfg(debug_assertions)]
            {
                let failed = runtime
                    .debug
                    .as_ref()
                    .is_some_and(|debug| debug.ha_network_fail);
                if failed {
                    runtime.ha_refresh_error = Some(crate::home_assistant::error_message(
                        &crate::home_assistant::HaError::Network,
                    ));
                } else {
                    runtime.ha_snapshot = Some(HaSnapshot {
                        entities: debug::synthetic_ha_entities(),
                        fetched_at: now,
                    });
                    runtime.ha_refresh_error = None;
                }
            }
        } else {
            start_ha_fetch(runtime);
        }
    }
    let parsed = parse_tail(tail);
    if runtime.ha_snapshot.is_some() {
        completion = ha_completion(runtime, tail);
    }
    let prefix_text = &query[..runtime.settings.buddybar_ha_prefix.len()];
    if parsed.action.is_none() && parsed.filter.is_empty() {
        if let Some(snapshot) = runtime.ha_snapshot.as_ref() {
            let recent = runtime.settings.buddybar_ha_recent.clone();
            for entity_id in &recent {
                if rows.len() >= RESULT_LIMIT {
                    break;
                }
                if let Some(entity) = snapshot
                    .entities
                    .iter()
                    .find(|entity| &entity.entity_id == entity_id)
                {
                    push_ha_entity_row(entity, prefix_text, &mut targets, &mut rows);
                }
            }
            if rows.is_empty() {
                message = crate::lang::t(
                    "Nessuna entità Home Assistant recente. Digita il nome di un’entità.",
                )
                .into();
            }
        }
    } else if let Some(snapshot) = runtime.ha_snapshot.as_ref() {
        let completed = if parsed.action.is_none() && tail.ends_with(char::is_whitespace) {
            exact_entity(&snapshot.entities, parsed.filter)
                .filter(|entity| !actions_for(&entity.entity_id).is_empty())
        } else {
            None
        };
        if let Some(entity) = completed {
            for action in actions_for(&entity.entity_id) {
                push_ha_action_row(entity, action, &mut targets, &mut rows);
            }
        } else if let Some(action) = parsed.action {
            let matches = filter_entities(&snapshot.entities, parsed.filter);
            for entity in matches
                .into_iter()
                .filter(|entity| actions_for(&entity.entity_id).contains(&action))
                .take(RESULT_LIMIT)
            {
                push_ha_action_row(entity, action, &mut targets, &mut rows);
            }
            if rows.is_empty() {
                message = crate::lang::tf(
                    "Nessuna entità Home Assistant corrispondente per {}.",
                    &[action.token().to_owned()],
                );
            }
        } else {
            let matches = filter_entities(&snapshot.entities, parsed.filter);
            for entity in matches.into_iter().take(RESULT_LIMIT) {
                push_ha_entity_row(entity, prefix_text, &mut targets, &mut rows);
            }
            if rows.is_empty() && !parsed.filter.is_empty() {
                message = crate::lang::tf(
                    "Nessuna entità Home Assistant corrispondente a “{}”.",
                    &[parsed.filter.to_owned()],
                );
            }
        }
    }
    match &runtime.ha_refresh_error {
        Some(error) if rows.is_empty() && runtime.ha_snapshot.is_none() => {
            message = format!(
                "{} {}",
                crate::lang::t("Impossibile aggiornare Home Assistant."),
                error
            );
        }
        None if rows.is_empty() && runtime.ha_snapshot.is_none() => {
            message = crate::lang::t("Caricamento da Home Assistant…").into();
        }
        Some(error) if !rows.is_empty() => {
            message = crate::lang::tf(
                "Aggiornamento non riuscito: {}",
                std::slice::from_ref(error),
            );
        }
        _ => {}
    }
    (rows, targets, message, completion)
}

pub(super) fn buddybar_kill_tail<'a>(query: &'a str, prefix: &str) -> Option<&'a str> {
    (query.len() > prefix.len())
        .then(|| crate::command::prefix_tail(query, prefix))
        .flatten()
}

pub(super) fn refresh_buddybar_view() {
    let (query, selected, compact, rows, shell_view) = with_runtime(|runtime| {
        let query = runtime.buddybar_query.clone();
        let mut rows = Vec::new();
        let mut targets = Vec::new();
        let compact = runtime.settings.buddybar_mode() == settings::BuddybarMode::Compact;
        if runtime.buddybar_kill_active
            && buddybar_kill_tail(&query, &runtime.settings.buddybar_kill_prefix).is_none()
        {
            reset_kill_processes(runtime);
        }
        let prefixes = &runtime.settings.buddybar_shell_prefixes;
        if let Some(raw_name_query) = query.strip_prefix(':').filter(|_| {
            buddybar_script::parse_command(&query, &runtime.settings.buddybar_script_prefix)
                .is_none()
                && prefixes.request(&query).is_none()
                && crate::command::parse_command(&query, &runtime.settings.buddybar_ai_prefix)
                    .is_none()
                && crate::command::parse_command(
                    &query,
                    &runtime.settings.buddybar_web_search_prefix,
                )
                .is_none()
                && crate::command::parse_command(
                    &query,
                    &runtime.settings.buddybar_web_search_quick_prefix,
                )
                .is_none()
        }) {
            let name_query = raw_name_query.trim_end();
            if !runtime.settings.expansion_enabled {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let view = buddybar_shell_view(
                    runtime,
                    crate::lang::t(
                        "Attiva Espansione testo in Impostazioni → Buddybar → Azioni disponibili.",
                    ),
                );
                return (query, 0, compact, rows, view);
            }
            for name in text_expansion::BUILTINS {
                if text_expansion::matches(name, name_query) {
                    targets.push(BuddybarTarget::ExpansionBuiltin(name));
                    rows.push(BuddybarRowView {
                        title: format!(":{name}"),
                        detail: builtin_expansion(runtime, name).unwrap_or_default(),
                        target: (targets.len() - 1) as i32,
                        kind: 5,
                        section: crate::lang::t("ESPANSIONE TESTO").into(),
                        section_start: rows.is_empty(),
                        icon: None,
                        glyph: ":".into(),
                    });
                }
            }
            match runtime.metadata.expansions.as_deref() {
                Some(items) => {
                    for item in items
                        .iter()
                        .filter(|item| text_expansion::matches(&item.name, name_query))
                    {
                        targets.push(BuddybarTarget::Expansion(item.id));
                        rows.push(BuddybarRowView {
                            title: format!(":{}", item.name),
                            detail: item
                                .content
                                .lines()
                                .next()
                                .unwrap_or("")
                                .chars()
                                .take(100)
                                .collect(),
                            target: (targets.len() - 1) as i32,
                            kind: 5,
                            section: crate::lang::t("ESPANSIONE TESTO").into(),
                            section_start: rows.is_empty(),
                            icon: None,
                            glyph: ":".into(),
                        });
                    }
                }
                None => {
                    runtime.buddybar_targets.clear();
                    let view = buddybar_shell_view(
                        runtime,
                        crate::lang::t("Impossibile leggere le espansioni salvate."),
                    );
                    return (query, 0, compact, Vec::new(), view);
                }
            }
            runtime.buddybar_targets = targets;
            runtime.buddybar_selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            let selected = runtime.buddybar_selected;
            let mut view = buddybar_shell_view(runtime, "");
            view.completion = rows
                .get(selected)
                .and_then(|row| row.title.strip_prefix(':'))
                .and_then(|name| crate::command::completion_suffix(name_query, name))
                .unwrap_or_default();
            if rows.is_empty() {
                view.message = crate::lang::t("Nessuna espansione corrispondente.").into();
            }
            return (query, selected, compact, rows, view);
        }
        if let Some(script_tokens) =
            buddybar_script::parse_command(&query, &runtime.settings.buddybar_script_prefix)
        {
            let message = if !runtime.settings.buddybar_scripts_enabled {
                crate::lang::t("Attiva Script in Impostazioni → Buddybar → Azioni disponibili.")
            } else if script_tokens.is_err() {
                crate::lang::t("Virgolette o escape non completati.")
            } else {
                ""
            };
            if !message.is_empty() {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let mut view = buddybar_shell_view(runtime, message);
                view.request = true;
                view.inline = true;
                view.listing = true;
                return (query, 0, compact, rows, view);
            }
            let tokens = script_tokens.expect("validated script tokens");
            let name_query = tokens.first().map_or("", String::as_str);
            match runtime.metadata.scripts.as_deref() {
                Some(scripts) => {
                    for script in scripts.iter().filter(|script| {
                        script
                            .name
                            .to_lowercase()
                            .starts_with(&name_query.to_lowercase())
                    }) {
                        let args = tokens.iter().skip(1).cloned().collect::<Vec<_>>();
                        let target = targets.len() as i32;
                        targets.push(BuddybarTarget::Script(script.id, args));
                        rows.push(buddybar_script_row(script, target, rows.is_empty()));
                    }
                    let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
                    let completion = selected_script_completion(
                        &query,
                        &runtime.settings.buddybar_script_prefix,
                        scripts,
                        name_query,
                        selected,
                    );
                    runtime.buddybar_targets = targets;
                    runtime.buddybar_selected = selected;
                    let mut view = buddybar_shell_view(runtime, "");
                    if !name_query.is_empty() && rows.is_empty() {
                        view.message = crate::lang::t("Nessuno script corrispondente.").into();
                    } else if name_query.is_empty() && rows.is_empty() {
                        view.message = crate::lang::t("Nessuno script salvato.").into();
                    }
                    view.completion = if view.consent_name.is_empty()
                        && !view.snippet_pick_open
                        && !view.dialog_open
                    {
                        completion
                    } else {
                        String::new()
                    };
                    view.request = true;
                    view.inline = true;
                    view.listing = true;
                    return (query, selected, compact, rows, view);
                }
                None => {
                    let mut view = buddybar_shell_view(
                        runtime,
                        crate::lang::t("Impossibile leggere gli script salvati."),
                    );
                    view.request = true;
                    view.inline = true;
                    view.listing = true;
                    return (query, 0, compact, rows, view);
                }
            }
        }
        if let Some((route, command)) = prefixes.request(&query) {
            let inline = route == ShellRoute::Inline;
            let message = if !runtime.settings.buddybar_shell_enabled {
                crate::lang::t("Attiva Shell in Impostazioni → Buddybar → Azioni disponibili.")
                    .into()
            } else if command == Some("") {
                crate::lang::tf(
                    "Scrivi un comando dopo {} e lo spazio.",
                    &[prefixes.get(route).into()],
                )
            } else {
                rows.push(buddybar_shell_row(
                    runtime.settings.buddybar_shell_terminal,
                    command,
                    inline,
                ));
                targets.push(match (inline, command) {
                    (true, Some(command)) => BuddybarTarget::InlineShell(command.to_owned()),
                    _ => BuddybarTarget::Shell(command.map(str::to_owned)),
                });
                String::new()
            };
            runtime.buddybar_targets = targets;
            runtime.buddybar_selected = 0;
            let mut view = buddybar_shell_view(runtime, &message);
            view.request = true;
            view.inline = inline;
            return (query, 0, compact, rows, view);
        }
        if let Some(tail) =
            crate::command::prefix_tail(&query, &runtime.settings.buddybar_file_search_prefix)
        {
            let mut message;
            if !runtime.settings.buddybar_file_search_enabled {
                message = crate::lang::t(
                    "Attiva Ricerca file in Impostazioni → Buddybar → Azioni disponibili.",
                )
                .to_owned();
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
            } else if tail.trim().is_empty() {
                message = crate::lang::t(
                    "Scrivi il nome di un file o di una cartella dopo il prefisso e uno spazio.",
                )
                .to_owned();
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
            } else if tail.chars().count() > FILE_SEARCH_MAX_QUERY_CHARS {
                message =
                    crate::lang::t("Il testo da cercare è troppo lungo (massimo 200 caratteri).")
                        .to_owned();
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
            } else {
                let outcome = match runtime.file_search_outcome.take() {
                    Some(outcome) if outcome.key == query => Some(outcome),
                    other => {
                        runtime.file_search_outcome = other;
                        None
                    }
                };
                match outcome {
                    Some(outcome) => {
                        message = if runtime.buddybar_file_open_failed {
                            crate::lang::t("Impossibile aprire l’elemento selezionato.").to_owned()
                        } else {
                            outcome.message.clone()
                        };
                        for hit in &outcome.hits {
                            targets.push(BuddybarTarget::File(hit.path.clone(), hit.is_dir));
                            rows.push(BuddybarRowView {
                                title: hit.name.clone(),
                                detail: hit
                                    .path
                                    .parent()
                                    .map(|parent| parent.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                                target: (targets.len() - 1) as i32,
                                kind: 7,
                                section: crate::lang::t("FILE E CARTELLE").into(),
                                section_start: rows.is_empty(),
                                icon: None,
                                glyph: if hit.is_dir { "▸" } else { "•" }.into(),
                            });
                        }
                        if message.is_empty() && rows.is_empty() {
                            message =
                                crate::lang::t("Nessun file o cartella corrispondente.").to_owned();
                        }
                        runtime.file_search_outcome = Some(outcome);
                    }
                    None => {
                        message = crate::lang::t("Ricerca in corso…").to_owned();
                        if runtime.file_search_inflight.as_deref() != Some(query.as_str()) {
                            start_file_search(runtime, &query, tail.trim());
                        }
                    }
                }
            }
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.request = true;
            view.inline = true;
            view.listing = true;
            return (query, selected, compact, rows, view);
        }
        if let Some(tail) = buddybar_kill_tail(&query, &runtime.settings.buddybar_kill_prefix) {
            let mut completion = String::new();
            let mut message;
            if !runtime.settings.buddybar_kill_enabled {
                message = crate::lang::t(
                    "Attiva Kill processi in Impostazioni → Buddybar → Azioni disponibili.",
                )
                .to_owned();
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
            } else {
                if !runtime.buddybar_kill_active {
                    runtime.buddybar_kill_active = true;
                    runtime.buddybar_kill_feedback.clear();
                    runtime.buddybar_kill_error.clear();
                    start_process_list(runtime);
                }
                message = runtime.buddybar_kill_error.clone();
                if let Some(processes) = runtime.kill_processes.clone() {
                    let tail = tail.trim();
                    completion = crate::processes::completion(&processes, tail);
                    for process in
                        crate::processes::filter(&processes, tail, crate::processes::MAX_RESULTS)
                    {
                        targets.push(BuddybarTarget::Kill(process.clone()));
                        rows.push(BuddybarRowView {
                            title: process.name.clone(),
                            detail: format!("PID {}", process.pid),
                            target: (targets.len() - 1) as i32,
                            kind: 8,
                            section: crate::lang::t("PROCESSI").into(),
                            section_start: rows.is_empty(),
                            icon: None,
                            glyph: "×".into(),
                        });
                    }
                    if message.is_empty() && rows.is_empty() {
                        message = crate::lang::t("Nessun processo corrispondente.").to_owned();
                    }
                } else if runtime.kill_loading {
                    message = crate::lang::t("Caricamento processi.").to_owned();
                }
            }
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.request = true;
            view.inline = true;
            view.listing = true;
            view.completion = completion;
            view.feedback = runtime.buddybar_kill_feedback.clone();
            return (query, selected, compact, rows, view);
        }
        if let Some(tail) =
            crate::command::prefix_tail(&query, &runtime.settings.buddybar_ha_prefix)
        {
            let (rows, targets, message, completion) = ha_query_results(runtime, &query, tail);
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.request = true;
            view.inline = true;
            view.listing = true;
            view.completion = completion;
            return (query, selected, compact, rows, view);
        }
        let search_match =
            crate::command::prefix_tail(&query, &runtime.settings.buddybar_web_search_prefix)
                .map(|tail| (&runtime.settings.buddybar_web_search_prefix, tail))
                .or_else(|| {
                    crate::command::prefix_tail(
                        &query,
                        &runtime.settings.buddybar_web_search_quick_prefix,
                    )
                    .map(|tail| (&runtime.settings.buddybar_web_search_quick_prefix, tail))
                });
        if let Some((prefix, tail)) = search_match {
            if !runtime.settings.buddybar_web_search_enabled {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let mut view = buddybar_shell_view(
                    runtime,
                    crate::lang::t(
                        "Attiva Ricerca web in Impostazioni → Buddybar → Azioni disponibili.",
                    ),
                );
                view.request = true;
                view.inline = true;
                view.listing = true;
                return (query, 0, compact, rows, view);
            }
            let input = crate::command::reference_input(tail);
            let mut message = String::new();
            let mut completion = String::new();
            match input {
                crate::command::ReferenceInput::List
                | crate::command::ReferenceInput::Completing { .. } => {
                    let (partial, list_all) = match input {
                        crate::command::ReferenceInput::List => ("", true),
                        crate::command::ReferenceInput::Completing { partial } => (partial, false),
                        _ => unreachable!(),
                    };
                    for (index, engine) in crate::search::SearchEngine::ALL
                        .into_iter()
                        .filter(|engine| engine.reference_matches(partial))
                        .enumerate()
                    {
                        let suffix = engine.reference_completion(partial);
                        let new_query = if list_all {
                            format!("{} @{} ", &query[..prefix.len()], engine.command_names()[0])
                        } else {
                            format!("{}{} ", query, suffix.as_deref().unwrap_or(""))
                        };
                        if index == 0
                            && !list_all
                            && !partial.is_empty()
                            && let Some(suffix) = suffix.filter(|suffix| !suffix.is_empty())
                        {
                            completion = suffix;
                        }
                        targets.push(BuddybarTarget::CompleteReference(new_query));
                        rows.push(BuddybarRowView {
                            title: format!("@{}", engine.command_names()[0]),
                            detail: engine.label().into(),
                            target: (targets.len() - 1) as i32,
                            kind: 6,
                            section: crate::lang::t("RICERCA WEB").into(),
                            section_start: index == 0,
                            icon: None,
                            glyph: "@".into(),
                        });
                    }
                    if rows.is_empty() {
                        message = crate::lang::tf(
                            "Nessun motore di ricerca corrispondente a @{}.",
                            &[partial.to_owned()],
                        );
                    }
                }
                crate::command::ReferenceInput::Resolved { name, rest } => {
                    if let Some(engine) = crate::search::SearchEngine::from_command_name(name) {
                        if rest.is_empty() {
                            message = crate::lang::tf(
                                "Scrivi il testo da cercare dopo @{}.",
                                &[engine.command_names()[0].to_owned()],
                            );
                        } else if rest.chars().count() > crate::search::MAX_QUERY_CHARS {
                            message = crate::lang::tf(
                                "Il testo da cercare è troppo lungo (massimo {} caratteri).",
                                &[crate::search::MAX_QUERY_CHARS.to_string()],
                            );
                        } else {
                            if runtime.buddybar_web_search_failed {
                                message =
                                    crate::lang::t("Impossibile aprire il browser predefinito.")
                                        .to_owned();
                            }
                            targets.push(BuddybarTarget::WebSearch(engine, rest.to_owned()));
                            rows.push(BuddybarRowView {
                                title: crate::lang::tf(
                                    "Cerca \"{}\" con {}",
                                    &[rest.to_owned(), engine.label().to_owned()],
                                ),
                                detail: crate::lang::t(
                                    "Apre il risultato nel browser predefinito.",
                                )
                                .into(),
                                target: 0,
                                kind: 6,
                                section: crate::lang::t("RICERCA WEB").into(),
                                section_start: true,
                                icon: None,
                                glyph: "?".into(),
                            });
                        }
                    } else {
                        message = crate::lang::tf(
                            "Motore di ricerca sconosciuto: @{}.",
                            &[name.to_owned()],
                        );
                    }
                }
                crate::command::ReferenceInput::Plain => {
                    let text = tail.trim();
                    if text.chars().count() > crate::search::MAX_QUERY_CHARS {
                        message = crate::lang::tf(
                            "Il testo da cercare è troppo lungo (massimo {} caratteri).",
                            &[crate::search::MAX_QUERY_CHARS.to_string()],
                        );
                    } else {
                        let engine = runtime.settings.buddybar_web_search_engine;
                        if runtime.buddybar_web_search_failed {
                            message = crate::lang::t("Impossibile aprire il browser predefinito.")
                                .to_owned();
                        }
                        targets.push(BuddybarTarget::WebSearch(engine, text.to_owned()));
                        rows.push(BuddybarRowView {
                            title: crate::lang::tf(
                                "Cerca \"{}\" con {}",
                                &[text.to_owned(), engine.label().to_owned()],
                            ),
                            detail: crate::lang::t("Apre il risultato nel browser predefinito.")
                                .into(),
                            target: 0,
                            kind: 6,
                            section: crate::lang::t("RICERCA WEB").into(),
                            section_start: true,
                            icon: None,
                            glyph: "?".into(),
                        });
                    }
                }
            }
            let listing = !completion.is_empty()
                || matches!(
                    input,
                    crate::command::ReferenceInput::List
                        | crate::command::ReferenceInput::Completing { .. }
                );
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.completion = completion;
            view.request = true;
            view.inline = true;
            view.listing = listing;
            return (query, selected, compact, rows, view);
        }
        if let Some(tail) =
            crate::command::prefix_tail(&query, &runtime.settings.buddybar_ai_prefix)
        {
            if !runtime.settings.buddybar_ai_enabled {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let mut view = buddybar_shell_view(
                    runtime,
                    crate::lang::t("Attiva AI in Impostazioni → Buddybar → Azioni disponibili."),
                );
                view.request = true;
                view.inline = true;
                view.listing = true;
                return (query, 0, compact, rows, view);
            }
            let input = crate::command::reference_input(tail);
            let mut message = String::new();
            let mut completion = String::new();
            match input {
                crate::command::ReferenceInput::List
                | crate::command::ReferenceInput::Completing { .. } => {
                    let (partial, list_all) = match input {
                        crate::command::ReferenceInput::List => ("", true),
                        crate::command::ReferenceInput::Completing { partial } => (partial, false),
                        _ => unreachable!(),
                    };
                    for (index, provider) in crate::ai::AiProvider::ALL
                        .into_iter()
                        .filter(|provider| {
                            runtime.metadata.ai_keys.contains(provider)
                                && provider.reference_matches(partial)
                        })
                        .enumerate()
                    {
                        let suffix = provider.reference_completion(partial);
                        let new_query = if list_all {
                            format!(
                                "{} @{} ",
                                &query[..runtime.settings.buddybar_ai_prefix.len()],
                                provider.command_names()[0]
                            )
                        } else {
                            format!("{}{} ", query, suffix.as_deref().unwrap_or(""))
                        };
                        if index == 0
                            && !list_all
                            && !partial.is_empty()
                            && let Some(suffix) = suffix.filter(|suffix| !suffix.is_empty())
                        {
                            completion = suffix;
                        }
                        let model = ai_model_for(&runtime.settings, provider);
                        let detail = if model.trim().is_empty() {
                            provider.label().to_owned()
                        } else {
                            format!("{} · {}", provider.label(), model)
                        };
                        targets.push(BuddybarTarget::CompleteReference(new_query));
                        rows.push(BuddybarRowView {
                            title: format!("@{}", provider.command_names()[0]),
                            detail,
                            target: (targets.len() - 1) as i32,
                            kind: 6,
                            section: "AI".into(),
                            section_start: index == 0,
                            icon: None,
                            glyph: "@".into(),
                        });
                    }
                    if rows.is_empty() {
                        message = if partial.is_empty() {
                            crate::lang::t(
                                "Nessun provider AI configurato. Aggiungi una chiave API in Impostazioni → Buddybar → Azioni disponibili.",
                            )
                            .to_owned()
                        } else {
                            crate::lang::tf(
                                "Nessun provider AI corrispondente a @{}.",
                                &[partial.to_owned()],
                            )
                        };
                    }
                }
                crate::command::ReferenceInput::Resolved { name, rest } => {
                    if let Some(provider) = crate::ai::AiProvider::from_command_name(name) {
                        let model = ai_model_for(&runtime.settings, provider).trim().to_owned();
                        if rest.is_empty() {
                            message = crate::lang::tf(
                                "Scrivi la domanda dopo @{}.",
                                &[provider.command_names()[0].to_owned()],
                            );
                        } else if rest.chars().count() > crate::ai::MAX_QUESTION_CHARS {
                            message = crate::lang::tf(
                                "La domanda è troppo lunga (massimo {} caratteri).",
                                &[crate::ai::MAX_QUESTION_CHARS.to_string()],
                            );
                        } else if model.is_empty() {
                            message = crate::lang::t(
                                "Configura il modello AI in Impostazioni → Buddybar → Azioni disponibili.",
                            )
                            .to_owned();
                        } else if runtime.metadata.ai_keys.contains(&provider) {
                            targets.push(BuddybarTarget::Ask(provider, rest.to_owned()));
                            rows.push(BuddybarRowView {
                                title: rest.to_owned(),
                                detail: crate::lang::tf(
                                    "Chiedi a {} con il modello {}",
                                    &[provider.label().to_owned(), model],
                                ),
                                target: 0,
                                kind: 6,
                                section: "AI".into(),
                                section_start: true,
                                icon: None,
                                glyph: "AI".into(),
                            });
                        } else {
                            message = crate::lang::tf(
                                "Inserisci la chiave API {} in Impostazioni → Buddybar → Azioni disponibili.",
                                &[provider.label().to_owned()],
                            );
                        }
                    } else {
                        message =
                            crate::lang::tf("Provider AI sconosciuto: @{}.", &[name.to_owned()]);
                    }
                }
                crate::command::ReferenceInput::Plain => {
                    let question = tail.trim();
                    let provider = runtime.settings.buddybar_ai_provider;
                    let model = ai_model_for(&runtime.settings, provider).trim().to_owned();
                    if question.chars().count() > crate::ai::MAX_QUESTION_CHARS {
                        message = crate::lang::tf(
                            "La domanda è troppo lunga (massimo {} caratteri).",
                            &[crate::ai::MAX_QUESTION_CHARS.to_string()],
                        );
                    } else if model.is_empty() {
                        message = crate::lang::t(
                            "Configura il modello AI in Impostazioni → Buddybar → Azioni disponibili.",
                        )
                        .to_owned();
                    } else if runtime.metadata.ai_keys.contains(&provider) {
                        targets.push(BuddybarTarget::Ask(provider, question.to_owned()));
                        rows.push(BuddybarRowView {
                            title: question.to_owned(),
                            detail: crate::lang::tf(
                                "Chiedi a {} con il modello {}",
                                &[provider.label().to_owned(), model],
                            ),
                            target: 0,
                            kind: 6,
                            section: "AI".into(),
                            section_start: true,
                            icon: None,
                            glyph: "AI".into(),
                        });
                    } else {
                        message = crate::lang::tf(
                            "Inserisci la chiave API {} in Impostazioni → Buddybar → Azioni disponibili.",
                            &[provider.label().to_owned()],
                        );
                    }
                }
            }
            let listing = !completion.is_empty()
                || matches!(
                    input,
                    crate::command::ReferenceInput::List
                        | crate::command::ReferenceInput::Completing { .. }
                );
            runtime.buddybar_targets = targets;
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, &message);
            view.completion = completion;
            view.request = true;
            view.inline = true;
            view.listing = listing;
            return (query, selected, compact, rows, view);
        }
        let alias_match = runtime.metadata.scripts.as_deref().and_then(|scripts| {
            scripts.iter().find_map(|script| {
                let alias = script.alias.as_deref().filter(|alias| !alias.is_empty())?;
                buddybar_script::parse_command(&query, alias).map(|tokens| (script.id, tokens))
            })
        });
        if let Some((id, tokens)) = alias_match {
            let message = if !runtime.settings.buddybar_scripts_enabled {
                crate::lang::t("Attiva Script in Impostazioni  Buddybar  Azioni disponibili.")
            } else if tokens.is_err() {
                crate::lang::t("Virgolette o escape non completati.")
            } else {
                ""
            };
            if !message.is_empty() {
                runtime.buddybar_targets.clear();
                runtime.buddybar_selected = 0;
                let mut view = buddybar_shell_view(runtime, message);
                view.request = true;
                view.inline = true;
                view.listing = true;
                return (query, 0, compact, rows, view);
            }
            let args = tokens.expect("validated alias tokens");
            match runtime.metadata.scripts.as_deref() {
                Some(scripts) => {
                    if let Some(script) = scripts.iter().find(|script| script.id == id) {
                        targets.push(BuddybarTarget::Script(id, args));
                        rows.push(buddybar_script_row(script, 0, true));
                        runtime.buddybar_targets = targets;
                        runtime.buddybar_selected = 0;
                        let mut view = buddybar_shell_view(runtime, "");
                        view.request = true;
                        view.inline = true;
                        view.listing = true;
                        return (query, 0, compact, rows, view);
                    }
                }
                None => {
                    let mut view = buddybar_shell_view(
                        runtime,
                        crate::lang::t("Impossibile leggere gli script salvati."),
                    );
                    view.request = true;
                    view.inline = true;
                    view.listing = true;
                    return (query, 0, compact, rows, view);
                }
            }
        }
        let suggestions = command_suggestions(&runtime.settings, &query);
        let aliases = if runtime.settings.buddybar_scripts_enabled {
            runtime
                .metadata
                .scripts
                .as_deref()
                .map(|scripts| alias_matches(&query, scripts))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if !suggestions.is_empty() || !aliases.is_empty() {
            let mut completions = Vec::with_capacity(suggestions.len() + aliases.len());
            for (index, (prefix, detail)) in suggestions.into_iter().enumerate() {
                let target = targets.len() as i32;
                targets.push(BuddybarTarget::CompleteReference(format!("{prefix} ")));
                completions
                    .push(crate::command::completion_suffix(&query, &prefix).unwrap_or_default());
                rows.push(BuddybarRowView {
                    title: prefix,
                    detail,
                    target,
                    kind: 4,
                    section: crate::lang::t("AZIONI").into(),
                    section_start: index == 0,
                    icon: None,
                    glyph: ">_".into(),
                });
            }
            for (index, (script, suffix)) in aliases.iter().enumerate() {
                let target = targets.len() as i32;
                targets.push(BuddybarTarget::Script(script.id, Vec::new()));
                rows.push(buddybar_script_row(script, target, index == 0));
                completions.push(suffix.clone());
            }
            let selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
            runtime.buddybar_targets = targets;
            runtime.buddybar_selected = selected;
            let mut view = buddybar_shell_view(runtime, "");
            view.completion = completions.get(selected).cloned().unwrap_or_default();
            view.request = true;
            view.inline = true;
            view.listing = true;
            return (query, selected, compact, rows, view);
        }
        let search = query.trim().to_lowercase();
        if runtime.settings.buddybar_shell_enabled
            && !search.is_empty()
            && "shell".starts_with(&search)
        {
            rows.push(buddybar_shell_row(
                runtime.settings.buddybar_shell_terminal,
                None,
                false,
            ));
            targets.push(BuddybarTarget::Shell(None));
        }
        if !compact || !query.trim().is_empty() {
            for (name, detail, glyph, target) in [
                (
                    "Apri Clipboard",
                    "Vai alla cronologia degli appunti",
                    "▣",
                    BuddybarTarget::History,
                ),
                (
                    "Cerca snippet",
                    "Testi salvati e pronti da incollare",
                    "✎",
                    BuddybarTarget::SnippetSearch,
                ),
                (
                    "Apri catalogo scorciatoie",
                    "Profili e combinazioni",
                    "▤",
                    BuddybarTarget::Catalog,
                ),
                (
                    "Apri impostazioni",
                    "Preferenze di ShortcutBuddy",
                    "⚙",
                    BuddybarTarget::Settings,
                ),
            ] {
                if query.trim().is_empty()
                    || format!("{name} {detail}")
                        .to_lowercase()
                        .contains(&query.trim().to_lowercase())
                {
                    targets.push(target);
                    rows.push(BuddybarRowView {
                        title: crate::lang::t(name).into(),
                        detail: crate::lang::t(detail).into(),
                        target: (targets.len() - 1) as i32,
                        kind: 2,
                        section: "SHORTCUTBUDDY".into(),
                        section_start: false,
                        icon: None,
                        glyph: glyph.into(),
                    });
                }
            }
        }
        if runtime.settings.buddybar_search_content() && (!compact || !query.trim().is_empty()) {
            for index in runtime.cache.filter_entries(&query).into_iter().take(6) {
                if let Some(entry) = runtime.cache.entry(index) {
                    let (title, glyph) = if entry.image.is_some() {
                        ("Immagine".to_owned(), "▧")
                    } else {
                        let title = entry.text.lines().next().unwrap_or("").trim();
                        let title = if title.chars().count() > 70 {
                            format!("{}…", title.chars().take(69).collect::<String>())
                        } else {
                            title.to_owned()
                        };
                        (title, "▣")
                    };
                    targets.push(BuddybarTarget::Clipboard(entry.id));
                    rows.push(BuddybarRowView {
                        title,
                        detail: crate::lang::t("Appunti").into(),
                        target: (targets.len() - 1) as i32,
                        kind: 0,
                        section: "CONTENUTI".into(),
                        section_start: false,
                        icon: None,
                        glyph: glyph.into(),
                    });
                }
            }
            for index in runtime.cache.filter_snippets(&query).into_iter().take(6) {
                if let Some(snippet) = runtime.cache.snippet(index) {
                    targets.push(BuddybarTarget::Snippet(snippet.id));
                    rows.push(BuddybarRowView {
                        title: snippet.title.clone(),
                        detail: crate::lang::t("Snippet").into(),
                        target: (targets.len() - 1) as i32,
                        kind: 1,
                        section: "CONTENUTI".into(),
                        section_start: false,
                        icon: None,
                        glyph: "≡".into(),
                    });
                }
            }
        }
        if runtime.settings.buddybar_search_apps() && (!compact || !query.trim().is_empty()) {
            let query = query.trim().to_lowercase();
            for app in runtime
                .buddybar_apps
                .iter()
                .filter(|app| app.name.to_lowercase().contains(&query))
                .take(18)
            {
                targets.push(BuddybarTarget::Application(app.launch.clone()));
                let icon = app.icon.as_ref().map(|(rgba, width, height)| {
                    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        rgba, *width, *height,
                    );
                    slint::Image::from_rgba8(buffer)
                });
                rows.push(BuddybarRowView {
                    title: app.name.clone(),
                    detail: app.source.clone(),
                    target: (targets.len() - 1) as i32,
                    kind: 3,
                    section: "APP INSTALLATE".into(),
                    section_start: false,
                    icon,
                    glyph: "◉".into(),
                });
            }
        }
        let section_starts: Vec<bool> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| index == 0 || rows[index - 1].section != row.section)
            .collect();
        for (row, start) in rows.iter_mut().zip(section_starts) {
            row.section_start = start;
        }
        runtime.buddybar_targets = targets;
        runtime.buddybar_selected = runtime.buddybar_selected.min(rows.len().saturating_sub(1));
        let selected = runtime.buddybar_selected;
        let mut view = buddybar_shell_view(runtime, "");
        view.completion = completion_from_rows(&query, &rows, selected);
        (query, selected, compact, rows, view)
    });
    ui::set_buddybar(&query, &rows, selected, compact, shell_view);
}

pub(super) const FILE_SEARCH_MAX_QUERY_CHARS: usize = 200;
pub(super) const FILE_SEARCH_DEBOUNCE_MS: u64 = 150;

pub(super) fn start_file_search(runtime: &mut Runtime, key: &str, tail: &str) {
    if let Some(cancel) = runtime.file_search_cancel.take() {
        cancel.store(true, Ordering::Relaxed);
    }
    runtime.file_search_seq = runtime.file_search_seq.wrapping_add(1);
    let seq = runtime.file_search_seq;
    let cancelled = Arc::new(AtomicBool::new(false));
    runtime.file_search_cancel = Some(cancelled.clone());
    runtime.file_search_inflight = Some(key.to_owned());
    let backend = runtime.settings.buddybar_file_search_backend;
    let roots = runtime.settings.file_search_roots.paths().to_vec();
    let tail = tail.to_owned();
    let key_owned = key.to_owned();
    let worker_cancelled = cancelled;
    let spawned = std::thread::Builder::new()
        .name("buddybar-files".into())
        .spawn(move || {
            for _ in 0..(FILE_SEARCH_DEBOUNCE_MS / 10) {
                if worker_cancelled.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let result = run_file_search(backend, &roots, &tail, &worker_cancelled);
            if worker_cancelled.load(Ordering::Relaxed) {
                return;
            }
            let (hits, message) = match result {
                Ok(hits) => (hits, String::new()),
                Err(message) => (Vec::new(), message),
            };
            on_ui_thread(move || finish_file_search(seq, key_owned, hits, message));
        });
    if spawned.is_err() {
        runtime.file_search_inflight = None;
        runtime.file_search_outcome = Some(FileSearchOutcome {
            key: key.to_owned(),
            hits: Vec::new(),
            message: crate::lang::t("Ricerca file non disponibile.").into(),
        });
    }
}

pub(super) fn finish_file_search(
    seq: u64,
    key: String,
    hits: Vec<crate::fs_search::FsHit>,
    message: String,
) {
    let current = with_runtime(|runtime| {
        if runtime.file_search_seq != seq
            || runtime.file_search_inflight.as_deref() != Some(key.as_str())
        {
            return false;
        }
        runtime.file_search_inflight = None;
        runtime.file_search_outcome = Some(FileSearchOutcome { key, hits, message });
        runtime.buddybar_visible
    });
    if current {
        refresh_buddybar_view();
    }
}

pub(super) fn start_process_list(runtime: &mut Runtime) {
    runtime.kill_seq = runtime.kill_seq.wrapping_add(1);
    let seq = runtime.kill_seq;
    runtime.kill_loading = true;
    runtime.kill_processes = None;
    let spawned = std::thread::Builder::new()
        .name("buddybar-processes".into())
        .spawn(move || {
            let result = processes::list_processes();
            on_ui_thread(move || finish_process_list(seq, result));
        });
    if spawned.is_err() {
        runtime.kill_loading = false;
        runtime.buddybar_kill_error =
            crate::lang::t("Impossibile leggere i processi attivi.").into();
    }
}

pub(super) fn finish_process_list(
    seq: u64,
    result: Result<Vec<crate::processes::ProcessInfo>, ()>,
) {
    let current = with_runtime(|runtime| {
        if runtime.kill_seq != seq || !runtime.buddybar_kill_active {
            return false;
        }
        runtime.kill_loading = false;
        match result {
            Ok(processes) => runtime.kill_processes = Some(processes),
            Err(()) => {
                runtime.buddybar_kill_error =
                    crate::lang::t("Impossibile leggere i processi attivi.").into();
            }
        }
        runtime.buddybar_visible && runtime.buddybar_kill_active
    });
    if current {
        refresh_buddybar_view();
    }
}

pub(super) fn terminate_buddybar_process(process: crate::processes::ProcessInfo) {
    use crate::processes::KillFailure;
    let result = processes::kill_process(&process);
    with_runtime(|runtime| match result {
        Ok(()) => {
            if let Some(processes) = runtime.kill_processes.as_mut() {
                processes.retain(|item| item.pid != process.pid || item.started != process.started);
            }
            runtime.buddybar_kill_error.clear();
            runtime.buddybar_kill_feedback = crate::lang::tf(
                "Processo terminato: {} (PID {}).",
                &[process.name.clone(), process.pid.to_string()],
            );
        }
        Err(failure) => {
            runtime.buddybar_kill_feedback.clear();
            runtime.buddybar_kill_error = match failure {
                KillFailure::SelfProcess => {
                    crate::lang::t("Non puoi terminare ShortcutBuddy da qui.")
                }
                KillFailure::Protected => {
                    crate::lang::t("Processo di sistema protetto: non può essere terminato.")
                }
                KillFailure::NotFound => crate::lang::t("Il processo non è più in esecuzione."),
                KillFailure::AccessDenied => {
                    crate::lang::t("Permesso negato: il processo richiede privilegi superiori.")
                }
                KillFailure::Failed => crate::lang::t("Impossibile terminare il processo."),
            }
            .into();
            if failure == KillFailure::NotFound
                && let Some(processes) = runtime.kill_processes.as_mut()
            {
                processes.retain(|item| item.pid != process.pid || item.started != process.started);
            }
        }
    });
    refresh_buddybar_view();
}

pub(super) fn start_ha_fetch(runtime: &mut Runtime) {
    let endpoints = ha_urls(runtime);
    let Ok(Some(token)) = runtime.history.ha_token() else {
        return;
    };
    runtime.ha_fetch_seq = runtime.ha_fetch_seq.wrapping_add(1);
    let seq = runtime.ha_fetch_seq;
    runtime.ha_fetch_inflight = true;
    let spawned = std::thread::Builder::new()
        .name("buddybar-ha".into())
        .spawn(move || {
            let result = crate::home_assistant::fetch_entities(&endpoints, &token);
            on_ui_thread(move || finish_ha_fetch(seq, result));
        });
    if spawned.is_err() {
        runtime.ha_fetch_inflight = false;
        runtime.ha_refresh_error = Some(crate::home_assistant::error_message(
            &crate::home_assistant::HaError::Network,
        ));
    }
}

pub(super) fn finish_ha_fetch(
    seq: u64,
    result: Result<(Vec<crate::home_assistant::Entity>, String), crate::home_assistant::HaError>,
) {
    let refresh = with_runtime(|runtime| {
        if runtime.ha_fetch_seq != seq || !runtime.ha_fetch_inflight {
            return false;
        }
        runtime.ha_fetch_inflight = false;
        match result {
            Ok((entities, url)) => {
                let now = Instant::now();
                runtime.ha_snapshot = Some(HaSnapshot {
                    entities,
                    fetched_at: now,
                });
                runtime.ha_refresh_error = None;
                runtime.ha_auth_error = false;
                runtime.ha_preferred_url = Some((url, now));
            }
            Err(error) => {
                runtime.ha_auth_error = matches!(
                    error,
                    crate::home_assistant::HaError::Http { status: 401 | 403 }
                );
                runtime.ha_refresh_error = Some(crate::home_assistant::error_message(&error));
            }
        }
        runtime.buddybar_visible
            && crate::command::prefix_tail(
                &runtime.buddybar_query,
                &runtime.settings.buddybar_ha_prefix,
            )
            .is_some()
    });
    if refresh {
        refresh_buddybar_view();
    }
}

pub(super) fn run_file_search(
    backend: crate::fs_search::SearchBackend,
    roots: &[String],
    query: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<crate::fs_search::FsHit>, String> {
    match backend {
        crate::fs_search::SearchBackend::Live => {
            Ok(crate::fs_search::search_live(roots, query, cancelled))
        }
        crate::fs_search::SearchBackend::Everything => search_everything(query, roots, cancelled),
    }
}

pub(super) const EVERYTHING_IPC_IS_DB_LOADED: usize = 401;
pub(super) const EVERYTHING_IPC_COPYDATAQUERYW: usize = 2;
pub(super) const EVERYTHING_IPC_ITEM_FOLDER: u32 = 1;
pub(super) const EVERYTHING_IPC_MATCH_PATH: u32 = 4;
pub(super) const EVERYTHING_RESULT_LIMIT: u32 = 500;
pub(super) const EVERYTHING_REPLY_ID: u32 = 0x5342;
pub(super) const EVERYTHING_SEARCH_TIMEOUT_MS: u64 = 2_000;

thread_local! {
    pub(super) static EVERYTHING_REPLY: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn everything_ipc_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_COPYDATA {
        // SAFETY: Everything sends a COPYDATASTRUCT pointer in lParam for WM_COPYDATA.
        let data = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
        if data.dwData == EVERYTHING_REPLY_ID as usize && !data.lpData.is_null() {
            // SAFETY: cbData bytes are readable for the duration of the message.
            let bytes = unsafe {
                std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize)
            };
            EVERYTHING_REPLY.with(|slot| {
                *slot.borrow_mut() = Some(bytes.to_vec());
            });
            return LRESULT(1);
        }
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

pub(super) fn everything_ipc_window() -> Option<HWND> {
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    let class_name = windows::core::w!("ShortcutBuddyEverythingIpc");
    let class = WNDCLASSW {
        lpfnWndProc: Some(everything_ipc_window_proc),
        hInstance: HINSTANCE(instance.0),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::RegisterClassW(&class);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            class_name,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(HINSTANCE(instance.0)),
            None,
        )
    }
    .ok()?;
    Some(hwnd)
}

pub(super) fn everything_query_once(
    everything: HWND,
    reply: HWND,
    search: &str,
    cancelled: &AtomicBool,
) -> Option<Vec<u8>> {
    EVERYTHING_REPLY.with(|slot| {
        *slot.borrow_mut() = None;
    });
    let wide: Vec<u16> = search.encode_utf16().chain(std::iter::once(0)).collect();
    let mut payload = Vec::with_capacity(20 + wide.len() * 2);
    payload.extend_from_slice(&(reply.0 as u32).to_le_bytes());
    payload.extend_from_slice(&EVERYTHING_REPLY_ID.to_le_bytes());
    payload.extend_from_slice(&EVERYTHING_IPC_MATCH_PATH.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&EVERYTHING_RESULT_LIMIT.to_le_bytes());
    for unit in &wide {
        payload.extend_from_slice(&unit.to_le_bytes());
    }
    let data = COPYDATASTRUCT {
        dwData: EVERYTHING_IPC_COPYDATAQUERYW,
        cbData: payload.len() as u32,
        lpData: payload.as_ptr() as *mut c_void,
    };
    let accepted = unsafe {
        SendMessageW(
            everything,
            WM_COPYDATA,
            Some(WPARAM(reply.0 as usize)),
            Some(LPARAM(&data as *const _ as isize)),
        )
    };
    if accepted.0 == 0 {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(EVERYTHING_SEARCH_TIMEOUT_MS);
    loop {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, Some(reply), 0, 0, PM_REMOVE) }.as_bool() {
            let _ = unsafe { TranslateMessage(&message) };
            unsafe { DispatchMessageW(&message) };
        }
        if let Some(bytes) = EVERYTHING_REPLY.with(|slot| slot.borrow_mut().take()) {
            return Some(bytes);
        }
        if cancelled.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn wide_string_at(bytes: &[u8], offset: usize) -> Option<String> {
    if offset >= bytes.len() {
        return None;
    }
    let mut units = Vec::new();
    let mut cursor = offset;
    while cursor + 1 < bytes.len() {
        let unit = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]);
        if unit == 0 {
            break;
        }
        units.push(unit);
        cursor += 2;
    }
    Some(String::from_utf16_lossy(&units))
}

pub(super) fn everything_list_hits(bytes: &[u8]) -> Vec<crate::fs_search::FsHit> {
    let dword = |offset: usize| -> Option<u32> {
        let slice = bytes.get(offset..offset + 4)?;
        Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    };
    // EVERYTHING_IPC_LISTW: seven DWORDs, then numitems ITEMW entries of three DWORDs.
    let num_items = dword(20).unwrap_or(0) as usize;
    let mut hits = Vec::new();
    for index in 0..num_items {
        let base = 28 + index * 12;
        let Some(flags) = dword(base) else { break };
        let Some(name_offset) = dword(base + 4) else {
            break;
        };
        let Some(path_offset) = dword(base + 8) else {
            break;
        };
        let name = wide_string_at(bytes, name_offset as usize).unwrap_or_default();
        let path = wide_string_at(bytes, path_offset as usize).unwrap_or_default();
        if name.is_empty() && path.is_empty() {
            continue;
        }
        let full = if path.is_empty() {
            name.clone()
        } else if path.ends_with('\\') || path.ends_with('/') {
            format!("{path}{name}")
        } else {
            format!("{path}\\{name}")
        };
        hits.push(crate::fs_search::FsHit {
            path: PathBuf::from(full),
            name,
            is_dir: flags & EVERYTHING_IPC_ITEM_FOLDER != 0,
        });
    }
    hits
}

pub(super) fn search_everything_inner(
    everything: HWND,
    reply: HWND,
    query: &str,
    roots: &[String],
    cancelled: &AtomicBool,
) -> Result<Vec<crate::fs_search::FsHit>, String> {
    let tokens = crate::fs_search::tokens(query);
    let terms = tokens
        .iter()
        .map(|token| format!("\"{}\"", token.replace('"', " ")))
        .collect::<Vec<_>>()
        .join(" ");
    let mut hits = Vec::new();
    let mut queried = false;
    for root in roots {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let search = format!("path:\"{}\" {terms}", root.trim_end_matches(['\\', '/']));
        let Some(bytes) = everything_query_once(everything, reply, &search, cancelled) else {
            if cancelled.load(Ordering::Relaxed) {
                return Ok(Vec::new());
            }
            return Err(crate::lang::t("Everything non risponde.").into());
        };
        queried = true;
        hits.extend(everything_list_hits(&bytes).into_iter().filter(|hit| {
            crate::fs_search::under_roots(&hit.path.to_string_lossy(), std::slice::from_ref(root))
        }));
    }
    if !queried {
        return Err(crate::lang::t("Everything non risponde.").into());
    }
    Ok(crate::fs_search::rank(
        hits,
        query,
        crate::fs_search::MAX_RESULTS,
    ))
}

pub(super) fn search_everything(
    query: &str,
    roots: &[String],
    cancelled: &AtomicBool,
) -> Result<Vec<crate::fs_search::FsHit>, String> {
    if crate::fs_search::tokens(query).is_empty() || roots.is_empty() {
        return Ok(Vec::new());
    }
    let Ok(everything) =
        (unsafe { FindWindowW(windows::core::w!("EVERYTHING_TASKBAR_NOTIFICATION"), None) })
    else {
        return Err(crate::lang::t("Everything non è installato o non è in esecuzione.").into());
    };
    let loaded = unsafe {
        SendMessageW(
            everything,
            WM_USER,
            Some(WPARAM(EVERYTHING_IPC_IS_DB_LOADED)),
            Some(LPARAM(0)),
        )
    };
    if loaded.0 == 0 {
        return Err(crate::lang::t("Everything non è pronto. Riprova tra poco.").into());
    }
    let Some(reply) = everything_ipc_window() else {
        return Err(crate::lang::t("Everything non risponde.").into());
    };
    let result = search_everything_inner(everything, reply, query, roots, cancelled);
    let _ = unsafe { DestroyWindow(reply) };
    result
}

pub(super) fn builtin_expansion(runtime: &Runtime, name: &str) -> Option<String> {
    let time = unsafe { GetLocalTime() };
    text_expansion::expand_builtin(
        name,
        LocalDateTime {
            year: time.wYear,
            month: time.wMonth,
            day: time.wDay,
            weekday: time.wDayOfWeek,
            hour: time.wHour,
            minute: time.wMinute,
        },
        &runtime.settings.expansion_date_format,
        &runtime.settings.expansion_time_format,
    )
}

pub(super) fn buddybar_shell_view(runtime: &Runtime, message: &str) -> BuddybarShellView {
    use crate::lang::t;
    let wsl = runtime.settings.buddybar_shell_terminal == ShellTerminal::Wsl;
    let wsl_unavailable = "Impossibile avviare WSL. Verifica che WSL sia installato.";
    let mut view = BuddybarShellView {
        message: if runtime.buddybar_shell_launch_failed {
            if wsl {
                t(wsl_unavailable)
            } else {
                t("Impossibile aprire il terminale.")
            }
        } else {
            message
        }
        .into(),
        feedback: runtime.ha_feedback.clone(),
        ..Default::default()
    };
    if let Some(pending) = &runtime.buddybar_pending_script {
        view.consent_name = pending.name.clone();
        view.consent_folders = pending.folders.clone();
        view.consent_error = pending.folder_error.clone();
        view.consent_powershell = pending.language == ScriptLanguage::PowerShell;
    }
    if let Some(pending) = &runtime.buddybar_snippet_pick {
        let matches = runtime.cache.filter_snippets(&pending.query);
        view.snippet_pick_open = true;
        view.snippet_pick_query = pending.query.clone();
        view.snippet_pick_selected = pending.selected.min(matches.len().saturating_sub(1)) as i32;
        view.snippet_pick_rows = matches
            .into_iter()
            .filter_map(|index| runtime.cache.snippet(index))
            .map(|snippet| SnippetPickRowView {
                title: snippet.title.clone(),
                detail: snippet
                    .tags
                    .iter()
                    .map(|tag| format!("#{}", tag.name))
                    .collect::<Vec<_>>()
                    .join(" "),
            })
            .collect();
    }
    if let Some(dialog) = &runtime.buddybar_dialog {
        view.dialog_open = true;
        view.dialog_kind = dialog.request.kind.code();
        view.dialog_prompt = dialog.request.prompt.clone();
        view.dialog_input = dialog.request.input.clone();
        view.dialog_options = dialog.request.options.clone();
        view.dialog_selected = dialog
            .selected
            .min(dialog.request.options.len().saturating_sub(1))
            as i32;
    }
    match &runtime.buddybar_inline_shell {
        Some(InlineShell::Running(_)) => {
            view.status = t("In esecuzione…").into();
            view.running = true;
        }
        Some(InlineShell::Finished(Ok(output))) => {
            view.status = output.exit_code.map_or_else(
                || t("Tempo limite raggiunto").into(),
                |code| crate::lang::tf("Codice di uscita: {}", &[code.to_string()]),
            );
            view.error = output.exit_code != Some(0);
            view.output = if output.text.is_empty() {
                t("Nessun output.").into()
            } else {
                output.text.clone()
            };
            if output.truncated {
                view.output.push_str("\n\n");
                view.output.push_str(t("Output troncato."));
            }
        }
        Some(InlineShell::Finished(Err(()))) => {
            view.status = if wsl {
                t(wsl_unavailable)
            } else {
                t("Impossibile eseguire il comando.")
            }
            .into();
            view.error = true;
        }
        None => {}
    }
    view
}

pub(super) fn buddybar_shell_row(
    terminal: ShellTerminal,
    command: Option<&str>,
    inline: bool,
) -> BuddybarRowView {
    let name = match terminal {
        ShellTerminal::PowerShell => "PowerShell",
        ShellTerminal::Cmd => "CMD",
        ShellTerminal::Wsl => crate::lang::t("WSL · distribuzione predefinita"),
    };
    let title = match (inline, command.is_some()) {
        (true, _) => "Esegui nella Buddybar · {}",
        (false, true) => "Esegui nel terminale · {}",
        (false, false) => "Apri {}",
    };
    BuddybarRowView {
        title: crate::lang::tf(title, &[name.into()]),
        detail: command
            .unwrap_or_else(|| crate::lang::t("Apri il terminale senza eseguire un comando."))
            .into(),
        target: 0,
        kind: 4,
        section: crate::lang::t("MODULO SHELL").into(),
        section_start: true,
        icon: None,
        glyph: ">_".into(),
    }
}

pub(super) fn handle_buddybar_action(action: i32, index: i32, text: slint::SharedString) {
    match action {
        0 => close_buddybar(),
        5 => {
            let pending = with_runtime(|runtime| {
                let mut pending = runtime.buddybar_pending_script.take()?;
                if !text.is_empty() && !add_pending_script_folder(&mut pending, text.as_str()) {
                    runtime.buddybar_pending_script = Some(pending);
                    return None;
                }
                let current = runtime
                    .history
                    .buddybar_scripts()
                    .ok()?
                    .into_iter()
                    .find(|script| script.id == pending.id)?;
                if current.source != pending.source || current.language != pending.language {
                    return None;
                }
                if runtime
                    .history
                    .approve_script(pending.id, &pending.folders)
                    .ok()?
                {
                    Some(pending)
                } else {
                    None
                }
            });
            if let Some(pending) = pending {
                start_buddybar_script(pending.id, pending.args);
            } else {
                refresh_buddybar_view();
            }
        }
        6 => {
            with_runtime(|runtime| runtime.buddybar_pending_script = None);
            refresh_buddybar_view();
        }
        7 => {
            with_runtime(|runtime| {
                let Some(pending) = runtime.buddybar_pending_script.as_mut() else {
                    return;
                };
                add_pending_script_folder(pending, text.as_str());
            });
            refresh_buddybar_view();
        }
        8 => {
            with_runtime(|runtime| {
                if let Some(pending) = runtime.buddybar_pending_script.as_mut()
                    && index >= 0
                    && (index as usize) < pending.folders.len()
                {
                    pending.folders.remove(index as usize);
                }
            });
            refresh_buddybar_view();
        }
        10 => {
            with_runtime(|runtime| {
                if let Some(pick) = runtime.buddybar_snippet_pick.as_mut() {
                    pick.query = text.to_string();
                    pick.selected = 0;
                }
            });
            refresh_buddybar_view();
        }
        11 => cancel_script_interaction(),
        12 => accept_snippet_pick(index),
        13 => move_snippet_pick(-1),
        14 => move_snippet_pick(1),
        20 => update_dialog_input(text.as_str()),
        21 => select_dialog_option(index),
        22 => accept_dialog(index, text.as_str()),
        23 => cancel_script_interaction(),
        24 => move_dialog_selection(index),
        25 => answer_confirm_dialog(false),
        1 => {
            with_runtime(|runtime| {
                runtime.buddybar_query = text.to_string();
                runtime.ha_feedback.clear();
                runtime.buddybar_kill_feedback.clear();
                runtime.buddybar_kill_error.clear();
                runtime.buddybar_selected = 0;
                runtime.buddybar_shell_launch_failed = false;
                runtime.buddybar_web_search_failed = false;
                runtime.buddybar_file_open_failed = false;
                cancel_file_search(runtime);
                runtime.file_search_outcome = None;
                cancel_inline_shell(runtime);
            });
            refresh_buddybar_view();
        }
        2 => execute_buddybar_selection(index),
        3 | 4 => {
            with_runtime(|runtime| {
                let count = runtime.buddybar_targets.len();
                if count > 0 {
                    runtime.buddybar_selected = if action == 3 {
                        runtime.buddybar_selected.saturating_sub(1)
                    } else {
                        (runtime.buddybar_selected + 1).min(count - 1)
                    };
                }
            });
            refresh_buddybar_view();
        }
        _ => {}
    }
}

pub(super) fn installed_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    for variable in ["APPDATA", "PROGRAMDATA"] {
        if let Some(root) = std::env::var_os(variable) {
            collect_start_menu_apps(
                &PathBuf::from(root).join("Microsoft\\Windows\\Start Menu\\Programs"),
                0,
                &mut apps,
            );
        }
    }

    if let Ok(output) = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); Get-StartApps | Select-Object Name, AppID | ConvertTo-Json -Compress",
        ])
        .output()
        && output.status.success()
        && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&output.stdout)
    {
        let rows = value.as_array().cloned().unwrap_or_else(|| vec![value]);
        for row in rows {
            let Some(name) = row["Name"].as_str().map(str::trim) else {
                continue;
            };
            let Some(app_id) = row["AppID"].as_str().map(str::trim) else {
                continue;
            };
            if name.is_empty()
                || app_id.is_empty()
                || name.chars().any(char::is_control)
                || app_id.chars().any(char::is_control)
            {
                continue;
            }
            let launch = format!("shell:AppsFolder\\{app_id}");
            apps.push(InstalledApp {
                name: name.to_owned(),
                launch,
                source: "Microsoft Store".into(),
                icon: None,
            });
        }
    }

    apps.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.launch.cmp(&right.launch))
    });
    apps.dedup_by(|left, right| {
        left.name.eq_ignore_ascii_case(&right.name) && left.launch == right.launch
    });
    apps
}

pub(super) fn collect_start_menu_apps(directory: &Path, depth: u8, apps: &mut Vec<InstalledApp>) {
    if depth > 10 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_start_menu_apps(&path, depth + 1, apps);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
        {
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.is_empty() || name.chars().any(char::is_control) {
                continue;
            }
            apps.push(InstalledApp {
                name: name.to_owned(),
                launch: path.to_string_lossy().into_owned(),
                source: "Menu Start".into(),
                icon: None,
            });
        }
    }
}

pub(super) fn load_app_icons(apps: &mut [InstalledApp]) {
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let owned = init.is_ok();
    for app in apps {
        if app.icon.is_none() {
            app.icon = shell_icon(&app.launch);
        }
    }
    if owned {
        unsafe { CoUninitialize() };
    }
}

pub(super) fn shell_icon(path: &str) -> Option<(Vec<u8>, u32, u32)> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut info = SHFILEINFOW::default();
    let result = unsafe {
        SHGetFileInfoW(
            windows::core::PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        )
    };
    if result == 0 || info.hIcon.0.is_null() {
        return None;
    }
    let icon = icon_to_rgba(info.hIcon);
    let _ = unsafe { DestroyIcon(info.hIcon) };
    icon
}

pub(super) fn execute_buddybar_selection(index: i32) {
    let target = with_runtime(|runtime| {
        if !runtime.buddybar_visible {
            return None;
        }
        usize::try_from(index)
            .ok()
            .and_then(|index| runtime.buddybar_targets.get(index).cloned())
    });
    match target {
        Some(BuddybarTarget::CompleteReference(query)) => {
            with_runtime(|runtime| {
                runtime.buddybar_query = query;
                runtime.buddybar_selected = 0;
                runtime.buddybar_shell_launch_failed = false;
                runtime.buddybar_web_search_failed = false;
                runtime.buddybar_file_open_failed = false;
                cancel_file_search(runtime);
                runtime.file_search_outcome = None;
                cancel_inline_shell(runtime);
            });
            refresh_buddybar_view();
            ui::move_buddybar_cursor_to_end();
        }
        Some(BuddybarTarget::Catalog) => {
            close_buddybar();
            open_catalog_editor();
        }
        Some(BuddybarTarget::History) => {
            close_buddybar();
            open_history();
        }
        Some(BuddybarTarget::SnippetSearch) => {
            close_buddybar();
            open_history();
            handle_history_action(1, 1, "".into(), "".into(), "".into());
        }
        Some(BuddybarTarget::Settings) => {
            close_buddybar();
            open_settings();
        }
        Some(BuddybarTarget::Clipboard(id)) => {
            let entry = with_runtime(|runtime| {
                runtime
                    .cache
                    .filter_entries(&runtime.buddybar_query)
                    .into_iter()
                    .filter_map(|index| runtime.cache.entry(index))
                    .find(|entry| entry.id == id)
                    .cloned()
            });
            let Some(entry) = entry else { return };
            let result = if let Some(image) = entry.image {
                with_runtime(|runtime| runtime.history.image_png(id).ok().flatten())
                    .ok_or(())
                    .and_then(|png| app_clipboard_write_image(&png, image.width, image.height))
            } else {
                app_clipboard_write(&entry.text)
            };
            if result.is_err() {
                eprintln!("[buddybar] could not restore selected clipboard item");
                return;
            }
            if with_runtime(|runtime| runtime.settings.buddybar_close_after_execution()) {
                close_buddybar();
            }
        }
        Some(BuddybarTarget::Snippet(id)) => {
            let snippet = with_runtime(|runtime| {
                runtime
                    .cache
                    .filter_snippets(&runtime.buddybar_query)
                    .into_iter()
                    .filter_map(|index| runtime.cache.snippet(index))
                    .find(|snippet| snippet.id == id)
                    .map(|snippet| snippet.content.clone())
            });
            let Some(snippet) = snippet else { return };
            paste_buddybar_text(&snippet);
        }
        Some(BuddybarTarget::ExpansionBuiltin(name)) => {
            if let Some(text) = with_runtime(|runtime| builtin_expansion(runtime, name)) {
                paste_buddybar_text(&text);
            }
        }
        Some(BuddybarTarget::Expansion(id)) => {
            let text = with_runtime(|runtime| {
                runtime
                    .history
                    .text_expansions()
                    .ok()?
                    .into_iter()
                    .find(|item| item.id == id)
                    .map(|item| item.content)
            });
            if let Some(text) = text {
                paste_buddybar_text(&text);
            }
        }
        Some(BuddybarTarget::Application(launch)) => {
            if app_open_uri(&launch).is_err() {
                eprintln!("[buddybar] could not launch selected application");
            } else if with_runtime(|runtime| runtime.settings.buddybar_close_after_execution()) {
                close_buddybar();
            }
        }
        Some(BuddybarTarget::Shell(command)) => {
            let (enabled, terminal, close) = with_runtime(|runtime| {
                (
                    runtime.settings.buddybar_shell_enabled,
                    runtime.settings.buddybar_shell_terminal,
                    runtime.settings.buddybar_close_after_execution(),
                )
            });
            if enabled {
                let failed = launch_buddybar_shell(terminal, command.as_deref()).is_err();
                if !failed && close {
                    close_buddybar();
                } else {
                    with_runtime(|runtime| runtime.buddybar_shell_launch_failed = failed);
                    refresh_buddybar_view();
                }
            }
        }
        Some(BuddybarTarget::InlineShell(command)) => start_inline_shell(command),
        Some(BuddybarTarget::Ask(provider, question)) => start_ai_ask(provider, question),
        Some(BuddybarTarget::HaAction { entity_id, verb }) => start_ha_action(entity_id, verb),
        Some(BuddybarTarget::HaDetail(entity_id)) => show_ha_detail(&entity_id),
        Some(BuddybarTarget::WebSearch(engine, query)) => open_web_search(engine, query),
        Some(BuddybarTarget::File(path, _is_dir)) => {
            let target = path.to_string_lossy().into_owned();
            if app_open_uri(&target).is_err() {
                with_runtime(|runtime| runtime.buddybar_file_open_failed = true);
                refresh_buddybar_view();
            } else if with_runtime(|runtime| runtime.settings.buddybar_close_after_execution()) {
                close_buddybar();
            }
        }
        Some(BuddybarTarget::Kill(process)) => terminate_buddybar_process(process),
        Some(BuddybarTarget::Script(id, args)) => start_buddybar_script(id, args),
        None => {}
    }
}

pub(super) fn paste_buddybar_text(text: &str) {
    let (destination, close) = with_runtime(|runtime| {
        (
            runtime.history_destination,
            runtime.settings.buddybar_close_after_execution(),
        )
    });
    let Some(destination) = destination.filter(|window| app_window_exists(*window)) else {
        close_buddybar();
        return;
    };
    let foreground_matches = if app_is_virtual() {
        app_foreground() == Some(destination)
    } else {
        app_foreground() == ui::buddybar_hwnd().map(WindowId)
    };
    if !foreground_matches {
        close_buddybar();
        return;
    }
    if app_clipboard_write(text).is_err() {
        eprintln!("[buddybar] could not prepare selected text");
        return;
    }
    if close {
        close_buddybar();
    }
    app_set_foreground(destination);
    with_runtime(|runtime| {
        runtime.pending_history_paste =
            Some((destination, Instant::now() + Duration::from_secs(1)));
    });
    schedule_history_paste();
}

pub(super) fn launch_buddybar_shell(
    terminal: ShellTerminal,
    command: Option<&str>,
) -> std::io::Result<()> {
    #[cfg(debug_assertions)]
    if let Some(result) = with_runtime(|runtime| {
        let debug = runtime.debug.as_mut()?;
        Some(if debug.shell_unavailable {
            Err(std::io::ErrorKind::NotFound.into())
        } else {
            debug
                .shell_launches
                .push((terminal.as_str(), command.map(str::to_owned)));
            Ok(())
        })
    }) {
        return result;
    }
    shell::open_terminal(terminal, command)
}

pub(super) fn start_inline_shell(command: String) {
    let Some((terminal, cancelled)) = with_runtime(|runtime| {
        if !runtime.settings.buddybar_shell_enabled
            || matches!(runtime.buddybar_inline_shell, Some(InlineShell::Running(_)))
        {
            return None;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        runtime.buddybar_inline_shell = Some(InlineShell::Running(cancelled.clone()));
        runtime.buddybar_running_script_id = None;
        Some((runtime.settings.buddybar_shell_terminal, cancelled))
    }) else {
        return;
    };
    #[cfg(debug_assertions)]
    if let Some(result) = with_runtime(|runtime| {
        runtime
            .debug
            .as_mut()
            .map(|debug| debug.inline_shell(terminal, &command))
    }) {
        finish_inline_shell(&cancelled, result);
        return;
    }
    refresh_buddybar_view();
    let worker_token = cancelled.clone();
    if std::thread::Builder::new()
        .name("buddybar-shell".into())
        .spawn(move || {
            let result = shell::run_inline(terminal, &command, &worker_token).map_err(|_| ());
            on_ui_thread(move || finish_inline_shell(&worker_token, result));
        })
        .is_err()
    {
        finish_inline_shell(&cancelled, Err(()));
    }
}

pub(super) fn start_ai_ask(provider: crate::ai::AiProvider, question: String) {
    let question = question.trim().to_owned();
    if question.is_empty() {
        return;
    }
    let (model, api_key, session) = with_runtime(|runtime| {
        if let Some(previous) = runtime.ai_request.take() {
            previous.store(true, Ordering::Relaxed);
        }
        let model = ai_model_for(&runtime.settings, provider).trim().to_owned();
        let api_key = runtime.history.ai_api_key(provider);
        let session = if provider == crate::ai::AiProvider::OpenCodeGo {
            Some(runtime.history.ai_opencode_session())
        } else {
            None
        };
        (model, api_key, session)
    });
    let api_key = match api_key {
        Ok(Some(key)) => key,
        Ok(None) => {
            close_buddybar();
            open_notification_viewer(
                crate::ai::error_title(),
                &crate::lang::tf(
                    "Inserisci la chiave API {} in Impostazioni → Buddybar → Azioni disponibili.",
                    &[provider.label().to_owned()],
                ),
            );
            return;
        }
        Err(_) => {
            close_buddybar();
            open_notification_viewer(
                crate::ai::error_title(),
                crate::lang::t("Impossibile leggere la chiave API."),
            );
            return;
        }
    };
    if model.is_empty() {
        close_buddybar();
        open_notification_viewer(
            crate::ai::error_title(),
            crate::lang::t(
                "Configura il modello AI in Impostazioni → Buddybar → Azioni disponibili.",
            ),
        );
        return;
    }
    let session = match session {
        Some(Ok(session)) => Some(session),
        Some(Err(_)) => {
            close_buddybar();
            open_notification_viewer(
                crate::ai::error_title(),
                crate::lang::t("Impossibile preparare la sessione OpenCode Go."),
            );
            return;
        }
        None => None,
    };
    let token = Arc::new(AtomicBool::new(false));
    with_runtime(|runtime| runtime.ai_request = Some(token.clone()));
    #[cfg(debug_assertions)]
    let simulated = with_runtime(|runtime| {
        if let Some(debug) = runtime.debug.as_mut() {
            debug.ai_requests.push(debug::AiRequestLog {
                provider: provider.as_str().to_owned(),
                model: model.clone(),
                question: question.clone(),
                token: token.clone(),
            });
            true
        } else {
            false
        }
    });
    #[cfg(not(debug_assertions))]
    let simulated = false;
    close_buddybar();
    let _ = show_script_notification(&crate::ai::thinking_text());
    if simulated {
        return;
    }
    let worker_token = token.clone();
    let spawn = std::thread::Builder::new()
        .name("buddybar-ai".into())
        .spawn(move || {
            let result = crate::ai::ask(provider, &api_key, &model, session.as_deref(), &question)
                .map_err(|error| crate::ai::error_message(&error));
            if worker_token.load(Ordering::Relaxed) {
                return;
            }
            let finish_token = worker_token.clone();
            let _ = slint::invoke_from_event_loop(move || {
                finish_ai_ask(finish_token, result);
            });
        });
    if spawn.is_err() {
        finish_ai_ask(
            token,
            Err(crate::lang::t("Impossibile avviare la richiesta AI.").to_owned()),
        );
    }
}

pub(super) fn finish_ai_ask(
    token: Arc<AtomicBool>,
    result: Result<crate::ai::AiAnswer, String>,
) -> bool {
    let current = with_runtime(|runtime| {
        if token.load(Ordering::Relaxed)
            || !runtime
                .ai_request
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &token))
        {
            return false;
        }
        runtime.ai_request = None;
        true
    });
    if !current {
        return false;
    }
    hide_script_notification_if_text(&crate::ai::thinking_text());
    match result {
        Ok(answer) => {
            let title = answer.title.trim();
            let heading = if title.is_empty() {
                crate::ai::fallback_title()
            } else {
                title
            };
            open_notification_viewer(heading, answer.answer.trim());
        }
        Err(message) => open_notification_viewer(crate::ai::error_title(), message.trim()),
    }
    true
}

pub(super) fn show_ha_detail(entity_id: &str) {
    let entity = with_runtime(|runtime| {
        runtime.ha_snapshot.as_ref().and_then(|snapshot| {
            snapshot
                .entities
                .iter()
                .find(|entity| entity.entity_id == entity_id)
                .cloned()
        })
    });
    if let Some(entity) = entity {
        close_buddybar();
        open_notification_viewer(&entity.name, &crate::home_assistant::entity_detail(&entity));
    }
}

pub(super) fn finish_ha_action(
    result: Result<(Vec<crate::home_assistant::Entity>, String), crate::home_assistant::HaError>,
) {
    match result {
        Ok((states, url)) => {
            let refresh = with_runtime(|runtime| {
                if !url.is_empty() {
                    runtime.ha_preferred_url = Some((url, Instant::now()));
                }
                if let Some(snapshot) = runtime.ha_snapshot.as_mut() {
                    if !states.is_empty() {
                        crate::home_assistant::merge_states(&mut snapshot.entities, &states);
                    }
                    // Home Assistant usually returns an empty array for service calls:
                    // mark the snapshot stale so the next view fetches fresh states.
                    snapshot.fetched_at = Instant::now()
                        .checked_sub(HA_SNAPSHOT_TTL)
                        .unwrap_or_else(Instant::now);
                }
                cancel_ha_fetch(runtime);
                runtime.ha_last_attempt = None;
                runtime.ha_auth_error = false;
                runtime.ha_refresh_error = None;
                let refresh = runtime.buddybar_visible
                    && crate::command::prefix_tail(
                        &runtime.buddybar_query,
                        &runtime.settings.buddybar_ha_prefix,
                    )
                    .is_some();
                if refresh {
                    runtime.ha_feedback = crate::lang::t("Comando inviato").to_owned();
                }
                refresh
            });
            if refresh {
                refresh_buddybar_view();
            }
        }
        Err(error) => {
            with_runtime(|runtime| runtime.ha_feedback.clear());
            let message = crate::home_assistant::error_message(&error);
            open_notification_viewer(crate::home_assistant::error_title(), &message);
        }
    }
}

#[cfg(debug_assertions)]
pub(super) fn simulate_ha_action(
    call: &crate::home_assistant::ServiceCall,
) -> Option<Result<(Vec<crate::home_assistant::Entity>, String), crate::home_assistant::HaError>> {
    with_runtime(|runtime| {
        let debug = runtime.debug.as_mut()?;
        if debug.ha_network_fail {
            Some(Err(crate::home_assistant::HaError::Network))
        } else {
            debug.ha_actions.push(debug::HaActionLog {
                entity_id: call.entity_id.clone(),
                service: call.path.clone(),
            });
            Some(Ok((Vec::new(), String::new())))
        }
    })
}

pub(super) fn start_ha_action(entity_id: String, verb: crate::home_assistant::ActionVerb) {
    let Some(call) = crate::home_assistant::service_call(&entity_id, verb) else {
        return;
    };
    let (enabled, keep_open, endpoints, token) = with_runtime(|runtime| {
        if !runtime.settings.buddybar_ha_enabled {
            return (false, false, Vec::new(), Ok(None));
        }
        let mut recent = runtime.settings.buddybar_ha_recent.clone();
        let previous = recent.clone();
        crate::home_assistant::record_recent(&mut recent, &entity_id);
        if recent != previous {
            let json = crate::home_assistant::recent_to_json(&recent);
            let mut candidate = runtime.settings.clone();
            candidate.buddybar_ha_recent = recent;
            save_settings_candidate(runtime, candidate, settings::BUDDYBAR_HA_RECENT_KEY, &json);
        }
        (
            true,
            runtime.settings.buddybar_ha_keep_open,
            ha_urls(runtime),
            runtime.history.ha_token(),
        )
    });
    if !enabled {
        return;
    }
    let token = match token {
        Ok(Some(token)) => token,
        Ok(None) => {
            close_buddybar();
            open_notification_viewer(
                crate::home_assistant::error_title(),
                crate::lang::t(
                    "Inserisci il token di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
                ),
            );
            return;
        }
        Err(_) => {
            close_buddybar();
            open_notification_viewer(
                crate::home_assistant::error_title(),
                crate::lang::t("Impossibile leggere il token di Home Assistant."),
            );
            return;
        }
    };
    if endpoints.is_empty() {
        close_buddybar();
        open_notification_viewer(
            crate::home_assistant::error_title(),
            crate::lang::t(
                "Inserisci un URL di Home Assistant in Impostazioni → Buddybar → Azioni disponibili.",
            ),
        );
        return;
    }
    if !keep_open {
        close_buddybar();
    }
    #[cfg(debug_assertions)]
    if let Some(result) = simulate_ha_action(&call) {
        finish_ha_action(result);
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("buddybar-ha-action".into())
        .spawn(move || {
            let result = crate::home_assistant::call_service(&endpoints, &token, &call);
            on_ui_thread(move || finish_ha_action(result));
        });
    if spawned.is_err() {
        finish_ha_action(Err(crate::home_assistant::HaError::Network));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(name: &str) -> crate::storage::BuddybarScript {
        crate::storage::BuddybarScript {
            id: 1,
            name: name.into(),
            description: String::new(),
            source: String::new(),
            language: crate::storage::ScriptLanguage::JavaScript,
            approved: true,
            api_approved: true,
            folders: Vec::new(),
            alias: None,
        }
    }

    #[test]
    fn script_ghost_completion_follows_the_selected_row() {
        let scripts = [script("storetest_js"), script("storetest_pwsh")];
        assert_eq!(
            selected_script_completion(".exec store", ".exec", &scripts, "store", 0),
            "test_js"
        );
        assert_eq!(
            selected_script_completion(".exec store", ".exec", &scripts, "store", 1),
            "test_pwsh"
        );
    }

    #[test]
    fn alias_ghost_completion_lists_partial_aliases() {
        let mut browser = script("browser");
        browser.alias = Some(".bw".into());
        let mut bitwarden = script("bitwarden");
        bitwarden.alias = Some(".bwd".into());
        let scripts = [browser, bitwarden, script("plain")];
        let matches = alias_matches(".b", &scripts);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].1, "w");
        assert_eq!(matches[1].1, "wd");
        let narrower = alias_matches(".bw", &scripts);
        assert_eq!(narrower.len(), 1);
        assert_eq!(narrower[0].1, "d");
        assert!(alias_matches(".b ", &scripts).is_empty());
        assert!(alias_matches("", &scripts).is_empty());
    }

    fn row(title: &str) -> BuddybarRowView {
        BuddybarRowView {
            title: title.into(),
            detail: String::new(),
            target: 0,
            kind: 0,
            section: String::new(),
            section_start: false,
            icon: None,
            glyph: String::new(),
        }
    }

    #[test]
    fn plain_ghost_completion_uses_a_prefix_match_across_rows() {
        let rows = [row("Cerca snippet"), row("Command Prompt")];
        assert_eq!(completion_from_rows("co", &rows, 0), "mmand Prompt");
        assert_eq!(completion_from_rows("ce", &rows, 0), "rca snippet");
        assert_eq!(completion_from_rows("zz", &rows, 0), "");
    }

    #[test]
    fn command_suggestions_list_only_enabled_module_prefixes() {
        let mut settings = settings::Settings::default();
        assert_eq!(
            command_suggestions(&settings, ".")
                .into_iter()
                .map(|(prefix, _)| prefix)
                .collect::<Vec<_>>(),
            [".find"]
        );
        settings.buddybar_scripts_enabled = true;
        settings.buddybar_ai_enabled = true;
        settings.buddybar_web_search_enabled = true;
        settings.buddybar_shell_enabled = true;
        let prefixes = command_suggestions(&settings, ".")
            .into_iter()
            .map(|(prefix, _)| prefix)
            .collect::<Vec<_>>();
        assert_eq!(prefixes, [".exec", ".ask", ".search", ".find", ".shell"]);
        assert_eq!(
            command_suggestions(&settings, ".se")
                .into_iter()
                .map(|(prefix, _)| prefix)
                .collect::<Vec<_>>(),
            [".search"]
        );
        assert!(command_suggestions(&settings, ".zz").is_empty());
        assert!(command_suggestions(&settings, ".exec ").is_empty());
    }

    #[test]
    fn buddybar_closes_when_foreground_leaves_it() {
        assert!(!buddybar_foreground_closes(true, true, Some(10), Some(20)));
        assert!(!buddybar_foreground_closes(false, true, Some(10), Some(10)));
        assert!(!buddybar_foreground_closes(
            false,
            false,
            Some(10),
            Some(20)
        ));
        assert!(buddybar_foreground_closes(false, true, Some(10), Some(20)));
        assert!(buddybar_foreground_closes(false, true, Some(10), None));
    }

    #[test]
    fn kill_prefix_lists_only_after_a_separator() {
        assert_eq!(buddybar_kill_tail(".kill", ".kill"), None);
        assert_eq!(buddybar_kill_tail(".kill ", ".kill"), Some(" "));
        assert_eq!(buddybar_kill_tail(".KILL note", ".kill"), Some(" note"));
        assert_eq!(buddybar_kill_tail(".killnote", ".kill"), None);
    }
}
