use boa_engine::{
    Context, JsError, JsNativeError, JsResult, JsString, JsValue, Module, NativeFunction, Source,
    builtins::promise::PromiseState,
    js_string,
    module::IdleModuleLoader,
    object::{ObjectInitializer, builtins::JsArray, builtins::JsPromise},
};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    io::{self, BufRead, Read, Write},
    path::Path,
    process::{Command, Stdio},
    rc::Rc,
    sync::mpsc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

const REQUEST_LIMIT: u64 = 256 * 1024;
// Snippet content is up to 1 MiB; JSON escaping can multiply its wire size.
const BRIDGE_LIMIT: u64 = 8 * 1024 * 1024;
const OUTPUT_LIMIT: usize = 64 * 1024;
const WORKER_TIMEOUT: Duration = Duration::from_secs(5);
// Outside main(args)'s exit-code range, for the future console to recognize.
const WORKER_TIMEOUT_EXIT_CODE: u32 = 256;

#[derive(Deserialize)]
struct Request {
    source: String,
    args: Vec<String>,
    #[serde(default)]
    bridge: bool,
    #[serde(default)]
    api_approved: bool,
}

#[derive(Serialize)]
struct WorkerRequest<'a> {
    source: &'a str,
    args: &'a [String],
    bridge: bool,
    api_approved: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum BridgeEvent {
    Output {
        text: String,
    },
    Call {
        operation: String,
        data: Option<String>,
    },
}

#[derive(Deserialize, Serialize)]
struct BridgeResponse {
    value: Option<String>,
    error: Option<String>,
}

struct BridgeState {
    approved: bool,
    waiting_for_host: Arc<AtomicBool>,
}

pub(crate) struct WorkerOutput {
    pub(crate) text: String,
    pub(crate) exit_code: Option<u32>,
}

pub(crate) fn parse_command(query: &str, prefix: &str) -> Option<Result<Vec<String>, ()>> {
    let tail = query.get(..prefix.len())?;
    if !tail.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = &query[prefix.len()..];
    if rest.is_empty() {
        return Some(Ok(Vec::new()));
    }
    if !rest.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    Some(tokenize(rest))
}

fn tokenize(input: &str) -> Result<Vec<String>, ()> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut started = false;
    let mut characters = input.chars().peekable();
    while let Some(character) = characters.next() {
        if escaped {
            token.push(character);
            escaped = false;
            started = true;
        } else if character == '\\'
            && characters.peek().is_some_and(|next| {
                next.is_whitespace() || *next == '\\' || *next == '"' || *next == '\''
            })
        {
            escaped = true;
            started = true;
        } else if quote == Some(character) {
            quote = None;
        } else if quote.is_none() && (character == '"' || character == '\'') {
            quote = Some(character);
            started = true;
        } else if quote.is_none() && character.is_whitespace() {
            if started {
                tokens.push(std::mem::take(&mut token));
                started = false;
            }
        } else {
            token.push(character);
            started = true;
        }
    }
    if escaped || quote.is_some() {
        return Err(());
    }
    if started {
        tokens.push(token);
    }
    Ok(tokens)
}

pub(crate) fn invoke_worker(
    source: &str,
    args: &[String],
    cancelled: &AtomicBool,
    api_approved: bool,
    host: impl FnMut(&str, Option<&str>) -> Result<Option<String>, String> + Send + 'static,
) -> io::Result<WorkerOutput> {
    invoke_worker_with_binary(
        &std::env::current_exe()?,
        source,
        args,
        cancelled,
        api_approved,
        host,
    )
}

