use super::*;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use windows::Win32::UI::WindowsAndMessaging::{
    RegisterClassW, SW_SHOW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

const DEBUG_PORT_FILE: &str = "debug-port.txt";
const DEBUG_TARGET_CLASS: &str = "ShortcutBuddyDebugTarget";

thread_local! {
    static IN_REQUEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static PORT_FILE: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

pub(crate) fn in_request() -> bool {
    IN_REQUEST.with(|value| value.get())
}

pub(crate) fn cleanup() {
    if let Some(slot) = PORT_FILE.get()
        && let Ok(mut slot) = slot.lock()
        && let Some(path) = slot.take()
    {
        let _ = std::fs::remove_file(path);
    }
}

pub(crate) struct Config {
    pub(crate) real_io: bool,
    pub(crate) data_dir: PathBuf,
    pub(crate) language: Option<crate::lang::Lang>,
}

impl Config {
    pub(crate) fn from_args() -> Result<Option<Self>, Box<dyn std::error::Error>> {
        let mut debug = false;
        let mut real_io = false;
        let mut data_dir: Option<PathBuf> = None;
        let mut language: Option<crate::lang::Lang> = None;
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--debug" => debug = true,
                "--real-io" => real_io = true,
                "--data-dir" => {
                    let value = args.next().ok_or("--data-dir requires a directory path")?;
                    data_dir = Some(PathBuf::from(value));
                }
                value if value.starts_with("--data-dir=") => {
                    data_dir = Some(PathBuf::from(&value["--data-dir=".len()..]));
                }
                "--lang" => {
                    let value = args.next().ok_or("--lang requires it, en or auto")?;
                    match value.as_str() {
                        "it" => language = Some(crate::lang::Lang::Italian),
                        "en" => language = Some(crate::lang::Lang::English),
                        "auto" => language = None,
                        _ => return Err("--lang requires it, en or auto".into()),
                    }
                }
                value if value.starts_with("--lang=") => {
                    let value = &value["--lang=".len()..];
                    match value {
                        "it" => language = Some(crate::lang::Lang::Italian),
                        "en" => language = Some(crate::lang::Lang::English),
                        "auto" => language = None,
                        _ => return Err("--lang requires it, en or auto".into()),
                    }
                }
                _ => {}
            }
        }
        if !debug {
            if real_io || data_dir.is_some() || language.is_some() {
                return Err("--real-io, --data-dir and --lang require --debug".into());
            }
            return Ok(None);
        }
        let data_dir = data_dir.unwrap_or_else(|| std::env::temp_dir().join("ShortcutBuddyDebug"));
        Ok(Some(Self {
            real_io,
            data_dir,
            language,
        }))
    }

    pub(crate) fn prepare_database_path(&self) -> Result<PathBuf, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(&self.data_dir)?;
        let port_file = self.data_dir.join(DEBUG_PORT_FILE);
        if port_file.exists() {
            let _ = std::fs::remove_file(port_file);
        }
        Ok(self.data_dir.join("history.sqlite"))
    }
}

#[derive(Clone)]
pub(crate) struct Delivery {
    destination: Option<WindowId>,
    label: String,
    events: Vec<String>,
}

#[derive(Clone)]
pub(crate) enum MockClipboard {
    Empty,
    Text(String),
    Image {
        png: Vec<u8>,
        width: u32,
        height: u32,
    },
}

#[derive(Clone, Copy)]
pub(crate) struct MockImageMeta {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bytes: usize,
}

impl MockClipboard {
    pub(crate) fn as_text(&self) -> Option<String> {
        match self {
            Self::Empty => Some(String::new()),
            Self::Text(text) => Some(text.clone()),
            Self::Image { .. } => None,
        }
    }

    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Text(_) => "text",
            Self::Image { .. } => "image",
        }
    }

    pub(crate) fn image(&self) -> Option<MockImageMeta> {
        match self {
            Self::Image { png, width, height } => Some(MockImageMeta {
                width: *width,
                height: *height,
                bytes: png.len(),
            }),
            _ => None,
        }
    }
}

pub(crate) struct AiRequestLog {
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) question: String,
    pub(crate) token: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

pub(crate) struct HaActionLog {
    pub(crate) entity_id: String,
    pub(crate) service: String,
}

pub(crate) fn virtual_processes() -> Result<Vec<crate::processes::ProcessInfo>, ()> {
    with_runtime(|runtime| {
        runtime
            .debug
            .as_ref()
            .map(|debug| debug.processes.clone())
            .ok_or(())
    })
}

pub(crate) fn virtual_kill_process(
    target: &crate::processes::ProcessInfo,
) -> Result<(), crate::processes::KillFailure> {
    use crate::processes::KillFailure;
    with_runtime(|runtime| {
        let Some(debug) = runtime.debug.as_mut() else {
            return Err(KillFailure::Failed);
        };
        if debug.process_protected.contains(&target.pid) {
            return Err(KillFailure::Protected);
        }
        if debug.process_denied.contains(&target.pid) {
            return Err(KillFailure::AccessDenied);
        }
        let Some(index) = debug
            .processes
            .iter()
            .position(|process| process.pid == target.pid && process.started == target.started)
        else {
            return Err(KillFailure::NotFound);
        };
        debug.killed_processes.push(debug.processes.remove(index));
        Ok(())
    })
}

pub(crate) fn synthetic_ha_entities() -> Vec<crate::home_assistant::Entity> {
    let entity = |entity_id: &str, name: &str, state: &str, unit: Option<&str>| {
        crate::home_assistant::Entity {
            entity_id: entity_id.into(),
            name: name.into(),
            state: state.into(),
            unit: unit.map(str::to_owned),
            last_changed: None,
        }
    };
    vec![
        entity("light.lume_soggiorno", "Lume soggiorno", "on", None),
        entity("sensor.temperatura", "Temperatura", "21.5", Some("°C")),
        entity("script.buonanotte", "Buonanotte", "off", None),
        entity("automation.allarme", "Allarme", "on", None),
        entity("zone.casa", "Casa", "2", None),
        entity("person.marco", "Marco", "Casa", None),
        entity("lock.porta", "Porta", "locked", None),
    ]
}

