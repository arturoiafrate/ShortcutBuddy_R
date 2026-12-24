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
    io::{self, Read, Write},
    process::{Command, Stdio},
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    sync::mpsc,
    thread,
    time::Duration,
};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

const REQUEST_LIMIT: u64 = 256 * 1024;
const OUTPUT_LIMIT: usize = 64 * 1024;
const WORKER_TIMEOUT: Duration = Duration::from_secs(5);
// Outside main(args)'s exit-code range, for the future console to recognize.
const WORKER_TIMEOUT_EXIT_CODE: u32 = 256;

#[derive(Deserialize)]
struct Request {
    source: String,
    args: Vec<String>,
}

#[derive(Serialize)]
struct WorkerRequest<'a> {
    source: &'a str,
    args: &'a [String],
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
) -> io::Result<WorkerOutput> {
    let request = serde_json::to_vec(&WorkerRequest { source, args }).map_err(io::Error::other)?;
    if request.len() as u64 > REQUEST_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "script request is too large",
        ));
    }
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--buddybar-script-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("script worker stdin unavailable"))?
        .write_all(&request)?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("script worker stdout unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("script worker stderr unavailable"))?;
    let stdout = thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = io::BufReader::new(stdout).read_to_end(&mut bytes);
        result.map(|_| bytes)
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
    let watchdog = thread::spawn(move || {
        if deadline.recv_timeout(WORKER_TIMEOUT) == Err(mpsc::RecvTimeoutError::Timeout) {
            // Do not wait on stdout/stderr locks or pipes when terminating a stalled worker.
            unsafe {
                let _ = TerminateProcess(GetCurrentProcess(), WORKER_TIMEOUT_EXIT_CODE);
            }
        }
    });

    let exit_code = match read_request(io::stdin().lock()).and_then(|request| {
        execute(&request).map_err(|error| {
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
    input
        .take(REQUEST_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the JavaScript request.".to_owned())?;
    if bytes.len() as u64 > REQUEST_LIMIT {
        return Err("The JavaScript request is too large.".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid JavaScript request.".into())
}

fn execute(request: &Request) -> JsResult<u8> {
    let mut context = Context::builder()
        .module_loader(Rc::new(IdleModuleLoader))
        .build()?;
    context
        .runtime_limits_mut()
        .set_loop_iteration_limit(100_000);
    context.insert_data(Cell::new(OUTPUT_LIMIT));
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
    for (index, arg) in args.iter().enumerate() {
        let text = arg.to_string(context)?.to_std_string_escaped();
        if index != 0 {
            write_output(context, &mut output, " ")?;
        }
        write_output(context, &mut output, &text)?;
    }
    write_output(context, &mut output, "\n")?;
    Ok(JsValue::undefined())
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
