use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    os::windows::io::AsRawHandle,
    path::{Component, Path},
};
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW},
};

const FILE_LIMIT: u64 = 256 * 1024;
const LIST_LIMIT: usize = 1_000;

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let value = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        encoded.push(BASE64_ALPHABET[((value >> 18) & 63) as usize] as char);
        encoded.push(BASE64_ALPHABET[((value >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            encoded.push(BASE64_ALPHABET[((value >> 6) & 63) as usize] as char);
        } else {
            encoded.push('=');
        }
        if chunk.len() > 2 {
            encoded.push(BASE64_ALPHABET[(value & 63) as usize] as char);
        } else {
            encoded.push('=');
        }
    }
    encoded
}

pub(crate) fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let value_of = |byte: u8| -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some(u32::from(byte - b'A')),
            b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut decoded = Vec::with_capacity(bytes.len() / 4 * 3);
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let last = index + 1 == bytes.len() / 4;
        let padding = chunk.iter().rev().take_while(|byte| **byte == b'=').count();
        if padding > 2 || (!last && padding > 0) {
            return None;
        }
        let mut value = 0u32;
        for (position, byte) in chunk.iter().enumerate() {
            let digit = if *byte == b'=' {
                if position < 4 - padding {
                    return None;
                }
                0
            } else {
                value_of(*byte)?
            };
            value = (value << 6) | digit;
        }
        decoded.push((value >> 16) as u8);
        if padding < 2 {
            decoded.push((value >> 8) as u8);
        }
        if padding < 1 {
            decoded.push(value as u8);
        }
    }
    Some(decoded)
}

fn write_file_bytes(
    dir: &Dir,
    path: &Path,
    bytes: &[u8],
    too_large: &str,
) -> Result<Option<String>, String> {
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(too_large.to_owned());
    }
    let parent = dir
        .open_dir(
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )
        .map_err(|_| "Could not write file.")?;
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).map_err(|_| "Could not write file.")?;
    let temporary = format!(".shortcutbuddy-{:016x}.tmp", u64::from_le_bytes(nonce));
    let result = parent
        .open_with(&temporary, OpenOptions::new().write(true).create_new(true))
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| parent.rename(&temporary, &parent, path.file_name().unwrap()));
    if result.is_err() {
        let _ = parent.remove_file(&temporary);
        return Err("Could not write file.".into());
    }
    Ok(None)
}

#[derive(Deserialize, Serialize)]
pub(crate) struct FileRequest {
    pub(crate) folder: usize,
    pub(crate) path: String,
    #[serde(default)]
    pub(crate) text: Option<String>,
    #[serde(default)]
    pub(crate) destination: Option<String>,
}

pub(crate) fn normalize_path_text(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        path.to_owned()
    }
}

fn relative(path: &str, allow_root: bool) -> Result<&Path, String> {
    if path.len() > 4096 || path.chars().any(char::is_control) {
        return Err("Invalid file path.".into());
    }
    let path = Path::new(path);
    if path.as_os_str().is_empty() && allow_root {
        return Ok(path);
    }
    if path.as_os_str().is_empty()
        || !path.components().all(|part| match part {
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                let base = name.split('.').next().unwrap_or("").to_ascii_uppercase();
                !name.contains(':')
                    && !name.ends_with(['.', ' '])
                    && !matches!(
                        base.as_str(),
                        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                    )
                    && !(base.len() == 4
                        && (base.starts_with("COM") || base.starts_with("LPT"))
                        && base.as_bytes()[3].is_ascii_digit()
                        && base.as_bytes()[3] != b'0')
            }
            _ => false,
        })
    {
        return Err("Use a relative path inside the authorized folder.".into());
    }
    Ok(path)
}

