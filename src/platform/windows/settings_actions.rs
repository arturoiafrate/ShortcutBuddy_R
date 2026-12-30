use super::*;

pub(super) fn open_settings() {
    if with_runtime(|runtime| runtime.settings_visible) {
        let _ = ui::show_settings();
        focus_settings_window();
        ui::focus_settings_scope();
        return;
    }
    if with_runtime(|runtime| runtime.catalog_editor_visible) {
        close_catalog_editor();
    }
    let was_running = with_runtime(|runtime| runtime.monitor == MonitorState::Running);
    with_runtime(|runtime| {
        runtime.settings_was_running = was_running;
        runtime.settings_visible = true;
        runtime.settings_tab = 0;
        runtime.settings_error.clear();
        runtime.settings_recording = None;
        runtime.settings_capture = None;
        runtime.settings_feedback_action = None;
        runtime.settings_feedback.clear();
        runtime.settings_feedback_error = false;
        runtime.settings_transfer_status.clear();
        runtime.settings_transfer_status_error = false;
        runtime.settings_tutorial_open = false;
        runtime.settings_script_edit_id = None;
        runtime.settings_script_draft = None;
        runtime.settings_script_delete_id = None;
        runtime.settings_script_alias_target = None;
        runtime.settings_script_alias_error.clear();
        runtime.settings_pending_limit = None;
        runtime.settings_shortcut_exclusion_draft.clear();
        runtime.settings_clipboard_exclusion_draft.clear();
        runtime.settings_shortcut_exclusion_error.clear();
        runtime.settings_clipboard_exclusion_error.clear();
        runtime.ha_test_seq = runtime.ha_test_seq.wrapping_add(1);
        runtime.ha_test_inflight = false;
        runtime.ha_test_status.clear();
        runtime.ha_test_error = false;
    });
    close_history();
    pause_monitor();
    refresh_settings_view();
    if !ui::show_settings() {
        close_settings();
        eprintln!("[settings] could not open settings window");
    } else {
        if let Some(hwnd) = ui::settings_hwnd() {
            set_window_icon(HWND(hwnd as *mut _));
        }
        focus_settings_window();
        ui::focus_settings_scope();
    }
}

pub(super) fn close_settings() {
    if with_runtime(|runtime| runtime.settings_picker.take()).is_some() {
        cleanup_settings_picker();
    }
    ui::hide_settings();
    let resume = with_runtime(|runtime| {
        runtime.settings_visible = false;
        runtime.settings_recording = None;
        runtime.settings_capture = None;
        runtime.settings_feedback_action = None;
        runtime.settings_feedback.clear();
        runtime.settings_feedback_error = false;
        runtime.settings_transfer_status.clear();
        runtime.settings_transfer_status_error = false;
        runtime.settings_pending_limit = None;
        runtime.settings_shortcut_exclusion_draft.clear();
        runtime.settings_clipboard_exclusion_draft.clear();
        runtime.settings_shortcut_exclusion_error.clear();
        runtime.settings_clipboard_exclusion_error.clear();
        runtime.settings_error.clear();
        std::mem::take(&mut runtime.settings_was_running)
    });
    if resume {
        resume_monitor();
    }
}

pub(super) fn focus_settings_window() {
    if let Some(hwnd) = ui::settings_hwnd() {
        activate_window(HWND(hwnd as *mut _), true);
    }
}

pub(super) fn refresh_settings_view() {
    if !with_runtime(|runtime| runtime.settings_visible) {
        return;
    }
    let view = with_runtime(|runtime| settings_view(runtime));
    ui::set_settings(view);
}

pub(super) fn finish_settings_action() {
    refresh_settings_view();
    if with_runtime(|runtime| runtime.settings_visible)
        && with_runtime(|runtime| runtime.settings_pending_limit.is_none())
        && !with_runtime(|runtime| {
            runtime.settings_script_draft.is_some()
                || runtime.settings_script_delete_id.is_some()
                || runtime.settings_script_alias_target.is_some()
        })
    {
        ui::focus_settings_scope();
    }
}

pub(super) fn ai_model_for(settings: &settings::Settings, provider: crate::ai::AiProvider) -> &str {
    match provider {
        crate::ai::AiProvider::OpenAi => &settings.buddybar_ai_model,
        crate::ai::AiProvider::OpenCodeGo => &settings.ai_opencode_model,
        crate::ai::AiProvider::Claude => &settings.ai_claude_model,
        crate::ai::AiProvider::Gemini => &settings.ai_gemini_model,
    }
}

pub(super) fn active_ai_model(settings: &settings::Settings) -> &str {
    ai_model_for(settings, settings.buddybar_ai_provider)
}

pub(super) fn settings_save_error() -> &'static str {
    crate::lang::t("Salvataggio non riuscito. L’impostazione è rimasta al valore precedente.")
}

pub(super) fn settings_count(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

pub(super) fn format_settings_mib(bytes: i64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0)).replace('.', ",")
}

pub(super) fn format_settings_limit(kind: LimitKind, value: u32) -> String {
    match kind {
        LimitKind::RetentionDays => settings_count(
            value as usize,
            crate::lang::t("giorno"),
            crate::lang::t("giorni"),
        ),
        LimitKind::MaxEntries => settings_count(
            value as usize,
            crate::lang::t("voce"),
            crate::lang::t("voci"),
        ),
        LimitKind::MaxHistoryMib => format!("{value} MiB"),
    }
}

pub(super) fn limit_preference_key(kind: LimitKind) -> &'static str {
    match kind {
        LimitKind::RetentionDays => settings::RETENTION_DAYS_KEY,
        LimitKind::MaxEntries => settings::MAX_ENTRIES_KEY,
        LimitKind::MaxHistoryMib => settings::MAX_HISTORY_MIB_KEY,
    }
}

pub(super) fn settings_hotkey_action_name(action: HotkeyAction) -> &'static str {
    match action {
        HotkeyAction::Pause => crate::lang::t("Pausa/riprendi promemoria"),
        HotkeyAction::History => crate::lang::t("Apri Buddyclip"),
        HotkeyAction::Capture => crate::lang::t("Attiva/disattiva cattura Buddyclip"),
        HotkeyAction::Buddybar => crate::lang::t("Apri Buddybar"),
    }
}

pub(super) fn settings_hotkey_error_message(error: settings::HotkeyError) -> String {
    match error {
        settings::HotkeyError::Conflict(other) => crate::lang::tf(
            "Combinazione già usata da «{}».",
            &[crate::lang::t(settings_hotkey_action_name(other)).to_owned()],
        ),
        settings::HotkeyError::MissingModifier => {
            crate::lang::t("Serve almeno un modificatore: Ctrl, Alt o Shift.").into()
        }
        settings::HotkeyError::UnsupportedKey => {
            crate::lang::t("Tasto non supportato per un tasto globale.").into()
        }
        settings::HotkeyError::Invalid => {
            crate::lang::t("Combinazione non valida: premi un modificatore e un tasto.").into()
        }
    }
}

