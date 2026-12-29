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
    net::{TcpListener, TcpStream},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Command, Stdio},
    rc::Rc,
    sync::mpsc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{CREATE_NO_WINDOW, GetCurrentProcess, TerminateProcess},
        },
    },
    core::PCWSTR,
};

const REQUEST_LIMIT: u64 = 256 * 1024;
// Snippet content is up to 1 MiB; JSON escaping can multiply its wire size.
const BRIDGE_LIMIT: u64 = 8 * 1024 * 1024;
const OUTPUT_LIMIT: usize = 64 * 1024;
const WORKER_TIMEOUT: Duration = Duration::from_secs(15);
const BACKGROUND_TIMEOUT: Duration = Duration::from_secs(600);
// Outside main(args)'s exit-code range, for the future console to recognize.
const WORKER_TIMEOUT_EXIT_CODE: u32 = 256;
const PWSH_MISSING_MARKER: &str = "__BUDDYBAR_PWSH_MISSING__";

#[derive(Deserialize)]
struct Request {
    source: String,
    args: Vec<String>,
    #[serde(default)]
    bridge: bool,
    #[serde(default)]
    api_approved: bool,
    #[serde(default)]
    language: String,
    #[serde(default)]
    background_timeout_ms: Option<u64>,
}

#[derive(Serialize)]
struct WorkerRequest<'a> {
    source: &'a str,
    args: &'a [String],
    bridge: bool,
    api_approved: bool,
    language: &'a str,
    background_timeout_ms: Option<u64>,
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
    background: Arc<AtomicBool>,
}

