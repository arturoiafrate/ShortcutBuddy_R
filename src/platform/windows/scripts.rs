use super::*;

pub(super) fn validate_snippet_query(query: Option<&str>) -> Result<String, String> {
    match query {
        None => Ok(String::new()),
        Some(query) if query.chars().count() <= 200 && !query.chars().any(char::is_control) => {
            Ok(query.to_owned())
        }
        Some(_) => Err("Invalid snippet search query.".into()),
    }
}

pub(super) fn picked_snippet_content(
    cache: &HistoryCache,
    query: &str,
    selected: usize,
) -> Option<String> {
    cache
        .filter_snippets(query)
        .get(selected)
        .and_then(|index| cache.snippet(*index))
        .map(|snippet| snippet.content.clone())
}

pub(super) fn cancel_script_interaction() {
    let updated = with_runtime(|runtime| {
        let had_interaction = runtime.buddybar_snippet_pick.take().is_some()
            | runtime.buddybar_dialog.take().is_some();
        if !had_interaction {
            return false;
        }
        if let Some(InlineShell::Running(cancelled)) = runtime.buddybar_inline_shell.take() {
            cancelled.store(true, Ordering::Relaxed);
            runtime.buddybar_running_script_id = None;
            runtime.buddybar_inline_shell = Some(InlineShell::Finished(Ok(shell::Output {
                text: crate::lang::t("Esecuzione annullata.").into(),
                exit_code: Some(1),
                truncated: false,
            })));
        }
        true
    });
    if updated {
        refresh_buddybar_view();
    }
}

pub(super) fn accept_snippet_pick(index: i32) {
    let accepted = with_runtime(|runtime| {
        let content = {
            let pick = runtime.buddybar_snippet_pick.as_ref()?;
            let selected = usize::try_from(index).ok()?;
            picked_snippet_content(&runtime.cache, &pick.query, selected)?
        };
        let pick = runtime.buddybar_snippet_pick.take()?;
        Some((pick.respond, content))
    });
    if let Some((respond, content)) = accepted {
        let _ = respond.send(Ok(Some(content)));
        refresh_buddybar_view();
    }
}

pub(super) fn move_snippet_pick(delta: i32) {
    with_runtime(|runtime| {
        let Some((current, count)) = runtime.buddybar_snippet_pick.as_ref().map(|pick| {
            (
                pick.selected,
                runtime.cache.filter_snippets(&pick.query).len(),
            )
        }) else {
            return;
        };
        if count == 0 {
            return;
        }
        if let Some(pick) = runtime.buddybar_snippet_pick.as_mut() {
            pick.selected = if delta < 0 {
                current.min(count - 1).saturating_sub(1)
            } else {
                (current + 1).min(count - 1)
            };
        }
    });
    refresh_buddybar_view();
}

pub(super) fn update_dialog_input(text: &str) {
    with_runtime(|runtime| {
        if let Some(dialog) = runtime.buddybar_dialog.as_mut() {
            dialog.request.input = text.to_owned();
        }
    });
}

pub(super) fn select_dialog_option(index: i32) {
    let changed = with_runtime(|runtime| {
        let Some(dialog) = runtime.buddybar_dialog.as_mut() else {
            return false;
        };
        if dialog.request.kind != script_dialogs::DialogKind::Choice {
            return false;
        }
        let Ok(index) = usize::try_from(index) else {
            return false;
        };
        if index >= dialog.request.options.len() || index == dialog.selected {
            return false;
        }
        dialog.selected = index;
        true
    });
    if changed {
        refresh_buddybar_view();
    }
}

pub(super) fn move_dialog_selection(delta: i32) {
    let changed = with_runtime(|runtime| {
        let Some(dialog) = runtime.buddybar_dialog.as_mut() else {
            return false;
        };
        if dialog.request.kind != script_dialogs::DialogKind::Choice
            || dialog.request.options.is_empty()
        {
            return false;
        }
        let last = dialog.request.options.len() - 1;
        let selected = if delta < 0 {
            dialog.selected.min(last).saturating_sub(1)
        } else {
            (dialog.selected + 1).min(last)
        };
        if selected == dialog.selected {
            return false;
        }
        dialog.selected = selected;
        true
    });
    if changed {
        refresh_buddybar_view();
    }
}

