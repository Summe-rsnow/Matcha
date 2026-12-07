//! `redb` CRUD operations for Matcha bookshelf, reading history, and settings.

use redb::{Database, ReadableDatabase, ReadableTable};

use crate::db::models::{
    AppSettings, BookshelfItem, ContentType, HistoryItem, BOOKSHELF_TABLE, HISTORY_TABLE,
    SETTINGS_TABLE,
};

fn map_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn get_settings(db: &Database) -> Result<AppSettings, String> {
    let tx = db.begin_read().map_err(map_err)?;
    let table = tx.open_table(SETTINGS_TABLE).map_err(map_err)?;
    let res = table
        .get("app_settings")
        .map_err(map_err)?
        .and_then(|v| serde_json::from_str(v.value()).ok())
        .unwrap_or_default();
    Ok(res)
}

pub fn save_settings(db: &Database, settings: &AppSettings) -> Result<(), String> {
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(SETTINGS_TABLE).map_err(map_err)?;
        let json = serde_json::to_string(settings).map_err(map_err)?;
        table
            .insert("app_settings", json.as_str())
            .map_err(map_err)?;
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

pub fn get_bookshelf(db: &Database) -> Result<Vec<BookshelfItem>, String> {
    let tx = db.begin_read().map_err(map_err)?;
    let table = tx.open_table(BOOKSHELF_TABLE).map_err(map_err)?;
    let mut items = Vec::new();
    for entry in table.iter().map_err(map_err)? {
        let (_, val) = entry.map_err(map_err)?;
        if let Ok(item) = serde_json::from_str::<BookshelfItem>(val.value()) {
            items.push(item);
        }
    }
    items.sort_by(|a, b| b.has_update.cmp(&a.has_update).then_with(|| b.added_at.cmp(&a.added_at)));
    Ok(items)
}

pub fn upsert_bookshelf(db: &Database, item: &BookshelfItem) -> Result<(), String> {
    let key = item.content_type.work_key(&item.path_word);
    let json = serde_json::to_string(item).map_err(map_err)?;
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(BOOKSHELF_TABLE).map_err(map_err)?;
        table.insert(key.as_str(), json.as_str()).map_err(map_err)?;
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

pub fn remove_bookshelf(db: &Database, content_type: ContentType, path_word: &str) -> Result<(), String> {
    let key = content_type.work_key(path_word);
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(BOOKSHELF_TABLE).map_err(map_err)?;
        table.remove(key.as_str()).map_err(map_err)?;
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

pub fn get_history(db: &Database) -> Result<Vec<HistoryItem>, String> {
    let tx = db.begin_read().map_err(map_err)?;
    let table = tx.open_table(HISTORY_TABLE).map_err(map_err)?;
    let mut items = Vec::new();
    for entry in table.iter().map_err(map_err)? {
        let (_, val) = entry.map_err(map_err)?;
        if let Ok(item) = serde_json::from_str::<HistoryItem>(val.value()) {
            items.push(item);
        }
    }
    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(items)
}

pub fn upsert_history(db: &Database, item: &HistoryItem) -> Result<(), String> {
    let key = item.content_type.work_key(&item.path_word);
    let json = serde_json::to_string(item).map_err(map_err)?;
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(HISTORY_TABLE).map_err(map_err)?;
        table.insert(key.as_str(), json.as_str()).map_err(map_err)?;
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

pub fn clear_history(db: &Database) -> Result<(), String> {
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(HISTORY_TABLE).map_err(map_err)?;
        let keys: Vec<String> = table
            .iter()
            .map_err(map_err)?
            .filter_map(|e| e.ok().map(|(k, _)| k.value().to_owned()))
            .collect();
        for k in keys {
            table.remove(k.as_str()).map_err(map_err)?;
        }
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_at;

    #[test]
    fn bookshelf_history_and_settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_at(&dir.path().join("test.redb")).unwrap();

        let mut settings = AppSettings::default();
        settings.cdn_region = 0;
        settings.proxy_mode = crate::db::models::ProxyMode::Socks5;
        save_settings(&db, &settings).unwrap();
        let loaded = get_settings(&db).unwrap();
        assert_eq!(loaded.cdn_region, 0);
        assert_eq!(loaded.proxy_mode, crate::db::models::ProxyMode::Socks5);

        let shelf = BookshelfItem {
            content_type: ContentType::Manga,
            path_word: "demo".into(),
            title: "Demo Manga".into(),
            cover: String::new(),
            authors: vec!["Author".into()],
            status_display: "连载中".into(),
            last_known_chapter_id: Some("ch1".into()),
            last_known_chapter_name: Some("第1话".into()),
            has_update: false,
            added_at: "2026-01-01T00:00:00Z".into(),
        };
        upsert_bookshelf(&db, &shelf).unwrap();
        assert_eq!(get_bookshelf(&db).unwrap().len(), 1);
        remove_bookshelf(&db, ContentType::Manga, "demo").unwrap();
        assert!(get_bookshelf(&db).unwrap().is_empty());
    }
}
