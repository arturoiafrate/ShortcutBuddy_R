use std::{
    collections::HashSet,
    io::{self, Seek, Write},
};

use serde::{Deserialize, Serialize};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use crate::snippets::{self, Draft};

const BACKUP_FORMAT: &str = "shortcutbuddy-snippets";
const BACKUP_VERSION: u32 = 1;
pub(crate) const MAX_BACKUP_BYTES: u64 = 256 * 1024 * 1024;
const MAX_BACKUP_SNIPPETS: usize = 100_000;
const MAX_FILE_STEM_UNITS: usize = 255 - ".txt".len();

pub(crate) struct TransferSnippet<'a> {
    pub(crate) title: &'a str,
    pub(crate) content: &'a str,
    pub(crate) tags: Vec<&'a str>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum TransferError {
    TooLarge,
    TooMany,
    InvalidBackup,
    UnsupportedVersion,
    InvalidSnippet,
    ReadFailed,
    WriteFailed,
    ArchiveFailed,
}

#[derive(Serialize)]
struct BackupRef<'a> {
    format: &'static str,
    version: u32,
    snippets: Vec<BackupSnippetRef<'a>>,
}

#[derive(Serialize)]
struct BackupSnippetRef<'a> {
    title: &'a str,
    tags: Vec<&'a str>,
    content: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    format: String,
    version: u32,
    snippets: Vec<BackupSnippet>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupSnippet {
    title: String,
    tags: Vec<String>,
    content: String,
}

pub(crate) fn encode_backup(
    writer: impl Write,
    snippets: &[TransferSnippet<'_>],
) -> Result<(), TransferError> {
    encode_backup_limited(writer, snippets, MAX_BACKUP_BYTES)
}

fn encode_backup_limited(
    writer: impl Write,
    snippets: &[TransferSnippet<'_>],
    max_bytes: u64,
) -> Result<(), TransferError> {
    if snippets.len() > MAX_BACKUP_SNIPPETS {
        return Err(TransferError::TooMany);
    }
    let backup = BackupRef {
        format: BACKUP_FORMAT,
        version: BACKUP_VERSION,
        snippets: snippets
            .iter()
            .map(|snippet| BackupSnippetRef {
                title: snippet.title,
                tags: snippet.tags.clone(),
                content: snippet.content,
            })
            .collect(),
    };
    let mut writer = LimitedWriter {
        inner: writer,
        written: 0,
        limit: max_bytes,
        exceeded: false,
    };
    match serde_json::to_writer(&mut writer, &backup) {
        Ok(()) => Ok(()),
        Err(_) if writer.exceeded => Err(TransferError::TooLarge),
        Err(_) => Err(TransferError::WriteFailed),
    }
}

struct LimitedWriter<W> {
    inner: W,
    written: u64,
    limit: u64,
    exceeded: bool,
}

impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if self.written.saturating_add(buffer.len() as u64) > self.limit {
            self.exceeded = true;
            return Err(io::Error::other("backup exceeds size limit"));
        }
        let written = self.inner.write(buffer)?;
        self.written += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub(crate) fn decode_backup(bytes: &[u8]) -> Result<Vec<Draft>, TransferError> {
    if bytes.len() as u64 > MAX_BACKUP_BYTES {
        return Err(TransferError::TooLarge);
    }
    let backup: Backup = serde_json::from_slice(bytes).map_err(|_| TransferError::InvalidBackup)?;
    if backup.format != BACKUP_FORMAT {
        return Err(TransferError::InvalidBackup);
    }
    if backup.version != BACKUP_VERSION {
        return Err(TransferError::UnsupportedVersion);
    }
    if backup.snippets.len() > MAX_BACKUP_SNIPPETS {
        return Err(TransferError::TooMany);
    }
    backup
        .snippets
        .into_iter()
        .map(|snippet| {
            let joined = snippet.tags.join(",");
            let draft = snippets::draft(&snippet.title, &snippet.content, &joined)
                .ok_or(TransferError::InvalidSnippet)?;
            if draft.title != snippet.title
                || draft.tags.len() != snippet.tags.len()
                || draft
                    .tags
                    .iter()
                    .zip(&snippet.tags)
                    .any(|(tag, name)| tag.name != *name)
            {
                return Err(TransferError::InvalidSnippet);
            }
            Ok(draft)
        })
        .collect()
}

pub(crate) fn encode_zip(
    writer: impl Write + Seek,
    snippets: &[TransferSnippet<'_>],
) -> Result<(), TransferError> {
    let mut archive = ZipWriter::new(writer);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut used = HashSet::new();
    for snippet in snippets {
        let name = unique_file_name(snippet.title, &mut used);
        archive
            .start_file(name, options)
            .map_err(|_| TransferError::ArchiveFailed)?;
        archive
            .write_all(snippet.content.as_bytes())
            .map_err(|_| TransferError::ArchiveFailed)?;
    }
    archive.finish().map_err(|_| TransferError::ArchiveFailed)?;
    Ok(())
}

fn unique_file_name(title: &str, used: &mut HashSet<String>) -> String {
    let base = sanitize_file_stem(title);
    for index in 1u64.. {
        let suffix = if index == 1 {
            String::new()
        } else {
            format!(" ({index})")
        };
        let mut stem = truncate_utf16(&base, MAX_FILE_STEM_UNITS - suffix.len())
            .trim_end_matches([' ', '.'])
            .to_owned();
        if stem.is_empty() {
            stem = "Snippet".into();
        }
        let name = format!("{stem}{suffix}.txt");
        if used.insert(name.to_lowercase()) {
            return name;
        }
    }
    unreachable!()
}

fn sanitize_file_stem(title: &str) -> String {
    let replaced: String = title
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect();
    let trimmed = replaced.trim_matches(|character| character == ' ' || character == '.');
    let prefix = if is_reserved_name(trimmed) { "_" } else { "" };
    let candidate = format!("{prefix}{trimmed}");
    let stem = truncate_utf16(&candidate, MAX_FILE_STEM_UNITS)
        .trim_end_matches([' ', '.'])
        .to_owned();
    if stem.is_empty() {
        "Snippet".into()
    } else {
        stem
    }
}

fn is_reserved_name(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix)
            .is_some_and(|number| number.len() == 1 && matches!(number.as_bytes()[0], b'1'..=b'9'))
    })
}