pub(crate) fn invoke_worker_with_binary(
    binary: &Path,
    source: &str,
    args: &[String],
    cancelled: &AtomicBool,
    api_approved: bool,
    mut host: impl FnMut(&str, Option<&str>) -> Result<Option<String>, String> + Send + 'static,
) -> io::Result<WorkerOutput> {
    let mut request = serde_json::to_vec(&WorkerRequest {
        source,
        args,
        bridge: true,
        api_approved,
    })
    .map_err(io::Error::other)?;
    if request.len() as u64 > REQUEST_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "script request is too large",
        ));
    }
    let mut child = Command::new(binary)
        .arg("--buddybar-script-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    request.push(b'\n');
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("script worker stdin unavailable"))?;
    stdin.write_all(&request)?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("script worker stdout unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("script worker stderr unavailable"))?;
    let stdout = thread::spawn(move || -> io::Result<Vec<u8>> {
        let mut output = Vec::new();
        let mut reader = io::BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            if reader
                .by_ref()
                .take(BRIDGE_LIMIT + 1)
                .read_until(b'\n', &mut line)?
                == 0
            {
                break;
            }
            if line.len() as u64 > BRIDGE_LIMIT || !line.ends_with(b"\n") {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid script response",
                ));
            }
            let event: BridgeEvent = serde_json::from_slice(&line).map_err(io::Error::other)?;
            match event {
                BridgeEvent::Output { text } => {
                    let remaining = OUTPUT_LIMIT.saturating_sub(output.len());
                    let end = text.floor_char_boundary(remaining);
                    output.extend_from_slice(&text.as_bytes()[..end]);
                }
                BridgeEvent::Call { operation, data } => {
                    let result = host(&operation, data.as_deref());
                    let response = match result {
                        Ok(value) => BridgeResponse { value, error: None },
                        Err(error) => BridgeResponse {
                            value: None,
                            error: Some(error),
                        },
                    };
                    serde_json::to_writer(&mut stdin, &response)?;
                    stdin.write_all(b"\n")?;
                    stdin.flush()?;
                }
            }
        }
        Ok(output)
    });
    let stderr = thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = io::BufReader::new(stderr).read_to_end(&mut bytes);
        result.map(|_| bytes)
    });
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if cancelled.load(Ordering::Relaxed) {
            let _ = child.kill();
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(10));
    };
    let stdout = stdout
        .join()
        .map_err(|_| io::Error::other("script worker stdout reader stopped"))??;
    let stderr = stderr
        .join()
        .map_err(|_| io::Error::other("script worker stderr reader stopped"))??;
    let exit_code = status.code().map(|code| code as u32);
    let timed_out = exit_code == Some(WORKER_TIMEOUT_EXIT_CODE);
    let mut text = String::from_utf8_lossy(&stdout).into_owned();
    let stderr = String::from_utf8_lossy(&stderr);
    if !stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    Ok(WorkerOutput {
        text,
        exit_code: if timed_out { None } else { exit_code },
    })
}

pub(crate) fn run_worker() -> u8 {
    // The engine cannot interrupt every native builtin or continuously queued promise job.
    // The deadline applies to this worker process, never the desktop process.
    let (finished, deadline) = mpsc::channel::<()>();
    let waiting_for_host = Arc::new(AtomicBool::new(false));
    let waiting = waiting_for_host.clone();
    let watchdog = thread::spawn(move || {
        let mut active = Duration::ZERO;
        let mut last = Instant::now();
        while let Err(mpsc::RecvTimeoutError::Timeout) =
            deadline.recv_timeout(Duration::from_millis(20))
        {
            let now = Instant::now();
            if !waiting.load(Ordering::Relaxed) {
                active += now.duration_since(last);
            }
            last = now;
            if active >= WORKER_TIMEOUT {
                // Do not wait on stdout/stderr locks or pipes when terminating a stalled worker.
                unsafe {
                    let _ = TerminateProcess(GetCurrentProcess(), WORKER_TIMEOUT_EXIT_CODE);
                }
                break;
            }
        }
    });

    let exit_code = match read_request(io::stdin().lock()).and_then(|request| {
        execute(&request, waiting_for_host).map_err(|error| {
            let mut message = error.to_string();
            message.truncate(message.floor_char_boundary(1024));
            message
        })
    }) {
        Ok(exit_code) => exit_code,
        Err(error) => {
            let _ = writeln!(io::stderr(), "{error}");
            1
        }
    };
    let _ = io::stdout().flush();
    let _ = io::stderr().flush();
    drop(finished);
    let _ = watchdog.join();
    exit_code
}

