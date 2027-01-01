use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::types::FaultId;

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JournalEntry {
    pub target_id: String,
    pub fault_id: FaultId,
    pub rollback_commands: Vec<String>,
    pub created_at_unix_ms: u64,
}

impl JournalEntry {
    pub fn new(
        target_id: impl Into<String>,
        fault_id: FaultId,
        rollback_commands: Vec<String>,
    ) -> Result<Self, JournalError> {
        let created_at_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| JournalError::ClockBeforeEpoch)?
            .as_millis()
            .try_into()
            .map_err(|_| JournalError::TimestampOverflow)?;

        Ok(Self {
            target_id: target_id.into(),
            fault_id,
            rollback_commands,
            created_at_unix_ms,
        })
    }
}

#[derive(Debug, Error)]
pub enum JournalError {
    #[error("journal I/O failed at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("journal JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("journal lock was poisoned")]
    LockPoisoned,
    #[error("journal already contains fault {0}")]
    DuplicateFault(FaultId),
    #[error("journal does not contain fault {0}")]
    MissingFault(FaultId),
    #[error("system clock is before the Unix epoch")]
    ClockBeforeEpoch,
    #[error("timestamp does not fit in milliseconds")]
    TimestampOverflow,
}

#[derive(Debug)]
pub struct RollbackJournal {
    path: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl Clone for RollbackJournal {
    fn clone(&self) -> Self {
        Self {
            path: self.path.clone(),
            lock: Arc::clone(&self.lock),
        }
    }
}

impl RollbackJournal {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn entries(&self) -> Result<Vec<JournalEntry>, JournalError> {
        let _guard = self.lock.lock().map_err(|_| JournalError::LockPoisoned)?;
        self.read_entries()
    }

    pub fn get(&self, fault_id: &FaultId) -> Result<Option<JournalEntry>, JournalError> {
        let _guard = self.lock.lock().map_err(|_| JournalError::LockPoisoned)?;
        Ok(self
            .read_entries()?
            .into_iter()
            .find(|entry| &entry.fault_id == fault_id))
    }

    pub fn append(&self, entry: JournalEntry) -> Result<(), JournalError> {
        let _guard = self.lock.lock().map_err(|_| JournalError::LockPoisoned)?;
        let mut entries = self.read_entries()?;
        if entries
            .iter()
            .any(|existing| existing.fault_id == entry.fault_id)
        {
            return Err(JournalError::DuplicateFault(entry.fault_id));
        }
        entries.push(entry);
        self.write_entries(&entries)
    }

    pub fn remove(&self, fault_id: &FaultId) -> Result<JournalEntry, JournalError> {
        let _guard = self.lock.lock().map_err(|_| JournalError::LockPoisoned)?;
        let mut entries = self.read_entries()?;
        let index = entries
            .iter()
            .position(|entry| &entry.fault_id == fault_id)
            .ok_or_else(|| JournalError::MissingFault(fault_id.clone()))?;
        let removed = entries.remove(index);
        self.write_entries(&entries)?;
        Ok(removed)
    }

    fn read_entries(&self) -> Result<Vec<JournalEntry>, JournalError> {
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(JournalError::Io {
                    path: self.path.clone(),
                    source,
                });
            }
        };
        let mut contents = Vec::new();
        file.read_to_end(&mut contents)
            .map_err(|source| JournalError::Io {
                path: self.path.clone(),
                source,
            })?;
        if contents.is_empty() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_slice(&contents)?)
    }

    fn write_entries(&self, entries: &[JournalEntry]) -> Result<(), JournalError> {
        let parent = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|source| JournalError::Io {
            path: parent.to_path_buf(),
            source,
        })?;

        let temporary_path = self.temporary_path();
        let result = self.write_temporary(&temporary_path, entries);
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary_path);
            return Err(error);
        }

        if let Err(source) = fs::rename(&temporary_path, &self.path) {
            let _ = fs::remove_file(&temporary_path);
            return Err(JournalError::Io {
                path: self.path.clone(),
                source,
            });
        }
        File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(|source| JournalError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        Ok(())
    }

    fn write_temporary(
        &self,
        temporary_path: &Path,
        entries: &[JournalEntry],
    ) -> Result<(), JournalError> {
        let contents = serde_json::to_vec_pretty(entries)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(temporary_path)
            .map_err(|source| JournalError::Io {
                path: temporary_path.to_path_buf(),
                source,
            })?;
        file.write_all(&contents)
            .and_then(|()| file.sync_all())
            .map_err(|source| JournalError::Io {
                path: temporary_path.to_path_buf(),
                source,
            })
    }

    fn temporary_path(&self) -> PathBuf {
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let file_name = self.path.file_name().unwrap_or_default().to_string_lossy();
        self.path.with_file_name(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            sequence
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn entry(fault_id: &str) -> JournalEntry {
        JournalEntry::new(
            "target-1",
            FaultId::new(fault_id),
            vec!["rollback command".to_owned()],
        )
        .expect("journal entry")
    }

    #[test]
    fn atomically_persists_reads_and_removes_entries() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("nested/journal.json");
        let journal = RollbackJournal::new(&path);
        let original = entry("fault-1");

        journal.append(original.clone()).expect("append");
        assert_eq!(journal.entries().expect("entries"), vec![original.clone()]);
        assert_eq!(
            journal.get(&original.fault_id).expect("get"),
            Some(original.clone())
        );

        let removed = journal.remove(&original.fault_id).expect("remove");
        assert_eq!(removed, original);
        assert!(journal.entries().expect("empty entries").is_empty());
    }

    #[test]
    fn rejects_duplicates_and_preserves_journal_contents() {
        let directory = tempdir().expect("tempdir");
        let journal = RollbackJournal::new(directory.path().join("journal.json"));
        let original = entry("fault-1");

        journal.append(original.clone()).expect("append");
        assert!(matches!(
            journal.append(original.clone()),
            Err(JournalError::DuplicateFault(_))
        ));
        assert_eq!(journal.entries().expect("entries"), vec![original]);
    }

    #[test]
    fn reports_corrupt_journal_instead_of_treating_it_as_empty() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("journal.json");
        fs::write(&path, "not json").expect("write corrupted journal");

        assert!(matches!(
            RollbackJournal::new(path).entries(),
            Err(JournalError::Json(_))
        ));
    }
}