pub(super) fn settings_view(runtime: &Runtime) -> SettingsView {
    let scripts = runtime.metadata.scripts.clone();
    let expansions = runtime.metadata.expansions.clone();
    let stats = runtime.history.history_stats().unwrap_or_default();
    let recording = runtime
        .settings_recording
        .map(HotkeyAction::index)
        .unwrap_or(-1);
    let capture_tokens = runtime
        .settings_capture
        .as_ref()
        .map(|capture| capture.tokens.clone())
        .unwrap_or_default();
    let feedback_action = runtime
        .settings_feedback_action
        .map(HotkeyAction::index)
        .unwrap_or(-1);
    let (
        limit_open,
        limit_title,
        limit_summary,
        limit_value,
        limit_removed,
        limit_freed,
        limit_warning,
        limit_confirm_label,
    ) = if let Some(pending) = runtime.settings_pending_limit {
        let current = runtime.settings.limit_value(pending.kind);
        let title = match pending.kind {
            LimitKind::RetentionDays => crate::lang::t("Ridurre la conservazione?"),
            LimitKind::MaxEntries => crate::lang::t("Ridurre il numero massimo di voci?"),
            LimitKind::MaxHistoryMib => crate::lang::t("Ridurre la dimensione massima?"),
        };
        let name = match pending.kind {
            LimitKind::RetentionDays => crate::lang::t("la conservazione"),
            LimitKind::MaxEntries => crate::lang::t("il numero massimo di voci"),
            LimitKind::MaxHistoryMib => crate::lang::t("la dimensione massima"),
        };
        let summary = if pending.impact.removed_count > 0 {
            let count = pending.impact.removed_count;
            let mut args = vec![
                crate::lang::t(name).to_owned(),
                format_settings_limit(pending.kind, current),
                format_settings_limit(pending.kind, pending.value),
            ];
            let template = if count == 1 {
                "Riducendo {} da {} a {} verrà eliminata 1 voce non fissata. Le voci fissate non vengono toccate."
            } else {
                args.push(count.to_string());
                "Riducendo {} da {} a {} verranno eliminate {} voci non fissate. Le voci fissate non vengono toccate."
            };
            crate::lang::tf(template, &args)
        } else {
            crate::lang::t(
                "Il nuovo limite non elimina voci, ma le voci fissate occupano già più del limite consentito.",
            )
            .into()
        };
        let value = format!(
            "{} → {}",
            format_settings_limit(pending.kind, current),
            format_settings_limit(pending.kind, pending.value)
        );
        let removed = settings_count(
            pending.impact.removed_count,
            crate::lang::t("voce"),
            crate::lang::t("voci"),
        );
        let freed = format_settings_mib(pending.impact.removed_bytes);
        let warning = if pending.impact.pinned_exceeded {
            crate::lang::t("Le voci fissate superano già il nuovo limite: restano tutte e le nuove catture vengono ignorate finché non ne sblocchi o elimini alcune.").to_owned()
        } else {
            String::new()
        };
        let confirm_label = if pending.impact.removed_count > 0 {
            crate::lang::t("Applica e riduci")
        } else {
            "Applica"
        };
        (
            true,
            title.to_owned(),
            summary,
            value,
            removed,
            freed,
            warning,
            confirm_label.to_owned(),
        )
    } else {
        (
            false,
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        )
    };
    SettingsView {
        tab: runtime.settings_tab,
        error_text: if scripts.is_none() {
            crate::lang::t("Impossibile leggere gli script salvati.").into()
        } else if expansions.is_none() {
            crate::lang::t("Impossibile leggere le espansioni salvate.").into()
        } else {
            runtime.settings_error.clone()
        },
        hold_delay: runtime.settings.hold_delay_ms(),
        hold_delay_text: format!("{} ms", runtime.settings.hold_delay_ms()),
        overlay_scale: runtime.settings.overlay_scale_percent(),
        overlay_scale_text: format!("{}%", runtime.settings.overlay_scale_percent()),
        animations_mode: runtime.settings.animations().index(),
        theme_mode: runtime.settings.theme().index(),
        accent_mode: runtime.settings.accent().index(),
        language_mode: runtime.settings.language().index(),
        capture_enabled: runtime.capture_enabled,
        capture_images: runtime.settings.capture_images(),
        retention_days: runtime.settings.retention_days(),
        retention_text: format_settings_limit(
            LimitKind::RetentionDays,
            runtime.settings.retention_days(),
        ),
        max_entries: runtime.settings.max_entries(),
        max_entries_text: format_settings_limit(
            LimitKind::MaxEntries,
            runtime.settings.max_entries(),
        ),
        max_history_mib: runtime.settings.max_history_mib(),
        max_history_text: format_settings_limit(
            LimitKind::MaxHistoryMib,
            runtime.settings.max_history_mib(),
        ),
        history_summary: crate::lang::tf(
            "Cronologia: {} · {} · {}",
            &[
                settings_count(
                    stats.entries,
                    crate::lang::t("voce"),
                    crate::lang::t("voci"),
                ),
                format_settings_mib(stats.bytes),
                settings_count(
                    stats.pinned,
                    crate::lang::t("fissata"),
                    crate::lang::t("fissate"),
                ),
            ],
        ),
        pause_keys: runtime.settings.hotkey(HotkeyAction::Pause).to_vec(),
        history_keys: runtime.settings.hotkey(HotkeyAction::History).to_vec(),
        capture_keys: runtime.settings.hotkey(HotkeyAction::Capture).to_vec(),
        buddybar_keys: runtime.settings.hotkey(HotkeyAction::Buddybar).to_vec(),
        buddybar_enabled: runtime.settings.buddybar_enabled(),
        buddybar_mode: runtime.settings.buddybar_mode().index(),
        buddybar_search_content: runtime.settings.buddybar_search_content(),
        buddybar_search_apps: runtime.settings.buddybar_search_apps(),
        buddybar_close_after_execution: runtime.settings.buddybar_close_after_execution(),
        buddybar_shell_enabled: runtime.settings.buddybar_shell_enabled,
        buddybar_shell_terminal: runtime.settings.buddybar_shell_terminal.index(),
        buddybar_shell_inline_prefix: runtime
            .settings
            .buddybar_shell_prefixes
            .get(ShellRoute::Inline)
            .into(),
        buddybar_shell_terminal_prefix: runtime
            .settings
            .buddybar_shell_prefixes
            .get(ShellRoute::Terminal)
            .into(),
        buddybar_scripts_enabled: runtime.settings.buddybar_scripts_enabled,
        buddybar_script_prefix: runtime.settings.buddybar_script_prefix.clone(),
        buddybar_ai_enabled: runtime.settings.buddybar_ai_enabled,
        buddybar_ai_prefix: runtime.settings.buddybar_ai_prefix.clone(),
        buddybar_ai_providers: crate::ai::AiProvider::ALL
            .iter()
            .map(|provider| provider.label().to_owned())
            .collect(),
        buddybar_ai_provider: runtime.settings.buddybar_ai_provider.index(),
        buddybar_ai_model: active_ai_model(&runtime.settings).to_owned(),
        ai_key_label: crate::lang::tf(
            "Chiave API {}",
            &[runtime.settings.buddybar_ai_provider.label().to_owned()],
        ),
        ai_api_key_set: runtime
            .metadata
            .ai_keys
            .contains(&runtime.settings.buddybar_ai_provider),
        buddybar_web_search_enabled: runtime.settings.buddybar_web_search_enabled,
        buddybar_web_search_engines: crate::search::SearchEngine::ALL
            .iter()
            .map(|engine| engine.label().to_owned())
            .collect(),
        buddybar_web_search_engine: runtime.settings.buddybar_web_search_engine.index(),
        buddybar_web_search_prefix: runtime.settings.buddybar_web_search_prefix.clone(),
        buddybar_web_search_quick_prefix: runtime.settings.buddybar_web_search_quick_prefix.clone(),
        buddybar_file_search_enabled: runtime.settings.buddybar_file_search_enabled,
        buddybar_file_search_backends: crate::fs_search::SearchBackend::ALL
            .iter()
            .map(|backend| crate::lang::t(backend.label()).to_owned())
            .collect(),
        buddybar_file_search_backend: runtime.settings.buddybar_file_search_backend.index(),
        buddybar_file_search_prefix: runtime.settings.buddybar_file_search_prefix.clone(),
        file_search_roots: runtime.settings.file_search_roots.paths().to_vec(),
        buddybar_kill_enabled: runtime.settings.buddybar_kill_enabled,
        buddybar_kill_prefix: runtime.settings.buddybar_kill_prefix.clone(),
        buddybar_ha_enabled: runtime.settings.buddybar_ha_enabled,
        buddybar_ha_prefix: runtime.settings.buddybar_ha_prefix.clone(),
        buddybar_ha_url_internal: runtime.settings.buddybar_ha_url_internal.clone(),
        buddybar_ha_url_external: runtime.settings.buddybar_ha_url_external.clone(),
        buddybar_ha_token_set: runtime.metadata.ha_token_set,
        buddybar_ha_keep_open: runtime.settings.buddybar_ha_keep_open,
        buddybar_ha_test_status: runtime.ha_test_status.clone(),
        buddybar_ha_test_error: runtime.ha_test_error,
        buddybar_scripts: scripts.map_or_else(Vec::new, |scripts| {
            scripts
                .into_iter()
                .map(|script| {
                    let language = match script.language {
                        ScriptLanguage::PowerShell => 1,
                        ScriptLanguage::JavaScript => 0,
                    };
                    (
                        script.name,
                        script.description,
                        language,
                        script.alias.unwrap_or_default(),
                    )
                })
                .collect()
        }),
        expansion_date_format: runtime.settings.expansion_date_format.clone(),
        expansion_time_format: runtime.settings.expansion_time_format.clone(),
        expansion_enabled: runtime.settings.expansion_enabled,
        expansions: expansions.map_or_else(Vec::new, |items| {
            items
                .into_iter()
                .map(|item| {
                    (
                        item.name,
                        item.content.lines().next().unwrap_or("").to_owned(),
                    )
                })
                .collect()
        }),
        expansion_editor_open: runtime.settings_expansion_draft.is_some(),
        expansion_editor_name: runtime
            .settings_expansion_draft
            .as_ref()
            .map_or("", |draft| draft.0.as_str())
            .into(),
        expansion_editor_content: runtime
            .settings_expansion_draft
            .as_ref()
            .map_or("", |draft| draft.1.as_str())
            .into(),
        expansion_delete_open: runtime.settings_expansion_delete_id.is_some(),
        script_editor_open: runtime.settings_script_draft.is_some(),
        script_editor_name: runtime
            .settings_script_draft
            .as_ref()
            .map_or("", |draft| draft.0.as_str())
            .into(),
        script_editor_description: runtime
            .settings_script_draft
            .as_ref()
            .map_or("", |draft| draft.1.as_str())
            .into(),
        script_editor_source: runtime
            .settings_script_draft
            .as_ref()
            .map_or("", |draft| draft.2.as_str())
            .into(),
        script_editor_language: runtime.settings_script_draft.as_ref().map_or(
            0,
            |draft| match draft.3 {
                ScriptLanguage::JavaScript => 0,
                ScriptLanguage::PowerShell => 1,
            },
        ),
        script_editor_alias: runtime
            .settings_script_draft
            .as_ref()
            .map_or("", |draft| draft.4.as_str())
            .into(),
        script_delete_open: runtime.settings_script_delete_id.is_some(),
        script_alias_editor_open: runtime.settings_script_alias_target.is_some(),
        script_alias_editor_name: runtime
            .settings_script_alias_target
            .as_ref()
            .map_or("", |target| target.1.as_str())
            .into(),
        script_alias_editor_value: runtime
            .settings_script_alias_target
            .as_ref()
            .map_or("", |target| target.2.as_str())
            .into(),
        script_alias_editor_error: runtime.settings_script_alias_error.clone(),
        shortcut_exclusions: runtime.settings.shortcut_exclusions().names().to_vec(),
        clipboard_exclusions: runtime.settings.clipboard_exclusions().names().to_vec(),
        shortcut_exclusion_draft: runtime.settings_shortcut_exclusion_draft.clone(),
        clipboard_exclusion_draft: runtime.settings_clipboard_exclusion_draft.clone(),
        shortcut_exclusion_error: runtime.settings_shortcut_exclusion_error.clone(),
        clipboard_exclusion_error: runtime.settings_clipboard_exclusion_error.clone(),
        recording,
        capture_tokens,
        feedback_action,
        feedback_text: runtime.settings_feedback.clone(),
        feedback_error: runtime.settings_feedback_error,
        limit_open,
        limit_title,
        limit_summary,
        limit_value,
        limit_removed,
        limit_freed,
        limit_warning,
        limit_confirm_label,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        data_dir: runtime.data_dir.clone(),
        transfer_status: runtime.settings_transfer_status.clone(),
        transfer_status_error: runtime.settings_transfer_status_error,
        tutorial_open: runtime.settings_tutorial_open,
        auto_update_check: runtime.settings.auto_update_check(),
        update_status: if runtime.update_checking {
            crate::lang::t("Controllo aggiornamenti in corso…").into()
        } else {
            match &runtime.update_result {
                Some(Ok(update::CheckResult::UpToDate)) => {
                    crate::lang::t("ShortcutBuddy è aggiornato.").into()
                }
                Some(Ok(update::CheckResult::Available(version))) => crate::lang::tf(
                    "È disponibile la versione {}.",
                    std::slice::from_ref(version),
                ),
                Some(Err(())) => {
                    crate::lang::t("Controllo aggiornamenti non riuscito. Riprova più tardi.")
                        .into()
                }
                None => String::new(),
            }
        },
        update_available: runtime
            .update_result
            .as_ref()
            .is_some_and(|result| matches!(result, Ok(update::CheckResult::Available(_)))),
        update_checking: runtime.update_checking,
    }
}

pub(super) fn finish_update_check(
    check_id: u64,
    result: Result<update::CheckResult, ()>,
    automatic: bool,
) {
    let (completed, notify) = with_runtime(|runtime| {
        if !update_check_is_current(runtime.update_checking, runtime.update_check_id, check_id) {
            return (false, None);
        }
        runtime.update_checking = false;
        let notify = if automatic {
            match &result {
                Ok(update::CheckResult::Available(version))
                    if runtime.update_notified_version.as_ref() != Some(version) =>
                {
                    runtime.update_notified_version = Some(version.clone());
                    Some(version.clone())
                }
                _ => None,
            }
        } else {
            None
        };
        runtime.update_result = Some(result);
        (true, notify)
    });
    if completed {
        UPDATE_TIMEOUT_TIMER.with(|timer| timer.borrow().stop());
    }
    refresh_settings_view();
    if let Some(version) = notify {
        show_update_notification(&version);
    }
}

pub(super) fn update_check_is_current(checking: bool, active_id: u64, result_id: u64) -> bool {
    checking && active_id == result_id
}

pub(super) fn start_update_check(automatic: bool) {
    let check_id = with_runtime(|runtime| {
        if runtime.update_checking {
            return None;
        }
        runtime.update_checking = true;
        runtime.update_check_id = runtime.update_check_id.wrapping_add(1);
        Some(runtime.update_check_id)
    });
    let Some(check_id) = check_id else {
        return;
    };
    refresh_settings_view();
    UPDATE_TIMEOUT_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(10),
            move || finish_update_check(check_id, Err(()), automatic),
        );
    });

    #[cfg(debug_assertions)]
    if with_runtime(|runtime| runtime.debug.is_some()) {
        finish_update_check(
            check_id,
            update::parse_latest_release(r#"{"tag_name":"v999.0.0"}"#, env!("CARGO_PKG_VERSION")),
            automatic,
        );
        return;
    }

    if std::thread::Builder::new()
        .name("shortcutbuddy-update-check".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(update::check_latest_release).unwrap_or(Err(()));
            let _ = slint::invoke_from_event_loop(move || {
                finish_update_check(check_id, result, automatic)
            });
        })
        .is_err()
    {
        finish_update_check(check_id, Err(()), automatic);
    }
}