pub(crate) struct Runtime {
    pub(crate) real_io: bool,
    pub(crate) foreground: Option<WindowId>,
    pub(crate) windows: HashMap<isize, String>,
    pub(crate) next_window: isize,
    pub(crate) held_keys: HashSet<u32>,
    pub(crate) clipboard: MockClipboard,
    pub(crate) delivered: Vec<Delivery>,
    pub(crate) opened: Vec<String>,
    pub(crate) shell_launches: Vec<(&'static str, Option<String>)>,
    pub(crate) inline_shell_runs: Vec<(&'static str, String)>,
    pub(crate) script_runs: Vec<(String, Vec<String>)>,
    pub(crate) ai_requests: Vec<AiRequestLog>,
    pub(crate) ha_actions: Vec<HaActionLog>,
    pub(crate) ha_network_fail: bool,
    pub(crate) shell_unavailable: bool,
    pub(crate) processes: Vec<crate::processes::ProcessInfo>,
    pub(crate) process_protected: HashSet<u32>,
    pub(crate) process_denied: HashSet<u32>,
    pub(crate) killed_processes: Vec<crate::processes::ProcessInfo>,
    pub(crate) real_target: Option<isize>,
}

impl Runtime {
    pub(crate) fn new(real_io: bool) -> Self {
        Self {
            real_io,
            foreground: None,
            windows: HashMap::new(),
            next_window: 1,
            held_keys: HashSet::new(),
            clipboard: MockClipboard::Empty,
            delivered: Vec::new(),
            opened: Vec::new(),
            shell_launches: Vec::new(),
            inline_shell_runs: Vec::new(),
            script_runs: Vec::new(),
            ai_requests: Vec::new(),
            ha_actions: Vec::new(),
            ha_network_fail: false,
            shell_unavailable: false,
            processes: vec![
                crate::processes::ProcessInfo {
                    pid: 4,
                    name: "System".into(),
                    started: 4,
                },
                crate::processes::ProcessInfo {
                    pid: 4100,
                    name: "notepad.exe".into(),
                    started: 4100,
                },
                crate::processes::ProcessInfo {
                    pid: 4200,
                    name: "chrome.exe".into(),
                    started: 4200,
                },
                crate::processes::ProcessInfo {
                    pid: 4201,
                    name: "chrome.exe".into(),
                    started: 4201,
                },
                crate::processes::ProcessInfo {
                    pid: 4300,
                    name: "explorer.exe".into(),
                    started: 4300,
                },
                crate::processes::ProcessInfo {
                    pid: 4400,
                    name: "locked.exe".into(),
                    started: 4400,
                },
            ],
            process_protected: HashSet::from([4]),
            process_denied: HashSet::from([4400]),
            killed_processes: Vec::new(),
            real_target: None,
        }
    }

    pub(crate) fn record_opened(&mut self, uri: &str) {
        self.opened.push(uri.to_owned());
    }

    pub(super) fn inline_shell(
        &mut self,
        terminal: ShellTerminal,
        command: &str,
    ) -> Result<shell::Output, ()> {
        if self.shell_unavailable {
            return Err(());
        }
        self.inline_shell_runs
            .push((terminal.as_str(), command.into()));
        Ok(shell::Output {
            text: command
                .strip_prefix("echo ")
                .unwrap_or("simulated error")
                .into(),
            exit_code: Some(u32::from(!command.starts_with("echo "))),
            truncated: false,
        })
    }

    pub(super) fn run_script(&mut self, name: String, args: Vec<String>) -> shell::Output {
        self.script_runs.push((name, args.clone()));
        shell::Output {
            text: if args.is_empty() {
                "script completed".into()
            } else {
                args.join("\n")
            },
            exit_code: Some(0),
            truncated: false,
        }
    }

    pub(crate) fn key_down(&self, vk: u32) -> bool {
        let any = |codes: &[u32]| codes.iter().any(|code| self.held_keys.contains(code));
        match vk {
            value if value == VK_CONTROL.0 as u32 || value == 0xA2 || value == 0xA3 => {
                any(&[VK_CONTROL.0 as u32, 0xA2, 0xA3])
            }
            value if value == VK_SHIFT.0 as u32 || value == 0xA0 || value == 0xA1 => {
                any(&[VK_SHIFT.0 as u32, 0xA0, 0xA1])
            }
            0x12 | 0xA4 | 0xA5 => any(&[0x12, 0xA4, 0xA5]),
            0x5B | 0x5C => any(&[0x5B, 0x5C]),
            other => self.held_keys.contains(&other),
        }
    }

    pub(crate) fn set_key(&mut self, vk: u32, down: bool) {
        if down {
            self.held_keys.insert(vk);
        } else {
            self.held_keys.remove(&vk);
        }
    }

    pub(crate) fn record_delivery(
        &mut self,
        destination: Option<WindowId>,
        events: &[KeyEvent],
        label: &str,
    ) {
        self.delivered.push(Delivery {
            destination,
            label: label.to_owned(),
            events: event_names(events),
        });
    }
}

pub(crate) fn start(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let port_file = config.data_dir.join(DEBUG_PORT_FILE);
    std::fs::write(&port_file, format!("{port}\n"))?;
    if let Some(slot) = PORT_FILE.get() {
        *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(port_file);
    } else {
        let _ = PORT_FILE.set(Mutex::new(Some(port_file)));
    }
    eprintln!(
        "[debug] mode={} data-dir={} listening=http://127.0.0.1:{port}",
        if config.real_io {
            "real-io"
        } else {
            "simulated"
        },
        config.data_dir.display()
    );
    let real_io = config.real_io;
    with_runtime(|runtime| {
        runtime.debug = Some(Runtime::new(real_io));
        let _ = runtime.monitor.resume();
    });
    thread::Builder::new()
        .name("shortcutbuddy-debug".into())
        .spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        if handle_connection(stream) {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        })?;
    Ok(())
}

fn event_names(events: &[KeyEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| {
            format!(
                "{} {}",
                key_name(event.key),
                if event.pressed { "down" } else { "up" }
            )
        })
        .collect()
}

fn key_name(key: ShortcutKey) -> String {
    match key {
        ShortcutKey::Control => "Ctrl".into(),
        ShortcutKey::Shift => "Shift".into(),
        ShortcutKey::Alt => "Alt".into(),
        ShortcutKey::Windows => "Win".into(),
        ShortcutKey::Letter(letter) => char::from(letter).to_string(),
        ShortcutKey::Digit(number) => number.to_string(),
        ShortcutKey::Function(number) => format!("F{number}"),
        ShortcutKey::Named(named) => match named {
            NamedKey::Backspace => "Backspace".into(),
            NamedKey::Tab => "Tab".into(),
            NamedKey::Enter => "Enter".into(),
            NamedKey::Escape => "Escape".into(),
            NamedKey::Space => "Space".into(),
            NamedKey::Delete => "Delete".into(),
            NamedKey::Insert => "Insert".into(),
            NamedKey::Home => "Home".into(),
            NamedKey::End => "End".into(),
            NamedKey::PageUp => "PageUp".into(),
            NamedKey::PageDown => "PageDown".into(),
            NamedKey::Left => "Left".into(),
            NamedKey::Up => "Up".into(),
            NamedKey::Right => "Right".into(),
            NamedKey::Down => "Down".into(),
            NamedKey::NumpadAdd => "NumpadAdd".into(),
            NamedKey::NumpadSubtract => "NumpadSubtract".into(),
            NamedKey::NumpadDivide => "NumpadDivide".into(),
        },
        ShortcutKey::Symbol(symbol) => symbol.to_string(),
    }
}

fn on_ui<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (sender, receiver) = mpsc::channel();
    slint::invoke_from_event_loop(move || {
        IN_REQUEST.with(|value| value.set(true));
        let result = f();
        IN_REQUEST.with(|value| value.set(false));
        let _ = sender.send(result);
    })
    .map_err(|error| error.to_string())?;
    receiver
        .recv_timeout(Duration::from_secs(20))
        .map_err(|error| error.to_string())
}

enum Outcome {
    Ready(Value),
    Wait(u64),
    Quit(Value),
}

fn handle_connection(mut stream: TcpStream) -> bool {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return false,
            Ok(count) => {
                buffer.extend_from_slice(&chunk[..count]);
                if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                    header_end = position + 4;
                    break;
                }
                if buffer.len() > 64 * 1024 {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
    let header = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = header.split("\r\n");
    let mut request_line = lines.next().unwrap_or("").split_whitespace();
    let method = request_line.next().unwrap_or("").to_owned();
    let path = request_line.next().unwrap_or("").to_owned();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = buffer[header_end..].to_vec();
    while body.len() < content_length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => body.extend_from_slice(&chunk[..count]),
            Err(_) => return false,
        }
    }
    let body = &body[..content_length.min(body.len())];

    let (status, outcome) = match (method.as_str(), path.as_str()) {
        ("GET", "/state") => match on_ui(snapshot) {
            Ok(state) => (200, Outcome::Ready(state)),
            Err(error) => (500, Outcome::Ready(json!({"ok": false, "error": error}))),
        },
        ("POST", "/command") => match serde_json::from_slice::<Value>(body) {
            Ok(request) => execute_command(request),
            Err(error) => (
                400,
                Outcome::Ready(json!({"ok": false, "error": format!("invalid JSON: {error}")})),
            ),
        },
        _ => (
            404,
            Outcome::Ready(json!({"ok": false, "error": "use GET /state or POST /command"})),
        ),
    };

    match outcome {
        Outcome::Ready(response) => {
            write_response(&mut stream, status, &response);
            false
        }
        Outcome::Wait(ms) => {
            thread::sleep(Duration::from_millis(ms));
            write_response(&mut stream, 200, &json!({"ok": true, "waited_ms": ms}));
            false
        }
        Outcome::Quit(response) => {
            write_response(&mut stream, 200, &response);
            let _ = stream.flush();
            QUIT_REQUESTED.store(true, Ordering::Relaxed);
            let _ = slint::invoke_from_event_loop(exit_application);
            true
        }
    }
}

