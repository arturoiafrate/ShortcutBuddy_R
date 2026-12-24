use crate::settings::ShellTerminal;
use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read},
    mem::{size_of, size_of_val},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_BROKEN_PIPE, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
            WAIT_TIMEOUT,
        },
        Globalization::{GetOEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar},
        System::{
            JobObjects::{
                CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Pipes::PeekNamedPipe,
            SystemInformation::GetSystemDirectoryW,
            Threading::{
                CREATE_NEW_CONSOLE, CREATE_NO_WINDOW, CreateProcessW,
                DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess,
                InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
                PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
                UpdateProcThreadAttribute, WaitForSingleObject,
            },
        },
    },
    core::{PCWSTR, PWSTR},
};

const OUTPUT_LIMIT: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

pub(super) struct Output {
    pub(super) text: String,
    pub(super) exit_code: Option<u32>,
    pub(super) truncated: bool,
}

fn executable(terminal: ShellTerminal) -> io::Result<PathBuf> {
    let mut buffer = [0; 260];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(io::Error::other(
            "Could not locate the Windows system directory",
        ));
    }
    let directory = PathBuf::from(OsString::from_wide(&buffer[..length]));
    Ok(directory.join(match terminal {
        ShellTerminal::PowerShell => r"WindowsPowerShell\v1.0\powershell.exe",
        ShellTerminal::Cmd => "cmd.exe",
        ShellTerminal::Wsl => "wsl.exe",
    }))
}

pub(super) fn open_terminal(terminal: ShellTerminal, command: Option<&str>) -> io::Result<()> {
    let mut process = Command::new(executable(terminal)?);
    if let Some(command) = command {
        match terminal {
            ShellTerminal::PowerShell => process.args(["-NoExit", "-Command", command]),
            ShellTerminal::Cmd => process
                .args(["/D", "/S", "/K"])
                .raw_arg(format!("\"{command}\"")),
            ShellTerminal::Wsl => process.raw_arg(wsl_command_line(command, true)),
        };
    }
    process.creation_flags(CREATE_NEW_CONSOLE.0).spawn()?;
    Ok(())
}