pub(super) fn check_updates_timer() {
    if with_runtime(|runtime| runtime.settings.auto_update_check()) {
        start_update_check(true);
    } else {
        UPDATE_TIMER.with(|timer| timer.borrow().stop());
    }
}

pub(super) fn start_auto_update_timer() {
    UPDATE_TIMER.with(|timer| {
        timer.borrow_mut().start(
            slint::TimerMode::Repeated,
            update::CHECK_INTERVAL,
            check_updates_timer,
        );
    });
}

pub(super) fn clear_settings_feedback(runtime: &mut Runtime) {
    runtime.settings_feedback_action = None;
    runtime.settings_feedback.clear();
    runtime.settings_feedback_error = false;
}

pub(super) fn save_settings_candidate(
    runtime: &mut Runtime,
    candidate: Settings,
    key: &str,
    value: &str,
) -> bool {
    match runtime.history.set_preference(key, value) {
        Ok(()) => {
            runtime.settings = candidate;
            runtime.settings_error.clear();
            true
        }
        Err(_) => {
            runtime.settings_error = settings_save_error().into();
            false
        }
    }
}

pub(super) enum LimitStepOutcome {
    Unchanged,
    Pending,
    Applied { reload_cache: bool },
}

pub(super) fn step_settings_limit(kind: LimitKind, delta: i32) {
    let Ok(now) = crate::storage::unix_time_seconds() else {
        with_runtime(|runtime| runtime.settings_error = settings_save_error().into());
        return;
    };
    let outcome = with_runtime(|runtime| {
        let current = runtime.settings.limit_value(kind);
        let step = i64::from(Settings::limit_step(kind));
        let candidate = (i64::from(current) + i64::from(delta) * step).clamp(
            i64::from(Settings::limit_min(kind)),
            i64::from(Settings::limit_max(kind)),
        ) as u32;
        if candidate == current {
            return LimitStepOutcome::Unchanged;
        }
        let mut next = runtime.settings.clone();
        if !next.set_limit(kind, candidate) {
            return LimitStepOutcome::Unchanged;
        }
        if candidate < current {
            match runtime.history.limit_impact(kind, candidate, now) {
                Ok(impact) if impact.removed_count > 0 || impact.pinned_exceeded => {
                    runtime.settings_pending_limit = Some(PendingLimit {
                        kind,
                        value: candidate,
                        impact,
                    });
                    runtime.settings_error.clear();
                    return LimitStepOutcome::Pending;
                }
                Ok(_) => {}
                Err(_) => {
                    runtime.settings_error = settings_save_error().into();
                    return LimitStepOutcome::Unchanged;
                }
            }
        }
        match runtime.history.apply_clipboard_limit(
            kind,
            candidate,
            limit_preference_key(kind),
            now,
        ) {
            Ok(_) => {
                runtime.settings = next;
                runtime
                    .history
                    .set_rules(runtime.settings.clipboard_rules());
                runtime.settings_error.clear();
                runtime.settings_pending_limit = None;
                LimitStepOutcome::Applied {
                    reload_cache: runtime.cache_loaded || runtime.cache_loading,
                }
            }
            Err(_) => {
                runtime.settings_error = settings_save_error().into();
                LimitStepOutcome::Unchanged
            }
        }
    });
    if let LimitStepOutcome::Applied { reload_cache } = outcome {
        if reload_cache {
            with_runtime(mark_history_cache_stale);
        }
        if with_runtime(|runtime| runtime.history_visible) {
            update_history_view();
        }
    }
}

pub(super) fn confirm_settings_limit() {
    let Ok(now) = crate::storage::unix_time_seconds() else {
        with_runtime(|runtime| runtime.settings_error = settings_save_error().into());
        return;
    };
    let pending = with_runtime(|runtime| runtime.settings_pending_limit.take());
    let Some(pending) = pending else {
        return;
    };
    let applied = with_runtime(|runtime| {
        let mut next = runtime.settings.clone();
        if !next.set_limit(pending.kind, pending.value) {
            runtime.settings_error = settings_save_error().into();
            return false;
        }
        match runtime.history.apply_clipboard_limit(
            pending.kind,
            pending.value,
            limit_preference_key(pending.kind),
            now,
        ) {
            Ok(_) => {
                runtime.settings = next;
                runtime
                    .history
                    .set_rules(runtime.settings.clipboard_rules());
                runtime.settings_error.clear();
                true
            }
            Err(_) => {
                runtime.settings_error = settings_save_error().into();
                false
            }
        }
    });
    if applied {
        if with_runtime(|runtime| runtime.cache_loaded || runtime.cache_loading) {
            with_runtime(mark_history_cache_stale);
        }
        if with_runtime(|runtime| runtime.history_visible) {
            update_history_view();
        }
    }
}

pub(super) fn start_or_cancel_settings_recording(action: Option<HotkeyAction>) {
    with_runtime(|runtime| {
        if runtime.settings_recording.is_some() && runtime.settings_recording == action {
            runtime.settings_recording = None;
            runtime.settings_capture = None;
            clear_settings_feedback(runtime);
        } else if let Some(action) = action {
            runtime.settings_recording = Some(action);
            runtime.settings_capture = Some(ShortcutCapture::default());
            runtime.settings_feedback_action = Some(action);
            runtime.settings_feedback =
                crate::lang::t("Premi Ctrl, Alt o Shift più un tasto. Esc annulla.").into();
            runtime.settings_feedback_error = false;
            runtime.settings_error.clear();
            runtime.capture_toggle = HotkeyState::default();
            runtime.history_hotkey = HotkeyState::default();
            runtime.pause_hotkey = HotkeyState::default();
        }
    });
}

pub(super) fn handle_settings_capture_key(action_index: i32, token: &str, down: bool) {
    let Some(action) = HotkeyAction::from_index(action_index) else {
        return;
    };
    let updated = with_runtime(|runtime| {
        if runtime.settings_recording != Some(action) {
            return false;
        }
        let Some(mut capture) = runtime.settings_capture.take() else {
            return false;
        };
        match update_shortcut_capture(&mut capture, token, down) {
            ShortcutCaptureUpdate::Cancel => {
                runtime.settings_recording = None;
                runtime.settings_capture = None;
                clear_settings_feedback(runtime);
                false
            }
            ShortcutCaptureUpdate::Unsupported => {
                runtime.settings_capture = Some(capture);
                runtime.settings_feedback_action = Some(action);
                runtime.settings_feedback =
                    crate::lang::t("Tasto non supportato; premi Esc per annullare.").into();
                runtime.settings_feedback_error = true;
                false
            }
            ShortcutCaptureUpdate::Continue => {
                runtime.settings_capture = Some(capture);
                false
            }
            ShortcutCaptureUpdate::Complete(tokens) => {
                let mut candidate = runtime.settings.clone();
                match candidate.set_hotkey(action, &tokens) {
                    Ok(()) => {
                        let value = candidate.hotkey_json(action);
                        if save_settings_candidate(
                            runtime,
                            candidate,
                            action.preference_key(),
                            &value,
                        ) {
                            runtime.settings_recording = None;
                            runtime.settings_capture = None;
                            runtime.settings_feedback_action = Some(action);
                            runtime.settings_feedback = crate::lang::t(
                                "Combinazione aggiornata. La vecchia non è più attiva.",
                            )
                            .into();
                            runtime.settings_feedback_error = false;
                            runtime.capture_toggle = HotkeyState::default();
                            runtime.history_hotkey = HotkeyState::default();
                            runtime.pause_hotkey = HotkeyState::default();
                            true
                        } else {
                            runtime.settings_recording = None;
                            runtime.settings_capture = None;
                            clear_settings_feedback(runtime);
                            false
                        }
                    }
                    Err(error) => {
                        runtime.settings_capture = Some(ShortcutCapture::default());
                        runtime.settings_feedback_action = Some(action);
                        runtime.settings_feedback = settings_hotkey_error_message(error);
                        runtime.settings_feedback_error = true;
                        false
                    }
                }
            }
        }
    });
    if updated {
        update_tray();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SettingsExclusionKind {
    Shortcut,
    Clipboard,
}

impl SettingsExclusionKind {
    pub(super) fn picker_destination(self) -> &'static str {
        match self {
            Self::Shortcut => crate::lang::t("Scorciatoie escluse"),
            Self::Clipboard => crate::lang::t("Esclusi da Buddyclip"),
        }
    }

    pub(super) fn preference_key(self) -> &'static str {
        match self {
            Self::Shortcut => settings::SHORTCUT_EXCLUSIONS_KEY,
            Self::Clipboard => settings::CLIPBOARD_EXCLUSIONS_KEY,
        }
    }

    pub(super) fn draft_mut(self, runtime: &mut Runtime) -> &mut String {
        match self {
            Self::Shortcut => &mut runtime.settings_shortcut_exclusion_draft,
            Self::Clipboard => &mut runtime.settings_clipboard_exclusion_draft,
        }
    }

    pub(super) fn error_mut(self, runtime: &mut Runtime) -> &mut String {
        match self {
            Self::Shortcut => &mut runtime.settings_shortcut_exclusion_error,
            Self::Clipboard => &mut runtime.settings_clipboard_exclusion_error,
        }
    }
}

pub(super) fn settings_exclusion_error_message(error: settings::ExclusionError) -> &'static str {
    match error {
        settings::ExclusionError::Empty => {
            crate::lang::t("Inserisci il nome di un eseguibile, per esempio app.exe.")
        }
        settings::ExclusionError::Path => {
            crate::lang::t("Inserisci solo il nome del file, senza percorso.")
        }
        settings::ExclusionError::Extension => crate::lang::t("Il nome deve terminare con .exe."),
        settings::ExclusionError::TooLong => {
            crate::lang::t("Il nome dell’eseguibile è troppo lungo.")
        }
        settings::ExclusionError::Invalid => crate::lang::t("Nome eseguibile non valido."),
        settings::ExclusionError::Duplicate => {
            crate::lang::t("Applicazione già presente nell’elenco.")
        }
    }
}

pub(super) fn save_exclusion_list(
    runtime: &mut Runtime,
    kind: SettingsExclusionKind,
    candidate: Settings,
    json: &str,
) {
    match runtime.history.set_preference(kind.preference_key(), json) {
        Ok(()) => {
            runtime.settings = candidate;
            runtime.settings_error.clear();
            kind.draft_mut(runtime).clear();
            kind.error_mut(runtime).clear();
        }
        Err(_) => {
            *kind.error_mut(runtime) = settings_save_error().into();
        }
    }
}

pub(super) fn add_settings_exclusion(kind: SettingsExclusionKind, value: &str) {
    with_runtime(|runtime| {
        let mut candidate = runtime.settings.clone();
        let serialized = match kind {
            SettingsExclusionKind::Shortcut => {
                match candidate.shortcut_exclusions_mut().add(value) {
                    Ok(()) => Ok(candidate.shortcut_exclusions().to_json()),
                    Err(error) => Err(error),
                }
            }
            SettingsExclusionKind::Clipboard => {
                match candidate.clipboard_exclusions_mut().add(value) {
                    Ok(()) => Ok(candidate.clipboard_exclusions().to_json()),
                    Err(error) => Err(error),
                }
            }
        };
        match serialized {
            Ok(json) => save_exclusion_list(runtime, kind, candidate, &json),
            Err(error) => {
                *kind.draft_mut(runtime) = value.to_owned();
                *kind.error_mut(runtime) = settings_exclusion_error_message(error).into();
            }
        }
    });
}