fn read_request(input: impl Read) -> Result<Request, String> {
    let mut bytes = Vec::new();
    io::BufReader::new(input)
        .take(REQUEST_LIMIT + 1)
        .read_until(b'\n', &mut bytes)
        .map_err(|_| "Could not read the JavaScript request.".to_owned())?;
    if bytes.len() as u64 > REQUEST_LIMIT {
        return Err("The JavaScript request is too large.".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid JavaScript request.".into())
}

fn execute(request: &Request, waiting_for_host: Arc<AtomicBool>) -> JsResult<u8> {
    let mut context = Context::builder()
        .module_loader(Rc::new(IdleModuleLoader))
        .build()?;
    context
        .runtime_limits_mut()
        .set_loop_iteration_limit(100_000);
    context.insert_data(Cell::new(OUTPUT_LIMIT));
    if request.bridge {
        context.insert_data(BridgeState {
            approved: request.api_approved,
            waiting_for_host,
        });
        let clipboard = ObjectInitializer::new(&mut context)
            .function(
                NativeFunction::from_fn_ptr(read_clipboard),
                js_string!("readText"),
                0,
            )
            .function(
                NativeFunction::from_fn_ptr(write_clipboard),
                js_string!("writeText"),
                1,
            )
            .build();
        let files = ObjectInitializer::new(&mut context)
            .function(
                NativeFunction::from_fn_ptr(read_file),
                js_string!("readText"),
                2,
            )
            .function(
                NativeFunction::from_fn_ptr(write_file),
                js_string!("writeText"),
                3,
            )
            .function(
                NativeFunction::from_fn_ptr(list_files),
                js_string!("list"),
                2,
            )
            .function(
                NativeFunction::from_fn_ptr(remove_file),
                js_string!("removeFile"),
                2,
            )
            .function(
                NativeFunction::from_fn_ptr(create_dir),
                js_string!("createDir"),
                2,
            )
            .function(
                NativeFunction::from_fn_ptr(remove_dir),
                js_string!("removeDir"),
                2,
            )
            .function(
                NativeFunction::from_fn_ptr(rename_file),
                js_string!("rename"),
                3,
            )
            .build();
        let snippets = ObjectInitializer::new(&mut context)
            .function(
                NativeFunction::from_fn_ptr(pick_snippet),
                js_string!("pick"),
                1,
            )
            .build();
        let dialogs = ObjectInitializer::new(&mut context)
            .function(
                NativeFunction::from_fn_ptr(dialog_message),
                js_string!("message"),
                1,
            )
            .function(
                NativeFunction::from_fn_ptr(dialog_confirm),
                js_string!("confirm"),
                1,
            )
            .function(
                NativeFunction::from_fn_ptr(dialog_text),
                js_string!("text"),
                2,
            )
            .function(
                NativeFunction::from_fn_ptr(dialog_password),
                js_string!("password"),
                1,
            )
            .function(
                NativeFunction::from_fn_ptr(dialog_choice),
                js_string!("choice"),
                2,
            )
            .build();
        let buddy = ObjectInitializer::new(&mut context)
            .property(
                js_string!("clipboard"),
                clipboard,
                boa_engine::property::Attribute::empty(),
            )
            .property(
                js_string!("files"),
                files,
                boa_engine::property::Attribute::empty(),
            )
            .property(
                js_string!("snippets"),
                snippets,
                boa_engine::property::Attribute::empty(),
            )
            .property(
                js_string!("dialogs"),
                dialogs,
                boa_engine::property::Attribute::empty(),
            )
            .function(NativeFunction::from_fn_ptr(notify), js_string!("notify"), 1)
            .build();
        context.register_global_property(
            js_string!("buddy"),
            buddy,
            boa_engine::property::Attribute::empty(),
        )?;
    }
    let console = ObjectInitializer::new(&mut context)
        .function(
            NativeFunction::from_copy_closure(|_, args, context| {
                write_console(args, context, io::stdout())
            }),
            js_string!("log"),
            0,
        )
        .function(
            NativeFunction::from_copy_closure(|_, args, context| {
                write_console(args, context, io::stderr())
            }),
            js_string!("error"),
            0,
        )
        .build();
    context.register_global_property(
        js_string!("console"),
        console,
        boa_engine::property::Attribute::empty(),
    )?;

    let module = Module::parse(Source::from_bytes(&request.source), None, &mut context)?;
    resolve_promise(&module.load_link_evaluate(&mut context), &mut context)?;
    let main = module
        .namespace(&mut context)
        .get(js_string!("main"), &mut context)?
        .as_callable()
        .ok_or_else(|| JsNativeError::typ().with_message("Export a callable main(args)."))?;
    let args = JsArray::from_iter(
        request
            .args
            .iter()
            .map(|arg| JsValue::from(JsString::from(arg.as_str()))),
        &mut context,
    );
    let mut result = main.call(&JsValue::undefined(), &[args.into()], &mut context)?;
    if let Some(promise) = result.as_promise() {
        result = resolve_promise(&promise, &mut context)?;
    }
    match result.as_number() {
        Some(code) if (0.0..=255.0).contains(&code) && code.fract() == 0.0 => Ok(code as u8),
        _ => Err(JsNativeError::typ()
            .with_message("main(args) must return an integer exit code from 0 to 255.")
            .into()),
    }
}

fn resolve_promise(promise: &JsPromise, context: &mut Context) -> JsResult<JsValue> {
    context.run_jobs()?;
    match promise.state() {
        PromiseState::Fulfilled(value) => Ok(value),
        PromiseState::Rejected(reason) => Err(JsError::from_opaque(reason)),
        PromiseState::Pending => Err(JsNativeError::typ()
            .with_message("The JavaScript promise did not settle.")
            .into()),
    }
}

fn write_console(
    args: &[JsValue],
    context: &mut Context,
    mut output: impl Write,
) -> JsResult<JsValue> {
    let bridge = context.get_data::<BridgeState>().is_some();
    let mut bytes = Vec::new();
    for (index, arg) in args.iter().enumerate() {
        let text = arg.to_string(context)?.to_std_string_escaped();
        if index != 0 {
            write_output(context, &mut bytes, " ")?;
        }
        write_output(context, &mut bytes, &text)?;
    }
    write_output(context, &mut bytes, "\n")?;
    if bridge {
        let text = String::from_utf8(bytes)
            .map_err(|_| JsNativeError::error().with_message("Invalid console output."))?;
        send_event(&BridgeEvent::Output { text }).map_err(|_| {
            JsNativeError::error().with_message("Could not write JavaScript output.")
        })?;
    } else {
        output.write_all(&bytes).map_err(|_| {
            JsNativeError::error().with_message("Could not write JavaScript output.")
        })?;
    }
    Ok(JsValue::undefined())
}

fn send_event(event: &BridgeEvent) -> io::Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, event)?;
    output.write_all(b"\n")?;
    output.flush()
}