pub(super) fn accept_dialog(index: i32, text: &str) {
    let finished = with_runtime(|runtime| {
        let dialog = runtime.buddybar_dialog.take()?;
        let result = match dialog.request.kind {
            script_dialogs::DialogKind::Message => Ok(None),
            script_dialogs::DialogKind::Confirm => dialog.request.confirm_response(true),
            script_dialogs::DialogKind::Text | script_dialogs::DialogKind::Password => {
                dialog.request.text_response(text)
            }
            script_dialogs::DialogKind::Choice => usize::try_from(index)
                .map_err(|_| "Invalid choice.".to_owned())
                .and_then(|index| dialog.request.choice_response(index)),
        };
        Some((dialog.respond, result))
    });
    if let Some((respond, result)) = finished {
        let _ = respond.send(result);
        refresh_buddybar_view();
    }
}

pub(super) fn answer_confirm_dialog(yes: bool) {
    let finished = with_runtime(|runtime| {
        if runtime
            .buddybar_dialog
            .as_ref()
            .is_none_or(|dialog| dialog.request.kind != script_dialogs::DialogKind::Confirm)
        {
            return None;
        }
        let dialog = runtime.buddybar_dialog.take()?;
        Some((dialog.respond, dialog.request.confirm_response(yes)))
    });
    if let Some((respond, result)) = finished {
        let _ = respond.send(result);
        refresh_buddybar_view();
    }
}

