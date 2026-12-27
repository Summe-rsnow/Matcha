//! `redb` CRUD operations for Matcha bookshelf, reading history, and settings.

use std::collections::HashMap;

use redb::{Database, ReadableDatabase, ReadableTable};

use crate::db::models::{
    AppSettings, BOOKSHELF_TABLE, BookshelfItem, CachedWorkMeta, ContentType, DOWNLOADS_TABLE,
    DownloadStatus, DownloadTask, HISTORY_TABLE, HistoryItem, MANGA_READING_MODES_TABLE,
    ReadingMode, SEARCH_HISTORY_TABLE, SETTINGS_TABLE, SHELF_META_TABLE, SearchHistoryEntry,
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

pub fn get_keymap_json(db: &Database) -> Option<String> {
    let tx = db.begin_read().ok()?;
    let table = tx.open_table(SETTINGS_TABLE).ok()?;
    table
        .get("matcha.keymap.v1")
        .ok()?
        .map(|v| v.value().to_owned())
}

pub fn save_keymap_json(db: &Database, json: &str) -> Result<(), String> {
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(SETTINGS_TABLE).map_err(map_err)?;
        table.insert("matcha.keymap.v1", json).map_err(map_err)?;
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
    items.sort_by(|a, b| {
        b.has_update
            .cmp(&a.has_update)
            .then_with(|| b.added_at.cmp(&a.added_at))
    });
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

pub fn remove_bookshelf(
    db: &Database,
    content_type: ContentType,
    path_word: &str,
) -> Result<(), String> {
    let key = content_type.work_key(path_word);
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(BOOKSHELF_TABLE).map_err(map_err)?;
        table.remove(key.as_str()).map_err(map_err)?;
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

pub fn get_shelf_meta(
    db: &Database,
    content_type: ContentType,
    path_word: &str,
) -> Result<Option<CachedWorkMeta>, String> {
    let key = content_type.work_key(path_word);
    let tx = db.begin_read().map_err(map_err)?;
    let table = tx.open_table(SHELF_META_TABLE).map_err(map_err)?;
    let res = table
        .get(key.as_str())
        .map_err(map_err)?
        .and_then(|v| serde_json::from_str::<CachedWorkMeta>(v.value()).ok());
    Ok(res)
}

pub fn upsert_shelf_meta(db: &Database, meta: &CachedWorkMeta) -> Result<(), String> {
    let key = meta.detail.content_type.work_key(&meta.detail.path_word);
    let json = serde_json::to_string(meta).map_err(map_err)?;
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(SHELF_META_TABLE).map_err(map_err)?;
        table.insert(key.as_str(), json.as_str()).map_err(map_err)?;
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

pub fn remove_shelf_meta(
    db: &Database,
    content_type: ContentType,
    path_word: &str,
) -> Result<(), String> {
    let key = content_type.work_key(path_word);
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(SHELF_META_TABLE).map_err(map_err)?;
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

pub fn remove_history(
    db: &Database,
    content_type: ContentType,
    path_word: &str,
) -> Result<(), String> {
    let key = content_type.work_key(path_word);
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(HISTORY_TABLE).map_err(map_err)?;
        table.remove(key.as_str()).map_err(map_err)?;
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

pub fn get_downloads(db: &Database) -> Result<Vec<DownloadTask>, String> {
    let tx = db.begin_read().map_err(map_err)?;
    let table = tx.open_table(DOWNLOADS_TABLE).map_err(map_err)?;
    let mut items = Vec::new();
    for entry in table.iter().map_err(map_err)? {
        let (_, val) = entry.map_err(map_err)?;
        if let Ok(item) = serde_json::from_str::<DownloadTask>(val.value()) {
            items.push(item);
        }
    }
    items.sort_by(|a, b| {
        let rank = |s: DownloadStatus| match s {
            DownloadStatus::Downloading => 0,
            DownloadStatus::Queued => 1,
            DownloadStatus::Failed => 2,
            DownloadStatus::Cancelled => 3,
            DownloadStatus::Completed => 4,
        };
        rank(a.status)
            .cmp(&rank(b.status))
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    Ok(items)
}

pub fn get_download(
    db: &Database,
    content_type: ContentType,
    path_word: &str,
    chapter_id: &str,
) -> Result<Option<DownloadTask>, String> {
    let key = DownloadTask::task_key(content_type, path_word, chapter_id);
    let tx = db.begin_read().map_err(map_err)?;
    let table = tx.open_table(DOWNLOADS_TABLE).map_err(map_err)?;
    let res = table
        .get(key.as_str())
        .map_err(map_err)?
        .and_then(|v| serde_json::from_str::<DownloadTask>(v.value()).ok());
    Ok(res)
}

pub fn upsert_download(db: &Database, task: &DownloadTask) -> Result<(), String> {
    let json = serde_json::to_string(task).map_err(map_err)?;
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(DOWNLOADS_TABLE).map_err(map_err)?;
        table
            .insert(task.id.as_str(), json.as_str())
            .map_err(map_err)?;
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

pub fn remove_download(db: &Database, task_id: &str) -> Result<(), String> {
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(DOWNLOADS_TABLE).map_err(map_err)?;
        table.remove(task_id).map_err(map_err)?;
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

pub fn get_manga_reading_modes(db: &Database) -> Result<HashMap<String, ReadingMode>, String> {
    let tx = db.begin_read().map_err(map_err)?;
    let Ok(table) = tx.open_table(MANGA_READING_MODES_TABLE) else {
        return Ok(HashMap::new());
    };
    let mut map = HashMap::new();
    for entry in table.iter().map_err(map_err)? {
        let (k, v) = entry.map_err(map_err)?;
        if let Ok(mode) = serde_json::from_str::<ReadingMode>(v.value()) {
            map.insert(k.value().to_owned(), mode);
        }
    }
    Ok(map)
}

pub fn set_manga_reading_mode(
    db: &Database,
    path_word: &str,
    mode: Option<ReadingMode>,
) -> Result<(), String> {
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(MANGA_READING_MODES_TABLE).map_err(map_err)?;
        match mode {
            Some(m) => {
                let json = serde_json::to_string(&m).map_err(map_err)?;
                table.insert(path_word, json.as_str()).map_err(map_err)?;
            }
            None => {
                table.remove(path_word).map_err(map_err)?;
            }
        }
    }
    tx.commit().map_err(map_err)?;
    Ok(())
}

const MAX_SEARCH_HISTORY: usize = 20;

pub fn get_search_history(db: &Database) -> Result<Vec<SearchHistoryEntry>, String> {
    let tx = db.begin_read().map_err(map_err)?;
    let Ok(table) = tx.open_table(SEARCH_HISTORY_TABLE) else {
        return Ok(Vec::new());
    };
    let mut items = Vec::new();
    for entry in table.iter().map_err(map_err)? {
        let (_, v) = entry.map_err(map_err)?;
        if let Ok(item) = serde_json::from_str::<SearchHistoryEntry>(v.value()) {
            items.push(item);
        }
    }
    items.sort_by(|a, b| b.searched_at.cmp(&a.searched_at));
    items.truncate(MAX_SEARCH_HISTORY);
    Ok(items)
}

pub fn record_search_history(
    db: &Database,
    query: &str,
    searched_at: &str,
) -> Result<Vec<SearchHistoryEntry>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return get_search_history(db);
    }
    let mut items = get_search_history(db)?;
    items.retain(|e| e.query != trimmed);
    items.insert(
        0,
        SearchHistoryEntry {
            query: trimmed.to_owned(),
            searched_at: searched_at.to_owned(),
        },
    );
    items.truncate(MAX_SEARCH_HISTORY);

    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(SEARCH_HISTORY_TABLE).map_err(map_err)?;
        let keys: Vec<String> = table
            .iter()
            .map_err(map_err)?
            .filter_map(|r| r.ok().map(|(k, _)| k.value().to_owned()))
            .collect();
        for k in keys {
            let _ = table.remove(k.as_str());
        }
        for item in &items {
            let json = serde_json::to_string(item).map_err(map_err)?;
            table
                .insert(item.query.as_str(), json.as_str())
                .map_err(map_err)?;
        }
    }
    tx.commit().map_err(map_err)?;
    Ok(items)
}

pub fn remove_search_history_item(
    db: &Database,
    query: &str,
) -> Result<Vec<SearchHistoryEntry>, String> {
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(SEARCH_HISTORY_TABLE).map_err(map_err)?;
        let _ = table.remove(query.trim());
    }
    tx.commit().map_err(map_err)?;
    get_search_history(db)
}

pub fn clear_search_history(db: &Database) -> Result<(), String> {
    let tx = db.begin_write().map_err(map_err)?;
    {
        let mut table = tx.open_table(SEARCH_HISTORY_TABLE).map_err(map_err)?;
        let keys: Vec<String> = table
            .iter()
            .map_err(map_err)?
            .filter_map(|r| r.ok().map(|(k, _)| k.value().to_owned()))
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

        let settings = AppSettings {
            cdn_region: 0,
            proxy_mode: crate::db::models::ProxyMode::Socks5,
            ..Default::default()
        };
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

        let meta = CachedWorkMeta {
            detail: crate::db::models::WorkDetail {
                content_type: ContentType::Manga,
                path_word: "demo".into(),
                title: "Demo Manga".into(),
                ..Default::default()
            },
            default_group: "default".into(),
            chapters: vec![crate::db::models::ChapterItem {
                id: "ch1".into(),
                name: "第1话".into(),
                ..Default::default()
            }],
            cached_at: "2026-01-01T00:00:00Z".into(),
        };
        upsert_shelf_meta(&db, &meta).unwrap();
        let loaded_meta = get_shelf_meta(&db, ContentType::Manga, "demo")
            .unwrap()
            .unwrap();
        assert_eq!(loaded_meta.detail.title, "Demo Manga");
        assert_eq!(loaded_meta.chapters.len(), 1);
        remove_shelf_meta(&db, ContentType::Manga, "demo").unwrap();
        assert!(
            get_shelf_meta(&db, ContentType::Manga, "demo")
                .unwrap()
                .is_none()
        );

        remove_bookshelf(&db, ContentType::Manga, "demo").unwrap();
        assert!(get_bookshelf(&db).unwrap().is_empty());

        let dl = DownloadTask {
            id: DownloadTask::task_key(ContentType::Manga, "demo", "ch1"),
            content_type: ContentType::Manga,
            path_word: "demo".into(),
            work_title: "Demo Manga".into(),
            work_cover: String::new(),
            chapter_id: "ch1".into(),
            chapter_name: "第1话".into(),
            status: DownloadStatus::Completed,
            progress: 12,
            total: 12,
            local_dir: "C:/tmp/demo/ch1".into(),
            local_files: vec!["C:/tmp/demo/ch1/001.jpg".into()],
            novel_blocks_path: None,
            total_bytes: 0,
            error: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        };
        upsert_download(&db, &dl).unwrap();
        assert_eq!(get_downloads(&db).unwrap().len(), 1);
        assert!(
            get_download(&db, ContentType::Manga, "demo", "ch1")
                .unwrap()
                .is_some()
        );
        remove_download(&db, &dl.id).unwrap();
        assert!(get_downloads(&db).unwrap().is_empty());

        // Per-manga reading mode preference round-trip
        assert!(get_manga_reading_modes(&db).unwrap().is_empty());
        set_manga_reading_mode(&db, "demo", Some(ReadingMode::PageFlip)).unwrap();
        assert_eq!(
            get_manga_reading_modes(&db).unwrap().get("demo"),
            Some(&ReadingMode::PageFlip)
        );
        set_manga_reading_mode(&db, "demo", None).unwrap();
        assert!(!get_manga_reading_modes(&db).unwrap().contains_key("demo"));

        // Search history dedupe, 20-entry cap, single remove & clear
        for i in 0..25 {
            record_search_history(
                &db,
                &format!("query-{i:02}"),
                &format!("2026-01-01T00:00:{i:02}Z"),
            )
            .unwrap();
        }
        let hist = get_search_history(&db).unwrap();
        assert_eq!(hist.len(), 20);
        assert_eq!(hist[0].query, "query-24");

        // Re-submitting existing query promotes it to index 0 without growing length
        let deduped = record_search_history(&db, "query-10", "2026-01-02T00:00:00Z").unwrap();
        assert_eq!(deduped.len(), 20);
        assert_eq!(deduped[0].query, "query-10");
        assert_eq!(deduped.iter().filter(|e| e.query == "query-10").count(), 1);

        let after_rm = remove_search_history_item(&db, "query-10").unwrap();
        assert_eq!(after_rm.len(), 19);
        assert!(after_rm.iter().all(|e| e.query != "query-10"));

        clear_search_history(&db).unwrap();
        assert!(get_search_history(&db).unwrap().is_empty());
    }
}
