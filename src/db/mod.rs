//! `redb` database initialization for Matcha.

pub mod models;
pub mod operations;

use std::path::{Path, PathBuf};

use redb::{Database, DatabaseError, StorageError};

use crate::db::models::{
    BOOKSHELF_TABLE, DOWNLOADS_TABLE, HISTORY_TABLE, MANGA_READING_MODES_TABLE,
    SEARCH_HISTORY_TABLE, SETTINGS_TABLE, SHELF_META_TABLE,
};

pub fn default_db_path() -> PathBuf {
    crate::paths::default_db_path()
}

pub fn open_default() -> Result<Database, String> {
    open_at(&default_db_path())
}

fn is_corrupt_db_error(err: &DatabaseError) -> bool {
    match err {
        DatabaseError::Storage(StorageError::Corrupted(_)) | DatabaseError::UpgradeRequired(_) => {
            true
        }
        DatabaseError::Storage(StorageError::Io(io_err)) => {
            io_err.kind() == std::io::ErrorKind::InvalidData
        }
        _ => false,
    }
}

pub fn open_at(path: &Path) -> Result<Database, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create Matcha data dir: {e}"))?;
    }
    let db = match Database::create(path) {
        Ok(d) => d,
        Err(first_err) if path.is_file() && is_corrupt_db_error(&first_err) => {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let file_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("matcha.redb");
            let mut backup = path.with_file_name(format!("{file_name}.corrupt-{ts}"));
            let mut seq = 1u32;
            while backup.exists() {
                backup = path.with_file_name(format!("{file_name}.corrupt-{ts}-{seq}"));
                seq += 1;
            }
            log::warn!(
                "Matcha db open failed ({first_err}); quarantining {} to {} and recreating",
                path.display(),
                backup.display()
            );
            if let Err(rename_err) = std::fs::rename(path, &backup) {
                log::warn!("Failed to quarantine corrupt db ({rename_err}); attempting remove");
                let _ = std::fs::remove_file(path);
            }
            Database::create(path).map_err(|e| format!("Failed to recreate Matcha db: {e}"))?
        }
        Err(first_err) => {
            return Err(format!("Failed to open Matcha db: {first_err}"));
        }
    };
    let tx = db
        .begin_write()
        .map_err(|e| format!("Failed to begin init tx: {e}"))?;
    {
        let _ = tx
            .open_table(BOOKSHELF_TABLE)
            .map_err(|e| format!("Failed to open bookshelf table: {e}"))?;
        let _ = tx
            .open_table(SHELF_META_TABLE)
            .map_err(|e| format!("Failed to open shelf_meta table: {e}"))?;
        let _ = tx
            .open_table(DOWNLOADS_TABLE)
            .map_err(|e| format!("Failed to open downloads table: {e}"))?;
        let _ = tx
            .open_table(HISTORY_TABLE)
            .map_err(|e| format!("Failed to open history table: {e}"))?;
        let _ = tx
            .open_table(SEARCH_HISTORY_TABLE)
            .map_err(|e| format!("Failed to open search_history table: {e}"))?;
        let _ = tx
            .open_table(SETTINGS_TABLE)
            .map_err(|e| format!("Failed to open settings table: {e}"))?;
        let _ = tx
            .open_table(MANGA_READING_MODES_TABLE)
            .map_err(|e| format!("Failed to open manga_reading_modes table: {e}"))?;
    }
    tx.commit()
        .map_err(|e| format!("Failed to commit init tx: {e}"))?;
    Ok(db)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn open_at_quarantines_corrupt_db_and_recreates() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("matcha.redb");
        std::fs::write(&db_path, vec![0xDEu8; 4096]).unwrap();

        let db = open_at(&db_path).expect("corrupt header db should be quarantined and recreated");
        drop(db);

        // Also corrupt an actual redb file's internal payload while preserving the magic header.
        let mut bytes = std::fs::read(&db_path).unwrap();
        for b in bytes.iter_mut().skip(64) {
            *b ^= 0xFF;
        }
        std::fs::write(&db_path, &bytes).unwrap();

        let db2 = open_at(&db_path).expect("corrupt body db should be quarantined and recreated");
        drop(db2);

        let backups: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("matcha.redb.corrupt-")
            })
            .collect();
        assert_eq!(backups.len(), 2, "expected two .corrupt-* backup files");

        let reopened = open_at(&db_path).expect("recreated db should reopen cleanly");
        assert!(operations::get_downloads(&reopened).unwrap().is_empty());
    }

    #[test]
    fn open_at_does_not_quarantine_already_open_db() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("matcha.redb");

        let live_db = open_at(&db_path).unwrap();
        let settings = models::AppSettings {
            api_host: "custom.example.com".to_owned(),
            ..Default::default()
        };
        operations::save_settings(&live_db, &settings).unwrap();

        let err = open_at(&db_path).expect_err("second open while locked must fail");
        assert!(
            err.contains("Failed to open Matcha db"),
            "unexpected error: {err}"
        );

        let backups: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
            .collect();
        assert!(
            backups.is_empty(),
            "already-open healthy db must never be quarantined"
        );

        drop(live_db);
        let reopened = open_at(&db_path).unwrap();
        assert_eq!(
            operations::get_settings(&reopened).unwrap().api_host,
            "custom.example.com"
        );
    }
}
