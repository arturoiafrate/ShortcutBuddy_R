use crate::processes::{KillFailure, ProcessInfo};
use std::path::Path;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, HANDLE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, IsProcessCritical, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
    TerminateProcess,
};
use windows::core::PWSTR;

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn wide_string(buffer: &[u16]) -> String {
    let len = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

fn image_name(process: HANDLE) -> Option<String> {
    let mut buffer = [0u16; 32_768];
    let mut len = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    let path = String::from_utf16_lossy(&buffer[..len as usize]);
    Path::new(&path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

fn creation_time(process: HANDLE) -> Option<u64> {
    let mut creation = Default::default();
    let mut exit = Default::default();
    let mut kernel = Default::default();
    let mut user = Default::default();
    unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) }.ok()?;
    Some((u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
}

fn failure_for(error: windows::core::Error) -> KillFailure {
    if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
        KillFailure::AccessDenied
    } else if error.code() == ERROR_INVALID_PARAMETER.to_hresult() {
        KillFailure::NotFound
    } else {
        KillFailure::Failed
    }
}

pub(crate) fn list_processes() -> Result<Vec<ProcessInfo>, ()> {
    #[cfg(debug_assertions)]
    if super::app_is_virtual() {
        return super::debug::virtual_processes();
    }
    os_list_processes()
}

pub(crate) fn kill_process(target: &ProcessInfo) -> Result<(), KillFailure> {
    #[cfg(debug_assertions)]
    if super::app_is_virtual() {
        return super::debug::virtual_kill_process(target);
    }
    os_kill_process(target)
}

fn os_list_processes() -> Result<Vec<ProcessInfo>, ()> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.map_err(|_| ())?;
    let snapshot = OwnedHandle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe { Process32FirstW(snapshot.0, &mut entry) }.map_err(|_| ())?;
    let mut processes = Vec::new();
    loop {
        let pid = entry.th32ProcessID;
        let name = wide_string(&entry.szExeFile);
        if pid != 0 && !name.is_empty() {
            let started = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
                .ok()
                .and_then(|handle| {
                    let handle = OwnedHandle(handle);
                    creation_time(handle.0)
                })
                .unwrap_or(0);
            processes.push(ProcessInfo { pid, name, started });
        }
        if unsafe { Process32NextW(snapshot.0, &mut entry) }.is_err() {
            break;
        }
    }
    Ok(processes)
}

fn os_kill_process(target: &ProcessInfo) -> Result<(), KillFailure> {
    if target.pid == std::process::id() {
        return Err(KillFailure::SelfProcess);
    }
    let process = unsafe {
        OpenProcess(
            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            target.pid,
        )
    }
    .map_err(failure_for)?;
    let process = OwnedHandle(process);
    if target.started != 0 && creation_time(process.0) != Some(target.started) {
        return Err(KillFailure::NotFound);
    }
    if !image_name(process.0).is_some_and(|name| name.eq_ignore_ascii_case(&target.name)) {
        return Err(KillFailure::NotFound);
    }
    let mut critical = windows::core::BOOL::default();
    unsafe { IsProcessCritical(process.0, &mut critical) }.map_err(|_| KillFailure::Failed)?;
    if critical.as_bool() {
        return Err(KillFailure::Protected);
    }
    unsafe { TerminateProcess(process.0, 1) }.map_err(failure_for)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_snapshot_lists_the_current_process_and_refuses_self_termination() {
        let current_pid = std::process::id();
        let processes = os_list_processes().expect("process snapshot");
        let current = processes
            .iter()
            .find(|process| process.pid == current_pid)
            .expect("current process is listed");
        assert!(!current.name.is_empty());
        assert_eq!(os_kill_process(current), Err(KillFailure::SelfProcess));
    }
}
