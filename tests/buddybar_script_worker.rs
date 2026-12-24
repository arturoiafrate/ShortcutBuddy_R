#![cfg(windows)]

use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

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