fn write_response(stream: &mut TcpStream, status: u16, body: &Value) {
    let text = body.to_string();
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Internal Server Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn execute_command(request: Value) -> (u16, Outcome) {
    let Some(cmd) = request["cmd"].as_str() else {
        return (
            400,
            Outcome::Ready(json!({"ok": false, "error": "missing cmd"})),
        );
    };
    match cmd {
        "wait" => {
            let ms = request["ms"].as_u64().unwrap_or(0).min(60_000);
            (200, Outcome::Wait(ms))
        }
        "quit" => (200, Outcome::Quit(json!({"ok": true}))),
        _ => match on_ui(move || run_command(request)) {
            Ok(response) => (200, Outcome::Ready(response)),
            Err(error) => (500, Outcome::Ready(json!({"ok": false, "error": error}))),
        },
    }
}

fn ok_with(result: Value) -> Value {
    json!({"ok": true, "result": result})
}

fn run_command(request: Value) -> Value {
    let response = match request["cmd"].as_str().unwrap_or("") {
        "state" => ok_with(snapshot()),
        "key" => command_key(&request),
        "type" => command_type(&request),
        "focus" => command_focus(&request),
        "foreground" => command_foreground(&request),
        "close-window" => command_close_window(&request),
        "clipboard-set" => command_clipboard_set(&request),
        "clipboard-get" => ok_with(clipboard_status()),
        "action" => match run_action(&request) {
            Ok(result) => ok_with(result),
            Err(error) => json!({"ok": false, "error": error}),
        },
        "target-reset" => {
            reset_target_log();
            ok_with(Value::Null)
        }
        "open-buddybar" => {
            open_buddybar();
            ok_with(snapshot())
        }
        "buddybar-query" => {
            handle_buddybar_action(1, 0, request["query"].as_str().unwrap_or("").into());
            ok_with(snapshot())
        }
        "buddybar-select" => {
            handle_buddybar_action(2, request["index"].as_i64().unwrap_or(0) as i32, "".into());
            ok_with(snapshot())
        }
        "buddybar-close" => {
            close_buddybar();
            ok_with(snapshot())
        }
        "notification-show" => match request["text"].as_str() {
            None => json!({"ok": false, "error": "missing text"}),
            Some(text) if validate_notification_text(text).is_err() => {
                json!({"ok": false, "error": "invalid notification text"})
            }
            Some(text) => match show_script_notification(text) {
                Ok(()) => ok_with(Value::Null),
                Err(()) => json!({"ok": false, "error": "could not show notification"}),
            },
        },
        "notification-click" => {
            activate_script_notification();
            ok_with(Value::Null)
        }
        "notification-viewer-copy" => {
            copy_notification_viewer();
            ok_with(Value::Null)
        }
        "notification-viewer-close" => {
            close_notification_viewer();
            ok_with(Value::Null)
        }
        "notification-viewer-cancel" => {
            cancel_notification_viewer_job();
            ok_with(Value::Null)
        }
        "background-complete" => {
            let token = with_runtime(|runtime| {
                runtime.background_jobs.last().map(|job| job.cancel.clone())
            });
            match token {
                Some(token) => {
                    let exit_code = request["exit_code"]
                        .as_u64()
                        .map(|code| code as u32)
                        .unwrap_or(0);
                    let text = request["text"]
                        .as_str()
                        .unwrap_or("background done")
                        .to_owned();
                    finish_script_run(
                        &token,
                        Ok(shell::Output {
                            text,
                            exit_code: Some(exit_code),
                            truncated: false,
                        }),
                    );
                    ok_with(Value::Null)
                }
                None => json!({"ok": false, "error": "no background job"}),
            }
        }
        "ai-respond" => {
            let requested = request["index"].as_u64().map(|value| value as usize);
            let token = with_runtime(|runtime| {
                let debug = runtime.debug.as_ref()?;
                let index = requested.unwrap_or_else(|| debug.ai_requests.len().saturating_sub(1));
                debug
                    .ai_requests
                    .get(index)
                    .map(|request| request.token.clone())
            });
            match token {
                Some(token) => {
                    let result = if let Some(error) = request["error"].as_str() {
                        Err(error.to_owned())
                    } else {
                        Ok(crate::ai::AiAnswer {
                            title: request["title"].as_str().unwrap_or("").to_owned(),
                            answer: request["answer"].as_str().unwrap_or("").to_owned(),
                        })
                    };
                    finish_ai_ask(token, result);
                    ok_with(snapshot())
                }
                None => json!({"ok": false, "error": "no AI request"}),
            }
        }
        other => json!({"ok": false, "error": format!("unknown cmd: {other}")}),
    };
    flush_writer_for_debug();
    response
}

struct KeySpec {
    vk: u32,
    text: String,
}

fn slint_key(key: slint::platform::Key) -> String {
    let text: slint::SharedString = key.into();
    text.to_string()
}

fn key_spec(name: &str) -> Option<KeySpec> {
    let special = |vk: u32, key: slint::platform::Key| {
        Some(KeySpec {
            vk,
            text: slint_key(key),
        })
    };
    let name_lower = name.to_ascii_lowercase();
    match name_lower.as_str() {
        "ctrl" | "control" => special(VK_CONTROL.0 as u32, slint::platform::Key::Control),
        "shift" => special(VK_SHIFT.0 as u32, slint::platform::Key::Shift),
        "alt" => special(0x12, slint::platform::Key::Alt),
        "win" | "windows" | "meta" => special(0x5B, slint::platform::Key::Meta),
        "enter" | "return" => special(VK_RETURN.0 as u32, slint::platform::Key::Return),
        "esc" | "escape" => special(VK_ESCAPE.0 as u32, slint::platform::Key::Escape),
        "tab" => special(VK_TAB.0 as u32, slint::platform::Key::Tab),
        "space" | "spacebar" => special(VK_SPACE.0 as u32, slint::platform::Key::Space),
        "backspace" | "back" => special(VK_BACK.0 as u32, slint::platform::Key::Backspace),
        "delete" | "del" => special(VK_DELETE.0 as u32, slint::platform::Key::Delete),
        "insert" | "ins" => special(VK_INSERT.0 as u32, slint::platform::Key::Insert),
        "up" | "uparrow" => special(VK_UP.0 as u32, slint::platform::Key::UpArrow),
        "down" | "downarrow" => special(VK_DOWN.0 as u32, slint::platform::Key::DownArrow),
        "left" | "leftarrow" => special(VK_LEFT.0 as u32, slint::platform::Key::LeftArrow),
        "right" | "rightarrow" => special(VK_RIGHT.0 as u32, slint::platform::Key::RightArrow),
        "home" => special(0x24, slint::platform::Key::Home),
        "end" => special(0x23, slint::platform::Key::End),
        "pageup" | "pgup" => special(0x21, slint::platform::Key::PageUp),
        "pagedown" | "pgdn" => special(0x22, slint::platform::Key::PageDown),
        _ => function_key(&name_lower).or_else(|| single_key(name)),
    }
}

fn function_key(name: &str) -> Option<KeySpec> {
    use slint::platform::Key;
    let number: u8 = name.strip_prefix('f')?.parse().ok()?;
    let (vk, text) = match number {
        1 => (0x70, Key::F1),
        2 => (0x71, Key::F2),
        3 => (0x72, Key::F3),
        4 => (0x73, Key::F4),
        5 => (0x74, Key::F5),
        6 => (0x75, Key::F6),
        7 => (0x76, Key::F7),
        8 => (0x77, Key::F8),
        9 => (0x78, Key::F9),
        10 => (0x79, Key::F10),
        11 => (0x7A, Key::F11),
        12 => (0x7B, Key::F12),
        13 => (0x7C, Key::F13),
        14 => (0x7D, Key::F14),
        15 => (0x7E, Key::F15),
        16 => (0x7F, Key::F16),
        17 => (0x80, Key::F17),
        18 => (0x81, Key::F18),
        19 => (0x82, Key::F19),
        20 => (0x83, Key::F20),
        21 => (0x84, Key::F21),
        22 => (0x85, Key::F22),
        23 => (0x86, Key::F23),
        24 => (0x87, Key::F24),
        _ => return None,
    };
    Some(KeySpec {
        vk,
        text: slint_key(text),
    })
}

fn single_key(name: &str) -> Option<KeySpec> {
    let mut chars = name.chars();
    let character = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let upper = character.to_ascii_uppercase();
    let (vk, text) = if upper.is_ascii_alphabetic() {
        (upper as u32, character.to_ascii_lowercase().to_string())
    } else if character.is_ascii_digit() {
        (character as u32, character.to_string())
    } else {
        let vk = match character {
            ' ' => 0x20,
            '+' | '=' => 0xBB,
            ',' => 0xBC,
            '-' => 0xBD,
            '.' => 0xBE,
            '/' => 0xBF,
            '`' => 0xC0,
            '[' => 0xDB,
            '\\' => 0xDC,
            ']' => 0xDD,
            ';' => 0xBA,
            '\'' => 0xDE,
            _ => return None,
        };
        (vk, character.to_string())
    };
    Some(KeySpec { vk, text })
}

fn slint_target() -> Option<&'static str> {
    with_runtime(|runtime| {
        if runtime.buddybar_visible {
            Some("buddybar")
        } else if runtime.catalog_editor_visible {
            Some("catalog-editor")
        } else if runtime.snippet_editor_visible {
            Some("snippet-editor")
        } else if runtime.settings_visible && runtime.settings_script_draft.is_some() {
            Some("settings-script")
        } else if runtime.history_visible {
            Some("history")
        } else if runtime.session.is_visible() {
            Some("overlay")
        } else {
            None
        }
    })
}

fn dispatch_to_slint(target: &str, text: &str, down: bool) {
    match target {
        "buddybar" => ui::dispatch_buddybar_key(text, down),
        "catalog-editor" => ui::dispatch_catalog_key(text, down),
        "snippet-editor" | "history" => ui::dispatch_history_key(text, down),
        "settings-script" => ui::dispatch_settings_key(text, down),
        "overlay" => ui::dispatch_overlay_key(text, down),
        _ => {}
    }
}

fn send_key(spec: &KeySpec, down: bool) -> bool {
    let swallow = process_key_event(spec.vk, 0, down, false);
    if !swallow && let Some(target) = slint_target() {
        dispatch_to_slint(target, &spec.text, down);
    }
    swallow
}

fn command_key(request: &Value) -> Value {
    let Some(name) = request["key"].as_str() else {
        return json!({"ok": false, "error": "missing key"});
    };
    let Some(spec) = key_spec(name) else {
        return json!({"ok": false, "error": format!("unknown key: {name}")});
    };
    let action = request["action"].as_str().unwrap_or("tap");
    let swallowed = match action {
        "down" => vec![send_key(&spec, true)],
        "up" => vec![send_key(&spec, false)],
        "tap" => {
            let down = send_key(&spec, true);
            let up = send_key(&spec, false);
            vec![down, up]
        }
        other => return json!({"ok": false, "error": format!("unknown key action: {other}")}),
    };
    ok_with(json!({"swallowed": swallowed}))
}

fn focus_field(field: &str) -> bool {
    match field {
        "snippet-title" | "snippet-content" | "snippet-tags" | "clipboard-content"
        | "clipboard-text" => ui::focus_snippet_field(field),
        "script-source" => ui::focus_script_source(),
        "app-name" | "display-name" | "filter" | "shortcut-filter" | "profile-filter"
        | "description" => ui::focus_catalog_field(field),
        _ => false,
    }
}

fn command_focus(request: &Value) -> Value {
    let Some(field) = request["field"].as_str() else {
        return json!({"ok": false, "error": "missing field"});
    };
    ok_with(json!({"focused": focus_field(field)}))
}