pub(super) fn await_host_response(
    token: &AtomicBool,
    receiver: &mpsc::Receiver<Result<Option<String>, String>>,
) -> Result<Option<String>, String> {
    loop {
        if token.load(Ordering::Relaxed) {
            return Err("Script cancelled.".into());
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("Buddybar is unavailable.".into());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

pub(super) fn schedule_host_interaction(
    ui_token: Arc<AtomicBool>,
    sender: mpsc::Sender<Result<Option<String>, String>>,
    setup: impl FnOnce(&mut Runtime, mpsc::Sender<Result<Option<String>, String>>) -> Result<(), String>
    + Send
    + 'static,
) -> Result<(), String> {
    let sender_error = sender.clone();
    slint::invoke_from_event_loop(move || {
        if ui_token.load(Ordering::Relaxed) {
            let _ = sender_error.send(Err("Script cancelled.".into()));
            return;
        }
        let result = with_runtime(|runtime| setup(runtime, sender));
        if let Err(error) = result {
            let _ = sender_error.send(Err(error));
        } else {
            refresh_buddybar_view();
        }
    })
    .map_err(|_| "Buddybar is unavailable.".to_owned())
}

pub(super) fn start_buddybar_script(id: i64, args: Vec<String>) {
    let Some((name, source, api_approved, language, folders, token)) = with_runtime(|runtime| {
        if !runtime.settings.buddybar_scripts_enabled
            || matches!(runtime.buddybar_inline_shell, Some(InlineShell::Running(_)))
        {
            return None;
        }
        let script = runtime
            .history
            .buddybar_scripts()
            .ok()?
            .into_iter()
            .find(|script| script.id == id)?;
        if !script.approved {
            runtime.buddybar_pending_script = Some(PendingScriptConsent {
                id,
                name: script.name,
                source: script.source,
                language: script.language,
                args: args.clone(),
                folders: Vec::new(),
                folder_error: String::new(),
            });
            return None;
        }
        let token = Arc::new(AtomicBool::new(false));
        runtime.buddybar_inline_shell = Some(InlineShell::Running(token.clone()));
        runtime.buddybar_running_script_id = Some(id);
        Some((
            script.name,
            script.source,
            script.api_approved,
            script.language,
            script.folders,
            token,
        ))
    }) else {
        refresh_buddybar_view();
        return;
    };

    #[cfg(debug_assertions)]
    if let Some(output) = with_runtime(|runtime| {
        runtime
            .debug
            .as_mut()
            .map(|debug| debug.run_script(name.clone(), args.clone()))
    }) {
        if source.contains("buddy.background") {
            with_runtime(|runtime| {
                runtime.background_jobs.push(BackgroundJob {
                    name: name.clone(),
                    label: "debug job".into(),
                    cancel: token.clone(),
                });
                runtime.buddybar_inline_shell = None;
                runtime.buddybar_running_script_id = None;
            });
            if with_runtime(|runtime| runtime.buddybar_visible) {
                close_buddybar();
            }
            let display = "debug job".to_owned();
            let summary = crate::lang::tf(
                "Script {} in esecuzione in background.",
                std::slice::from_ref(&display),
            );
            let heading = crate::lang::tf("Script {}", std::slice::from_ref(&display));
            let body = crate::lang::t(
                "Il lavoro continua anche chiudendo Buddybar. Premi Annulla per interromperlo.",
            )
            .to_owned();
            let _ = show_background_progress_notification(&summary, &heading, &body, token.clone());
            refresh_buddybar_view();
            return;
        }
        finish_inline_shell(&token, Ok(output));
        return;
    }

    refresh_buddybar_view();
    let worker_token = token.clone();
    let script_name = name;
    if std::thread::Builder::new()
        .name("buddybar-script".into())
        .spawn(move || {
            let host_token = worker_token.clone();
            let result = Ok(
                match buddybar_script::invoke_worker(
                    &source,
                    &args,
                    &worker_token,
                    api_approved,
                    language.as_str(),
                    move |operation, data| {
                        if host_token.load(Ordering::Relaxed) {
                            return Err("Script cancelled.".into());
                        }
                        if !api_approved {
                            return Err("Authorize this script's Buddybar APIs before using them."
                                .into());
                        }
                        if operation.starts_with("storage.") {
                            return with_runtime(|runtime| {
                                runtime
                                    .history
                                    .script_storage_call(id, operation, data)
                            });
                        }
                        if operation == "background" {
                            let label = data.unwrap_or("").trim();
                            if label.chars().count() > 80
                                || label.chars().any(char::is_control)
                            {
                                return Err("Invalid background label.".into());
                            }
                            let label = label.to_owned();
                            let started = with_runtime(|runtime| -> Result<bool, String> {
                                if runtime
                                    .background_jobs
                                    .iter()
                                    .any(|job| Arc::ptr_eq(&job.cancel, &host_token))
                                {
                                    return Ok(false);
                                }
                                if runtime.background_jobs.len() >= BACKGROUND_JOB_LIMIT {
                                    return Err(crate::lang::t(
                                        "Troppi script in esecuzione in background.",
                                    )
                                    .to_owned());
                                }
                                runtime.background_jobs.push(BackgroundJob {
                                    name: script_name.clone(),
                                    label: label.clone(),
                                    cancel: host_token.clone(),
                                });
                                runtime.buddybar_inline_shell = None;
                                runtime.buddybar_running_script_id = None;
                                Ok(true)
                            })?;
                            if started {
                                let cancel_job = host_token.clone();
                                let display = if label.is_empty() {
                                    script_name.clone()
                                } else {
                                    label.clone()
                                };
                                on_ui_thread(move || {
                                    if with_runtime(|runtime| runtime.buddybar_visible) {
                                        close_buddybar();
                                    }
                                    let summary = crate::lang::tf(
                                        "Script {} in esecuzione in background.",
                                        std::slice::from_ref(&display),
                                    );
                                    let heading = crate::lang::tf(
                                        "Script {}",
                                        std::slice::from_ref(&display),
                                    );
                                    let body = crate::lang::t(
                                        "Il lavoro continua anche chiudendo Buddybar. Premi Annulla per interromperlo.",
                                    )
                                    .to_owned();
                                    let _ = show_background_progress_notification(
                                        &summary, &heading, &body, cancel_job,
                                    );
                                    refresh_buddybar_view();
                                });
                            } else {
                                on_ui_thread(refresh_buddybar_view);
                            }
                            return Ok(None);
                        }
                        if operation.starts_with("files.") {
                            return script_files::handle(&folders, operation, data);
                        }
                        if operation == "snippets.pick" || operation.starts_with("dialogs.") {
                            let (sender, receiver) = mpsc::channel();
                            let ui_token = host_token.clone();
                            if operation == "snippets.pick" {
                                let query = validate_snippet_query(data)?;
                                schedule_host_interaction(
                                    ui_token,
                                    sender,
                                    move |runtime, respond| {
                                        if runtime.buddybar_snippet_pick.is_some()
                                            || runtime.buddybar_dialog.is_some()
                                        {
                                            return Err(
                                                "Another script interaction is already open."
                                                    .to_owned(),
                                            );
                                        }
                                        if !runtime.buddybar_visible {
                                            return Err("Buddybar is unavailable.".to_owned());
                                        }
                                        runtime.buddybar_snippet_pick =
                                            Some(PendingSnippetPicker {
                                                query,
                                                selected: 0,
                                                respond,
                                            });
                                        Ok(())
                                    },
                                )?;
                            } else {
                                let request =
                                    script_dialogs::DialogRequest::parse(operation, data)?;
                                schedule_host_interaction(
                                    ui_token,
                                    sender,
                                    move |runtime, respond| {
                                        if runtime.buddybar_snippet_pick.is_some()
                                            || runtime.buddybar_dialog.is_some()
                                        {
                                            return Err(
                                                "Another script interaction is already open."
                                                    .to_owned(),
                                            );
                                        }
                                        if !runtime.buddybar_visible {
                                            return Err("Buddybar is unavailable.".to_owned());
                                        }
                                        runtime.buddybar_dialog = Some(PendingDialog {
                                            request,
                                            selected: 0,
                                            respond,
                                        });
                                        Ok(())
                                    },
                                )?;
                            }
                            return await_host_response(&host_token, &receiver);
                        }
                        let operation = operation.to_owned();
                        let data = data.map(str::to_owned);
                        let (sender, receiver) = mpsc::channel();
                        let ui_token = host_token.clone();
                        slint::invoke_from_event_loop(move || {
                            let result = if ui_token.load(Ordering::Relaxed) {
                                Err("Script cancelled.".into())
                            } else {
                                match operation.as_str() {
                                    "clipboard.readText" => match read_clipboard_text(None) {
                                        Some(text) if text.len() <= 256 * 1024 => Ok(Some(text)),
                                        Some(_) => Err("Clipboard text is too large.".into()),
                                        None => Ok(None),
                                    },
                                    "clipboard.writeText" => data
                                        .as_deref()
                                        .filter(|text| text.len() <= 256 * 1024)
                                        .ok_or_else(|| "Invalid clipboard text.".to_owned())
                                        .and_then(|text| {
                                            app_clipboard_write(text).map(|()| None).map_err(|()| {
                                                "Could not write clipboard.".to_owned()
                                            })
                                        }),
                                    "notify" => data
                                        .as_deref()
                                        .ok_or_else(|| "Invalid notification text.".to_owned())
                                        .and_then(|text| {
                                            validate_notification_text(text).map_err(|()| {
                                                "Invalid notification text.".to_owned()
                                            })?;
                                            show_script_notification(text).map(|()| None).map_err(
                                                |()| "Could not show script notification.".to_owned(),
                                            )
                                        }),
                                    _ => Err("Unknown Buddybar API.".into()),
                                }
                            };
                            let _ = sender.send(result);
                        })
                        .map_err(|_| "Buddybar is unavailable.".to_owned())?;
                        await_host_response(&host_token, &receiver)
                    },
                ) {
                    Ok(output) => {
                        let text = if output.missing_pwsh {
                            crate::lang::t(
                                "PowerShell 7 non disponibile. Installa pwsh per eseguire questo script.",
                            )
                            .to_owned()
                        } else if output.timed_out {
                            let mut text = output.text;
                            if !text.trim().is_empty() && !text.ends_with('\n') {
                                text.push('\n');
                            }
                            text.push_str(crate::lang::t(
                                "Tempo massimo di esecuzione superato.",
                            ));
                            text
                        } else {
                            output.text
                        };
                        shell::Output {
                            text,
                            exit_code: output.exit_code,
                            truncated: false,
                        }
                    }
                    Err(_) => shell::Output {
                        text: crate::lang::t("Impossibile avviare lo script.").into(),
                        exit_code: Some(1),
                        truncated: false,
                    },
                },
            );
            on_ui_thread(move || finish_script_run(&worker_token, result));
        })
        .is_err()
    {
        finish_inline_shell(
            &token,
            Ok(shell::Output {
                text: crate::lang::t("Impossibile avviare lo script.").into(),
                exit_code: Some(1),
                truncated: false,
            }),
        );
    }
}

pub(super) fn finish_script_run(token: &Arc<AtomicBool>, result: Result<shell::Output, ()>) {
    let job = with_runtime(|runtime| {
        runtime
            .background_jobs
            .iter()
            .position(|job| Arc::ptr_eq(&job.cancel, token))
            .map(|index| runtime.background_jobs.remove(index))
    });
    let Some(job) = job else {
        finish_inline_shell(token, result);
        return;
    };
    let display = if job.label.is_empty() {
        job.name.clone()
    } else {
        job.label.clone()
    };
    let (heading, body, summary) = match &result {
        Ok(output) => {
            let mut details = String::new();
            if !output.text.trim().is_empty() {
                details.push_str(output.text.trim_end());
                details.push('\n');
            }
            let status = match output.exit_code {
                Some(0) => crate::lang::t("Completato.").to_owned(),
                Some(code) => crate::lang::tf("Terminato con codice {}.", &[code.to_string()]),
                None => crate::lang::t("Tempo massimo di esecuzione superato.").to_owned(),
            };
            details.push_str(&status);
            let summary = if output.exit_code == Some(0) {
                crate::lang::tf("Script {} completato.", std::slice::from_ref(&display))
            } else {
                crate::lang::tf(
                    "Script {} terminato: {}",
                    &[display.clone(), status.clone()],
                )
            };
            (display.clone(), details, summary)
        }
        Err(_) => (
            display.clone(),
            crate::lang::t("Impossibile avviare lo script.").to_owned(),
            crate::lang::tf("Script {} non avviato.", std::slice::from_ref(&display)),
        ),
    };
    let summary: String = summary.chars().take(250).collect();
    let _ = show_detailed_script_notification(&summary, &heading, &body);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_pick_returns_only_the_selected_content() {
        let snippet =
            |id, title: &str, content: &str, tag: &str, updated_at| crate::storage::Snippet {
                id,
                title: title.into(),
                content: content.into(),
                kind: crate::clipboard::ContentKind::PlainText,
                created_at: updated_at,
                updated_at,
                tags: vec![crate::snippets::Tag {
                    name: tag.into(),
                    normalized: tag.to_lowercase(),
                }],
            };
        let cache = HistoryCache::new(
            vec![],
            vec![
                snippet(1, "Firma", "Testo della firma", "Lavoro", 2),
                snippet(2, "Indirizzo", "Via Roma", "Casa", 1),
            ],
        );
        assert_eq!(
            picked_snippet_content(&cache, "", 0),
            Some("Testo della firma".into())
        );
        assert_eq!(
            picked_snippet_content(&cache, "", 1),
            Some("Via Roma".into())
        );
        assert_eq!(
            picked_snippet_content(&cache, "#casa", 0),
            Some("Via Roma".into())
        );
        assert_eq!(
            picked_snippet_content(&cache, "firma", 0),
            Some("Testo della firma".into())
        );
        assert_eq!(picked_snippet_content(&cache, "nessuno", 0), None);
        assert_eq!(picked_snippet_content(&cache, "", 2), None);
        assert_eq!(validate_snippet_query(None).unwrap(), "");
        assert_eq!(validate_snippet_query(Some("firma")).unwrap(), "firma");
        assert!(validate_snippet_query(Some("x\ny")).is_err());
        assert!(validate_snippet_query(Some(&"x".repeat(201))).is_err());
    }
}
