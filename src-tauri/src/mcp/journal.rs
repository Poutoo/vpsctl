//! Journal des appels d'outils reçus de Claude (`mcp-journal.jsonl`) : une
//! ligne JSON par appel, ajoutée en fin de fichier. Le contenu renvoyé à
//! Claude n'y figure jamais.
//!
//! Rétention : au démarrage, et dès que le fichier dépasse `MAX_ENTRIES`, il
//! est réécrit sans les entrées de plus de 30 jours ni au-delà des
//! `MAX_ENTRIES` plus récentes. Une ligne illisible est ignorée.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config::write_atomic;
use crate::error::AppError;

const FILE_NAME: &str = "mcp-journal.jsonl";
pub const MAX_ENTRIES: usize = 5_000;
pub const RETENTION_MS: u64 = 30 * 24 * 60 * 60 * 1000;
pub const ARGUMENTS_MAX: usize = 1_024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum JournalOutcome {
    Ok,
    Refused,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JournalEntry {
    /// Millisecondes depuis l'epoch Unix.
    #[ts(type = "number")]
    pub at: u64,
    pub client: String,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub tool: String,
    /// JSON compact, `ARGUMENTS_MAX` caractères au plus.
    pub arguments: String,
    pub outcome: JournalOutcome,
    /// Cause d'un refus ou d'une erreur.
    pub detail: Option<String>,
    #[ts(type = "number")]
    pub duration_ms: u64,
}

/// Arguments tels qu'enregistrés : JSON compact, tronqué.
pub fn arguments_text(arguments: &serde_json::Value) -> String {
    let text = match arguments {
        serde_json::Value::Null => "{}".to_string(),
        other => other.to_string(),
    };
    if text.chars().count() <= ARGUMENTS_MAX {
        return text;
    }
    let mut cut: String = text.chars().take(ARGUMENTS_MAX - 1).collect();
    cut.push('…');
    cut
}

fn parse(content: &str) -> Vec<JournalEntry> {
    content
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// Entrées gardées, de la plus ancienne à la plus récente.
fn retain(mut entries: Vec<JournalEntry>, now: u64) -> Vec<JournalEntry> {
    entries.retain(|entry| now.saturating_sub(entry.at) <= RETENTION_MS);
    let excess = entries.len().saturating_sub(MAX_ENTRIES);
    entries.drain(..excess);
    entries
}

fn encode(entries: &[JournalEntry]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for entry in entries {
        bytes.extend(serde_json::to_vec(entry).expect("entrée sérialisable"));
        bytes.push(b'\n');
    }
    bytes
}

pub struct Journal {
    path: PathBuf,
    /// Nombre de lignes du fichier.
    count: Mutex<usize>,
}

impl Journal {
    pub fn open(config_dir: &Path, now: u64) -> Self {
        let journal = Self {
            path: config_dir.join(FILE_NAME),
            count: Mutex::new(0),
        };
        let _ = journal.compact(now);
        journal
    }

    fn lock(&self) -> MutexGuard<'_, usize> {
        self.count
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn read_file(&self) -> Vec<JournalEntry> {
        fs::read_to_string(&self.path)
            .map(|content| parse(&content))
            .unwrap_or_default()
    }

    /// Réécrit le fichier avec les seules entrées gardées.
    fn compact(&self, now: u64) -> Result<(), AppError> {
        let mut count = self.lock();
        let entries = retain(self.read_file(), now);
        if self.path.exists() {
            write_atomic(&self.path, &encode(&entries), "du journal de Claude")?;
        }
        *count = entries.len();
        Ok(())
    }

    pub fn append(&self, entry: &JournalEntry) -> Result<(), AppError> {
        let full = {
            let mut count = self.lock();
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)
                .map_err(|e| AppError::io(format!("écriture du journal de Claude : {e}")))?;
            file.write_all(&encode(std::slice::from_ref(entry)))
                .map_err(|e| AppError::io(format!("écriture du journal de Claude : {e}")))?;
            *count += 1;
            *count > MAX_ENTRIES
        };
        if full {
            self.compact(entry.at)?;
        }
        Ok(())
    }

    /// Entrées, la plus récente en premier.
    pub fn entries(&self) -> Vec<JournalEntry> {
        let _count = self.lock();
        let mut entries = self.read_file();
        entries.reverse();
        entries
    }

    pub fn clear(&self) -> Result<(), AppError> {
        let mut count = self.lock();
        match fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(AppError::io(format!(
                    "effacement du journal de Claude : {e}"
                )))
            }
        }
        *count = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DAY: u64 = 24 * 60 * 60 * 1000;

    fn entry(at: u64) -> JournalEntry {
        JournalEntry {
            at,
            client: "claude-code".into(),
            profile_id: Some("p".into()),
            profile_name: Some("vps".into()),
            tool: "atlas_status".into(),
            arguments: "{}".into(),
            outcome: JournalOutcome::Ok,
            detail: None,
            duration_ms: 3,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vpsctl-journal-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn arguments_are_compact_and_truncated() {
        assert_eq!(arguments_text(&serde_json::Value::Null), "{}");
        assert_eq!(arguments_text(&json!({ "x": 1 })), r#"{"x":1}"#);
        let long = arguments_text(&json!({ "x": "é".repeat(2_000) }));
        assert_eq!(long.chars().count(), ARGUMENTS_MAX);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn retention_drops_old_entries_and_keeps_the_newest() {
        let now = 100 * DAY;
        let kept = retain(vec![entry(now - 31 * DAY), entry(now - 29 * DAY)], now);
        assert_eq!(kept, [entry(now - 29 * DAY)]);

        let many: Vec<_> = (0..MAX_ENTRIES as u64 + 10)
            .map(|i| entry(now - 1_000 + i))
            .collect();
        let kept = retain(many, now);
        assert_eq!(kept.len(), MAX_ENTRIES);
        assert_eq!(kept[0].at, now - 1_000 + 10);
    }

    #[test]
    fn entries_are_appended_read_newest_first_and_cleared() {
        let dir = temp_dir("ajout");
        let journal = Journal::open(&dir, 10 * DAY);
        assert!(journal.entries().is_empty());
        journal.append(&entry(10 * DAY)).unwrap();
        journal.append(&entry(10 * DAY + 1)).unwrap();
        fs::OpenOptions::new()
            .append(true)
            .open(dir.join(FILE_NAME))
            .unwrap()
            .write_all(b"ligne abimee\n")
            .unwrap();
        let entries = journal.entries();
        assert_eq!(
            entries.iter().map(|e| e.at).collect::<Vec<_>>(),
            [10 * DAY + 1, 10 * DAY]
        );

        // Réouverture 31 jours plus tard : tout a expiré.
        let reopened = Journal::open(&dir, 41 * DAY + 2);
        assert!(reopened.entries().is_empty());

        reopened.append(&entry(41 * DAY)).unwrap();
        reopened.clear().unwrap();
        assert!(!dir.join(FILE_NAME).exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_file_is_compacted_beyond_the_limit() {
        let dir = temp_dir("limite");
        let now = 10 * DAY;
        fs::write(
            dir.join(FILE_NAME),
            encode(
                &(0..MAX_ENTRIES as u64)
                    .map(|i| entry(now + i))
                    .collect::<Vec<_>>(),
            ),
        )
        .unwrap();
        let journal = Journal::open(&dir, now);
        journal.append(&entry(now + MAX_ENTRIES as u64)).unwrap();
        let entries = journal.entries();
        assert_eq!(entries.len(), MAX_ENTRIES);
        assert_eq!(entries[0].at, now + MAX_ENTRIES as u64);
        let _ = fs::remove_dir_all(dir);
    }
}