fn command_type(request: &Value) -> Value {
    let text = request["text"].as_str().unwrap_or("");
    if let Some(field) = request["field"].as_str()
        && !focus_field(field)
    {
        return json!({"ok": false, "error": format!("unknown field: {field}")});
    }
    let (
        catalog_visible,
        snippet_visible,
        script_visible,
        overlay_searching,
        history_visible,
        search_open,
    ) = with_runtime(|runtime| {
        (
            runtime.catalog_editor_visible,
            runtime.snippet_editor_visible,
            runtime.settings_visible && runtime.settings_script_draft.is_some(),
            runtime.session.is_searching(),
            runtime.history_visible,
            runtime.history_search_open,
        )
    });
    let target = if catalog_visible {
        "catalog-editor"
    } else if snippet_visible {
        "snippet-editor"
    } else if script_visible {
        "settings-script"
    } else if overlay_searching {
        "overlay-search"
    } else if history_visible && search_open {
        "history-search"
    } else {
        "none"
    };
    match target {
        "catalog-editor" | "snippet-editor" | "settings-script" => {
            for character in text.chars() {
                let piece = character.to_string();
                dispatch_to_slint(target, &piece, true);
                dispatch_to_slint(target, &piece, false);
            }
        }
        "overlay-search" => {
            change_search_query(|query| query.push_str(text));
        }
        "history-search" => {
            with_runtime(|runtime| {
                reset_quick_state(runtime);
                if runtime.snippet_mode {
                    runtime.snippet_query.push_str(text);
                } else {
                    runtime.history_query.push_str(text);
                }
                runtime.history_search_focused = true;
            });
            update_history_view();
        }
        _ => {}
    }
    ok_with(json!({"target": target, "typed": text}))
}

fn clipboard_status() -> Value {
    let virtual_state = with_runtime(|runtime| {
        runtime
            .debug
            .as_ref()
            .filter(|debug| !debug.real_io)
            .map(|debug| (debug.clipboard.kind(), debug.clipboard.image()))
    });
    if let Some((kind, image)) = virtual_state {
        return json!({
            "text": app_clipboard_read(),
            "kind": kind,
            "image": image.map(|info| json!({
                "width": info.width,
                "height": info.height,
                "bytes": info.bytes,
            })),
        });
    }
    let text = app_clipboard_read();
    json!({
        "kind": if text.is_some() { "text" } else { "empty" },
        "text": text,
        "image": Value::Null,
    })
}