fn call_host(operation: &str, data: Option<String>, context: &mut Context) -> JsResult<JsValue> {
    let Some(state) = context
        .get_data::<BridgeState>()
        .filter(|state| state.approved)
    else {
        return Err(JsNativeError::error()
            .with_message("Authorize this script's Buddybar APIs before using them.")
            .into());
    };
    let waiting = state.waiting_for_host.clone();
    waiting.store(true, Ordering::Relaxed);
    send_event(&BridgeEvent::Call {
        operation: operation.into(),
        data,
    })
    .map_err(|_| JsNativeError::error().with_message("Could not contact Buddybar."))?;
    let mut line = Vec::new();
    io::stdin()
        .lock()
        .take(BRIDGE_LIMIT + 1)
        .read_until(b'\n', &mut line)
        .map_err(|_| JsNativeError::error().with_message("Could not read Buddybar response."))?;
    waiting.store(false, Ordering::Relaxed);
    if line.len() as u64 > BRIDGE_LIMIT || !line.ends_with(b"\n") {
        return Err(JsNativeError::error()
            .with_message("Invalid Buddybar response.")
            .into());
    }
    let response: BridgeResponse = serde_json::from_slice(&line)
        .map_err(|_| JsNativeError::error().with_message("Invalid Buddybar response."))?;
    if let Some(error) = response.error {
        return Err(JsNativeError::error().with_message(error).into());
    }
    Ok(response.value.map_or(JsValue::null(), |value| {
        JsValue::from(JsString::from(value.as_str()))
    }))
}

fn read_clipboard(_: &JsValue, _: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    call_host("clipboard.readText", None, context)
}