pub(super) fn remove_settings_exclusion(kind: SettingsExclusionKind, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    with_runtime(|runtime| {
        let mut candidate = runtime.settings.clone();
        let removed = match kind {
            SettingsExclusionKind::Shortcut => candidate.shortcut_exclusions_mut().remove(index),
            SettingsExclusionKind::Clipboard => candidate.clipboard_exclusions_mut().remove(index),
        };
        if !removed {
            return;
        }
        let json = match kind {
            SettingsExclusionKind::Shortcut => candidate.shortcut_exclusions().to_json(),
            SettingsExclusionKind::Clipboard => candidate.clipboard_exclusions().to_json(),
        };
        save_exclusion_list(runtime, kind, candidate, &json);
    });
}

pub(super) fn choose_settings_exclusion_file(kind: SettingsExclusionKind) {
    let Some(path) = pick_file_dialog(
        crate::lang::t("Scegli eseguibile"),
        crate::lang::t("Eseguibili Windows\0*.exe\0Tutti i file\0*.*\0\0"),
    ) else {
        return;
    };
    let Some(name) = path
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
    else {
        return;
    };
    with_runtime(|runtime| *kind.draft_mut(runtime) = name.clone());
    add_settings_exclusion(kind, &name);
}

pub(super) fn set_settings_exclusion_draft(kind: SettingsExclusionKind, value: &str) {
    with_runtime(|runtime| {
        *kind.draft_mut(runtime) = value.to_owned();
        kind.error_mut(runtime).clear();
    });
}

pub(super) fn cleanup_settings_picker() {
    PICKER_HOOK.with(|slot| {
        if let Some(hook) = slot.borrow_mut().take() {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
    });
    PICKER_LEFT_DOWN.set(false);
    PICKER_RIGHT_DOWN.set(false);
    ui::hide_picker_prompt();
}

pub(super) fn place_picker_prompt() {
    let Some(raw) = ui::picker_prompt_hwnd() else {
        return;
    };
    let hwnd = HWND(raw as *mut _);
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_ex = (ex & !(WS_EX_APPWINDOW.0 as isize))
            | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0) as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if !monitor.0.is_null() && GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
            }
        };
        let mut rect = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect);
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        let x = work.left + (work.right - work.left - width) / 2;
        let y = work.top + 24;
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
    }
}

pub(super) fn restore_settings_after_picker() {
    if ui::is_headless() {
        return;
    }
    if let Some(hwnd) = ui::settings_hwnd() {
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_RESTORE);
        }
    }
    focus_settings_window();
}

pub(super) fn start_settings_window_picker(kind: SettingsExclusionKind) {
    if with_runtime(|runtime| runtime.settings_picker.is_some()) {
        return;
    }
    with_runtime(|runtime| {
        runtime.settings_picker = Some(kind);
        runtime.settings_error.clear();
        kind.error_mut(runtime).clear();
    });
    if ui::is_headless() {
        return;
    }
    let Ok(hook) = (unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(picker_mouse_hook), None, 0) })
    else {
        with_runtime(|runtime| {
            runtime.settings_picker = None;
            runtime.settings_error =
                crate::lang::t("Impossibile avviare la selezione della finestra.").into();
        });
        return;
    };
    PICKER_HOOK.with(|slot| *slot.borrow_mut() = Some(hook));
    PICKER_LEFT_DOWN.set(false);
    PICKER_RIGHT_DOWN.set(false);
    if let Some(hwnd) = ui::settings_hwnd() {
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_MINIMIZE);
        }
    }
    if !ui::show_picker_prompt(kind.picker_destination()) {
        cleanup_settings_picker();
        restore_settings_after_picker();
        with_runtime(|runtime| {
            runtime.settings_picker = None;
            runtime.settings_error =
                crate::lang::t("Impossibile mostrare l’avviso di selezione.").into();
        });
        return;
    }
    place_picker_prompt();
}

pub(super) fn stop_settings_window_picker(cancel: bool, window: Option<WindowId>) -> bool {
    let Some(kind) = with_runtime(|runtime| runtime.settings_picker.take()) else {
        return false;
    };
    cleanup_settings_picker();
    restore_settings_after_picker();
    if !cancel {
        let name = window.and_then(executable_basename_for_window);
        if let Some(name) = name {
            add_settings_exclusion(kind, &name);
        } else {
            with_runtime(|runtime| {
                *kind.error_mut(runtime) =
                    crate::lang::t("Impossibile rilevare l’eseguibile della finestra selezionata.")
                        .into();
            });
        }
    }
    true
}

// shortcut: UWP windows resolve to ApplicationFrameHost.exe and elevated processes may refuse queries; manual and file-dialog entry remain.
pub(super) fn executable_basename_for_window(id: WindowId) -> Option<String> {
    let path = app_window_executable(id)?;
    let name = path.rsplit(['\\', '/']).next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

pub(super) fn pickable_window_at_point(point: POINT) -> Option<WindowId> {
    let hit = unsafe { WindowFromPoint(point) };
    if hit.0.is_null() {
        return None;
    }
    let root = unsafe { GetAncestor(hit, GA_ROOT) };
    let target = if root.0.is_null() { hit } else { root };
    if window_belongs_to_current_process(target) {
        return None;
    }
    let mut class = [0u16; 128];
    let length = unsafe { GetClassNameW(target, &mut class) } as usize;
    let class = String::from_utf16_lossy(&class[..length.min(class.len())]);
    if matches!(
        class.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "ForegroundStaging"
    ) {
        return None;
    }
    window_id(target)
}

pub(super) fn post_picker_message(cancel: bool, point: (i32, i32)) {
    let packed = ((point.0 as u32 & 0xffff) | ((point.1 as u32 & 0xffff) << 16)) as usize as isize;
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow().as_ref() {
            let _ = unsafe {
                PostMessageW(
                    Some(tray.hwnd),
                    PICKER_CALLBACK,
                    WPARAM(usize::from(cancel)),
                    LPARAM(packed),
                )
            };
        }
    });
}

pub(super) fn complete_settings_picker_from_hook(point: POINT) {
    let Some(target) = pickable_window_at_point(point) else {
        return;
    };
    if stop_settings_window_picker(false, Some(target)) {
        finish_settings_action();
    }
}

pub(super) fn cancel_settings_picker_from_hook() {
    if stop_settings_window_picker(true, None) {
        finish_settings_action();
    }
}