fn synthetic_image(request: &Value) -> Result<(Vec<u8>, u32, u32), String> {
    let width = request["width"].as_u64().unwrap_or(64);
    let height = request["height"].as_u64().unwrap_or(64);
    if request["header_only"].as_bool().unwrap_or(false) {
        let width = u32::try_from(width).map_err(|_| "width out of range")?;
        let height = u32::try_from(height).map_err(|_| "height out of range")?;
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[8..12].copy_from_slice(&13u32.to_be_bytes());
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        return Ok((png, width, height));
    }
    if width == 0
        || height == 0
        || width > 4096
        || height > 4096
        || width * height > 4 * 1024 * 1024
    {
        return Err("synthetic image dimensions must fit 1..=4096 and at most 4 MP".into());
    }
    let (width, height) = (width as u32, height as u32);
    let seed = request["seed"].as_u64().unwrap_or(0) as u8;
    let image = image::RgbaImage::from_fn(width, height, |x, y| {
        image::Rgba([
            (x as u8).wrapping_add(seed),
            (y as u8).wrapping_mul(3).wrapping_add(seed),
            ((x + y) as u8).wrapping_add(seed.wrapping_mul(7)),
            if (x + y) % 2 == 0 { 255 } else { 128 },
        ])
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|error| format!("could not encode synthetic PNG: {error}"))?;
    Ok((png, width, height))
}

fn command_clipboard_set(request: &Value) -> Value {
    if let Some(image_request) = request.get("image") {
        let real_io =
            with_runtime(|runtime| runtime.debug.as_ref().is_some_and(|debug| debug.real_io));
        let (png, width, height) = match synthetic_image(image_request) {
            Ok(image) => image,
            Err(error) => return json!({"ok": false, "error": error}),
        };
        if real_io {
            let written = if image_request["dib_only"].as_bool().unwrap_or(false) {
                images::png_to_dib(&png)
                    .ok_or(())
                    .and_then(|dib| write_dib_only_to_clipboard(&dib))
            } else {
                set_clipboard_image(&png)
            };
            if written.is_err() {
                return json!({"ok": false, "error": "could not write the real clipboard image"});
            }
            if let Some(raw) = read_clipboard_image(None) {
                capture_clipboard_raw_image(raw, clipboard_source_excluded(app_foreground()));
            }
            return ok_with(Value::Null);
        }
        #[cfg(debug_assertions)]
        with_runtime(|runtime| {
            if let Some(debug) = runtime.debug.as_mut() {
                debug.clipboard = MockClipboard::Image {
                    png: png.clone(),
                    width,
                    height,
                };
            }
        });
        capture_clipboard_image(png, clipboard_source_excluded(app_foreground()));
        return ok_with(Value::Null);
    }
    let Some(text) = request["text"].as_str() else {
        return json!({"ok": false, "error": "missing text"});
    };
    if !app_is_virtual() {
        let written =
            with_runtime(|runtime| runtime.debug.as_ref().is_some_and(|debug| debug.real_io));
        if written && set_clipboard_text(text).is_err() {
            return json!({"ok": false, "error": "could not write the real clipboard"});
        }
    }
    #[cfg(debug_assertions)]
    with_runtime(|runtime| {
        if let Some(debug) = runtime.debug.as_mut()
            && !debug.real_io
        {
            debug.clipboard = MockClipboard::Text(text.to_owned());
        }
    });
    capture_clipboard_text(text.to_owned(), clipboard_source_excluded(app_foreground()));
    ok_with(Value::Null)
}

fn notify_foreground_changed(foreground: WindowId) {
    let history_open = with_runtime(|runtime| runtime.history_visible);
    if history_open {
        close_history();
    }
    let buddybar_open = with_runtime(|runtime| {
        runtime.buddybar_visible
            && !runtime.buddybar_activating
            && Some(foreground.0) != ui::buddybar_hwnd()
    });
    if buddybar_open {
        close_buddybar();
    }
    apply_foreground_to_session(Some(foreground));
}

fn command_foreground(request: &Value) -> Value {
    let real_io = with_runtime(|runtime| runtime.debug.as_ref().is_some_and(|debug| debug.real_io));
    if let Some(id) = request["id"].as_i64() {
        let window = WindowId(id as isize);
        if !app_window_exists(window) {
            return json!({"ok": false, "error": format!("unknown window id {id}")});
        }
        if real_io && !force_foreground(window) {
            return json!({"ok": false, "error": "Windows refused to activate the window"});
        }
        notify_foreground_changed(window);
        return ok_with(json!({"id": window.0}));
    }
    let Some(exe) = request["exe"].as_str() else {
        return json!({"ok": false, "error": "missing exe or id"});
    };
    let window = if real_io {
        create_or_reuse_real_target(exe)
    } else {
        Ok(with_runtime(|runtime| {
            let debug = runtime.debug.as_mut().expect("debug runtime");
            let raw = debug.next_window;
            debug.next_window += 1;
            debug.windows.insert(raw, exe.to_owned());
            let window = WindowId(raw);
            debug.foreground = Some(window);
            window
        }))
    };
    let window = match window {
        Ok(window) => window,
        Err(error) => return json!({"ok": false, "error": error}),
    };
    if real_io && !force_foreground(window) {
        return json!({"ok": false, "error": "Windows refused to activate the debug target window"});
    }
    notify_foreground_changed(window);
    ok_with(json!({"id": window.0, "exe": exe}))
}

fn command_close_window(request: &Value) -> Value {
    let id = request["id"].as_i64().map(|value| value as isize);
    let target = match id {
        Some(raw) => Some(WindowId(raw)),
        None => app_foreground(),
    };
    let Some(target) = target else {
        return json!({"ok": false, "error": "no foreground window to close"});
    };
    let real_io = with_runtime(|runtime| runtime.debug.as_ref().is_some_and(|debug| debug.real_io));
    if real_io {
        if !unsafe { IsWindow(Some(HWND(target.0 as *mut _))).as_bool() } {
            return json!({"ok": false, "error": "window does not exist"});
        }
        unsafe {
            let _ = DestroyWindow(HWND(target.0 as *mut _));
        }
        let still_real_target = with_runtime(|runtime| {
            runtime
                .debug
                .as_ref()
                .is_some_and(|debug| debug.real_target == Some(target.0))
        });
        if still_real_target {
            reset_target_log();
            with_runtime(|runtime| {
                if let Some(debug) = runtime.debug.as_mut() {
                    debug.real_target = None;
                }
            });
        }
    }
    with_runtime(|runtime| {
        if let Some(debug) = runtime.debug.as_mut() {
            debug.windows.remove(&target.0);
            if debug.foreground == Some(target) {
                debug.foreground = None;
            }
        }
    });
    let history_open = with_runtime(|runtime| runtime.history_visible);
    if history_open {
        close_history();
    }
    let foreground = app_foreground();
    apply_foreground_to_session(foreground);
    ok_with(json!({"closed": target.0}))
}

fn run_action(request: &Value) -> Result<Value, String> {
    let Some(name) = request["name"].as_str() else {
        return Err("missing action name".into());
    };
    let index = request["index"].as_i64().unwrap_or(-1) as i32;
    let text = request["text"].as_str().unwrap_or("");
    let text2 = request["text2"].as_str().unwrap_or("");
    let text3 = request["text3"].as_str().unwrap_or("");
    match name {
        "open-history" => open_history(),
        "open-buddybar" => open_buddybar(),
        "buddybar-query" => handle_buddybar_action(1, 0, text.into()),
        "buddybar-select" => handle_buddybar_action(2, index, "".into()),
        "buddybar-script-approve" => handle_buddybar_action(5, 0, text.into()),
        "buddybar-script-refuse" => handle_buddybar_action(6, 0, "".into()),
        "buddybar-script-add-folder" => handle_buddybar_action(7, 0, text.into()),
        "buddybar-script-remove-folder" => handle_buddybar_action(8, index, "".into()),
        "settings-revoke-script-permissions" => handle_settings_action(60, index, "", ""),
        "settings-open-script-examples" => handle_settings_action(61, 0, "", ""),
        "buddybar-close" => close_buddybar(),
        "buddybar-shell-unavailable" => with_runtime(|runtime| {
            if let Some(debug) = runtime.debug.as_mut() {
                debug.shell_unavailable = index == 1;
            }
        }),
        "buddybar-ha-network-fail" => with_runtime(|runtime| {
            if let Some(debug) = runtime.debug.as_mut() {
                debug.ha_network_fail = index == 1;
            }
        }),
        "settings-toggle-buddybar-ha" => handle_settings_action(74, 0, "", ""),
        "settings-toggle-buddybar-ha-keep-open" => handle_settings_action(76, 0, "", ""),
        "settings-test-ha-connection" => handle_settings_action(75, 0, "", ""),
        "settings-set-ha-prefix" => {
            return save_ha_prefix(text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-set-ha-url-internal" => {
            return save_ha_url(true, text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-set-ha-url-external" => {
            return save_ha_url(false, text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-set-ha-token" => {
            return save_ha_token(text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-remove-ha-token" => remove_ha_token(),
        "settings-toggle-buddybar-mode" => handle_settings_action(37, index, "", ""),
        "settings-toggle-buddybar" => handle_settings_action(36, 0, "", ""),
        "settings-toggle-buddybar-content" => handle_settings_action(38, 0, "", ""),
        "settings-toggle-buddybar-apps" => handle_settings_action(39, 0, "", ""),
        "settings-toggle-buddybar-close" => handle_settings_action(40, 0, "", ""),
        "settings-toggle-buddybar-shell" => handle_settings_action(41, 0, "", ""),
        "settings-set-buddybar-shell-terminal" => handle_settings_action(42, index, "", ""),
        "settings-set-buddybar-shell-prefix" => {
            return save_shell_prefix(index, text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-toggle-buddybar-scripts" => handle_settings_action(43, 0, "", ""),
        "settings-toggle-buddybar-ai" => handle_settings_action(63, 0, "", ""),
        "settings-set-ai-provider" => handle_settings_action(64, index, "", ""),
        "settings-toggle-buddybar-web-search" => handle_settings_action(65, 0, "", ""),
        "settings-set-web-search-engine" => handle_settings_action(66, index, "", ""),
        "settings-set-web-search-prefix" => {
            return save_search_prefix(index, text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-toggle-buddybar-file-search" => handle_settings_action(67, 0, "", ""),
        "settings-set-file-search-backend" => handle_settings_action(68, index, "", ""),
        "settings-set-file-search-prefix" => {
            return save_file_search_prefix(text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-add-file-search-root" => {
            add_file_search_root(text);
        }
        "settings-remove-file-search-root" => handle_settings_action(70, index, "", ""),
        "settings-toggle-buddybar-kill" => handle_settings_action(77, 0, "", ""),
        "settings-set-kill-prefix" => {
            return save_kill_prefix(text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-set-ai-prefix" => {
            return save_ai_prefix(text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-set-ai-model" => {
            return save_ai_model(text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-set-ai-key" => {
            return save_ai_key(text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-remove-ai-key" => remove_ai_key(),
        "settings-new-script" => handle_settings_action(44, 0, "", ""),
        "settings-edit-script" => handle_settings_action(45, index, "", ""),
        "settings-cancel-script" => handle_settings_action(46, 0, "", ""),
        "settings-delete-script" => handle_settings_action(47, index, "", ""),
        "settings-confirm-script-delete" => handle_settings_action(48, 0, "", ""),
        "settings-cancel-script-delete" => handle_settings_action(49, 0, "", ""),
        "settings-edit-script-alias" => handle_settings_action(71, index, "", ""),
        "settings-save-script-alias" => {
            return apply_script_alias(text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-cancel-script-alias" => handle_settings_action(73, 0, "", ""),
        "settings-save-script" => {
            return save_script(
                text,
                "",
                text2,
                crate::storage::ScriptLanguage::JavaScript,
                text3,
            )
            .map(|()| Value::Null)
            .map_err(str::to_owned);
        }
        "settings-set-buddybar-script-prefix" => {
            return save_script_prefix(text)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "settings-set-expansion-date-format" => handle_settings_action(50, index, "", ""),
        "settings-set-expansion-time-format" => handle_settings_action(51, index, "", ""),
        "settings-toggle-expansion" => handle_settings_action(58, 0, "", ""),
        "settings-new-expansion" => handle_settings_action(52, 0, "", ""),
        "settings-edit-expansion" => handle_settings_action(53, index, "", ""),
        "settings-cancel-expansion" => handle_settings_action(54, 0, "", ""),
        "settings-delete-expansion" => handle_settings_action(55, index, "", ""),
        "settings-confirm-expansion-delete" => handle_settings_action(56, 0, "", ""),
        "settings-cancel-expansion-delete" => handle_settings_action(57, 0, "", ""),
        "settings-save-expansion" => {
            return save_expansion(text, text2)
                .map(|()| Value::Null)
                .map_err(str::to_owned);
        }
        "open-catalog-editor" => open_catalog_editor(),
        "open-settings" => open_settings(),
        "settings-tab" => handle_settings_action(0, index, "", ""),
        "settings-set-delay" => handle_settings_action(1, index, "", ""),
        "settings-set-scale" => handle_settings_action(2, index, "", ""),
        "settings-toggle-capture" => handle_settings_action(3, 0, "", ""),
        "settings-retention-step" => handle_settings_action(4, index, "", ""),
        "settings-max-entries-step" => handle_settings_action(5, index, "", ""),
        "settings-max-history-step" => handle_settings_action(6, index, "", ""),
        "settings-start-record" => handle_settings_action(7, index, "", ""),
        "settings-record-key" => handle_settings_action(8, index, text, text2),
        "settings-confirm-limit" => handle_settings_action(9, 0, "", ""),
        "settings-cancel-limit" => handle_settings_action(10, 0, "", ""),
        "settings-open-folder" => handle_settings_action(11, 0, "", ""),
        "settings-close" => handle_settings_action(12, 0, "", ""),
        "settings-add-shortcut-exclusion" => handle_settings_action(14, 0, text, ""),
        "settings-remove-shortcut-exclusion" => handle_settings_action(16, index, "", ""),
        "settings-add-clipboard-exclusion" => handle_settings_action(18, 0, text, ""),
        "settings-remove-clipboard-exclusion" => handle_settings_action(20, index, "", ""),
        "settings-open-github" => handle_settings_action(21, 0, "", ""),
        "settings-open-linkedin" => handle_settings_action(22, 0, "", ""),
        "settings-set-animations" => handle_settings_action(23, index, "", ""),
        "settings-set-language" => handle_settings_action(32, index, "", ""),
        "settings-set-theme" => handle_settings_action(62, index, "", ""),
        "settings-toggle-auto-update" => handle_settings_action(33, 0, "", ""),
        "settings-check-updates" => handle_settings_action(34, 0, "", ""),
        "settings-open-releases" => handle_settings_action(35, 0, "", ""),
        "settings-toggle-images" => handle_settings_action(24, 0, "", ""),
        "settings-pick-shortcut-window" => handle_settings_action(25, 0, "", ""),
        "settings-pick-clipboard-window" => handle_settings_action(26, 0, "", ""),
        "settings-finish-window-pick" => handle_settings_action(27, index, "", ""),
        "settings-cancel-window-pick" => handle_settings_action(28, 0, "", ""),
        "toggle-capture" => {
            toggle_capture();
        }
        "capture-pause" => pause_capture(),
        "capture-resume" => resume_capture(),
        "pause-monitor" => pause_monitor(),
        "resume-monitor" => resume_monitor(),
        "exit" => exit_application(),
        "history-mode-clipboard" => {
            handle_history_action(0, index, "".into(), "".into(), "".into())
        }
        "history-mode-snippet" => handle_history_action(1, index, "".into(), "".into(), "".into()),
        "snippet-new" => handle_history_action(2, index, "".into(), "".into(), "".into()),
        "snippet-edit" => handle_history_action(3, index, "".into(), "".into(), "".into()),
        "snippet-delete" => handle_history_action(4, index, "".into(), "".into(), "".into()),
        "snippet-save" => {
            let editor = ui::debug_snapshot_history();
            let title = editor["snippet_title"].as_str().unwrap_or("").to_owned();
            let content = editor["snippet_content"].as_str().unwrap_or("").to_owned();
            let tags = editor["snippet_tags"].as_str().unwrap_or("").to_owned();
            handle_history_action(5, -1, title.into(), content.into(), tags.into());
        }
        "snippet-editor-cancel" => handle_history_action(6, -1, "".into(), "".into(), "".into()),
        "clipboard-edit" => handle_history_action(13, index, "".into(), "".into(), "".into()),
        "clipboard-save" => {
            let editor = ui::debug_snapshot_history();
            let content = editor["clipboard_content"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            handle_history_action(5, -1, "".into(), content.into(), "".into());
        }
        "clipboard-cancel" => handle_history_action(6, -1, "".into(), "".into(), "".into()),
        "history-pin" => handle_history_action(20, -1, "".into(), "".into(), "".into()),
        "snippet-delete-confirm" => {
            handle_history_action(7, index, "".into(), "".into(), "".into())
        }
        "snippet-delete-cancel" => handle_history_action(8, index, "".into(), "".into(), "".into()),
        "quick-primary" => handle_quick_action(0, -1),
        "quick-menu-toggle" => handle_quick_action(1, -1),
        "quick-menu-close" => handle_quick_action(2, -1),
        "quick-menu-execute" => handle_quick_action(3, index),
        "quick-menu-up" => handle_quick_action(4, -1),
        "quick-menu-down" => handle_quick_action(5, -1),
        "history-close" => handle_history_action(9, -1, "".into(), "".into(), "".into()),
        "history-up" => handle_history_action(10, index, "".into(), "".into(), "".into()),
        "history-down" => handle_history_action(11, index, "".into(), "".into(), "".into()),
        "editor-select-profile" => handle_catalog_editor_action(0, index, "", ""),
        "editor-select-shortcut" => handle_catalog_editor_action(1, index, "", ""),
        "editor-filter" => handle_catalog_editor_action(2, 0, text, ""),
        "editor-save-profile" => {
            let editor = ui::debug_snapshot_catalog_editor();
            let app_name = editor["app_name"].as_str().unwrap_or("").to_owned();
            let display_name = editor["display_name"].as_str().unwrap_or("").to_owned();
            handle_catalog_editor_action(3, 0, &app_name, &display_name);
        }
        "editor-delete-profile" => handle_catalog_editor_action(4, 0, "", ""),
        "editor-new-profile" => handle_catalog_editor_action(5, 0, "", ""),
        "editor-save-shortcut" => {
            let editor = ui::debug_snapshot_catalog_editor();
            let keys = editor["keys"].as_str().unwrap_or("").to_owned();
            let description = editor["description"].as_str().unwrap_or("").to_owned();
            handle_catalog_editor_action(6, 0, &keys, &description);
        }
        "editor-new-shortcut" => handle_catalog_editor_action(7, 0, "", ""),
        "editor-delete-shortcut" => handle_catalog_editor_action(8, 0, "", ""),
        "editor-restore-keys" => handle_catalog_editor_action(9, 0, "", ""),
        "editor-start-capture" => handle_catalog_editor_action(10, 0, "", ""),
        "editor-close" => handle_catalog_editor_action(11, 0, "", ""),
        "editor-set-app-name" => handle_catalog_editor_action(12, 0, text, ""),
        "editor-set-display-name" => handle_catalog_editor_action(13, 0, text, ""),
        "editor-set-description" => handle_catalog_editor_action(14, 0, text, ""),
        "editor-filter-profile" => handle_catalog_editor_action(17, 0, text, ""),
        "editor-close-panel" => handle_catalog_editor_action(18, 0, "", ""),
        "editor-toggle-favorite-selected" => handle_catalog_editor_action(19, 0, "", ""),
        "editor-toggle-favorite" => handle_catalog_editor_action(20, index, "", ""),
        "editor-cancel-profile" => handle_catalog_editor_action(21, 0, "", ""),
        "editor-confirm-delete-profile" => handle_catalog_editor_action(22, 0, "", ""),
        "editor-cancel-delete-profile" => handle_catalog_editor_action(23, 0, "", ""),
        "editor-confirm-delete-shortcut" => handle_catalog_editor_action(24, 0, "", ""),
        "editor-cancel-delete-shortcut" => handle_catalog_editor_action(25, 0, "", ""),
        "editor-edit-profile" => handle_catalog_editor_action(26, 0, "", ""),
        "editor-escape" => handle_catalog_editor_action(30, 0, "", ""),
        "editor-f2" => handle_catalog_editor_action(31, 0, "", ""),
        "editor-upload-icon" => {
            debug_inject_editor_profile_icon(false);
            refresh_catalog_editor();
        }
        "editor-extract-icon" => {
            debug_inject_editor_profile_icon(true);
            refresh_catalog_editor();
        }
        "editor-reset-icon" => handle_catalog_editor_action(34, 0, "", ""),
        _ => return Err(format!("unknown action: {name}")),
    }
    let _ = text2;
    Ok(Value::Null)
}

fn snapshot() -> Value {
    let mut runtime_state = with_runtime(|runtime| {
        let monitor = match runtime.monitor {
            MonitorState::Running => "running",
            MonitorState::Paused => "paused",
            MonitorState::Exited => "exited",
        };
        let shell = buddybar_shell_view(runtime, "");
        let notification = current_script_notification();
        let viewer = current_notification_viewer();
        let script_completion = if runtime.settings.buddybar_scripts_enabled {
            runtime.history.buddybar_scripts().ok().and_then(|scripts| {
                buddybar_script::completion(
                    &runtime.buddybar_query,
                    &runtime.settings.buddybar_script_prefix,
                    scripts.iter().map(|script| script.name.as_str()),
                )
            })
        } else {
            None
        };
        let kill_completion = (runtime.buddybar_query.len()
            > runtime.settings.buddybar_kill_prefix.len())
        .then(|| {
            crate::command::prefix_tail(
                &runtime.buddybar_query,
                &runtime.settings.buddybar_kill_prefix,
            )
            .and_then(|tail| {
                runtime
                    .kill_processes
                    .as_ref()
                    .map(|processes| crate::processes::completion(processes, tail.trim()))
            })
        })
        .flatten()
        .filter(|suffix| !suffix.is_empty());
        let completion = script_completion
            .or(kill_completion)
            .or_else(|| {
                crate::command::prefix_tail(
                    &runtime.buddybar_query,
                    &runtime.settings.buddybar_ha_prefix,
                )
                .map(|tail| ha_completion(runtime, tail))
                .filter(|suffix| !suffix.is_empty())
            })
            .unwrap_or_else(|| reference_completion(runtime, &runtime.buddybar_query));
        json!({
            "theme_mode": runtime.settings.theme().as_str(),
            "theme_dark": crate::ui::theme_is_dark(),
            "monitor": monitor,
            "capture_enabled": runtime.capture_enabled,
            "capture_paused": runtime.capture_paused,
            "history_visible": runtime.history_visible,
            "buddybar_visible": runtime.buddybar_visible,
            "buddybar_selected": runtime.buddybar_selected,
            "buddybar_query": runtime.buddybar_query,
            "buddybar_result_count": runtime.buddybar_targets.len(),
            "buddybar_enabled": runtime.settings.buddybar_enabled(),
            "buddybar_mode": runtime.settings.buddybar_mode().as_str(),
            "buddybar_search_content": runtime.settings.buddybar_search_content(),
            "buddybar_search_apps": runtime.settings.buddybar_search_apps(),
            "buddybar_close_after_execution": runtime.settings.buddybar_close_after_execution(),
            "buddybar_shell_enabled": runtime.settings.buddybar_shell_enabled,
            "buddybar_shell_terminal": runtime.settings.buddybar_shell_terminal.as_str(),
            "buddybar_shell_inline_prefix": runtime.settings.buddybar_shell_prefixes.get(ShellRoute::Inline),
            "buddybar_shell_terminal_prefix": runtime.settings.buddybar_shell_prefixes.get(ShellRoute::Terminal),
            "buddybar_shell_output": shell.output,
            "buddybar_shell_status": shell.status,
            "buddybar_shell_message": shell.message,
            "buddybar_feedback": shell.feedback,
            "buddybar_scripts_enabled": runtime.settings.buddybar_scripts_enabled,
            "buddybar_script_prefix": runtime.settings.buddybar_script_prefix,
            "buddybar_completion": completion,
            "background_jobs": runtime.background_jobs.iter().map(|job| if job.label.is_empty() { job.name.clone() } else { job.label.clone() }).collect::<Vec<_>>(),
            "buddybar_script_consent": runtime.buddybar_pending_script.as_ref().map(|pending| pending.name.as_str()),
            "buddybar_script_folders": runtime.buddybar_pending_script.as_ref().map(|pending| &pending.folders),
            "notification_visible": notification.is_some(),
            "notification_text": notification.unwrap_or_default(),
            "notification_viewer_open": viewer.is_some(),
            "notification_viewer_can_cancel": current_notification_viewer_can_cancel(),
            "notification_viewer_heading": viewer.as_ref().map(|(heading, _)| heading.as_str()).unwrap_or(""),
            "notification_viewer_body": viewer.as_ref().map(|(_, body)| body.as_str()).unwrap_or(""),
            "buddybar_ai_enabled": runtime.settings.buddybar_ai_enabled,
            "buddybar_ai_prefix": runtime.settings.buddybar_ai_prefix,
            "buddybar_ai_provider": runtime.settings.buddybar_ai_provider.as_str(),
            "buddybar_ai_model": active_ai_model(&runtime.settings),
            "buddybar_web_search_enabled": runtime.settings.buddybar_web_search_enabled,
            "buddybar_web_search_engine": runtime.settings.buddybar_web_search_engine.as_str(),
            "buddybar_web_search_prefix": runtime.settings.buddybar_web_search_prefix,
            "buddybar_web_search_quick_prefix": runtime.settings.buddybar_web_search_quick_prefix,
            "ai_api_key_set": runtime.history.ai_api_key(runtime.settings.buddybar_ai_provider).ok().flatten().is_some(),
            "ai_request_active": runtime.ai_request.is_some(),
            "expansion_date_format": runtime.settings.expansion_date_format,
            "expansion_time_format": runtime.settings.expansion_time_format,
            "expansion_enabled": runtime.settings.expansion_enabled,
            "expansion_names": runtime.history.text_expansions().map(|items| items.into_iter().map(|item| item.name).collect::<Vec<_>>()).unwrap_or_default(),
            "expansion_editor_open": runtime.settings_expansion_draft.is_some(),
            "history_destination": runtime.history_destination.map(|window| window.0),
            "snippet_editor_visible": runtime.snippet_editor_visible,
            "clipboard_editor_visible": matches!(
                runtime.snippet_editor_mode,
                SnippetEditorMode::Clipboard(_)
            ),
            "catalog_editor_visible": runtime.catalog_editor_visible,
            "settings_visible": runtime.settings_visible,
            "settings_tab": runtime.settings_tab,
            "settings_recording": runtime.settings_recording.map(HotkeyAction::index).unwrap_or(-1),
            "settings_pending_limit": runtime.settings_pending_limit.map(|pending| json!({
                "kind": format!("{:?}", pending.kind),
                "value": pending.value,
                "removed": pending.impact.removed_count,
                "pinned_exceeded": pending.impact.pinned_exceeded,
            })),
            "settings_error": runtime.settings_error,
            "hold_delay_ms": runtime.settings.hold_delay_ms(),
            "overlay_scale_percent": runtime.settings.overlay_scale_percent(),
            "retention_days": runtime.settings.retention_days(),
            "max_entries": runtime.settings.max_entries(),
            "max_history_mib": runtime.settings.max_history_mib(),
            "hotkeys": {
                "pause": runtime.settings.hotkey(HotkeyAction::Pause),
                "history": runtime.settings.hotkey(HotkeyAction::History),
                "capture": runtime.settings.hotkey(HotkeyAction::Capture),
                "buddybar": runtime.settings.hotkey(HotkeyAction::Buddybar),
            },
            "shortcut_exclusions": runtime.settings.shortcut_exclusions().names(),
            "clipboard_exclusions": runtime.settings.clipboard_exclusions().names(),
            "snippet_query": runtime.snippet_query,
            "history_query": runtime.history_query,
            "history_search_open": runtime.history_search_open,
            "history_search_focused": runtime.history_search_focused,
            "quick_pending": runtime.quick_pending_text.is_some(),
            "session": {
                "visible": runtime.session.is_visible(),
                "searching": runtime.session.is_searching(),
                "selected": runtime.session.selected(),
                "destination": runtime.session.destination().map(|window| window.0),
                "profile": runtime.session.profile().map(|profile| crate::lang::t(shortcuts::profile(profile).name)),
                "pending": runtime.session.has_pending(),
                "active_catalog": runtime.active_catalog.as_ref().map(|catalog| catalog.name.clone()),
            },
            "pending": {
                "shortcut_delivery": runtime.pending_delivery.is_some(),
                "catalog_delivery": runtime.pending_catalog_delivery.is_some(),
                "history_paste": runtime.pending_history_paste.is_some(),
                "editor_delete": runtime.editor_delete_profile || runtime.editor_delete_shortcut,
                "editor_delete_profile": runtime.editor_delete_profile,
                "editor_delete_shortcut": runtime.editor_delete_shortcut,
            },
            "editor": {
                "key_capture": runtime.key_capture.is_some(),
                "profile_id": runtime.editor_profile_id,
                "shortcut_id": runtime.editor_shortcut_id,
                "new_shortcut": runtime.editor_new_shortcut,
                "profile_dialog": match runtime.editor_profile_dialog {
                    Some(ProfileDialogMode::New) => Some("new"),
                    Some(ProfileDialogMode::Edit(_)) => Some("edit"),
                    None => None,
                },
                "profile_filter": runtime.editor_profile_filter,
                "filter": runtime.editor_filter,
                "keys_storage": runtime.editor_keys_storage,
                "profile_dirty": runtime.editor_profile_dirty,
                "shortcut_dirty": runtime.editor_shortcut_dirty,
                "status_tone": runtime.editor_status_tone,
            },
        })
    });
    let (animations, capture_images, settings_picker, auto_update_check, update_checking) =
        with_runtime(|runtime| {
            (
                runtime.settings.animations().as_str(),
                runtime.settings.capture_images(),
                runtime.settings_picker.map(|kind| match kind {
                    SettingsExclusionKind::Shortcut => "shortcut",
                    SettingsExclusionKind::Clipboard => "clipboard",
                }),
                runtime.settings.auto_update_check(),
                runtime.update_checking,
            )
        });
    if let Some(object) = runtime_state.as_object_mut() {
        object.insert("animations".into(), json!(animations));
        object.insert("animations_enabled".into(), json!(animations_enabled()));
        object.insert("capture_images".into(), json!(capture_images));
        object.insert("auto_update_check".into(), json!(auto_update_check));
        object.insert("update_checking".into(), json!(update_checking));
        object.insert("settings_picker".into(), json!(settings_picker));
        let (
            file_search_enabled,
            file_search_backend,
            file_search_prefix,
            file_search_roots,
            file_search_message,
        ) = with_runtime(|runtime| {
            (
                runtime.settings.buddybar_file_search_enabled,
                runtime.settings.buddybar_file_search_backend.as_str(),
                runtime.settings.buddybar_file_search_prefix.clone(),
                runtime.settings.file_search_roots.paths().to_vec(),
                runtime
                    .file_search_outcome
                    .as_ref()
                    .map(|outcome| outcome.message.clone())
                    .unwrap_or_default(),
            )
        });
        object.insert(
            "buddybar_file_search_message".into(),
            json!(file_search_message),
        );
        object.insert(
            "buddybar_file_search_enabled".into(),
            json!(file_search_enabled),
        );
        object.insert(
            "buddybar_file_search_backend".into(),
            json!(file_search_backend),
        );
        object.insert(
            "buddybar_file_search_prefix".into(),
            json!(file_search_prefix),
        );
        object.insert("file_search_roots".into(), json!(file_search_roots));
        let (
            kill_enabled,
            kill_prefix,
            kill_processes,
            killed_processes,
            kill_feedback,
            kill_error,
        ) = with_runtime(|runtime| {
            (
                runtime.settings.buddybar_kill_enabled,
                runtime.settings.buddybar_kill_prefix.clone(),
                runtime
                    .kill_processes
                    .as_ref()
                    .map(|processes| {
                        processes
                            .iter()
                            .map(|process| json!({"pid": process.pid, "name": process.name}))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default(),
                runtime
                    .debug
                    .as_ref()
                    .map(|debug| {
                        debug
                            .killed_processes
                            .iter()
                            .map(|process| json!({"pid": process.pid, "name": process.name}))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default(),
                runtime.buddybar_kill_feedback.clone(),
                runtime.buddybar_kill_error.clone(),
            )
        });
        object.insert("buddybar_kill_enabled".into(), json!(kill_enabled));
        object.insert("buddybar_kill_prefix".into(), json!(kill_prefix));
        object.insert("buddybar_kill_processes".into(), json!(kill_processes));
        object.insert("buddybar_killed_processes".into(), json!(killed_processes));
        object.insert("buddybar_kill_feedback".into(), json!(kill_feedback));
        object.insert("buddybar_kill_error".into(), json!(kill_error));
        let ha = with_runtime(|runtime| {
            json!({
                "buddybar_ha_enabled": runtime.settings.buddybar_ha_enabled,
                "buddybar_ha_prefix": runtime.settings.buddybar_ha_prefix,
                "buddybar_ha_url_internal": runtime.settings.buddybar_ha_url_internal,
                "buddybar_ha_url_external": runtime.settings.buddybar_ha_url_external,
                "buddybar_ha_token_set": runtime.history.ha_token().ok().flatten().is_some(),
                "buddybar_ha_keep_open": runtime.settings.buddybar_ha_keep_open,
                "buddybar_ha_feedback": runtime.ha_feedback,
                "buddybar_ha_test_status": runtime.ha_test_status,
                "buddybar_ha_test_error": runtime.ha_test_error,
                "buddybar_ha_fetch_inflight": runtime.ha_fetch_inflight,
                "buddybar_ha_refresh_error": runtime.ha_refresh_error,
                "buddybar_ha_recent": runtime.settings.buddybar_ha_recent,
                "buddybar_ha_snapshot_count": runtime.ha_snapshot.as_ref().map(|snapshot| snapshot.entities.len()).unwrap_or(0),
            })
        });
        if let Some(ha) = ha.as_object() {
            for (key, value) in ha {
                object.insert(key.clone(), value.clone());
            }
        }
    }
    let debug_state = with_runtime(|runtime| {
        runtime.debug.as_ref().map(|debug| {
            let mut windows: Vec<Value> = debug
                .windows
                .iter()
                .map(|(id, exe)| json!({"id": id, "exe": exe}))
                .collect();
            windows.sort_by_key(|window| window["id"].as_i64().unwrap_or(0));
            let mut held: Vec<u32> = debug.held_keys.iter().copied().collect();
            held.sort_unstable();
            json!({
                "mode": if debug.real_io { "real-io" } else { "simulated" },
                "real_io": debug.real_io,
                "foreground": if debug.real_io { None } else { debug.foreground.map(|window| window.0) },
                "windows": windows,
                "held_keys": held,
                "clipboard": if debug.real_io { None } else { debug.clipboard.as_text() },
                "clipboard_kind": if debug.real_io { None } else { Some(debug.clipboard.kind()) },
                "clipboard_image": if debug.real_io || debug.clipboard.image().is_none() {
                    None
                } else {
                    debug.clipboard.image().map(|info| json!({
                        "width": info.width,
                        "height": info.height,
                        "bytes": info.bytes,
                    }))
                },
                "opened": debug.opened,
                "shell_launches": debug.shell_launches,
                "inline_shell_runs": debug.inline_shell_runs,
                "script_runs": debug.script_runs,
                "ai_requests": debug.ai_requests.iter().map(|request| request.question.clone()).collect::<Vec<_>>(),
                "ai_request_details": debug.ai_requests.iter().map(|request| json!({
                    "provider": request.provider,
                    "model": request.model,
                    "question": request.question,
                })).collect::<Vec<_>>(),
                "ha_actions": debug.ha_actions.iter().map(|action| json!({
                    "entity_id": action.entity_id,
                    "service": action.service,
                })).collect::<Vec<_>>(),
                "ha_network_fail": debug.ha_network_fail,
                "delivered": debug.delivered.iter().map(|delivery| json!({
                    "destination": delivery.destination.map(|window| window.0),
                    "label": delivery.label,
                    "events": delivery.events,
                })).collect::<Vec<_>>(),
            })
        })
    });
    let foreground = app_foreground().map(|window| window.0);
    let clipboard =
        if with_runtime(|runtime| runtime.debug.as_ref().is_some_and(|debug| !debug.real_io)) {
            None
        } else {
            app_clipboard_read()
        };
    let target = target_snapshot();
    json!({
        "ok": true,
        "language": if crate::lang::is_english() { "en" } else { "it" },
        "runtime": runtime_state,
        "overlay": ui::debug_snapshot_overlay(),
        "history": ui::debug_snapshot_history(),
        "catalog_editor": ui::debug_snapshot_catalog_editor(),
        "settings": ui::debug_snapshot_settings(),
        "debug": debug_state,
        "foreground": foreground,
        "clipboard": clipboard,
        "real_target": target,
    })
}

// ---- real-io test target ----------------------------------------------------

#[derive(Default)]
struct TargetLog {
    keys: Vec<u32>,
    text: String,
    ctrl_down: bool,
    image: Option<clipboard::ImageInfo>,
    png_format: bool,
    dib_format: bool,
}

fn target_log() -> &'static Mutex<TargetLog> {
    static LOG: OnceLock<Mutex<TargetLog>> = OnceLock::new();
    LOG.get_or_init(|| Mutex::new(TargetLog::default()))
}

fn reset_target_log() {
    if let Ok(mut log) = target_log().lock() {
        log.keys.clear();
        log.text.clear();
        log.ctrl_down = false;
        log.image = None;
        log.png_format = false;
        log.dib_format = false;
    }
}

fn target_snapshot() -> Value {
    let log = target_log()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    json!({
        "keys": log.keys.iter().map(|vk| format!("{vk:#x}")).collect::<Vec<_>>(),
        "text": log.text,
        "image": log.image.map(|info| json!({
            "width": info.width,
            "height": info.height,
            "bytes": info.byte_len,
        })),
        "clipboard_formats": {
            "png": log.png_format,
            "dib": log.dib_format,
        },
    })
}

unsafe extern "system" fn debug_target_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam.0 as u32;
            let is_ctrl = matches!(vk, 0x11 | 0xA2 | 0xA3);
            let paste = if let Ok(mut log) = target_log().lock() {
                if is_ctrl {
                    log.ctrl_down = true;
                }
                log.keys.push(vk);
                vk == 0x56 && log.ctrl_down
            } else {
                false
            };
            if paste {
                let text = read_clipboard_text(None);
                let png_format =
                    unsafe { IsClipboardFormatAvailable(clipboard_png_format()).is_ok() };
                let dib_format = unsafe { IsClipboardFormatAvailable(CF_DIB).is_ok() };
                let image = read_clipboard_image(None)
                    .and_then(normalize_clipboard_image)
                    .and_then(|png| clipboard::image_info(&png));
                if let Ok(mut log) = target_log().lock() {
                    if let Some(text) = text {
                        log.text.push_str(&text);
                    }
                    log.image = image;
                    log.png_format = png_format;
                    log.dib_format = dib_format;
                }
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_KEYUP
        | windows::Win32::UI::WindowsAndMessaging::WM_SYSKEYUP => {
            let vk = wparam.0 as u32;
            if matches!(vk, 0x11 | 0xA2 | 0xA3)
                && let Ok(mut log) = target_log().lock()
            {
                log.ctrl_down = false;
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_CHAR => {
            let code = wparam.0 as u32;
            if code >= 0x20
                && code != 0x7F
                && let Some(character) = char::from_u32(code)
                && let Ok(mut log) = target_log().lock()
            {
                log.text.push(character);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn create_or_reuse_real_target(exe: &str) -> Result<WindowId, String> {
    let existing =
        with_runtime(|runtime| runtime.debug.as_ref().and_then(|debug| debug.real_target));
    if let Some(raw) = existing
        && unsafe { IsWindow(Some(HWND(raw as *mut _))).as_bool() }
    {
        with_runtime(|runtime| {
            if let Some(debug) = runtime.debug.as_mut() {
                debug.windows.insert(raw, exe.to_owned());
            }
        });
        return Ok(WindowId(raw));
    }

    let class_name: Vec<u16> = DEBUG_TARGET_CLASS.encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = "ShortcutBuddy debug target"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let instance = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(debug_target_proc),
        hInstance: HINSTANCE(instance.0),
        lpszClassName: windows::core::PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&class);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            windows::core::PCWSTR(class_name.as_ptr()),
            windows::core::PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            120,
            120,
            520,
            260,
            None,
            None,
            Some(HINSTANCE(instance.0)),
            None,
        )
    }
    .map_err(|error| format!("could not create debug target window: {error}"))?;
    let raw = hwnd.0 as isize;
    reset_target_log();
    with_runtime(|runtime| {
        if let Some(debug) = runtime.debug.as_mut() {
            debug.real_target = Some(raw);
            debug.windows.insert(raw, exe.to_owned());
            debug.foreground = Some(WindowId(raw));
        }
    });
    Ok(WindowId(raw))
}

fn force_foreground(window: WindowId) -> bool {
    let hwnd = HWND(window.0 as *mut _);
    let current_thread = unsafe { GetCurrentThreadId() };
    let foreground = unsafe { GetForegroundWindow() };
    let foreground_thread = unsafe { GetWindowThreadProcessId(foreground, None) };
    let attached = foreground_thread != 0
        && foreground_thread != current_thread
        && unsafe { AttachThreadInput(current_thread, foreground_thread, true).as_bool() };
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
    }
    if attached {
        unsafe {
            let _ = AttachThreadInput(current_thread, foreground_thread, false);
        }
    }
    let current = unsafe { GetForegroundWindow() };
    current == hwnd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulated_modifier_state_tracks_left_right_aliases() {
        let mut runtime = Runtime::new(false);
        assert!(!runtime.key_down(VK_CONTROL.0 as u32));
        runtime.set_key(0xA2, true);
        assert!(runtime.key_down(0x11));
        assert!(runtime.key_down(0xA3));
        runtime.set_key(0xA2, false);
        assert!(!runtime.key_down(0x11));
        runtime.set_key(VK_SHIFT.0 as u32, true);
        runtime.set_key(0x12, true);
        assert!(runtime.key_down(VK_SHIFT.0 as u32));
        assert!(runtime.key_down(0xA5));
        runtime.set_key(0x12, false);
        assert!(!runtime.key_down(0x12));
    }

    #[test]
    fn debug_key_names_map_command_tokens_and_printable_keys() {
        let key = key_spec("Enter").expect("enter");
        assert_eq!(key.vk, VK_RETURN.0 as u32);
        let f12 = key_spec("F12").expect("f12");
        assert_eq!(f12.vk, 0x7B);
        let letter = key_spec("v").expect("letter");
        assert_eq!(letter.vk, 0x56);
        assert_eq!(letter.text, "v");
        assert_eq!(key_spec("Right").expect("right").vk, VK_RIGHT.0 as u32);
        assert!(key_spec("NotAKey").is_none());
    }

    #[test]
    fn delivery_records_readable_events_and_destination() {
        let mut runtime = Runtime::new(false);
        let events = [
            KeyEvent {
                key: ShortcutKey::Control,
                pressed: true,
            },
            KeyEvent {
                key: ShortcutKey::Letter(b'V'),
                pressed: true,
            },
            KeyEvent {
                key: ShortcutKey::Letter(b'V'),
                pressed: false,
            },
            KeyEvent {
                key: ShortcutKey::Control,
                pressed: false,
            },
        ];
        runtime.record_delivery(Some(WindowId(7)), &events, "paste");
        let delivery = &runtime.delivered[0];
        assert_eq!(delivery.destination, Some(WindowId(7)));
        assert_eq!(delivery.label, "paste");
        assert_eq!(delivery.events, ["Ctrl down", "V down", "V up", "Ctrl up"]);
    }
}