fn truncate_utf16(value: &str, max_units: usize) -> &str {
    let mut units = 0;
    for (index, character) in value.char_indices() {
        let next = units + character.len_utf16();
        if next > max_units {
            return &value[..index];
        }
        units = next;
    }
    value
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn snippet<'a>(title: &'a str, content: &'a str, tags: &[&'a str]) -> TransferSnippet<'a> {
        TransferSnippet {
            title,
            content,
            tags: tags.to_vec(),
        }
    }

    #[test]
    fn backup_round_trip_preserves_title_content_and_tags_exactly() {
        let content = "  Prima riga\r\n\"Virgolette\" e àèìòù\n\tfine  ";
        let source = [snippet("Città", content, &["Lavoro", "Email"])];
        let mut bytes = Vec::new();
        encode_backup(&mut bytes, &source).unwrap();

        let decoded = decode_backup(&bytes).unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].title, "Città");
        assert_eq!(decoded[0].content, content);
        assert_eq!(
            decoded[0]
                .tags
                .iter()
                .map(|tag| tag.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Lavoro", "Email"]
        );
    }

    #[test]
    fn backup_export_fails_when_the_result_would_exceed_the_import_limit() {
        let source = [snippet("Titolo", "contenuto", &[])];
        let mut bytes = Vec::new();
        assert_eq!(
            encode_backup_limited(&mut bytes, &source, 16),
            Err(TransferError::TooLarge)
        );
    }

    #[test]
    fn backup_rejects_unknown_format_version_and_invalid_snippets() {
        let valid = br#"{"format":"shortcutbuddy-snippets","version":1,"snippets":[{"title":"A","tags":["x"],"content":"testo"}]}"#;
        assert!(decode_backup(valid).is_ok());

        let wrong_format = br#"{"format":"other","version":1,"snippets":[]}"#;
        assert_eq!(
            decode_backup(wrong_format),
            Err(TransferError::InvalidBackup)
        );

        let future = br#"{"format":"shortcutbuddy-snippets","version":2,"snippets":[]}"#;
        assert_eq!(
            decode_backup(future),
            Err(TransferError::UnsupportedVersion)
        );

        let bad_tag = br#"{"format":"shortcutbuddy-snippets","version":1,"snippets":[{"title":"A","tags":["x,y"],"content":"testo"}]}"#;
        assert_eq!(decode_backup(bad_tag), Err(TransferError::InvalidSnippet));

        let missing_content = br#"{"format":"shortcutbuddy-snippets","version":1,"snippets":[{"title":"A","tags":[]}]}"#;
        assert_eq!(
            decode_backup(missing_content),
            Err(TransferError::InvalidBackup)
        );

        let padded_title = br#"{"format":"shortcutbuddy-snippets","version":1,"snippets":[{"title":" A ","tags":[],"content":"testo"}]}"#;
        assert_eq!(
            decode_backup(padded_title),
            Err(TransferError::InvalidSnippet)
        );
    }

    #[test]
    fn zip_contains_exact_text_and_safe_unique_file_names() {
        let long_title = "x".repeat(300);
        let source = [
            snippet("CON", "uno", &["tag"]),
            snippet("a/b:c*?", "due\r\ntre", &[]),
            snippet("Doppio", "quattro", &[]),
            snippet("doppio", "cinque", &[]),
            snippet("Città è", "sei", &[]),
            snippet(&long_title, "sette", &[]),
        ];
        let mut bytes = Cursor::new(Vec::new());
        encode_zip(&mut bytes, &source).unwrap();

        let mut archive = zip::ZipArchive::new(Cursor::new(bytes.into_inner())).unwrap();
        let names = (0..archive.len())
            .map(|index| archive.by_index(index).unwrap().name().unwrap().to_string())
            .collect::<Vec<_>>();
        assert_eq!(names[0], "_CON.txt");
        assert_eq!(names[1], "a_b_c__.txt");
        assert_eq!(names[2], "Doppio.txt");
        assert_eq!(names[3], "doppio (2).txt");
        assert_eq!(names[4], "Città è.txt");
        assert_eq!(names[5].len(), 255);
        assert!(names[5].ends_with(".txt"));

        let mut content = String::new();
        std::io::Read::read_to_string(&mut archive.by_index(1).unwrap(), &mut content).unwrap();
        assert_eq!(content, "due\r\ntre");
    }

    #[test]
    fn file_names_avoid_empty_and_trailing_dot_or_space_stems() {
        let mut used = HashSet::new();
        assert_eq!(unique_file_name("... ", &mut used), "Snippet.txt");
        assert_eq!(unique_file_name("nome. ", &mut used), "nome.txt");
        assert_eq!(
            unique_file_name("COM1.backup", &mut used),
            "_COM1.backup.txt"
        );
        assert_eq!(unique_file_name("NUL.txt", &mut used), "_NUL.txt.txt");
    }
}