pub(crate) struct WorkerOutput {
    pub(crate) text: String,
    pub(crate) exit_code: Option<u32>,
    pub(crate) missing_pwsh: bool,
    pub(crate) timed_out: bool,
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

// Returns the missing suffix of the first script name that extends the typed first argument.
pub(crate) fn completion<'a>(
    query: &str,
    prefix: &str,
    names: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let head = query.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = query.get(prefix.len()..)?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let partial = rest.trim_start();
    if partial.is_empty()
        || partial
            .chars()
            .any(|character| character.is_whitespace() || matches!(character, '"' | '\'' | '\\'))
    {
        return None;
    }
    let typed_lower = partial.to_lowercase();
    let typed_chars = partial.chars().count();
    for name in names {
        if !name.to_lowercase().starts_with(&typed_lower) {
            continue;
        }
        let head = name.chars().take(typed_chars).collect::<String>();
        if head.to_lowercase() != typed_lower {
            continue;
        }
        let suffix = name.chars().skip(typed_chars).collect::<String>();
        return (!suffix.is_empty()).then_some(suffix);
    }
    None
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
    language: &str,
    host: impl FnMut(&str, Option<&str>) -> Result<Option<String>, String> + Send + 'static,
) -> io::Result<WorkerOutput> {
    invoke_worker_language_with_binary(
        &std::env::current_exe()?,
        source,
        args,
        cancelled,
        api_approved,
        language,
        host,
    )
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn invoke_worker_with_binary(
    binary: &Path,
    source: &str,
    args: &[String],
    cancelled: &AtomicBool,
    api_approved: bool,
    host: impl FnMut(&str, Option<&str>) -> Result<Option<String>, String> + Send + 'static,
) -> io::Result<WorkerOutput> {
    invoke_worker_language_with_binary(binary, source, args, cancelled, api_approved, "js", host)
}

pub(crate) fn invoke_worker_language_with_binary(
    binary: &Path,
    source: &str,
    args: &[String],
    cancelled: &AtomicBool,
    api_approved: bool,
    language: &str,
    host: impl FnMut(&str, Option<&str>) -> Result<Option<String>, String> + Send + 'static,
) -> io::Result<WorkerOutput> {
    invoke_worker_with_options(
        binary,
        source,
        args,
        cancelled,
        api_approved,
        language,
        None,
        host,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn invoke_worker_with_options(
    binary: &Path,
    source: &str,
    args: &[String],
    cancelled: &AtomicBool,
    api_approved: bool,
    language: &str,
    background_timeout: Option<Duration>,
    mut host: impl FnMut(&str, Option<&str>) -> Result<Option<String>, String> + Send + 'static,
) -> io::Result<WorkerOutput> {
    let mut request = serde_json::to_vec(&WorkerRequest {
        source,
        args,
        bridge: true,
        api_approved,
        language,
        background_timeout_ms: background_timeout.map(|timeout| timeout.as_millis() as u64),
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
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()?;
    // Closing this handle (including on host exit) terminates the worker process.
    let _job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }
        .ok()
        .and_then(|handle| {
            let job = unsafe { OwnedHandle::from_raw_handle(handle.0) };
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ready = unsafe {
                SetInformationJobObject(
                    HANDLE(job.as_raw_handle()),
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    std::mem::size_of_val(&limits) as u32,
                )
            }
            .is_ok()
                && unsafe {
                    AssignProcessToJobObject(
                        HANDLE(job.as_raw_handle()),
                        HANDLE(child.as_raw_handle()),
                    )
                }
                .is_ok();
            ready.then_some(job)
        });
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
    let stderr = String::from_utf8_lossy(&stderr);
    if exit_code == Some(1) && stderr.trim() == PWSH_MISSING_MARKER {
        return Ok(WorkerOutput {
            text: String::new(),
            exit_code: Some(1),
            missing_pwsh: true,
            timed_out: false,
        });
    }
    let mut text = String::from_utf8_lossy(&stdout).into_owned();
    if !stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    Ok(WorkerOutput {
        text,
        exit_code: if timed_out { None } else { exit_code },
        missing_pwsh: false,
        timed_out,
    })
}

pub(crate) fn run_worker() -> u8 {
    let request = match read_request(io::stdin().lock()) {
        Ok(request) => request,
        Err(error) => {
            let _ = writeln!(io::stderr(), "{error}");
            return 1;
        }
    };
    // The engine cannot interrupt every native builtin or continuously queued promise job.
    // The deadline applies to this worker process, never the desktop process.
    let background_timeout = request
        .background_timeout_ms
        .map(Duration::from_millis)
        .unwrap_or(BACKGROUND_TIMEOUT);
    let (finished, deadline) = mpsc::channel::<()>();
    let waiting_for_host = Arc::new(AtomicBool::new(false));
    let background = Arc::new(AtomicBool::new(false));
    let waiting = waiting_for_host.clone();
    let background_flag = background.clone();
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
            let timeout = if background_flag.load(Ordering::Relaxed) {
                background_timeout
            } else {
                WORKER_TIMEOUT
            };
            if active >= timeout {
                // Do not wait on stdout/stderr locks or pipes when terminating a stalled worker.
                unsafe {
                    let _ = TerminateProcess(GetCurrentProcess(), WORKER_TIMEOUT_EXIT_CODE);
                }
                break;
            }
        }
    });

    let exit_code = {
        let result = if request.language == "ps" {
            execute_pwsh(&request, waiting_for_host, background).map_err(truncate_error)
        } else {
            execute(&request, waiting_for_host, background)
                .map_err(|error| truncate_error(error.to_string()))
        };
        match result {
            Ok(exit_code) => exit_code,
            Err(error) => {
                let _ = writeln!(io::stderr(), "{error}");
                1
            }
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
        .map_err(|_| "Could not read the script request.".to_owned())?;
    if bytes.len() as u64 > REQUEST_LIMIT {
        return Err("The script request is too large.".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid script request.".into())
}

fn truncate_error(mut message: String) -> String {
    message.truncate(message.floor_char_boundary(1024));
    message
}

fn execute(
    request: &Request,
    waiting_for_host: Arc<AtomicBool>,
    background: Arc<AtomicBool>,
) -> JsResult<u8> {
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
            background,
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
            .function(
                NativeFunction::from_fn_ptr(read_file_base64),
                js_string!("readBase64"),
                2,
            )
            .function(
                NativeFunction::from_fn_ptr(write_file_base64),
                js_string!("writeBase64"),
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
        let storage = ObjectInitializer::new(&mut context)
            .function(
                NativeFunction::from_fn_ptr(storage_get),
                js_string!("get"),
                1,
            )
            .function(
                NativeFunction::from_fn_ptr(storage_set),
                js_string!("set"),
                2,
            )
            .function(
                NativeFunction::from_fn_ptr(storage_remove),
                js_string!("remove"),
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
                js_string!("storage"),
                storage,
                boa_engine::property::Attribute::empty(),
            )
            .property(
                js_string!("dialogs"),
                dialogs,
                boa_engine::property::Attribute::empty(),
            )
            .function(NativeFunction::from_fn_ptr(notify), js_string!("notify"), 1)
            .function(
                NativeFunction::from_fn_ptr(background_api),
                js_string!("background"),
                1,
            )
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
    let background = state.background.clone();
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
    if operation == "background" {
        background.store(true, Ordering::Relaxed);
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

fn background_api(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let label = match args.first() {
        None => String::new(),
        Some(value) if value.is_null_or_undefined() => String::new(),
        Some(value) if value.is_string() => value.to_string(context)?.to_std_string_escaped(),
        Some(_) => {
            return Err(JsNativeError::typ()
                .with_message("Background label must be a string.")
                .into());
        }
    };
    if label.chars().count() > 80 || label.chars().any(char::is_control) {
        return Err(JsNativeError::range()
            .with_message(
                "Background label must be at most 80 characters without control characters.",
            )
            .into());
    }
    call_host("background", Some(label), context)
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

fn storage_key_argument(args: &[JsValue], context: &mut Context) -> JsResult<String> {
    let value = args
        .first()
        .filter(|value| value.is_string())
        .ok_or_else(|| JsNativeError::typ().with_message("Storage key must be a string."))?;
    Ok(value.to_string(context)?.to_std_string_escaped())
}

fn storage_get(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let key = storage_key_argument(args, context)?;
    call_host(
        "storage.get",
        Some(serde_json::json!({"key": key}).to_string()),
        context,
    )
}

fn storage_set(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let key = storage_key_argument(args, context)?;
    let value = args
        .get(1)
        .filter(|value| value.is_string())
        .ok_or_else(|| JsNativeError::typ().with_message("Storage value must be a string."))?;
    let value = value.to_string(context)?.to_std_string_escaped();
    call_host(
        "storage.set",
        Some(serde_json::json!({"key": key, "value": value}).to_string()),
        context,
    )
}

fn storage_remove(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let key = storage_key_argument(args, context)?;
    call_host(
        "storage.remove",
        Some(serde_json::json!({"key": key}).to_string()),
        context,
    )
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
    let text = if operation == "files.writeText" || operation == "files.writeBase64" {
        let text = args
            .get(2)
            .ok_or_else(|| JsNativeError::typ().with_message("File text is required."))?
            .to_string(context)?
            .to_std_string_escaped();
        let limit = if operation == "files.writeBase64" {
            400 * 1024
        } else {
            256 * 1024
        };
        if text.len() > limit {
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
fn read_file_base64(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    file_call("files.readBase64", args, context)
}
fn write_file_base64(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    file_call("files.writeBase64", args, context)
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

fn hex_encode(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(data.len() * 2);
    for byte in data {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

fn pwsh_spawn_error(error: io::Error) -> String {
    if error.kind() == io::ErrorKind::NotFound {
        PWSH_MISSING_MARKER.to_owned()
    } else {
        format!("Could not start PowerShell 7: {error}")
    }
}

fn pwsh_wrapper(port: u16, token: &str, source: &str, args: &[String]) -> String {
    let args_json = serde_json::to_string(args).unwrap_or_else(|_| "[]".into());
    let mut script = String::new();
    script.push_str(&format!(
        "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)\n\
         $OutputEncoding = [Console]::OutputEncoding\n\
         $global:__BuddyPort = {port}\n\
         $global:__BuddyToken = '{token}'\n"
    ));
    script.push_str(PWSH_HELPERS);
    script.push_str("$__buddy_source = ConvertFrom-BuddyHex '");
    script.push_str(&hex_encode(source.as_bytes()));
    script
        .push_str("'\n$__buddy_args = [string[]]@()\n$__buddy_args_json = ConvertFrom-BuddyHex '");
    script.push_str(&hex_encode(args_json.as_bytes()));
    script.push_str(
        "'\nif ($__buddy_args_json -and $__buddy_args_json -ne '[]') {\n\
           $__buddy_args = [string[]]@($__buddy_args_json | ConvertFrom-Json)\n\
         }\n\
         $__buddy_script = [ScriptBlock]::Create($__buddy_source)\n\
         try {\n\
           if ($__buddy_args.Count -eq 0) { & $__buddy_script } else { & $__buddy_script $__buddy_args }\n\
         } catch {\n  Write-Error $_\n  exit 1\n}\n\n",
    );
    script
}

const PWSH_HELPERS: &str = r#"
function ConvertFrom-BuddyHex([string]$Hex) {
  if ([string]::IsNullOrEmpty($Hex)) { return '' }
  $bytes = [byte[]]::new([int]($Hex.Length / 2))
  for ($i = 0; $i -lt $bytes.Length; $i++) {
    $bytes[$i] = [Convert]::ToByte($Hex.Substring($i * 2, 2), 16)
  }
  return [System.Text.Encoding]::UTF8.GetString($bytes)
}
function Invoke-BuddyBridge([string]$Operation, $Data) {
  $client = [System.Net.Sockets.TcpClient]::new()
  try {
    $client.Connect('127.0.0.1', $global:__BuddyPort)
    $stream = $client.GetStream()
    $writer = [System.IO.StreamWriter]::new($stream, [System.Text.UTF8Encoding]::new($false), 1024, $true)
    $reader = [System.IO.StreamReader]::new($stream, [System.Text.Encoding]::UTF8, $false, 1024, $true)
    try {
      $payload = @{ token = $global:__BuddyToken; operation = $Operation; data = $Data } | ConvertTo-Json -Compress -Depth 5
      $writer.WriteLine($payload)
      $writer.Flush()
      $line = $reader.ReadLine()
    } finally {
      $writer.Dispose()
      $reader.Dispose()
    }
  } finally {
    $client.Dispose()
  }
  if ($null -eq $line) { throw 'Buddybar bridge closed.' }
  $response = $line | ConvertFrom-Json
  if ($null -ne $response.error) { throw [string]$response.error }
  return $response.value
}
function Buddy-ReadClipboard { return Invoke-BuddyBridge 'clipboard.readText' $null }
function Buddy-WriteClipboard([string]$Text) { Invoke-BuddyBridge 'clipboard.writeText' $Text | Out-Null }
function Buddy-Notify([string]$Text) { Invoke-BuddyBridge 'notify' $Text | Out-Null }
function Buddy-Background([string]$Label = '') { Invoke-BuddyBridge 'background' $Label | Out-Null }
function Buddy-PickSnippet([string]$Query) {
  if ($PSBoundParameters.ContainsKey('Query')) { return Invoke-BuddyBridge 'snippets.pick' $Query }
  return Invoke-BuddyBridge 'snippets.pick' $null
}
function Buddy-ReadFile([int]$Folder, [string]$Path) {
  return Invoke-BuddyBridge 'files.readText' (@{ folder = $Folder; path = $Path } | ConvertTo-Json -Compress)
}
function Buddy-WriteFile([int]$Folder, [string]$Path, [string]$Text) {
  Invoke-BuddyBridge 'files.writeText' (@{ folder = $Folder; path = $Path; text = $Text } | ConvertTo-Json -Compress) | Out-Null
}
function Buddy-ListFiles([int]$Folder, [string]$Path = '') {
  $json = Invoke-BuddyBridge 'files.list' (@{ folder = $Folder; path = $Path } | ConvertTo-Json -Compress)
  if ([string]::IsNullOrEmpty($json)) { return @() }
  return @($json | ConvertFrom-Json)
}
function Buddy-RemoveFile([int]$Folder, [string]$Path) {
  Invoke-BuddyBridge 'files.removeFile' (@{ folder = $Folder; path = $Path } | ConvertTo-Json -Compress) | Out-Null
}
function Buddy-CreateFolder([int]$Folder, [string]$Path) {
  Invoke-BuddyBridge 'files.createDir' (@{ folder = $Folder; path = $Path } | ConvertTo-Json -Compress) | Out-Null
}
function Buddy-RemoveFolder([int]$Folder, [string]$Path) {
  Invoke-BuddyBridge 'files.removeDir' (@{ folder = $Folder; path = $Path } | ConvertTo-Json -Compress) | Out-Null
}
function Buddy-RenameFile([int]$Folder, [string]$Path, [string]$NewPath) {
  Invoke-BuddyBridge 'files.rename' (@{ folder = $Folder; path = $Path; destination = $NewPath } | ConvertTo-Json -Compress) | Out-Null
}
function Buddy-ReadFileBase64([int]$Folder, [string]$Path) {
  return Invoke-BuddyBridge 'files.readBase64' (@{ folder = $Folder; path = $Path } | ConvertTo-Json -Compress)
}
function Buddy-WriteFileBase64([int]$Folder, [string]$Path, [string]$Data) {
  Invoke-BuddyBridge 'files.writeBase64' (@{ folder = $Folder; path = $Path; text = $Data } | ConvertTo-Json -Compress) | Out-Null
}
function Buddy-ShowMessage([string]$Text) {
  Invoke-BuddyBridge 'dialogs.message' (@{ prompt = $Text } | ConvertTo-Json -Compress) | Out-Null
}
function Buddy-Confirm([string]$Text) {
  $answer = Invoke-BuddyBridge 'dialogs.confirm' (@{ prompt = $Text } | ConvertTo-Json -Compress)
  return ($answer -eq '1')
}
function Buddy-ReadInput([string]$Text, [string]$Initial = '') {
  return Invoke-BuddyBridge 'dialogs.text' (@{ prompt = $Text; initial = $Initial } | ConvertTo-Json -Compress)
}
function Buddy-ReadPassword([string]$Text) {
  return Invoke-BuddyBridge 'dialogs.password' (@{ prompt = $Text } | ConvertTo-Json -Compress)
}
function Buddy-Choose([string]$Text, [string[]]$Options) {
  return Invoke-BuddyBridge 'dialogs.choice' (@{ prompt = $Text; options = @($Options) } | ConvertTo-Json -Compress -Depth 5)
}
function Buddy-StorageGet([string]$Key) {
  return Invoke-BuddyBridge 'storage.get' (@{ key = $Key } | ConvertTo-Json -Compress)
}
function Buddy-StorageSet([string]$Key, [string]$Value) {
  Invoke-BuddyBridge 'storage.set' (@{ key = $Key; value = $Value } | ConvertTo-Json -Compress) | Out-Null
}
function Buddy-StorageRemove([string]$Key) {
  Invoke-BuddyBridge 'storage.remove' (@{ key = $Key } | ConvertTo-Json -Compress) | Out-Null
}
"#;

#[derive(Deserialize)]
struct PowershellBridgeRequest {
    token: String,
    operation: String,
    #[serde(default)]
    data: Option<serde_json::Value>,
}

fn spawn_output_reader(
    mut reader: impl Read + Send + 'static,
    budget: Arc<AtomicUsize>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(count) => {
                    let remaining = budget.load(Ordering::Relaxed);
                    if remaining == 0 {
                        continue;
                    }
                    let take = count.min(remaining);
                    let text = String::from_utf8_lossy(&buffer[..take]).into_owned();
                    let used = text.len().min(remaining);
                    budget
                        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                            Some(current.saturating_sub(used))
                        })
                        .ok();
                    if send_event(&BridgeEvent::Output { text }).is_err() {
                        break;
                    }
                }
            }
        }
    })
}

fn handle_pwsh_bridge(
    stream: TcpStream,
    token: &str,
    waiting_for_host: &Arc<AtomicBool>,
    background: &Arc<AtomicBool>,
) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut writer = stream.try_clone()?;
    let mut reader = io::BufReader::new(stream);
    let mut line = Vec::new();
    reader
        .by_ref()
        .take(BRIDGE_LIMIT + 1)
        .read_until(b'\n', &mut line)?;
    let response = if line.len() as u64 > BRIDGE_LIMIT || !line.ends_with(b"\n") {
        BridgeResponse {
            value: None,
            error: Some("Invalid bridge request.".into()),
        }
    } else {
        match serde_json::from_slice::<PowershellBridgeRequest>(&line) {
            Ok(request) if request.token != token => BridgeResponse {
                value: None,
                error: Some("Invalid bridge token.".into()),
            },
            Ok(request) => {
                let is_background = request.operation == "background";
                let data = match request.data {
                    None | Some(serde_json::Value::Null) => Ok(None),
                    Some(serde_json::Value::String(text)) => Ok(Some(text)),
                    Some(_) => Err("Invalid bridge request.".to_owned()),
                };
                let result = data.and_then(|data| {
                    waiting_for_host.store(true, Ordering::Relaxed);
                    let result = (|| {
                        send_event(&BridgeEvent::Call {
                            operation: request.operation,
                            data,
                        })
                        .map_err(|_| "Could not contact Buddybar.".to_owned())?;
                        let mut response_line = Vec::new();
                        io::stdin()
                            .lock()
                            .take(BRIDGE_LIMIT + 1)
                            .read_until(b'\n', &mut response_line)
                            .map_err(|_| "Could not read Buddybar response.".to_owned())?;
                        if response_line.len() as u64 > BRIDGE_LIMIT
                            || !response_line.ends_with(b"\n")
                        {
                            return Err("Invalid Buddybar response.".into());
                        }
                        let response: BridgeResponse = serde_json::from_slice(&response_line)
                            .map_err(|_| "Invalid Buddybar response.".to_owned())?;
                        match response.error {
                            Some(error) => Err(error),
                            None => Ok(response.value),
                        }
                    })();
                    waiting_for_host.store(false, Ordering::Relaxed);
                    result
                });
                match result {
                    Ok(value) => {
                        if is_background {
                            background.store(true, Ordering::Relaxed);
                        }
                        BridgeResponse { value, error: None }
                    }
                    Err(error) => BridgeResponse {
                        value: None,
                        error: Some(error),
                    },
                }
            }
            Err(_) => BridgeResponse {
                value: None,
                error: Some("Invalid bridge request.".into()),
            },
        }
    };
    serde_json::to_writer(&mut writer, &response)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn execute_pwsh(
    request: &Request,
    waiting_for_host: Arc<AtomicBool>,
    background: Arc<AtomicBool>,
) -> Result<u8, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|error| error.to_string())?;
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce)
        .map_err(|_| "Could not initialize PowerShell bridge.".to_owned())?;
    let token = hex_encode(&nonce);
    let wrapper = pwsh_wrapper(port, &token, &request.source, &request.args);
    let mut command = Command::new("pwsh");
    command
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW.0);
    let mut child = command.spawn().map_err(pwsh_spawn_error)?;
    let job = match unsafe { CreateJobObjectW(None, PCWSTR::null()) } {
        Ok(handle) => unsafe { OwnedHandle::from_raw_handle(handle.0) },
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("Could not initialize PowerShell job: {error}"));
        }
    };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let job_ready = unsafe {
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    }
    .is_ok()
        && unsafe {
            AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle()))
        }
        .is_ok();
    if !job_ready {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Could not configure PowerShell process.".into());
    }
    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("PowerShell stdin unavailable.".into());
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("PowerShell stdout unavailable.".into());
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("PowerShell stderr unavailable.".into());
    };
    let budget = Arc::new(AtomicUsize::new(OUTPUT_LIMIT));
    let stdout_reader = spawn_output_reader(stdout, budget.clone());
    let stderr_reader = spawn_output_reader(stderr, budget);
    if let Err(error) = stdin
        .write_all(wrapper.as_bytes())
        .and_then(|()| stdin.flush())
    {
        let _ = child.kill();
        let _ = child.wait();
        let _ = stdout_reader.join();
        let _ = stderr_reader.join();
        return Err(format!("Could not send script to PowerShell 7: {error}"));
    }
    drop(stdin);
    let mut exit_code = None;
    let mut loop_error = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_code = Some(status.code().unwrap_or(1).clamp(0, 255) as u8);
                break;
            }
            Ok(None) => {}
            Err(error) => {
                loop_error = Some(error.to_string());
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = handle_pwsh_bridge(stream, &token, &waiting_for_host, &background);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => {
                loop_error = Some(error.to_string());
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    drop(listener);
    drop(job);
    let _ = stdout_reader.join();
    let _ = stderr_reader.join();
    if let Some(error) = loop_error {
        return Err(error);
    }
    Ok(exit_code.unwrap_or(1))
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

    #[test]
    fn exec_completion_extends_only_a_partial_first_argument() {
        let names = ["sample", "test_alpha", "test_beta"];
        assert_eq!(
            completion(".exec test_", ".exec", names),
            Some("alpha".into())
        );
        assert_eq!(
            completion(".EXEC test_b", ".exec", names),
            Some("eta".into())
        );
        assert_eq!(completion(".exec sample", ".exec", names), None);
        assert_eq!(completion(".exec ", ".exec", names), None);
        assert_eq!(completion(".exec test_ ", ".exec", names), None);
        assert_eq!(completion(".exec test_ arg", ".exec", names), None);
        assert_eq!(completion(".exec missing", ".exec", names), None);
        assert_eq!(completion(".exec test_\"", ".exec", names), None);
        assert_eq!(completion(".executable test_", ".exec", names), None);
    }

    #[test]
    fn powershell_wrapper_embeds_the_source_and_api_helpers() {
        let source = "param([string[]]$Arguments)\nWrite-Output 'ok'";
        let wrapper = pwsh_wrapper(4321, "abc123", source, &["due parole".into(), "è".into()]);
        assert!(wrapper.contains("$global:__BuddyPort = 4321"));
        assert!(wrapper.contains("$global:__BuddyToken = 'abc123'"));
        assert!(wrapper.contains("function Buddy-ReadClipboard"));
        assert!(wrapper.contains("function Buddy-Choose"));
        assert!(wrapper.contains("function Buddy-StorageGet"));
        assert!(wrapper.contains("function Buddy-StorageSet"));
        assert!(wrapper.contains("function Buddy-StorageRemove"));
        assert!(wrapper.contains(&hex_encode(source.as_bytes())));
        assert!(!wrapper.contains(source));
        assert!(wrapper.contains("& $__buddy_script $__buddy_args"));
        assert!(wrapper.ends_with("\n\n"));
    }

    #[test]
    fn powershell_spawn_errors_distinguish_missing_pwsh() {
        assert_eq!(
            pwsh_spawn_error(io::Error::new(io::ErrorKind::NotFound, "missing")),
            PWSH_MISSING_MARKER
        );
        assert!(
            pwsh_spawn_error(io::Error::other("denied")).contains("Could not start PowerShell 7")
        );
    }
}