fn write_clipboard(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let value = args
        .first()
        .ok_or_else(|| JsNativeError::typ().with_message("Clipboard text is required."))?;
    let text = value.to_string(context)?.to_std_string_escaped();
    if text.len() as u64 > REQUEST_LIMIT {
        return Err(JsNativeError::range()
            .with_message("Clipboard text is too large.")
            .into());
    }
    call_host("clipboard.writeText", Some(text), context)
}

fn notify(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let value = args
        .first()
        .ok_or_else(|| JsNativeError::typ().with_message("Notification text is required."))?;
    let text = value.to_string(context)?.to_std_string_escaped();
    if text.trim().is_empty() || text.chars().count() > 250 {
        return Err(JsNativeError::range()
            .with_message("Notification text must be 1–250 characters.")
            .into());
    }
    call_host("notify", Some(text), context)
}

fn pick_snippet(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let query = match args.first() {
        None => None,
        Some(value) if value.is_null_or_undefined() => None,
        Some(value) if value.is_string() => {
            let text = value.to_string(context)?.to_std_string_escaped();
            if text.chars().count() > 200 || text.chars().any(char::is_control) {
                return Err(JsNativeError::range()
                    .with_message(
                        "Snippet search must be at most 200 characters without control characters.",
                    )
                    .into());
            }
            Some(text)
        }
        Some(_) => {
            return Err(JsNativeError::typ()
                .with_message("Snippet search must be a string.")
                .into());
        }
    };
    call_host("snippets.pick", query, context)
}

fn dialog_text_argument(
    args: &[JsValue],
    context: &mut Context,
    message: &'static str,
) -> JsResult<String> {
    let value = args
        .first()
        .filter(|value| value.is_string())
        .ok_or_else(|| JsNativeError::typ().with_message(message))?;
    Ok(value.to_string(context)?.to_std_string_escaped())
}

fn dialog_message(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let prompt = dialog_text_argument(args, context, "Dialog text must be a string.")?;
    call_host(
        "dialogs.message",
        Some(serde_json::json!({"prompt": prompt}).to_string()),
        context,
    )
}

fn dialog_confirm(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let prompt = dialog_text_argument(args, context, "Dialog text must be a string.")?;
    let answer = call_host(
        "dialogs.confirm",
        Some(serde_json::json!({"prompt": prompt}).to_string()),
        context,
    )?;
    let yes = answer
        .as_string()
        .is_some_and(|value| value.to_std_string_escaped() == "1");
    Ok(JsValue::from(yes))
}

fn dialog_text(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let prompt = dialog_text_argument(args, context, "Dialog text must be a string.")?;
    let initial = match args.get(1) {
        None => String::new(),
        Some(value) if value.is_null_or_undefined() => String::new(),
        Some(value) if value.is_string() => value.to_string(context)?.to_std_string_escaped(),
        Some(_) => {
            return Err(JsNativeError::typ()
                .with_message("Initial text must be a string.")
                .into());
        }
    };
    call_host(
        "dialogs.text",
        Some(serde_json::json!({"prompt": prompt, "initial": initial}).to_string()),
        context,
    )
}

fn dialog_password(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let prompt = dialog_text_argument(args, context, "Dialog text must be a string.")?;
    call_host(
        "dialogs.password",
        Some(serde_json::json!({"prompt": prompt}).to_string()),
        context,
    )
}

fn dialog_choice(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let prompt = dialog_text_argument(args, context, "Dialog text must be a string.")?;
    let object = args
        .get(1)
        .and_then(JsValue::as_object)
        .filter(|object| object.is_array())
        .ok_or_else(|| {
            JsNativeError::typ().with_message("Choice options must be an array of strings.")
        })?;
    let array = JsArray::from_object(object.clone())?;
    let length = array.length(context)?;
    if !(2..=20).contains(&length) {
        return Err(JsNativeError::range()
            .with_message("Choice dialog needs 2 to 20 options.")
            .into());
    }
    let mut options = Vec::with_capacity(length as usize);
    for index in 0..length {
        let item = array.get(index as usize, context)?;
        if !item.is_string() {
            return Err(JsNativeError::typ()
                .with_message("Choice options must be strings.")
                .into());
        }
        options.push(item.to_string(context)?.to_std_string_escaped());
    }
    call_host(
        "dialogs.choice",
        Some(serde_json::json!({"prompt": prompt, "options": options}).to_string()),
        context,
    )
}

