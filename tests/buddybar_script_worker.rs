#![cfg(windows)]

use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

#[allow(dead_code)]
#[path = "../src/buddybar_script.rs"]
mod bridge;
#[path = "../src/script_files.rs"]
mod script_files;

fn run(source: &str, args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_shortcutbuddy-r"))
        .arg("--buddybar-script-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let request = serde_json::json!({ "source": source, "args": args });
    stdin.write_all(request.to_string().as_bytes()).unwrap();
    drop(stdin);
    child.wait_with_output().unwrap()
}

#[test]
fn async_main_receives_each_argument_and_returns_exit_code() {
    let args = [
        "ciao",
        "due parole",
        "",
        r#"C:\demo\"#,
        r#"virgolette " interne"#,
        "è 文",
    ];
    let output = run(
        r#"
        export async function main(args) {
            await Promise.resolve();
            console.log(JSON.stringify(args));
            console.error("errore di esempio");
            return 7;
        }
        "#,
        &args,
    );
    assert_eq!(output.status.code(), Some(7), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<Vec<String>>(&output.stdout).unwrap(),
        args
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).trim(),
        "errore di esempio"
    );
}

#[test]
fn sync_main_and_console_output_are_bounded() {
    let output = run(
        "export function main() { console.log('é'.repeat(40_000)); return 0; }",
        &[],
    );
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(output.stdout.len(), 64 * 1024);
    assert!(std::str::from_utf8(&output.stdout).is_ok());
}

#[test]
fn invalid_modules_and_execution_errors_fail() {
    for (source, message) in [
        ("export function main( {", "SyntaxError"),
        ("export const main = 1;", "callable main"),
        (
            "export function main() { return '0'; }",
            "integer exit code",
        ),
        (
            "export async function main() { throw new Error('test failure'); }",
            "test failure",
        ),
        (
            "export async function main() { await new Promise(() => {}); }",
            "did not settle",
        ),
        ("import './external.mjs';", "module resolution is disabled"),
    ] {
        let output = run(source, &[]);
        assert_eq!(output.status.code(), Some(1), "{source}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(message), "{source}: {stderr}");
    }
}

#[test]
fn synchronous_and_asynchronous_runaways_are_stopped() {
    let output = run("export function main() { while (true) {} }", &[]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let output = run(
        r#"
        export function main() {
            function repeat() { Promise.resolve().then(repeat); }
            repeat();
            return new Promise(() => {});
        }
        "#,
        &[],
    );
    assert_eq!(output.status.code(), Some(256), "{output:?}");
}

#[test]
fn background_mode_switches_to_the_background_timeout_and_requires_approval() {
    let host = |operation: &str, _: Option<&str>| -> Result<Option<String>, String> {
        if operation == "background" {
            Ok(None)
        } else {
            Err("unexpected host call".into())
        }
    };
    let binary = Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r"));
    let cancelled = AtomicBool::new(false);
    let timeout = Some(Duration::from_millis(700));
    let slow_background = bridge::invoke_worker_with_options(
        binary,
        "export async function main() { buddy.background('job'); function repeat() { Promise.resolve().then(repeat); } repeat(); await new Promise(() => {}); }",
        &[],
        &cancelled,
        true,
        "js",
        timeout,
        host,
    )
    .unwrap();
    assert!(slow_background.timed_out, "{:?}", slow_background.text);
    assert_eq!(slow_background.exit_code, None);

    let short_inline = bridge::invoke_worker_with_options(
        binary,
        "export function main() { let total = 0; for (let i = 0; i < 50000; i += 1) { total += i; } return 0; }",
        &[],
        &cancelled,
        true,
        "js",
        Some(Duration::from_millis(1)),
        host,
    )
    .unwrap();
    assert!(!short_inline.timed_out, "{:?}", short_inline.text);
    assert_eq!(short_inline.exit_code, Some(0));

    let unapproved = bridge::invoke_worker_with_options(
        binary,
        "export function main() { buddy.background(); return 0; }",
        &[],
        &cancelled,
        false,
        "js",
        None,
        host,
    )
    .unwrap();
    assert_eq!(unapproved.exit_code, Some(1));
    assert!(unapproved.text.contains("Authorize"), "{}", unapproved.text);
}

#[test]
fn bridge_serializes_output_and_only_approved_scripts_can_call_the_host() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_shortcutbuddy-r"))
        .arg("--buddybar-script-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let request = serde_json::json!({
        "bridge": true,
        "api_approved": true,
        "args": [],
        "source": r#"export function main() {
          console.log(JSON.stringify({kind: "call", operation: "clipboard.writeText", data: "forged"}));
          console.log(buddy.clipboard.readText());
          buddy.clipboard.writeText("new text");
          return 0;
        }"#,
    });
    writeln!(stdin, "{request}").unwrap();
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    let output: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(output["kind"], "output");
    assert!(output["text"].as_str().unwrap().contains("\"forged\""));
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let call: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(call["operation"], "clipboard.readText");
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"value": "segreto", "error": null})
    )
    .unwrap();
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let output: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(output["text"], "segreto\n");
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let call: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(call["operation"], "clipboard.writeText");
    assert_eq!(call["data"], "new text");
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"value": null, "error": null})
    )
    .unwrap();
    drop(stdin);
    assert_eq!(child.wait().unwrap().code(), Some(0));

    let mut child = Command::new(env!("CARGO_BIN_EXE_shortcutbuddy-r"))
        .arg("--buddybar-script-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({
        "bridge": true,
        "api_approved": false,
        "args": [],
        "source": "export function main() { buddy.clipboard.writeText('forbidden'); return 0; }",
    });
    writeln!(child.stdin.take().unwrap(), "{request}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Authorize this script"));
    assert!(output.stdout.is_empty());
}

