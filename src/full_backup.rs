use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Write},
};

use serde::{Deserialize, Serialize};

use crate::snippets;

const BACKUP_FORMAT: &str = "shortcutbuddy-backup";
const BACKUP_VERSION: u32 = 1;
pub(crate) const MAX_BACKUP_BYTES: u64 = 256 * 1024 * 1024;
const MAX_PROFILES: usize = 10_000;
const MAX_SCRIPTS: usize = 10_000;
const MAX_SNIPPETS: usize = 100_000;
const MAX_SETTINGS: usize = 256;
const MAX_SETTING_VALUE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FullBackup {
    pub(crate) format: String,
    pub(crate) version: u32,
    pub(crate) profiles: Vec<ProfileRecord>,
    pub(crate) scripts: Vec<ScriptRecord>,
    pub(crate) snippets: Vec<SnippetRecord>,
    pub(crate) settings: BTreeMap<String, String>,
}

impl FullBackup {
    pub(crate) fn new(
        profiles: Vec<ProfileRecord>,
        scripts: Vec<ScriptRecord>,
        snippets: Vec<SnippetRecord>,
        settings: BTreeMap<String, String>,
    ) -> Self {
        Self {
            format: BACKUP_FORMAT.into(),
            version: BACKUP_VERSION,
            profiles,
            scripts,
            snippets,
            settings,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProfileRecord {
    pub(crate) app_name: String,
    pub(crate) display_name: String,
    pub(crate) usage_count: i64,
    pub(crate) shortcuts: Vec<ShortcutRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShortcutRecord {
    pub(crate) keys_storage: String,
    pub(crate) description: String,
    pub(crate) category: Option<String>,
    pub(crate) default_keys: String,
    pub(crate) starred: bool,
    pub(crate) usage_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScriptRecord {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) language: String,
    pub(crate) alias: Option<String>,
    pub(crate) source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SnippetRecord {
    pub(crate) title: String,
    pub(crate) tags: Vec<String>,
    pub(crate) content: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum BackupError {
    TooLarge,
    TooMany,
    InvalidBackup,
    UnsupportedVersion,
    InvalidProfile,
    InvalidScript,
    InvalidSnippet,
    InvalidSettings,
    WriteFailed,
}

pub(crate) fn encode_backup(writer: impl Write, backup: &FullBackup) -> Result<(), BackupError> {
    if backup.profiles.len() > MAX_PROFILES
        || backup.scripts.len() > MAX_SCRIPTS
        || backup.snippets.len() > MAX_SNIPPETS
        || backup.settings.len() > MAX_SETTINGS
    {
        return Err(BackupError::TooMany);
    }
    let mut writer = LimitedWriter {
        inner: writer,
        written: 0,
        limit: MAX_BACKUP_BYTES,
        exceeded: false,
    };
    match serde_json::to_writer(&mut writer, backup) {
        Ok(()) => Ok(()),
        Err(_) if writer.exceeded => Err(BackupError::TooLarge),
        Err(_) => Err(BackupError::WriteFailed),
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

pub(crate) fn decode_backup(bytes: &[u8]) -> Result<FullBackup, BackupError> {
    if bytes.len() as u64 > MAX_BACKUP_BYTES {
        return Err(BackupError::TooLarge);
    }
    let backup: FullBackup =
        serde_json::from_slice(bytes).map_err(|_| BackupError::InvalidBackup)?;
    if backup.format != BACKUP_FORMAT {
        return Err(BackupError::InvalidBackup);
    }
    if backup.version != BACKUP_VERSION {
        return Err(BackupError::UnsupportedVersion);
    }
    validate(&backup)?;
    Ok(backup)
}

fn validate(backup: &FullBackup) -> Result<(), BackupError> {
    if backup.profiles.len() > MAX_PROFILES
        || backup.scripts.len() > MAX_SCRIPTS
        || backup.snippets.len() > MAX_SNIPPETS
        || backup.settings.len() > MAX_SETTINGS
    {
        return Err(BackupError::TooMany);
    }
    let mut profile_names = HashSet::new();
    for profile in &backup.profiles {
        if profile.app_name.trim().is_empty()
            || profile.app_name.len() > 1024
            || profile.display_name.trim().is_empty()
            || profile.display_name.len() > 1024
            || profile.usage_count < 0
            || !profile_names.insert(profile.app_name.to_ascii_lowercase())
        {
            return Err(BackupError::InvalidProfile);
        }
        for shortcut in &profile.shortcuts {
            if shortcut.keys_storage.trim().is_empty()
                || shortcut.keys_storage.len() > 1024
                || shortcut.description.len() > 4096
                || shortcut.default_keys.len() > 1024
                || shortcut
                    .category
                    .as_ref()
                    .is_some_and(|category| category.len() > 256)
                || shortcut.usage_count < 0
            {
                return Err(BackupError::InvalidProfile);
            }
        }
    }
    let mut script_names = HashSet::new();
    let mut script_aliases = HashSet::new();
    for script in &backup.scripts {
        if !valid_script_name(&script.name)
            || !script_names.insert(script.name.to_ascii_lowercase())
            || script.description.len() > 1024
            || !matches!(script.language.as_str(), "js" | "ps")
            || script.source.trim().is_empty()
            || script.source.len() > 256 * 1024
        {
            return Err(BackupError::InvalidScript);
        }
        if let Some(alias) = script.alias.as_deref()
            && (alias.is_empty()
                || alias.starts_with(':')
                || !crate::settings::valid_buddybar_prefix(alias)
                || !script_aliases.insert(alias.to_ascii_lowercase()))
        {
            return Err(BackupError::InvalidScript);
        }
    }
    for snippet in &backup.snippets {
        let joined = snippet.tags.join(",");
        let draft = snippets::draft(&snippet.title, &snippet.content, &joined)
            .ok_or(BackupError::InvalidSnippet)?;
        if draft.title != snippet.title
            || draft.tags.len() != snippet.tags.len()
            || draft
                .tags
                .iter()
                .zip(&snippet.tags)
                .any(|(tag, name)| tag.name != *name)
        {
            return Err(BackupError::InvalidSnippet);
        }
    }
    for (key, value) in &backup.settings {
        if !crate::settings::is_portable_preference(key) || value.len() > MAX_SETTING_VALUE_BYTES {
            return Err(BackupError::InvalidSettings);
        }
    }
    Ok(())
}

fn valid_script_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.is_ascii()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> FullBackup {
        FullBackup {
            format: BACKUP_FORMAT.into(),
            version: BACKUP_VERSION,
            profiles: vec![ProfileRecord {
                app_name: "sample.exe".into(),
                display_name: "Sample".into(),
                usage_count: 2,
                shortcuts: vec![ShortcutRecord {
                    keys_storage: "Ctrl+K".into(),
                    description: "Open".into(),
                    category: Some("General".into()),
                    default_keys: "Ctrl+K".into(),
                    starred: true,
                    usage_count: 3,
                }],
            }],
            scripts: vec![ScriptRecord {
                name: "demo".into(),
                description: "Demo".into(),
                language: "js".into(),
                alias: Some(".demo".into()),
                source: "export function main() { return 0; }".into(),
            }],
            snippets: vec![SnippetRecord {
                title: "Snippet".into(),
                tags: vec!["tag".into()],
                content: "Text".into(),
            }],
            settings: BTreeMap::from([("ui_accent".into(), "orange".into())]),
        }
    }

    #[test]
    fn round_trip_keeps_all_sections() {
        let backup = sample();
        let mut bytes = Vec::new();
        encode_backup(&mut bytes, &backup).unwrap();
        let decoded = decode_backup(&bytes).unwrap();
        assert_eq!(decoded.profiles[0].shortcuts[0].keys_storage, "Ctrl+K");
        assert_eq!(decoded.scripts[0].alias.as_deref(), Some(".demo"));
        assert_eq!(decoded.snippets[0].tags, ["tag"]);
        assert_eq!(decoded.settings.get("ui_accent").unwrap(), "orange");
    }

    #[test]
    fn rejects_secret_settings_and_invalid_entries() {
        let mut backup = sample();
        backup.settings.insert("ha_token".into(), "secret".into());
        let bytes = serde_json::to_vec(&backup).unwrap();
        assert_eq!(
            decode_backup(&bytes).unwrap_err(),
            BackupError::InvalidSettings
        );

        let mut backup = sample();
        backup.scripts[0].name = "bad name".into();
        let bytes = serde_json::to_vec(&backup).unwrap();
        assert_eq!(
            decode_backup(&bytes).unwrap_err(),
            BackupError::InvalidScript
        );

        let mut backup = sample();
        backup.profiles.push(backup.profiles[0].clone());
        let bytes = serde_json::to_vec(&backup).unwrap();
        assert_eq!(
            decode_backup(&bytes).unwrap_err(),
            BackupError::InvalidProfile
        );
    }

    #[test]
    fn rejects_unknown_format_version_and_fields() {
        let backup = sample();
        let changed = FullBackup {
            format: "other".into(),
            ..backup
        };
        assert_eq!(
            decode_backup(&serde_json::to_vec(&changed).unwrap()).unwrap_err(),
            BackupError::InvalidBackup
        );
        let version = FullBackup {
            version: 99,
            ..sample()
        };
        assert_eq!(
            decode_backup(&serde_json::to_vec(&version).unwrap()).unwrap_err(),
            BackupError::UnsupportedVersion
        );
    }
}