fn file_call(operation: &str, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let folder = args
        .first()
        .and_then(JsValue::as_number)
        .filter(|number| (0.0..=9_007_199_254_740_991.0).contains(number) && number.fract() == 0.0)
        .ok_or_else(|| JsNativeError::typ().with_message("Folder index must be a number."))?
        as usize;
    let path = if operation == "files.list" && args.len() < 2 {
        String::new()
    } else {
        args.get(1)
            .ok_or_else(|| JsNativeError::typ().with_message("Relative file path is required."))?
            .to_string(context)?
            .to_std_string_escaped()
    };
    if path.len() > 4096 {
        return Err(JsNativeError::range()
            .with_message("File path is too long.")
            .into());
    }
    let text = if operation == "files.writeText" {
        let text = args
            .get(2)
            .ok_or_else(|| JsNativeError::typ().with_message("File text is required."))?
            .to_string(context)?
            .to_std_string_escaped();
        if text.len() > 256 * 1024 {
            return Err(JsNativeError::range()
                .with_message("File text is too large.")
                .into());
        }
        Some(text)
    } else {
        None
    };
    let destination = if operation == "files.rename" {
        Some(
            args.get(2)
                .ok_or_else(|| JsNativeError::typ().with_message("Destination is required."))?
                .to_string(context)?
                .to_std_string_escaped(),
        )
    } else {
        None
    };
    let data =
        serde_json::json!({"folder": folder, "path": path, "text": text, "destination": destination})
            .to_string();
    let result = call_host(operation, Some(data), context)?;
    if operation == "files.list" {
        let text = result
            .as_string()
            .ok_or_else(|| JsNativeError::error().with_message("Invalid folder listing."))?
            .to_std_string_escaped();
        let names: Vec<String> = serde_json::from_str(&text)
            .map_err(|_| JsNativeError::error().with_message("Invalid folder listing."))?;
        return Ok(JsArray::from_iter(
            names
                .into_iter()
                .map(|name| JsValue::from(JsString::from(name.as_str()))),
            context,
        )
        .into());
    }
    Ok(result)
}

fn read_file(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    file_call("files.readText", args, context)
}
fn write_file(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    file_call("files.writeText", args, context)
}
fn list_files(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    file_call("files.list", args, context)
}
fn remove_file(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    file_call("files.removeFile", args, context)
}
fn create_dir(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    file_call("files.createDir", args, context)
}
fn remove_dir(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    file_call("files.removeDir", args, context)
}
fn rename_file(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    file_call("files.rename", args, context)
}

fn write_output(context: &Context, output: &mut impl Write, text: &str) -> JsResult<()> {
    let remaining = context
        .get_data::<Cell<usize>>()
        .expect("console output budget");
    let end = text.floor_char_boundary(remaining.get());
    output
        .write_all(&text.as_bytes()[..end])
        .map_err(|_| JsNativeError::error().with_message("Could not write JavaScript output."))?;
    remaining.set(if end < text.len() {
        0
    } else {
        remaining.get() - end
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_prefix_boundary_and_arguments_are_parsed() {
        assert_eq!(parse_command(".EXEC ", ".exec"), Some(Ok(vec![])));
        assert_eq!(
            parse_command(r#".exec sample arg1 "due parole" 'tre parole'"#, ".exec"),
            Some(Ok(vec![
                "sample".into(),
                "arg1".into(),
                "due parole".into(),
                "tre parole".into()
            ]))
        );
        assert_eq!(parse_command(".executable sample", ".exec"), None);
        assert_eq!(parse_command(".execsample", ".exec"), None);
        assert_eq!(
            parse_command(".exec sample\\ value", ".exec"),
            Some(Ok(vec!["sample value".into()]))
        );
        assert_eq!(
            parse_command(r".exec sample C:\Users\Me", ".exec"),
            Some(Ok(vec!["sample".into(), r"C:\Users\Me".into()]))
        );
        assert_eq!(
            parse_command(".exec sample \"unfinished", ".exec"),
            Some(Err(()))
        );
    }
}