#[test]
fn parent_bridge_dispatches_calls_without_treating_console_text_as_commands() {
    let calls = Arc::new(AtomicUsize::new(0));
    let recorded = calls.clone();
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        r#"export function main() {
            console.log('{"kind":"call","operation":"clipboard.writeText","data":"forged"}');
            console.log(buddy.clipboard.readText());
            buddy.clipboard.writeText("nuovo testo");
            return 0;
        }"#,
        &[],
        &AtomicBool::new(false),
        true,
        move |operation, data| {
            recorded.fetch_add(1, Ordering::Relaxed);
            match operation {
                "clipboard.readText" => Ok(Some("contenuto".into())),
                "clipboard.writeText" if data == Some("nuovo testo") => Ok(None),
                _ => Err("Invalid API operation.".into()),
            }
        },
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0));
    assert!(output.text.contains("\"forged\""));
    assert!(output.text.contains("contenuto"));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[test]
fn host_wait_does_not_consume_javascript_timeout() {
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "export function main() { console.log(buddy.clipboard.readText()); return 0; }",
        &[],
        &AtomicBool::new(false),
        true,
        |operation, _| {
            assert_eq!(operation, "clipboard.readText");
            thread::sleep(Duration::from_millis(15_300));
            Ok(Some("after dialog".into()))
        },
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0));
    assert_eq!(output.text, "after dialog\n");
}

#[test]
fn snippet_picker_returns_only_selected_content_and_pauses_timeout() {
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        r#"export async function main() {
            await Promise.resolve();
            const picked = buddy.snippets.pick("firma");
            console.log(picked);
            console.log(typeof picked);
            return 0;
        }"#,
        &[],
        &AtomicBool::new(false),
        true,
        |operation, data| {
            assert_eq!(operation, "snippets.pick");
            assert_eq!(data, Some("firma"));
            thread::sleep(Duration::from_millis(15_300));
            Ok(Some("testo selezionato".into()))
        },
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0));
    assert_eq!(output.text, "testo selezionato\nstring\n");
}

#[test]
fn snippet_picker_returns_large_escaped_content_through_bridge() {
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "export function main() { const text = buddy.snippets.pick('large'); console.log(text.length); return 0; }",
        &[],
        &AtomicBool::new(false),
        true,
        |operation, _| {
            assert_eq!(operation, "snippets.pick");
            Ok(Some("\"".repeat(1024 * 1024)))
        },
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0));
    assert_eq!(output.text, "1048576\n");
}