pub(crate) fn handle(
    folders: &[String],
    operation: &str,
    data: Option<&str>,
) -> Result<Option<String>, String> {
    let request: FileRequest = serde_json::from_str(data.ok_or("Invalid file request.")?)
        .map_err(|_| "Invalid file request.")?;
    let root = folders
        .get(request.folder)
        .ok_or("Folder is not authorized.")?;
    let dir = Dir::open_ambient_dir(root, ambient_authority())
        .map_err(|_| "Authorized folder is unavailable.")?;
    let mut actual = vec![0u16; 32_768];
    let length = unsafe {
        GetFinalPathNameByHandleW(
            HANDLE(dir.as_raw_handle()),
            &mut actual,
            GETFINALPATHNAMEBYHANDLE_FLAGS(0),
        )
    } as usize;
    if length == 0
        || length >= actual.len()
        || !normalize_path_text(&String::from_utf16_lossy(&actual[..length]))
            .eq_ignore_ascii_case(&normalize_path_text(root))
    {
        return Err(
            "Authorized folder has changed. Revoke permissions and select it again.".into(),
        );
    }
    let path = relative(&request.path, operation == "files.list")?;
    match operation {
        "files.readText" => {
            let mut file = dir.open(path).map_err(|_| "Could not read file.")?;
            let mut bytes = Vec::new();
            Read::by_ref(&mut file)
                .take(FILE_LIMIT + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "Could not read file.")?;
            if bytes.len() as u64 > FILE_LIMIT {
                return Err("File is too large.".into());
            }
            String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| "File is not UTF-8 text.".into())
        }
        "files.readBase64" => {
            let mut file = dir.open(path).map_err(|_| "Could not read file.")?;
            let mut bytes = Vec::new();
            Read::by_ref(&mut file)
                .take(FILE_LIMIT + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "Could not read file.")?;
            if bytes.len() as u64 > FILE_LIMIT {
                return Err("File is too large.".into());
            }
            Ok(Some(base64_encode(&bytes)))
        }
        "files.writeText" => {
            let text = request.text.ok_or("File text is required.")?;
            write_file_bytes(&dir, path, text.as_bytes(), "File text is too large.")
        }
        "files.writeBase64" => {
            let text = request.text.ok_or("File text is required.")?;
            let bytes = base64_decode(&text).ok_or("Invalid base64 data.")?;
            write_file_bytes(&dir, path, &bytes, "File is too large.")
        }
        "files.list" => {
            let mut names = Vec::new();
            let listing = if path.as_os_str().is_empty() {
                Path::new(".")
            } else {
                path
            };
            for entry in dir
                .read_dir(listing)
                .map_err(|_| "Could not list folder.")?
            {
                let entry = entry.map_err(|_| "Could not list folder.")?;
                if names.len() == LIST_LIMIT {
                    return Err("Folder contains too many entries.".into());
                }
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
            names.sort();
            serde_json::to_string(&names)
                .map(Some)
                .map_err(|_| "Could not list folder.".into())
        }
        "files.removeFile" => {
            dir.remove_file(path)
                .map_err(|_| "Could not remove file.")?;
            Ok(None)
        }
        "files.createDir" => {
            dir.create_dir(path)
                .map_err(|_| "Could not create folder.")?;
            Ok(None)
        }
        "files.removeDir" => {
            dir.remove_dir(path)
                .map_err(|_| "Could not remove folder.")?;
            Ok(None)
        }
        "files.rename" => {
            let destination = relative(
                request
                    .destination
                    .as_deref()
                    .ok_or("Destination is required.")?,
                false,
            )?;
            dir.rename(path, &dir, destination)
                .map_err(|_| "Could not rename file or folder.")?;
            Ok(None)
        }
        _ => Err("Unknown Buddybar API.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn authorized_folder_can_manage_files_but_cannot_escape() {
        let base = std::env::temp_dir().join(format!(
            "shortcutbuddy-script-files-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let allowed = base.join("allowed");
        let outside = base.join("outside");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), "secret").unwrap();
        let folders = [allowed
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned()];
        let call = |op: &str, path: &str, text: Option<&str>| {
            let request = FileRequest {
                folder: 0,
                path: path.into(),
                text: text.map(str::to_owned),
                destination: None,
            };
            handle(
                &folders,
                op,
                Some(&serde_json::to_string(&request).unwrap()),
            )
        };
        assert_eq!(normalize_path_text(r"\\?\C:\Demo"), r"C:\Demo");
        assert_eq!(
            normalize_path_text(r"\\?\UNC\server\share"),
            r"\\server\share"
        );
        call("files.createDir", "sub", None).unwrap();
        call("files.writeText", "sub/note.txt", Some("hello")).unwrap();
        call("files.writeText", "sub/note.txt", Some("hello")).unwrap();
        call("files.writeBase64", "sub/bin.dat", Some("AAH+/w==")).unwrap();
        assert_eq!(
            call("files.readBase64", "sub/bin.dat", None).unwrap(),
            Some("AAH+/w==".into())
        );
        assert_eq!(
            std::fs::read(allowed.join("sub").join("bin.dat")).unwrap(),
            [0u8, 1, 254, 255]
        );
        assert_eq!(
            call("files.writeBase64", "sub/bad.dat", Some("not base64!")),
            Err("Invalid base64 data.".into())
        );
        let oversized = base64_encode(&vec![0u8; FILE_LIMIT as usize + 1]);
        assert_eq!(
            call("files.writeBase64", "sub/large.dat", Some(&oversized)),
            Err("File is too large.".into())
        );
        call("files.removeFile", "sub/bin.dat", None).unwrap();
        assert_eq!(
            call("files.readText", "sub/note.txt", None).unwrap(),
            Some("hello".into())
        );
        assert_eq!(
            call("files.list", "sub", None).unwrap(),
            Some(r#"["note.txt"]"#.into())
        );
        handle(
            &folders,
            "files.rename",
            Some(r#"{"folder":0,"path":"sub/note.txt","destination":"sub/renamed.txt"}"#),
        )
        .unwrap();
        assert_eq!(
            call("files.readText", "sub/renamed.txt", None).unwrap(),
            Some("hello".into())
        );
        assert!(
            call(
                "files.writeText",
                "sub/renamed.txt",
                Some(&"x".repeat(256 * 1024 + 1))
            )
            .is_err()
        );
        assert_eq!(
            call("files.readText", "sub/renamed.txt", None).unwrap(),
            Some("hello".into())
        );
        std::fs::write(allowed.join("binary.dat"), [0xff]).unwrap();
        assert!(call("files.readText", "binary.dat", None).is_err());
        for path in [
            "../outside/secret.txt",
            outside.join("secret.txt").to_str().unwrap(),
            r"\\?\C:\outside\secret.txt",
            "NUL",
            "sub/COM1.txt",
            "sub/note.txt:stream",
            "sub/trailing.",
        ] {
            assert!(call("files.readText", path, None).is_err());
            assert!(call("files.writeText", path, Some("bad")).is_err());
            assert!(call("files.removeFile", path, None).is_err());
        }
        assert!(handle(
            &folders,
            "files.rename",
            Some(r#"{"folder":0,"path":"sub/renamed.txt","destination":"../outside/renamed.txt"}"#),
        )
        .is_err());
        assert!(allowed.join("sub/renamed.txt").exists());
        assert!(!outside.join("renamed.txt").exists());
        let link = allowed.join("link");
        if std::os::windows::fs::symlink_dir(&outside, &link).is_ok() {
            assert!(call("files.readText", "link/secret.txt", None).is_err());
            assert!(call("files.writeText", "link/secret.txt", Some("bad")).is_err());
        }
        assert_eq!(
            std::fs::read_to_string(outside.join("secret.txt")).unwrap(),
            "secret"
        );
        assert_eq!(
            handle(
                &[
                    folders[0].clone(),
                    outside
                        .canonicalize()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned()
                ],
                "files.readText",
                Some(r#"{"folder":1,"path":"secret.txt"}"#),
            )
            .unwrap(),
            Some("secret".into())
        );
        call("files.removeFile", "sub/renamed.txt", None).unwrap();
        call("files.removeDir", "sub", None).unwrap();
        assert!(handle(&[], "files.list", Some(r#"{"folder":0,"path":""}"#)).is_err());
        let moved = base.join("moved");
        std::fs::rename(&allowed, &moved).unwrap();
        assert!(call("files.readText", "secret.txt", None).is_err());
        if std::os::windows::fs::symlink_dir(&outside, &allowed).is_ok() {
            assert!(call("files.readText", "secret.txt", None).is_err());
            std::fs::remove_dir(&allowed).unwrap();
        }
        std::fs::remove_dir_all(&base).unwrap();
    }
}