pub(super) fn handle_settings_action(action: i32, index: i32, first: &str, second: &str) {
    match action {
        0 => {
            let tab = index;
            if !(0..=6).contains(&tab) {
                return;
            }
            with_runtime(|runtime| {
                runtime.settings_tab = tab;
                runtime.settings_error.clear();
                runtime.settings_pending_limit = None;
                if tab != 2 {
                    runtime.settings_recording = None;
                    runtime.settings_capture = None;
                    clear_settings_feedback(runtime);
                }
            });
        }
        1 => {
            if index >= 0 {
                with_runtime(|runtime| {
                    let mut candidate = runtime.settings.clone();
                    if candidate.set_hold_delay_ms(index as u32) {
                        let value = candidate.hold_delay_ms().to_string();
                        save_settings_candidate(
                            runtime,
                            candidate,
                            settings::HOLD_DELAY_KEY,
                            &value,
                        );
                    }
                });
            }
        }
        2 => {
            if index >= 0 {
                with_runtime(|runtime| {
                    let mut candidate = runtime.settings.clone();
                    if candidate.set_overlay_scale_percent(index as u32) {
                        let value = candidate.overlay_scale_percent().to_string();
                        save_settings_candidate(
                            runtime,
                            candidate,
                            settings::OVERLAY_SCALE_KEY,
                            &value,
                        );
                    }
                });
            }
        }
        3 => {
            if !toggle_capture() {
                with_runtime(|runtime| {
                    runtime.settings_error = settings_save_error().into();
                });
            }
        }
        4 => step_settings_limit(LimitKind::RetentionDays, index),
        5 => step_settings_limit(LimitKind::MaxEntries, index),
        6 => step_settings_limit(LimitKind::MaxHistoryMib, index),
        7 => start_or_cancel_settings_recording(HotkeyAction::from_index(index)),
        8 => handle_settings_capture_key(index, first, second == "down"),
        9 => confirm_settings_limit(),
        10 => {
            with_runtime(|runtime| {
                runtime.settings_pending_limit = None;
            });
        }
        11 => {
            let directory = with_runtime(|runtime| runtime.data_dir.clone());
            if app_open_uri(&directory).is_err() {
                with_runtime(|runtime| {
                    runtime.settings_error =
                        crate::lang::t("Impossibile aprire la cartella dati.").into();
                });
            }
        }
        12 => {
            close_settings();
            return;
        }
        13 => set_settings_exclusion_draft(SettingsExclusionKind::Shortcut, first),
        14 => {
            set_settings_exclusion_draft(SettingsExclusionKind::Shortcut, first);
            add_settings_exclusion(SettingsExclusionKind::Shortcut, first);
        }
        15 => choose_settings_exclusion_file(SettingsExclusionKind::Shortcut),
        16 => remove_settings_exclusion(SettingsExclusionKind::Shortcut, index),
        17 => set_settings_exclusion_draft(SettingsExclusionKind::Clipboard, first),
        18 => {
            set_settings_exclusion_draft(SettingsExclusionKind::Clipboard, first);
            add_settings_exclusion(SettingsExclusionKind::Clipboard, first);
        }
        19 => choose_settings_exclusion_file(SettingsExclusionKind::Clipboard),
        20 => remove_settings_exclusion(SettingsExclusionKind::Clipboard, index),
        21 => open_settings_link("https://github.com/arturoiafrate/ShortcutBuddy_R"),
        22 => open_settings_link("https://www.linkedin.com/in/arturoiafrate"),
        23 => {
            let Some(mode) = AnimationMode::from_index(index) else {
                return;
            };
            let updated = with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.animations() == mode {
                    return false;
                }
                candidate.set_animations(mode);
                save_settings_candidate(runtime, candidate, settings::ANIMATIONS_KEY, mode.as_str())
            });
            if updated {
                ui::refresh_motion_preferences();
            }
        }
        24 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.set_capture_images(!candidate.capture_images());
                let value = candidate.capture_images().to_string();
                save_settings_candidate(runtime, candidate, settings::CAPTURE_IMAGES_KEY, &value);
            });
        }
        25 => start_settings_window_picker(SettingsExclusionKind::Shortcut),
        26 => start_settings_window_picker(SettingsExclusionKind::Clipboard),
        27 => {
            let Ok(target) = usize::try_from(index) else {
                return;
            };
            stop_settings_window_picker(false, Some(WindowId(target as isize)));
        }
        28 => {
            stop_settings_window_picker(true, None);
        }
        29 => export_snippet_transfer(SnippetExport::Backup),
        30 => import_snippet_backup(),
        31 => export_snippet_transfer(SnippetExport::Zip),
        79 => export_full_backup(),
        80 => import_full_backup(),
        81 => show_tutorial(),
        82 => close_tutorial(),
        32 => {
            let Some(mode) = LanguageMode::from_index(index) else {
                return;
            };
            let updated = with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.language() == mode {
                    return false;
                }
                candidate.set_language(mode);
                save_settings_candidate(runtime, candidate, settings::LANGUAGE_KEY, mode.as_str())
            });
            if updated {
                let language = mode.resolve(system_ui_is_english());
                crate::lang::set(language);
                let _ =
                    slint::select_bundled_translation(if language == crate::lang::Lang::English {
                        "en"
                    } else {
                        ""
                    });
            }
        }
        33 => {
            let enabled = with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.auto_update_check();
                candidate.set_auto_update_check(enabled);
                let value = enabled.to_string();
                save_settings_candidate(runtime, candidate, settings::AUTO_UPDATE_CHECK_KEY, &value)
                    .then_some(enabled)
            });
            if let Some(enabled) = enabled {
                if enabled {
                    start_auto_update_timer();
                    start_update_check(true);
                } else {
                    UPDATE_TIMER.with(|timer| timer.borrow().stop());
                }
            }
        }
        34 => start_update_check(false),
        35 => open_settings_link(update::RELEASES_URL),
        36 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.buddybar_enabled();
                candidate.set_buddybar_enabled(enabled);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_ENABLED_KEY,
                    &enabled.to_string(),
                );
            });
        }
        37 => {
            let Some(mode) = settings::BuddybarMode::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.set_buddybar_mode(mode);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_MODE_KEY,
                    mode.as_str(),
                );
            });
        }
        38 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.buddybar_search_content();
                candidate.set_buddybar_search_content(enabled);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SEARCH_CONTENT_KEY,
                    &enabled.to_string(),
                );
            });
        }
        39 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.buddybar_search_apps();
                candidate.set_buddybar_search_apps(enabled);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SEARCH_APPS_KEY,
                    &enabled.to_string(),
                );
            });
        }
        40 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                let enabled = !candidate.buddybar_close_after_execution();
                candidate.set_buddybar_close_after_execution(enabled);
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_CLOSE_AFTER_EXECUTION_KEY,
                    &enabled.to_string(),
                );
            });
        }
        41 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_shell_enabled = !candidate.buddybar_shell_enabled;
                let value = candidate.buddybar_shell_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SHELL_ENABLED_KEY,
                    &value,
                );
            });
        }
        42 => {
            let Some(terminal) = ShellTerminal::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_shell_terminal = terminal;
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SHELL_TERMINAL_KEY,
                    terminal.as_str(),
                );
            });
        }
        43 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_scripts_enabled = !candidate.buddybar_scripts_enabled;
                let value = candidate.buddybar_scripts_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_SCRIPTS_ENABLED_KEY,
                    &value,
                );
            });
        }
        63 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_ai_enabled = !candidate.buddybar_ai_enabled;
                let value = candidate.buddybar_ai_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_AI_ENABLED_KEY,
                    &value,
                );
            });
        }
        64 => {
            let Some(provider) = crate::ai::AiProvider::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.buddybar_ai_provider == provider {
                    return;
                }
                candidate.buddybar_ai_provider = provider;
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::AI_PROVIDER_KEY,
                    provider.as_str(),
                );
            });
        }
        65 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_web_search_enabled = !candidate.buddybar_web_search_enabled;
                let value = candidate.buddybar_web_search_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_WEB_SEARCH_ENABLED_KEY,
                    &value,
                );
            });
        }
        66 => {
            let Some(engine) = crate::search::SearchEngine::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.buddybar_web_search_engine == engine {
                    return;
                }
                candidate.buddybar_web_search_engine = engine;
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_WEB_SEARCH_ENGINE_KEY,
                    engine.as_str(),
                );
            });
        }
        44 => with_runtime(|runtime| {
            runtime.settings_script_edit_id = None;
            runtime.settings_script_draft = Some((
                String::new(),
                String::new(),
                "export async function main(args) {\n  console.log(args);\n  return 0;\n}".into(),
                ScriptLanguage::JavaScript,
                String::new(),
            ));
        }),
        45 => with_runtime(|runtime| {
            if let Ok(index) = usize::try_from(index)
                && let Some(script) = runtime
                    .metadata
                    .scripts
                    .as_deref()
                    .and_then(|scripts| scripts.get(index))
            {
                runtime.settings_script_edit_id = Some(script.id);
                runtime.settings_script_draft = Some((
                    script.name.clone(),
                    script.description.clone(),
                    script.source.clone(),
                    script.language,
                    script.alias.clone().unwrap_or_default(),
                ));
            }
        }),
        46 => with_runtime(|runtime| {
            runtime.settings_script_draft = None;
            runtime.settings_script_edit_id = None;
        }),
        47 => with_runtime(|runtime| {
            if let Ok(index) = usize::try_from(index)
                && let Some(script) = runtime
                    .metadata
                    .scripts
                    .as_deref()
                    .and_then(|scripts| scripts.get(index))
            {
                runtime.settings_script_delete_id = Some(script.id);
            }
        }),
        48 => with_runtime(|runtime| {
            if let Some(id) = runtime.settings_script_delete_id {
                match runtime.history.delete_buddybar_script(id) {
                    Ok(true) => {
                        runtime.settings_script_delete_id = None;
                        refresh_metadata(runtime);
                    }
                    Ok(false) => runtime.settings_script_delete_id = None,
                    Err(_) => runtime.settings_error = settings_save_error().into(),
                }
            }
        }),
        49 => with_runtime(|runtime| runtime.settings_script_delete_id = None),
        71 => with_runtime(|runtime| {
            runtime.settings_script_alias_error.clear();
            if let Ok(index) = usize::try_from(index)
                && let Some(script) = runtime
                    .metadata
                    .scripts
                    .as_deref()
                    .and_then(|scripts| scripts.get(index))
            {
                runtime.settings_script_alias_target = Some((
                    script.id,
                    script.name.clone(),
                    script.alias.clone().unwrap_or_default(),
                ));
            }
        }),
        72 => {
            let _ = apply_script_alias(first);
        }
        73 => with_runtime(|runtime| {
            runtime.settings_script_alias_target = None;
            runtime.settings_script_alias_error.clear();
        }),
        60 => {
            let refresh = with_runtime(|runtime| {
                if let Ok(index) = usize::try_from(index)
                    && let Some(script_id) = runtime
                        .metadata
                        .scripts
                        .as_deref()
                        .and_then(|scripts| scripts.get(index))
                        .map(|script| script.id)
                {
                    match runtime.history.revoke_script_apis(script_id) {
                        Ok(true) => {
                            refresh_metadata(runtime);
                            if runtime.buddybar_running_script_id == Some(script_id) {
                                cancel_inline_shell(runtime);
                            }
                            if runtime
                                .buddybar_pending_script
                                .as_ref()
                                .is_some_and(|pending| pending.id == script_id)
                            {
                                runtime.buddybar_pending_script = None;
                            }
                            return runtime.buddybar_visible;
                        }
                        Ok(false) => {}
                        Err(_) => runtime.settings_error = settings_save_error().into(),
                    }
                }
                false
            });
            if refresh {
                refresh_buddybar_view();
            }
        }
        61 => open_script_examples(),
        62 => {
            let Some(mode) = settings::ThemeMode::from_index(index) else {
                return;
            };
            let updated = with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.theme() == mode {
                    return false;
                }
                candidate.set_theme(mode);
                save_settings_candidate(runtime, candidate, settings::THEME_KEY, mode.as_str())
            });
            if updated {
                refresh_theme_from_runtime();
            }
        }
        78 => {
            let Some(accent) = settings::AccentColor::from_index(index) else {
                return;
            };
            let updated = with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.accent() == accent {
                    return false;
                }
                candidate.set_accent(accent);
                save_settings_candidate(runtime, candidate, settings::ACCENT_KEY, accent.as_str())
            });
            if updated {
                refresh_theme_from_runtime();
            }
        }
        50 | 51 => {
            let (key, value) = if action == 50 {
                (
                    settings::EXPANSION_DATE_FORMAT_KEY,
                    ["short", "iso", "long"].get(index as usize),
                )
            } else {
                (
                    settings::EXPANSION_TIME_FORMAT_KEY,
                    ["24", "12"].get(index as usize),
                )
            };
            if let Some(value) = value {
                with_runtime(|runtime| {
                    let mut candidate = runtime.settings.clone();
                    if action == 50 {
                        candidate.expansion_date_format = (*value).into();
                    } else {
                        candidate.expansion_time_format = (*value).into();
                    }
                    save_settings_candidate(runtime, candidate, key, value);
                });
            }
        }
        52 => with_runtime(|runtime| {
            runtime.settings_expansion_edit_id = None;
            runtime.settings_expansion_draft = Some((String::new(), String::new()));
        }),
        53 | 55 => with_runtime(|runtime| {
            if let Ok(index) = usize::try_from(index)
                && let Some(item) = runtime
                    .metadata
                    .expansions
                    .as_deref()
                    .and_then(|items| items.get(index))
            {
                if action == 53 {
                    runtime.settings_expansion_edit_id = Some(item.id);
                    runtime.settings_expansion_draft =
                        Some((item.name.clone(), item.content.clone()));
                } else {
                    runtime.settings_expansion_delete_id = Some(item.id);
                }
            }
        }),
        54 => with_runtime(|runtime| {
            runtime.settings_expansion_draft = None;
            runtime.settings_expansion_edit_id = None;
        }),
        56 => with_runtime(|runtime| {
            if let Some(id) = runtime.settings_expansion_delete_id {
                match runtime.history.delete_text_expansion(id) {
                    Ok(true) => {
                        runtime.settings_expansion_delete_id = None;
                        refresh_metadata(runtime);
                    }
                    Ok(false) => runtime.settings_expansion_delete_id = None,
                    Err(_) => runtime.settings_error = settings_save_error().into(),
                }
            }
        }),
        57 => with_runtime(|runtime| runtime.settings_expansion_delete_id = None),
        67 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_file_search_enabled = !candidate.buddybar_file_search_enabled;
                let value = candidate.buddybar_file_search_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_FILE_SEARCH_ENABLED_KEY,
                    &value,
                );
            });
        }
        68 => {
            let Some(backend) = crate::fs_search::SearchBackend::from_index(index) else {
                return;
            };
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                if candidate.buddybar_file_search_backend == backend {
                    return;
                }
                candidate.buddybar_file_search_backend = backend;
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_FILE_SEARCH_BACKEND_KEY,
                    backend.as_str(),
                );
            });
        }
        69 => choose_file_search_root(),
        70 => remove_file_search_root(index),
        74 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_ha_enabled = !candidate.buddybar_ha_enabled;
                let value = candidate.buddybar_ha_enabled.to_string();
                if save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_HA_ENABLED_KEY,
                    &value,
                ) {
                    reset_ha_fetch_state(runtime);
                }
            });
        }
        75 => start_ha_test_connection(),
        76 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_ha_keep_open = !candidate.buddybar_ha_keep_open;
                let value = candidate.buddybar_ha_keep_open.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_HA_KEEP_OPEN_KEY,
                    &value,
                );
            });
        }
        77 => {
            with_runtime(|runtime| {
                let mut candidate = runtime.settings.clone();
                candidate.buddybar_kill_enabled = !candidate.buddybar_kill_enabled;
                let value = candidate.buddybar_kill_enabled.to_string();
                save_settings_candidate(
                    runtime,
                    candidate,
                    settings::BUDDYBAR_KILL_ENABLED_KEY,
                    &value,
                );
            });
        }
        58 => with_runtime(|runtime| {
            let mut candidate = runtime.settings.clone();
            candidate.expansion_enabled = !candidate.expansion_enabled;
            let value = candidate.expansion_enabled.to_string();
            save_settings_candidate(runtime, candidate, settings::EXPANSION_ENABLED_KEY, &value);
        }),
        _ => {}
    }
    if matches!(action, 41..=43 | 58 | 63..=70 | 74 | 77) {
        refresh_buddybar_after_shell_setting();
    }
    if !with_runtime(|runtime| runtime.settings_picker.is_some()) {
        finish_settings_action();
    }
}