fn wsl_command_line(command: &str, visible: bool) -> String {
    let command = quote_argument(command);
    if visible {
        // Run the command separately so even `exit` leaves an interactive prompt.
        let wrapper = quote_argument(r#"/bin/sh -c "$1"; exec "${SHELL:-/bin/sh}" -i"#);
        format!("--exec /bin/sh -c {wrapper} buddybar {command}")
    } else {
        format!("--exec /bin/sh -c {command}")
    }
}

pub(super) fn run_inline(
    terminal: ShellTerminal,
    command: &str,
    cancelled: &AtomicBool,
) -> io::Result<Output> {
    if command.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "NUL in shell command",
        ));
    }
    check_cancelled(cancelled)?;
    let path = executable(terminal)?;
    let args = match terminal {
        ShellTerminal::PowerShell => {
            format!(
                "-NoProfile -NonInteractive -Command {}",
                quote_argument(command)
            )
        }
        // /S removes the outer quotes and leaves the typed command for CMD to parse.
        ShellTerminal::Cmd => format!("/D /S /C \"{command}\""),
        ShellTerminal::Wsl => wsl_command_line(command, false),
    };
    let mut command_line: Vec<u16> = "\""
        .encode_utf16()
        .chain(path.as_os_str().encode_wide())
        .chain("\" ".encode_utf16())
        .chain(args.encode_utf16())
        .chain([0])
        .collect();
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut reader, writer) = io::pipe()?;
    let input = File::open("NUL")?;
    let inherited = [
        HANDLE(input.as_raw_handle()),
        HANDLE(writer.as_raw_handle()),
    ];
    let job = unsafe { OwnedHandle::from_raw_handle(CreateJobObjectW(None, PCWSTR::null())?.0) };
    let jobs = [HANDLE(job.as_raw_handle())];
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        SetInformationJobObject(
            jobs[0],
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        )?;
        for handle in inherited {
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
        }
    }
    let attributes = ProcessAttributes::new()?;
    // Assign the job before the shell starts, and inherit only its own standard handles.
    unsafe {
        UpdateProcThreadAttribute(
            attributes.list,
            0,
            PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
            Some(jobs.as_ptr().cast()),
            size_of_val(&jobs),
            None,
            None,
        )?;
        UpdateProcThreadAttribute(
            attributes.list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(inherited.as_ptr().cast()),
            size_of_val(&inherited),
            None,
            None,
        )?;
    }
    let mut startup = STARTUPINFOEXW {
        lpAttributeList: attributes.list,
        ..Default::default()
    };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = inherited[0];
    startup.StartupInfo.hStdOutput = inherited[1];
    startup.StartupInfo.hStdError = inherited[1];
    let mut handles = PROCESS_INFORMATION::default();
    check_cancelled(cancelled)?;
    unsafe {
        CreateProcessW(
            PCWSTR(path.as_ptr()),
            Some(PWSTR(command_line.as_mut_ptr())),
            None,
            None,
            true,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &startup.StartupInfo,
            &mut handles,
        )?;
    }
    let process = unsafe { OwnedHandle::from_raw_handle(handles.hProcess.0) };
    drop(unsafe { OwnedHandle::from_raw_handle(handles.hThread.0) });
    drop(attributes);
    drop(writer);
    drop(input);

    let mut job = Some(job);
    let started = Instant::now();
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    let mut exit_code = None;
    let mut truncated = false;
    loop {
        check_cancelled(cancelled)?;
        if exit_code.is_none() {
            match unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), 0) } {
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    unsafe { GetExitCodeProcess(HANDLE(process.as_raw_handle()), &mut code)? };
                    exit_code = Some(code);
                    drop(job.take());
                }
                WAIT_TIMEOUT => {}
                _ => return Err(io::Error::last_os_error()),
            }
        }
        let mut available = 0;
        match unsafe {
            PeekNamedPipe(
                HANDLE(reader.as_raw_handle()),
                None,
                0,
                None,
                Some(&mut available),
                None,
            )
        } {
            Ok(()) => {}
            Err(error) if error.code() == ERROR_BROKEN_PIPE.to_hresult() => {}
            Err(error) => return Err(error.into()),
        }
        if available > 0 {
            let size = (available as usize).min(buffer.len());
            let count = reader.read(&mut buffer[..size])?;
            let keep = count.min(OUTPUT_LIMIT - bytes.len());
            bytes.extend_from_slice(&buffer[..keep]);
            truncated |= count > keep;
        } else if exit_code.is_some() {
            break;
        } else {
            std::thread::sleep(Duration::from_millis(15));
        }
        if started.elapsed() >= TIMEOUT {
            truncated |= exit_code.is_some();
            break;
        }
    }
    Ok(Output {
        text: decode_output(&bytes, terminal),
        exit_code,
        truncated,
    })
}

fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        Err(io::Error::from(io::ErrorKind::Interrupted))
    } else {
        Ok(())
    }
}

struct ProcessAttributes {
    _storage: Vec<usize>,
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
}

impl ProcessAttributes {
    fn new() -> io::Result<Self> {
        let mut size = 0;
        let _ = unsafe { InitializeProcThreadAttributeList(None, 2, None, &mut size) };
        let mut storage = vec![0; size.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(Some(list), 2, None, &mut size)? };
        Ok(Self {
            _storage: storage,
            list,
        })
    }
}

impl Drop for ProcessAttributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.list) };
    }
}

fn quote_argument(argument: &str) -> String {
    let mut quoted = String::from("\"");
    let mut backslashes = 0;
    for character in argument.chars() {
        if character == '\\' {
            backslashes += 1;
            continue;
        }
        // Windows treats backslashes as escapes only before a quote.
        let escapes = if character == '"' {
            2 * backslashes + 1
        } else {
            backslashes
        };
        quoted.extend(std::iter::repeat_n('\\', escapes));
        quoted.push(character);
        backslashes = 0;
    }
    quoted.extend(std::iter::repeat_n('\\', 2 * backslashes));
    quoted.push('"');
    quoted
}

