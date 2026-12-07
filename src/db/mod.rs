//! `redb` database initialization for Matcha.

pub mod models;
pub mod operations;

use std::path::{Path, PathBuf};

use redb::Database;

use crate::db::models::{
    BOOKSHELF_TABLE, DOWNLOADS_TABLE, HISTORY_TABLE, SETTINGS_TABLE, SHELF_META_TABLE,
};

pub fn default_db_path() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Matcha").join("matcha.redb")
}

pub fn open_default() -> Result<Database, String> {
    open_at(&default_db_path())
}

pub fn open_at(path: &Path) -> Result<Database, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create Matcha data dir: {e}"))?;
    }
    let db = Database::create(path).map_err(|e| format!("Failed to open Matcha db: {e}"))?;
    let tx = db
        .begin_write()
        .map_err(|e| format!("Failed to begin init tx: {e}"))?;
    {
        let _ = tx.open_table(BOOKSHELF_TABLE);
        let _ = tx.open_table(SHELF_META_TABLE);
        let _ = tx.open_table(DOWNLOADS_TABLE);
        let _ = tx.open_table(HISTORY_TABLE);
        let _ = tx.open_table(SETTINGS_TABLE);
    }
    tx.commit()
        .map_err(|e| format!("Failed to commit init tx: {e}"))?;
    Ok(db)
}