pub(super) fn save_prefix_slot(
    slot: settings::PrefixSlot,
    prefix: &str,
    refresh_buddybar: bool,
) -> Result<(), &'static str> {
    if prefix.starts_with(':') {
        return Err(crate::lang::t(
            "Il prefisso : è riservato alle espansioni di testo.",
        ));
    }
    let changed = with_runtime(|runtime| {
        if runtime.settings.prefix(slot) == prefix {
            return Ok(false);
        }
        let aliases = runtime
            .history
            .buddybar_script_aliases()
            .map_err(|_| settings_save_error())?;
        if aliases
            .iter()
            .any(|(_, alias)| alias.eq_ignore_ascii_case(prefix))
        {
            return Err(crate::lang::t("Questo prefisso è già in uso."));
        }
        let mut candidate = runtime.settings.clone();
        candidate.set_prefix(slot, prefix).map_err(|error| {
            crate::lang::t(match error {
                ShellPrefixError::Invalid => "Inserisci un prefisso senza spazi.",
                ShellPrefixError::Duplicate => "Questo prefisso è già in uso.",
            })
        })?;
        if save_settings_candidate(runtime, candidate, slot.preference_key(), prefix) {
            Ok(true)
        } else {
            runtime.settings_error.clear();
            Err(settings_save_error())
        }
    })?;
    if changed {
        refresh_settings_view();
        if refresh_buddybar {
            refresh_buddybar_after_shell_setting();
        }
    }
    Ok(())
}

pub(super) fn save_shell_prefix(index: i32, prefix: &str) -> Result<(), &'static str> {
    let route = ShellRoute::from_index(index).ok_or("Unknown Shell prefix")?;
    let slot = match route {
        ShellRoute::Inline => settings::PrefixSlot::ShellInline,
        ShellRoute::Terminal => settings::PrefixSlot::ShellTerminal,
    };
    save_prefix_slot(slot, prefix, true)
}

pub(super) fn save_script_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::Script, prefix, false)
}

pub(super) fn save_ai_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::Ai, prefix, true)
}

pub(super) fn save_search_prefix(index: i32, prefix: &str) -> Result<(), &'static str> {
    let slot = match index {
        0 => settings::PrefixSlot::Search,
        1 => settings::PrefixSlot::SearchQuick,
        _ => return Err("Unknown search prefix"),
    };
    save_prefix_slot(slot, prefix, true)
}

pub(super) fn save_file_search_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::FileSearch, prefix, true)
}

pub(super) fn save_kill_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::Kill, prefix, true)
}

pub(super) fn choose_file_search_root() {
    let Some(path) = pick_settings_folder(crate::lang::t("Scegli cartella da cercare")) else {
        return;
    };
    add_file_search_root(&path.to_string_lossy());
}

pub(super) fn add_file_search_root(path: &str) {
    with_runtime(|runtime| {
        let mut candidate = runtime.settings.clone();
        match candidate.file_search_roots.add(path) {
            Ok(()) => {
                let json = candidate.file_search_roots.to_json();
                save_settings_candidate(runtime, candidate, settings::FILE_SEARCH_ROOTS_KEY, &json);
            }
            Err(settings::RootError::Missing) => {
                runtime.settings_error =
                    crate::lang::t("La cartella selezionata non esiste più.").into();
            }
            Err(settings::RootError::Duplicate) => {
                runtime.settings_error =
                    crate::lang::t("Questa cartella è già nell’elenco o è contenuta in un’altra.")
                        .into();
            }
            Err(settings::RootError::Invalid) => {
                runtime.settings_error = crate::lang::t("Cartella non valida.").into();
            }
        }
    });
}

pub(super) fn remove_file_search_root(index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    with_runtime(|runtime| {
        let mut candidate = runtime.settings.clone();
        if !candidate.file_search_roots.remove(index) {
            return;
        }
        let json = candidate.file_search_roots.to_json();
        save_settings_candidate(runtime, candidate, settings::FILE_SEARCH_ROOTS_KEY, &json);
    });
}

pub(super) fn save_ai_model(model: &str) -> Result<(), &'static str> {
    let model = model.trim();
    if !settings::valid_ai_model(model) {
        return Err(crate::lang::t("Inserisci un modello valido senza spazi."));
    }
    let changed = with_runtime(|runtime| {
        if active_ai_model(&runtime.settings) == model {
            return Ok(false);
        }
        let mut candidate = runtime.settings.clone();
        let preference = match candidate.buddybar_ai_provider {
            crate::ai::AiProvider::OpenAi => {
                candidate.buddybar_ai_model = model.to_owned();
                settings::BUDDYBAR_AI_MODEL_KEY
            }
            crate::ai::AiProvider::OpenCodeGo => {
                candidate.ai_opencode_model = model.to_owned();
                settings::AI_OPENCODE_MODEL_KEY
            }
            crate::ai::AiProvider::Claude => {
                candidate.ai_claude_model = model.to_owned();
                settings::AI_CLAUDE_MODEL_KEY
            }
            crate::ai::AiProvider::Gemini => {
                candidate.ai_gemini_model = model.to_owned();
                settings::AI_GEMINI_MODEL_KEY
            }
        };
        if save_settings_candidate(runtime, candidate, preference, model) {
            Ok(true)
        } else {
            Err(settings_save_error())
        }
    })?;
    if changed {
        refresh_settings_view();
    }
    Ok(())
}

pub(super) fn save_ai_key(key: &str) -> Result<(), &'static str> {
    let key = key.trim();
    if key.is_empty()
        || key.len() > 512
        || key
            .chars()
            .any(|value| value.is_whitespace() || value.is_control())
    {
        return Err(crate::lang::t("Inserisci una chiave API valida."));
    }
    let saved = with_runtime(|runtime| {
        let provider = runtime.settings.buddybar_ai_provider;
        if runtime.history.set_ai_api_key(provider, Some(key)).is_ok() {
            runtime.settings_error.clear();
            refresh_metadata(runtime);
            true
        } else {
            runtime.settings_error = settings_save_error().into();
            false
        }
    });
    if !saved {
        return Err(settings_save_error());
    }
    refresh_settings_view();
    Ok(())
}

pub(super) fn remove_ai_key() {
    let removed = with_runtime(|runtime| {
        let provider = runtime.settings.buddybar_ai_provider;
        if runtime.history.set_ai_api_key(provider, None).is_ok() {
            runtime.settings_error.clear();
            refresh_metadata(runtime);
            true
        } else {
            runtime.settings_error = settings_save_error().into();
            false
        }
    });
    if removed {
        refresh_settings_view();
    }
}

pub(super) fn save_ha_prefix(prefix: &str) -> Result<(), &'static str> {
    save_prefix_slot(settings::PrefixSlot::Ha, prefix, true)
}

pub(super) fn save_ha_url(internal: bool, value: &str) -> Result<(), &'static str> {
    let url = crate::home_assistant::normalize_base_url(value)
        .map_err(|_| crate::lang::t("Inserisci un URL http:// o https:// valido."))?
        .unwrap_or_default();
    let changed = with_runtime(|runtime| {
        let current = if internal {
            &runtime.settings.buddybar_ha_url_internal
        } else {
            &runtime.settings.buddybar_ha_url_external
        };
        if current == &url {
            return Ok(false);
        }
        let mut candidate = runtime.settings.clone();
        let key = if internal {
            candidate.buddybar_ha_url_internal = url.clone();
            settings::BUDDYBAR_HA_URL_INTERNAL_KEY
        } else {
            candidate.buddybar_ha_url_external = url.clone();
            settings::BUDDYBAR_HA_URL_EXTERNAL_KEY
        };
        if save_settings_candidate(runtime, candidate, key, &url) {
            invalidate_ha_cache(runtime);
            Ok(true)
        } else {
            Err(settings_save_error())
        }
    })?;
    if changed {
        refresh_settings_view();
        refresh_buddybar_after_shell_setting();
    }
    Ok(())
}

pub(super) fn save_ha_token(token: &str) -> Result<(), &'static str> {
    let token = token.trim();
    if token.is_empty()
        || token.len() > 512
        || token
            .chars()
            .any(|value| value.is_whitespace() || value.is_control())
    {
        return Err(crate::lang::t("Inserisci un token valido."));
    }
    let saved = with_runtime(|runtime| {
        if runtime.history.set_ha_token(Some(token)).is_ok() {
            runtime.settings_error.clear();
            refresh_metadata(runtime);
            invalidate_ha_cache(runtime);
            true
        } else {
            runtime.settings_error = settings_save_error().into();
            false
        }
    });
    if !saved {
        return Err(settings_save_error());
    }
    refresh_settings_view();
    refresh_buddybar_after_shell_setting();
    Ok(())
}

pub(super) fn remove_ha_token() {
    let removed = with_runtime(|runtime| {
        if runtime.history.set_ha_token(None).is_ok() {
            runtime.settings_error.clear();
            refresh_metadata(runtime);
            invalidate_ha_cache(runtime);
            true
        } else {
            runtime.settings_error = settings_save_error().into();
            false
        }
    });
    if removed {
        refresh_settings_view();
        refresh_buddybar_after_shell_setting();
    }
}