fn decode_output(bytes: &[u8], terminal: ShellTerminal) -> String {
    // wsl.exe can emit UTF-16LE startup diagnostics before Linux starts.
    let (pairs, _) = bytes.as_chunks::<2>();
    let wsl_utf16 = terminal == ShellTerminal::Wsl
        && (bytes.starts_with(&[0xff, 0xfe])
            || pairs
                .iter()
                .take(24)
                .filter(|pair| pair[0] != 0 && pair[1] == 0)
                .count()
                >= 4);
    let text = if wsl_utf16 {
        let wide: Vec<u16> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        String::from_utf16_lossy(wide.strip_prefix(&[0xfeff]).unwrap_or(&wide))
    } else if let Ok(utf8) = std::str::from_utf8(bytes) {
        utf8.trim_start_matches('\u{feff}').to_owned()
    } else {
        let mut wide = vec![0; bytes.len()];
        let length = unsafe {
            MultiByteToWideChar(
                GetOEMCP(),
                MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
                bytes,
                Some(&mut wide),
            )
        };
        if length == 0 {
            String::from_utf8_lossy(bytes).into_owned()
        } else {
            String::from_utf16_lossy(&wide[..length as usize])
        }
    };
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\0', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wsl_keeps_quoted_linux_commands_in_a_single_argument() {
        let command = r#"printf '%s\n' "due parole" | cat"#;
        assert_eq!(
            wsl_command_line(command, false),
            r#"--exec /bin/sh -c "printf '%s\n' \"due parole\" | cat""#
        );
        assert_eq!(
            wsl_command_line(command, true),
            r#"--exec /bin/sh -c "/bin/sh -c \"$1\"; exec \"${SHELL:-/bin/sh}\" -i" buddybar "printf '%s\n' \"due parole\" | cat""#
        );
    }

    #[test]
    fn wsl_decodes_linux_output_and_windows_startup_diagnostics() {
        let diagnostic = "La distribuzione non è installata.\r\n";
        let utf16: Vec<u8> = diagnostic
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(
            decode_output(&utf16, ShellTerminal::Wsl),
            "La distribuzione non è installata.\n"
        );
        assert_eq!(decode_output("π\n".as_bytes(), ShellTerminal::Wsl), "π\n");
    }

    #[test]
    fn inline_shell_captures_output_and_exit_status_in_both_terminals() {
        for (terminal, command) in [
            (
                ShellTerminal::PowerShell,
                r#"Write-Output 'Buddybar "inline"'; [Console]::Error.WriteLine('warning'); exit 7"#,
            ),
            (
                ShellTerminal::Cmd,
                r#"echo Buddybar "inline" & echo warning 1>&2 & exit /b 7"#,
            ),
        ] {
            let output = run_inline(terminal, command, &AtomicBool::new(false)).unwrap();
            assert_eq!(output.exit_code, Some(7));
            assert!(output.text.contains("Buddybar \"inline\""));
            assert!(output.text.contains("warning"));
            assert!(!output.truncated);
        }
    }

    #[test]
    fn inline_shell_drains_output_beyond_the_display_limit() {
        let output = run_inline(
            ShellTerminal::PowerShell,
            "[Console]::Write('x' * 70000)",
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(output.exit_code, Some(0));
        assert_eq!(output.text.len(), OUTPUT_LIMIT);
        assert!(output.truncated);
    }

    #[test]
    fn inline_shell_can_be_cancelled_while_running() {
        let cancelled = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                run_inline(
                    ShellTerminal::PowerShell,
                    "Start-Sleep -Seconds 30",
                    &cancelled,
                )
            });
            std::thread::sleep(Duration::from_millis(450));
            cancelled.store(true, Ordering::Relaxed);
            assert!(
                matches!(worker.join().unwrap(), Err(error) if error.kind() == io::ErrorKind::Interrupted)
            );
        });
    }
}