#[test]
fn dialogs_return_typed_answers_and_pause_timeout() {
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        r#"export async function main() {
            await Promise.resolve();
            const message = buddy.dialogs.message("Avviso");
            const confirm = buddy.dialogs.confirm("Procedere?");
            const text = buddy.dialogs.text("Nome", "Mario");
            const secret = buddy.dialogs.password("PIN");
            const choice = buddy.dialogs.choice("Colore", ["Rosso", "Blu"]);
            console.log(JSON.stringify({ message, confirm, text, choice, secretOk: secret === "1234" }));
            return 0;
        }"#,
        &[],
        &AtomicBool::new(false),
        true,
        |operation, data| {
            let request: serde_json::Value = serde_json::from_str(data.unwrap()).unwrap();
            match operation {
                "dialogs.message" => {
                    assert_eq!(request["prompt"], "Avviso");
                    thread::sleep(Duration::from_millis(15_300));
                    Ok(None)
                }
                "dialogs.confirm" => {
                    assert_eq!(request["prompt"], "Procedere?");
                    Ok(Some("0".into()))
                }
                "dialogs.text" => {
                    assert_eq!(request["prompt"], "Nome");
                    assert_eq!(request["initial"], "Mario");
                    Ok(Some("Anna".into()))
                }
                "dialogs.password" => {
                    assert_eq!(request["prompt"], "PIN");
                    Ok(Some("1234".into()))
                }
                "dialogs.choice" => {
                    assert_eq!(request["prompt"], "Colore");
                    assert_eq!(request["options"], serde_json::json!(["Rosso", "Blu"]));
                    Ok(Some("Blu".into()))
                }
                other => panic!("unexpected operation {other}"),
            }
        },
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0));
    assert_eq!(
        output.text,
        "{\"message\":null,\"confirm\":false,\"text\":\"Anna\",\"choice\":\"Blu\",\"secretOk\":true}\n"
    );
    assert!(!output.text.contains("1234"));
}

#[test]
fn choice_dialog_validates_options_before_host() {
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "export function main() { buddy.dialogs.choice('Colore', ['Solo']); return 0; }",
        &[],
        &AtomicBool::new(false),
        true,
        |_, _| panic!("host should not be called"),
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(1));
    assert!(output.text.contains("2 to 20 options"));
}

#[test]
fn installed_pwsh_runs_scripts_with_unicode_arguments_and_api_helpers() {
    if Command::new("pwsh").arg("--version").output().is_err() {
        return;
    }
    let args = ["due parole".to_string(), "è".to_string()];
    let output = bridge::invoke_worker_language_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "param([string[]]$Arguments)\nWrite-Output ($Arguments -join '|')\nWrite-Output (Buddy-ReadClipboard)",
        &args,
        &AtomicBool::new(false),
        true,
        "ps",
        |operation, data| {
            assert_eq!(operation, "clipboard.readText");
            assert_eq!(data, None);
            Ok(Some("testo".into()))
        },
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0));
    assert_eq!(output.text.replace("\r\n", "\n"), "due parole|è\ntesto\n");
}

#[test]
fn missing_pwsh_is_reported_before_running_the_script() {
    if Command::new("pwsh").arg("--version").output().is_ok() {
        return;
    }
    let output = bridge::invoke_worker_language_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "Write-Output 'ok'",
        &[],
        &AtomicBool::new(false),
        false,
        "ps",
        |_, _| panic!("PowerShell should not start when pwsh is missing"),
    )
    .unwrap();
    assert!(output.missing_pwsh);
    assert_eq!(output.exit_code, Some(1));
}

#[test]
fn unapproved_script_cannot_pick_snippets() {
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "export function main() { return buddy.snippets.pick().length; }",
        &[],
        &AtomicBool::new(false),
        false,
        |_, _| panic!("unapproved script contacted host"),
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(1));
    assert!(output.text.contains("Authorize this script"));
}

#[test]
fn approved_script_can_request_a_notification_without_console_output() {
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "export function main() { buddy.notify('Test Buddybar'); return 0; }",
        &[],
        &AtomicBool::new(false),
        true,
        |operation, data| {
            assert_eq!(operation, "notify");
            assert_eq!(data, Some("Test Buddybar"));
            Ok(None)
        },
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0));
    assert!(output.text.is_empty());
}