pub(super) fn start_ha_test_connection() {
    let started = with_runtime(|runtime| {
        if runtime.ha_test_inflight {
            return None;
        }
        let token = match runtime.history.ha_token() {
            Ok(Some(token)) => token,
            Ok(None) => {
                runtime.ha_test_status =
                    crate::lang::t("Inserisci il token di Home Assistant.").into();
                runtime.ha_test_error = true;
                return None;
            }
            Err(_) => {
                runtime.ha_test_status =
                    crate::lang::t("Impossibile leggere il token di Home Assistant.").into();
                runtime.ha_test_error = true;
                return None;
            }
        };
        let endpoints = ha_urls(runtime);
        if endpoints.is_empty() {
            runtime.ha_test_status =
                crate::lang::t("Inserisci almeno un URL di Home Assistant.").into();
            runtime.ha_test_error = true;
            return None;
        }
        runtime.ha_test_seq = runtime.ha_test_seq.wrapping_add(1);
        runtime.ha_test_inflight = true;
        runtime.ha_test_status = crate::lang::t("Verifica della connessione…").into();
        runtime.ha_test_error = false;
        Some((runtime.ha_test_seq, endpoints, token))
    });
    refresh_settings_view();
    let Some((seq, endpoints, token)) = started else {
        return;
    };
    #[cfg(debug_assertions)]
    if with_runtime(|runtime| runtime.debug.is_some()) {
        let result = if with_runtime(|runtime| {
            runtime
                .debug
                .as_ref()
                .is_some_and(|debug| debug.ha_network_fail)
        }) {
            Err(crate::home_assistant::HaError::Network)
        } else {
            Ok((
                crate::home_assistant::ConnectionInfo {
                    version: Some("2026.12.0".into()),
                    location: Some("Casa".into()),
                },
                endpoints[0].url.clone(),
            ))
        };
        finish_ha_test_connection(seq, result);
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("buddybar-ha-test".into())
        .spawn(move || {
            let result = crate::home_assistant::test_connection(&endpoints, &token);
            on_ui_thread(move || finish_ha_test_connection(seq, result));
        });
    if spawned.is_err() {
        finish_ha_test_connection(seq, Err(crate::home_assistant::HaError::Network));
    }
}

pub(super) fn finish_ha_test_connection(
    seq: u64,
    result: Result<(crate::home_assistant::ConnectionInfo, String), crate::home_assistant::HaError>,
) {
    let updated = with_runtime(|runtime| {
        if runtime.ha_test_seq != seq || !runtime.ha_test_inflight {
            return false;
        }
        runtime.ha_test_inflight = false;
        match result {
            Ok((info, url)) => {
                runtime.ha_preferred_url = Some((url.clone(), Instant::now()));
                let mut description = info
                    .version
                    .map(|version| format!("Home Assistant {version}"))
                    .unwrap_or_else(|| "Home Assistant".to_owned());
                if let Some(location) = info.location {
                    description.push_str(&format!(" · {location}"));
                }
                runtime.ha_test_status =
                    crate::lang::tf("Connessione riuscita: {} ({}).", &[description, url]);
                runtime.ha_test_error = false;
            }
            Err(error) => {
                runtime.ha_test_status = crate::home_assistant::error_message(&error);
                runtime.ha_test_error = true;
            }
        }
        true
    });
    if updated {
        refresh_settings_view();
    }
}

pub(super) fn normalize_script_alias(alias: &str) -> Option<&str> {
    let alias = alias.trim();
    (!alias.is_empty()).then_some(alias)
}

pub(super) fn validate_script_alias_syntax(alias: &str) -> Result<(), &'static str> {
    if alias.starts_with(':') {
        return Err(crate::lang::t(
            "Il prefisso : è riservato alle espansioni di testo.",
        ));
    }
    if !settings::valid_buddybar_prefix(alias) {
        return Err(crate::lang::t("Inserisci un alias senza spazi."));
    }
    Ok(())
}

pub(super) fn validate_script_alias(
    runtime: &Runtime,
    id: Option<i64>,
    alias: Option<&str>,
) -> Result<(), &'static str> {
    let Some(alias) = alias else {
        return Ok(());
    };
    validate_script_alias_syntax(alias)?;
    let conflicts_builtin = settings::PrefixSlot::ALL
        .iter()
        .any(|slot| runtime.settings.prefix(*slot).eq_ignore_ascii_case(alias));
    let aliases = runtime
        .history
        .buddybar_script_aliases()
        .map_err(|_| settings_save_error())?;
    let conflicts_alias = aliases.iter().any(|(existing_id, existing)| {
        Some(*existing_id) != id && existing.eq_ignore_ascii_case(alias)
    });
    if conflicts_builtin || conflicts_alias {
        return Err(crate::lang::t("Questo alias è già in uso."));
    }
    Ok(())
}

pub(super) fn save_script_alias(alias: &str) -> Result<(), &'static str> {
    let alias = normalize_script_alias(alias);
    if let Some(alias) = alias {
        validate_script_alias_syntax(alias)?;
    }
    with_runtime(|runtime| {
        let Some(id) = runtime
            .settings_script_alias_target
            .as_ref()
            .map(|target| target.0)
        else {
            return Err(settings_save_error());
        };
        validate_script_alias(runtime, Some(id), alias)?;
        if !runtime
            .history
            .set_script_alias(id, alias)
            .map_err(|_| settings_save_error())?
        {
            return Err(settings_save_error());
        }
        refresh_metadata(runtime);
        Ok(())
    })
}

pub(super) fn apply_script_alias(alias: &str) -> Result<(), &'static str> {
    let result = save_script_alias(alias);
    with_runtime(|runtime| {
        if result.is_ok() {
            runtime.settings_script_alias_target = None;
            runtime.settings_script_alias_error.clear();
        } else {
            runtime.settings_script_alias_error =
                result.err().unwrap_or(settings_save_error()).into();
        }
    });
    refresh_settings_view();
    result
}

pub(super) fn save_script(
    name: &str,
    description: &str,
    source: &str,
    language: ScriptLanguage,
    alias: &str,
) -> Result<(), &'static str> {
    let name = name.trim();
    let alias = normalize_script_alias(alias);
    if name.is_empty()
        || !name.is_ascii()
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(crate::lang::t(
            "Usa solo lettere, numeri, trattino o underscore.",
        ));
    }
    if let Some(alias) = alias {
        validate_script_alias_syntax(alias)?;
    }
    if source.trim().is_empty() || source.len() > 256 * 1024 || description.len() > 1024 {
        return Err(crate::lang::t("Script o descrizione non validi."));
    }
    if language == ScriptLanguage::JavaScript {
        let mut context = boa_engine::Context::default();
        if boa_engine::Module::parse(boa_engine::Source::from_bytes(source), None, &mut context)
            .is_err()
        {
            return Err(crate::lang::t(
                "Il codice JavaScript contiene errori di sintassi.",
            ));
        }
    }
    let result = with_runtime(|runtime| {
        let id = runtime.settings_script_edit_id;
        validate_script_alias(runtime, id, alias)?;
        runtime
            .history
            .save_typed_script(id, name, description.trim(), source, language, alias)
            .map_err(|_| settings_save_error())
    });
    match result {
        Ok(Some(_)) => {
            with_runtime(|runtime| {
                runtime.settings_script_draft = None;
                runtime.settings_script_edit_id = None;
                refresh_metadata(runtime);
            });
            refresh_settings_view();
            Ok(())
        }
        Ok(None) => Err(settings_save_error()),
        Err(message) => Err(message),
    }
}

pub(super) fn save_expansion(name: &str, content: &str) -> Result<(), &'static str> {
    let name = name.trim().strip_prefix(':').unwrap_or(name.trim());
    if !text_expansion::valid_name(name) {
        return Err(crate::lang::t(
            "Usa un nome diverso dai comandi predefiniti: lettere, numeri, trattino o underscore.",
        ));
    }
    if content.trim().is_empty() || content.len() > 1024 * 1024 {
        return Err(crate::lang::t(
            "Inserisci un testo non vuoto di massimo 1 MiB.",
        ));
    }
    let result = with_runtime(|runtime| {
        let id = runtime.settings_expansion_edit_id;
        let duplicate =
            runtime.history.text_expansions()?.iter().any(|item| {
                item.id != id.unwrap_or_default() && item.name.eq_ignore_ascii_case(name)
            });
        if duplicate {
            return Ok(None);
        }
        runtime.history.save_text_expansion(id, name, content)
    });
    match result {
        Ok(Some(_)) => {
            with_runtime(|runtime| {
                runtime.settings_expansion_draft = None;
                runtime.settings_expansion_edit_id = None;
                refresh_metadata(runtime);
            });
            refresh_settings_view();
            Ok(())
        }
        Ok(None) => Err(crate::lang::t("Questo comando è già in uso.")),
        Err(_) => Err(settings_save_error()),
    }
}

#[derive(Clone, Copy)]
pub(super) enum SnippetExport {
    Backup,
    Zip,
}

pub(super) fn show_tutorial() {
    open_settings();
    with_runtime(|runtime| runtime.settings_tutorial_open = true);
    refresh_settings_view();
    ui::focus_settings_scope();
}

pub(super) fn close_tutorial() {
    with_runtime(|runtime| {
        runtime.settings_tutorial_open = false;
        let _ = runtime.history.finish_onboarding();
    });
    refresh_settings_view();
    ui::focus_settings_scope();
}

pub(super) fn export_full_backup() {
    let Some(path) = pick_settings_save_file(
        crate::lang::t("Esporta backup completo"),
        crate::lang::t("Backup ShortcutBuddy\0*.json\0Tutti i file\0*.*\0\0"),
        "shortcutbuddy-backup.json",
        "json",
    ) else {
        return;
    };
    let backup = with_runtime(|runtime| -> Option<crate::full_backup::FullBackup> {
        let profiles = runtime.history.catalog_backup_profiles().ok()?;
        let scripts = runtime
            .history
            .buddybar_scripts()
            .ok()?
            .into_iter()
            .map(|script| crate::full_backup::ScriptRecord {
                name: script.name,
                description: script.description,
                language: script.language.as_str().into(),
                alias: script.alias,
                source: script.source,
            })
            .collect();
        let snippets = runtime
            .history
            .snippets()
            .ok()?
            .into_iter()
            .map(|snippet| crate::full_backup::SnippetRecord {
                title: snippet.title,
                tags: snippet.tags.into_iter().map(|tag| tag.name).collect(),
                content: snippet.content,
            })
            .collect();
        let settings = runtime
            .history
            .preferences()
            .ok()?
            .into_iter()
            .filter(|(key, _)| settings::is_portable_preference(key))
            .collect();
        Some(crate::full_backup::FullBackup::new(
            profiles, scripts, snippets, settings,
        ))
    });
    let Some(backup) = backup else {
        set_snippet_transfer_status(
            crate::lang::t("Impossibile leggere i dati da esportare."),
            true,
        );
        return;
    };
    let counts = (
        backup.profiles.len(),
        backup.scripts.len(),
        backup.snippets.len(),
    );
    let result = write_file_atomically(&path, |file| {
        crate::full_backup::encode_backup(file, &backup)
            .map_err(|_| snippet_transfer::TransferError::WriteFailed)
    });
    match result {
        Ok(()) => set_snippet_transfer_status(
            crate::lang::tf(
                "Backup completo creato: {} profili, {} script, {} snippet. Non contiene chiavi API né token.",
                &[
                    counts.0.to_string(),
                    counts.1.to_string(),
                    counts.2.to_string(),
                ],
            ),
            false,
        ),
        Err(error) => set_snippet_transfer_status(transfer_error_message(error), true),
    }
}

