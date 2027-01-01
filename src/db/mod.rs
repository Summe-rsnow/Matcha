//! `redb` database initialization for Matcha.

pub mod models;
pub mod operations;

use std::path::{Path, PathBuf};

use redb::Database;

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

pub fn open_at(path: &Path) -> Result<Database, String> {
    let db = mochi::db_support::open_or_quarantine_db(path, "Matcha")?;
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
            err.contains("open Matcha redb database"),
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