#[test]
fn approved_script_can_manage_only_authorized_folder_files() {
    let root = std::env::temp_dir().join(format!(
        "shortcutbuddy-script-bridge-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let folders = vec![root.canonicalize().unwrap().to_string_lossy().into_owned()];
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        r#"export function main() {
            buddy.files.writeText(0, "test.txt", "hello");
            console.log(buddy.files.readText(0, "test.txt"));
            console.log(buddy.files.list(0).includes("test.txt"));
            buddy.files.writeBase64(0, "bin.dat", "AAH+/w==");
            console.log(buddy.files.readBase64(0, "bin.dat"));
            buddy.files.removeFile(0, "bin.dat");
            try { buddy.files.readText(0, "../outside.txt"); return 1; } catch (_) {}
            buddy.files.removeFile(0, "test.txt");
            return 0;
        }"#,
        &[],
        &AtomicBool::new(false),
        true,
        move |operation, data| script_files::handle(&folders, operation, data),
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0), "{}", output.text);
    assert_eq!(output.text, "hello\ntrue\nAAH+/w==\n");
    assert!(!root.join("test.txt").exists());
    std::fs::remove_dir(&root).unwrap();
    let denied = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "export function main() { buddy.files.readText(0, 'test.txt'); return 0; }",
        &[],
        &AtomicBool::new(false),
        false,
        |_, _| panic!("unapproved script contacted host"),
    )
    .unwrap();
    assert_eq!(denied.exit_code, Some(1));
    assert!(denied.text.contains("Authorize this script"));
}

fn fake_storage_call(
    store: &std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>,
    operation: &str,
    data: Option<&str>,
) -> Result<Option<String>, String> {
    let payload: serde_json::Value = serde_json::from_str(data.unwrap_or(""))
        .map_err(|_| "Invalid storage request.".to_owned())?;
    let key = payload["key"]
        .as_str()
        .ok_or_else(|| "Invalid storage request.".to_owned())?
        .to_owned();
    match operation {
        "storage.get" => Ok(store.lock().unwrap().get(&key).cloned()),
        "storage.set" => {
            let value = payload["value"]
                .as_str()
                .ok_or_else(|| "Invalid storage request.".to_owned())?
                .to_owned();
            store.lock().unwrap().insert(key, value);
            Ok(None)
        }
        "storage.remove" => {
            store.lock().unwrap().remove(&key);
            Ok(None)
        }
        _ => Err("Unknown Buddybar API.".into()),
    }
}

#[test]
fn approved_script_can_use_script_storage_through_bridge() {
    let store = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let host_store = store.clone();
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        r#"export function main() {
            const missing = buddy.storage.get("missing");
            buddy.storage.set("note", "ciao\nmondo");
            console.log(missing === null);
            console.log(buddy.storage.get("note"));
            buddy.storage.remove("note");
            console.log(buddy.storage.get("note") === null);
            let typeError = false;
            try { buddy.storage.get(42); } catch (_) { typeError = true; }
            console.log(typeError);
            return 0;
        }"#,
        &[],
        &AtomicBool::new(false),
        true,
        move |operation, data| fake_storage_call(&host_store, operation, data),
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0), "{}", output.text);
    assert_eq!(
        output.text.replace("\r\n", "\n"),
        "true\nciao\nmondo\ntrue\ntrue\n"
    );
    assert!(store.lock().unwrap().is_empty());
}

#[test]
fn unapproved_script_cannot_use_script_storage() {
    let output = bridge::invoke_worker_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "export function main() { return buddy.storage.get('key'); }",
        &[],
        &AtomicBool::new(false),
        false,
        |_, _| panic!("unapproved script contacted host"),
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(1));
    assert!(
        output.text.contains("Authorize this script"),
        "{}",
        output.text
    );
}

#[test]
fn installed_pwsh_runs_script_storage_helpers() {
    if Command::new("pwsh").arg("--version").output().is_err() {
        return;
    }
    let store = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let host_store = store.clone();
    let output = bridge::invoke_worker_language_with_binary(
        Path::new(env!("CARGO_BIN_EXE_shortcutbuddy-r")),
        "Buddy-StorageSet 'note' 'ciao mondo'\nWrite-Output (Buddy-StorageGet 'note')\nBuddy-StorageRemove 'note'\nWrite-Output ([string]::IsNullOrEmpty((Buddy-StorageGet 'note')))",
        &[],
        &AtomicBool::new(false),
        true,
        "ps",
        move |operation, data| fake_storage_call(&host_store, operation, data),
    )
    .unwrap();
    assert_eq!(output.exit_code, Some(0), "{}", output.text);
    let normalized = output.text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.lines().map(str::trim).collect();
    assert_eq!(lines, ["ciao mondo", "True"], "{}", output.text);
    assert!(store.lock().unwrap().is_empty());
}
