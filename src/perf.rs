use std::{
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::Instant,
};

static PROCESS_START: OnceLock<Instant> = OnceLock::new();
static OVERLAY_START: Mutex<Option<Instant>> = Mutex::new(None);
static LOG: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();

fn log() -> &'static Mutex<Option<std::fs::File>> {
    LOG.get_or_init(|| {
        let file = std::env::var_os("SHORTCUTBUDDY_PERF_LOG")
            .and_then(|path| OpenOptions::new().create(true).append(true).open(path).ok());
        Mutex::new(file)
    })
}

fn record(name: &str, elapsed: std::time::Duration) {
    let Ok(mut guard) = log().lock() else {
        return;
    };
    let Some(file) = guard.as_mut() else {
        return;
    };
    let _ = writeln!(file, "{name}\t{}", elapsed.as_micros());
    let _ = file.flush();
}

pub(crate) fn enabled() -> bool {
    log().lock().is_ok_and(|guard| guard.is_some())
}

pub(crate) fn init() {
    let _ = PROCESS_START.set(Instant::now());
    let _ = log();
}

pub(crate) fn startup_ready() {
    if let Some(start) = PROCESS_START.get().copied()
        && enabled()
    {
        record("startup_us", start.elapsed());
    }
}

pub(crate) fn overlay_requested() {
    if !enabled() {
        return;
    }
    if let Ok(mut pending) = OVERLAY_START.lock() {
        *pending = Some(Instant::now());
    }
}

pub(crate) fn overlay_shown() {
    if !enabled() {
        return;
    }
    let start = OVERLAY_START
        .lock()
        .ok()
        .and_then(|mut pending| pending.take());
    if let Some(start) = start {
        record("overlay_us", start.elapsed());
    }
}

pub(crate) fn on_trigger(mut callback: impl FnMut() + Send + 'static) {
    let Some(log_path) = std::env::var_os("SHORTCUTBUDDY_PERF_LOG").map(PathBuf::from) else {
        return;
    };
    let mut trigger = log_path.into_os_string();
    trigger.push(".trigger");
    let trigger = PathBuf::from(trigger);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if trigger.exists() {
                let _ = std::fs::remove_file(&trigger);
                callback();
            }
        }
    });
}