pub(super) fn import_full_backup() {
    let Some(path) = pick_settings_open_file(
        crate::lang::t("Importa backup completo"),
        crate::lang::t("Backup ShortcutBuddy\0*.json\0Tutti i file\0*.*\0\0"),
    ) else {
        return;
    };
    let bytes = match read_file_limited(&path, crate::full_backup::MAX_BACKUP_BYTES) {
        Ok(bytes) => bytes,
        Err(error) => {
            set_snippet_transfer_status(transfer_error_message(error), true);
            return;
        }
    };
    let backup = match crate::full_backup::decode_backup(&bytes) {
        Ok(backup) => backup,
        Err(error) => {
            set_snippet_transfer_status(full_backup_error_message(error), true);
            return;
        }
    };
    let result = with_runtime(|runtime| -> rusqlite::Result<(usize, usize)> {
        let mut added = 0;
        let mut skipped = 0;
        for profile in &backup.profiles {
            if runtime.history.import_catalog_profile(profile)? {
                added += 1;
            } else {
                skipped += 1;
            }
        }
        let existing_scripts = runtime.history.buddybar_scripts()?;
        let mut script_names: std::collections::HashSet<String> = existing_scripts
            .iter()
            .map(|script| script.name.to_ascii_lowercase())
            .collect();
        let mut aliases: std::collections::HashSet<String> = existing_scripts
            .iter()
            .filter_map(|script| script.alias.as_ref())
            .map(|alias| alias.to_ascii_lowercase())
            .collect();
        let builtin_prefixes: std::collections::HashSet<String> = settings::PrefixSlot::ALL
            .iter()
            .map(|slot| runtime.settings.prefix(*slot).to_ascii_lowercase())
            .collect();
        for script in &backup.scripts {
            let name_key = script.name.to_ascii_lowercase();
            if !script_names.insert(name_key) {
                skipped += 1;
                continue;
            }
            let alias = script
                .alias
                .as_deref()
                .filter(|alias| {
                    let key = alias.to_ascii_lowercase();
                    !aliases.contains(&key) && !builtin_prefixes.contains(&key)
                })
                .map(str::to_owned);
            if let Some(alias) = alias.as_deref() {
                aliases.insert(alias.to_ascii_lowercase());
            }
            let language = if script.language == "ps" {
                crate::storage::ScriptLanguage::PowerShell
            } else {
                crate::storage::ScriptLanguage::JavaScript
            };
            runtime.history.save_typed_script(
                None,
                &script.name,
                &script.description,
                &script.source,
                language,
                alias.as_deref(),
            )?;
            added += 1;
        }
        let drafts = backup
            .snippets
            .iter()
            .map(|snippet| {
                snippets::draft(&snippet.title, &snippet.content, &snippet.tags.join(","))
            })
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        let existing = runtime
            .history
            .snippets()?
            .into_iter()
            .map(|snippet| Identity::new(&snippet.title, &snippet.content, &snippet.tags));
        let (pending, skipped_snippets) = snippets::new_for_import(existing, drafts);
        added += pending.len();
        skipped += skipped_snippets;
        if !pending.is_empty() {
            runtime.history.insert_snippets(&pending)?;
            if runtime.cache_loaded || runtime.cache_loading {
                mark_history_cache_stale(runtime);
            }
        }
        for (key, value) in &backup.settings {
            runtime.history.set_preference(key, value)?;
        }
        Ok((added, skipped))
    });
    match result {
        Ok((added, skipped)) => set_snippet_transfer_status(
            crate::lang::tf(
                "Backup importato: {} elementi aggiunti, {} già presenti saltati. Riavvia ShortcutBuddy per applicare dati e impostazioni.",
                &[added.to_string(), skipped.to_string()],
            ),
            false,
        ),
        Err(_) => set_snippet_transfer_status(
            crate::lang::t(
                "Importazione non riuscita. I dati esistenti non sono stati modificati.",
            ),
            true,
        ),
    }
}

fn full_backup_error_message(error: crate::full_backup::BackupError) -> &'static str {
    use crate::full_backup::BackupError;
    match error {
        BackupError::TooLarge => crate::lang::t("Il backup supera il limite di 256 MiB."),
        BackupError::TooMany => crate::lang::t("Il backup contiene troppi elementi."),
        BackupError::InvalidBackup => {
            crate::lang::t("Il file non è un backup ShortcutBuddy valido.")
        }
        BackupError::UnsupportedVersion => {
            crate::lang::t("Il backup è stato creato da una versione non supportata.")
        }
        BackupError::InvalidProfile => crate::lang::t("Il backup contiene profili non validi."),
        BackupError::InvalidScript => crate::lang::t("Il backup contiene script non validi."),
        BackupError::InvalidSnippet => crate::lang::t("Il backup contiene snippet non validi."),
        BackupError::InvalidSettings => {
            crate::lang::t("Il backup contiene impostazioni non valide o riservate.")
        }
        BackupError::WriteFailed => crate::lang::t("Impossibile scrivere il file di backup."),
    }
}

pub(super) fn export_snippet_transfer(kind: SnippetExport) {
    let (title, filter, default_name, extension) = match kind {
        SnippetExport::Backup => (
            crate::lang::t("Esporta backup snippet"),
            crate::lang::t("Backup snippet ShortcutBuddy\0*.json\0Tutti i file\0*.*\0\0"),
            "shortcutbuddy-snippet.json",
            "json",
        ),
        SnippetExport::Zip => (
            crate::lang::t("Esporta snippet in ZIP"),
            crate::lang::t("Archivio ZIP\0*.zip\0Tutti i file\0*.*\0\0"),
            "shortcutbuddy-snippet.zip",
            "zip",
        ),
    };
    let Some(path) = pick_settings_save_file(title, filter, default_name, extension) else {
        return;
    };
    let snippets = match with_runtime(|runtime| runtime.history.snippets()) {
        Ok(snippets) => snippets,
        Err(_) => {
            set_snippet_transfer_status(
                crate::lang::t("Impossibile leggere gli snippet salvati."),
                true,
            );
            return;
        }
    };
    let transfer = transfer_snippets(&snippets);
    let result = write_file_atomically(&path, |file| match kind {
        SnippetExport::Backup => snippet_transfer::encode_backup(file, &transfer),
        SnippetExport::Zip => snippet_transfer::encode_zip(file, &transfer),
    });
    match result {
        Ok(()) => {
            let count = snippets.len();
            let message = match kind {
                SnippetExport::Backup => {
                    crate::lang::tf("Backup creato: {} snippet.", &[count.to_string()])
                }
                SnippetExport::Zip => crate::lang::tf(
                    "Archivio ZIP creato: {} file di testo.",
                    &[count.to_string()],
                ),
            };
            set_snippet_transfer_status(message, false);
        }
        Err(error) => set_snippet_transfer_status(transfer_error_message(error), true),
    }
}

pub(super) fn import_snippet_backup() {
    let Some(path) = pick_settings_open_file(
        crate::lang::t("Importa backup snippet"),
        crate::lang::t("Backup snippet ShortcutBuddy\0*.json\0Tutti i file\0*.*\0\0"),
    ) else {
        return;
    };
    let bytes = match read_file_limited(&path, snippet_transfer::MAX_BACKUP_BYTES) {
        Ok(bytes) => bytes,
        Err(error) => {
            set_snippet_transfer_status(transfer_error_message(error), true);
            return;
        }
    };
    let drafts = match snippet_transfer::decode_backup(&bytes) {
        Ok(drafts) => drafts,
        Err(error) => {
            set_snippet_transfer_status(transfer_error_message(error), true);
            return;
        }
    };
    let result = with_runtime(|runtime| -> rusqlite::Result<(usize, usize)> {
        let existing = runtime
            .history
            .snippets()?
            .into_iter()
            .map(|snippet| Identity::new(&snippet.title, &snippet.content, &snippet.tags));
        let (pending, skipped) = snippets::new_for_import(existing, drafts);
        let added = pending.len();
        if !pending.is_empty() {
            runtime.history.insert_snippets(&pending)?;
            if runtime.cache_loaded || runtime.cache_loading {
                mark_history_cache_stale(runtime);
            }
        }
        Ok((added, skipped))
    });
    match result {
        Ok((0, 0)) => {
            set_snippet_transfer_status(crate::lang::t("Il backup non contiene snippet."), false)
        }
        Ok((0, skipped)) => set_snippet_transfer_status(
            crate::lang::tf(
                "Nessun nuovo snippet: {} già presenti.",
                &[skipped.to_string()],
            ),
            false,
        ),
        Ok((added, skipped)) => set_snippet_transfer_status(
            crate::lang::tf(
                "Snippet importati: {}. Già presenti saltati: {}.",
                &[added.to_string(), skipped.to_string()],
            ),
            false,
        ),
        Err(_) => set_snippet_transfer_status(
            crate::lang::t(
                "Importazione non riuscita. Gli snippet esistenti non sono stati modificati.",
            ),
            true,
        ),
    }
}

pub(super) fn transfer_snippets(snippets: &[Snippet]) -> Vec<TransferSnippet<'_>> {
    snippets
        .iter()
        .map(|snippet| TransferSnippet {
            title: &snippet.title,
            content: &snippet.content,
            tags: snippet.tags.iter().map(|tag| tag.name.as_str()).collect(),
        })
        .collect()
}

pub(super) fn set_snippet_transfer_status(message: impl Into<String>, error: bool) {
    let message = message.into();
    with_runtime(|runtime| {
        runtime.settings_transfer_status = message;
        runtime.settings_transfer_status_error = error;
    });
}

pub(super) fn transfer_error_message(error: TransferError) -> &'static str {
    match error {
        TransferError::TooLarge => crate::lang::t("Il backup supera il limite di 256 MiB."),
        TransferError::TooMany => crate::lang::t("Il backup contiene troppi snippet."),
        TransferError::InvalidBackup => {
            crate::lang::t("Il file selezionato non è un backup di snippet valido.")
        }
        TransferError::UnsupportedVersion => {
            crate::lang::t("La versione del backup non è supportata.")
        }
        TransferError::InvalidSnippet => {
            crate::lang::t("Il backup contiene uno snippet non valido.")
        }
        TransferError::ReadFailed => crate::lang::t("Impossibile leggere il file di backup."),
        TransferError::WriteFailed => {
            crate::lang::t("Impossibile scrivere il file nella posizione scelta.")
        }
        TransferError::ArchiveFailed => crate::lang::t("Impossibile creare l’archivio ZIP."),
    }
}

pub(super) fn read_file_limited(path: &Path, limit: u64) -> Result<Vec<u8>, TransferError> {
    let file = File::open(path).map_err(|_| TransferError::ReadFailed)?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| TransferError::ReadFailed)?;
    if bytes.len() as u64 > limit {
        Err(TransferError::TooLarge)
    } else {
        Ok(bytes)
    }
}

pub(super) fn write_file_atomically(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), TransferError>,
) -> Result<(), TransferError> {
    let temporary = temporary_export_path(path).ok_or(TransferError::WriteFailed)?;
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|_| TransferError::WriteFailed)?;
        write(&mut file)?;
        file.sync_all().map_err(|_| TransferError::WriteFailed)?;
        drop(file);
        std::fs::rename(&temporary, path).map_err(|_| TransferError::WriteFailed)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

pub(super) fn temporary_export_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_os_string();
    for attempt in 0..1000 {
        let mut candidate = name.clone();
        candidate.push(format!(".tmp-{}-{attempt}", std::process::id()));
        let candidate = path.with_file_name(candidate);
        if !candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_out_update_check_ignores_late_results() {
        assert!(update_check_is_current(true, 4, 4));
        assert!(!update_check_is_current(false, 4, 4));
        assert!(!update_check_is_current(true, 5, 4));
    }

    #[test]
    fn atomic_export_replaces_target_and_cleans_partial_files() {
        use std::io::Write as _;

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "shortcutbuddy-exporttest-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("snippet.json");
        std::fs::write(&target, b"old").unwrap();

        write_file_atomically(&target, |file| {
            file.write_all(b"new")
                .map_err(|_| TransferError::WriteFailed)
        })
        .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");

        let result = write_file_atomically(&target, |file| {
            file.write_all(b"partial")
                .map_err(|_| TransferError::WriteFailed)?;
            Err(TransferError::ArchiveFailed)
        });
        assert_eq!(result, Err(TransferError::ArchiveFailed));
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        assert_eq!(read_file_limited(&target, 2), Err(TransferError::TooLarge));
        assert_eq!(read_file_limited(&target, 3).unwrap(), b"new");
        assert_eq!(
            read_file_limited(&dir.join("missing.json"), 3),
            Err(TransferError::ReadFailed)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
