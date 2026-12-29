//! Download queue queries, task enqueueing, single-item controls, and offline opening.

use std::path::Path;

use bento::shell::open_directory;
use nsh_core::prelude::*;

use crate::db::models::{ChapterItem, ContentType, DownloadStatus, DownloadTask};
use crate::db::operations;
use crate::downloader;
use crate::i18n;

use super::super::settings::locale;
use super::super::state::*;
use super::super::*;
use super::batch::delete_downloads_batch;
use super::engine::DOWNLOAD_ENGINE;
use super::worker::kick_download_worker;

pub fn downloads() -> Vec<DownloadTask> {
    global::<DownloadsState>().get().0
}

pub fn downloads_count() -> usize {
    global::<DownloadsState>().with(|d| d.0.len())
}

pub fn active_download_count() -> usize {
    global::<DownloadsState>().with(|d| {
        d.0.iter()
            .filter(|t| {
                matches!(
                    t.status,
                    DownloadStatus::Queued | DownloadStatus::Downloading
                )
            })
            .count()
    })
}

pub fn is_chapter_downloaded(ct: ContentType, path_word: &str, chapter_id: &str) -> bool {
    let key = DownloadTask::task_key(ct, path_word, chapter_id);
    global::<DownloadsState>().with(|d| {
        d.0.iter()
            .any(|t| t.id == key && t.status == DownloadStatus::Completed)
    })
}

pub fn download_dir_display() -> String {
    let cfg = global::<SettingsState>().get().0;
    downloader::resolve_download_dir(&cfg)
        .to_string_lossy()
        .into_owned()
}

pub fn set_download_dir(dir: String) {
    let trimmed = dir.trim().to_owned();
    update_settings(|s| s.download_dir = trimmed);
    notices().notify_ok(i18n::t(locale(), "NoticeDownloadDirSaved"));
}

pub fn open_download_root() {
    let cfg = global::<SettingsState>().get_untracked().0;
    let dir = downloader::resolve_download_dir(&cfg);
    let _ = std::fs::create_dir_all(&dir);
    let _ = open_directory(&dir);
}

pub fn open_download_task_dir(task_id: String) {
    let dir_opt = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .find(|t| t.id == task_id)
            .map(|t| t.local_dir.clone())
    });
    if let Some(dir) = dir_opt {
        let p = Path::new(&dir);
        if p.exists() {
            let _ = open_directory(p);
            return;
        }
    }
    open_download_root();
}

pub(super) fn reload_downloads() {
    if let Some(db_arc) = current_db() {
        let list = operations::get_downloads(&db_arc.lock()).unwrap_or_default();
        global::<DownloadsState>().set(DownloadsState(list));
    }
}

pub(super) fn save_download_task(task: &DownloadTask) {
    if let Some(db_arc) = current_db() {
        let _ = operations::upsert_download(&db_arc.lock(), task);
    }
    reload_downloads();
}

pub(super) fn update_download_task_in_memory_if_status(
    task: &DownloadTask,
    allowed: &[DownloadStatus],
) -> bool {
    let mut updated = false;
    global::<DownloadsState>().update(|state| {
        if let Some(slot) = state.0.iter_mut().find(|t| t.id == task.id)
            && allowed.contains(&slot.status)
        {
            *slot = task.clone();
            updated = true;
        }
    });
    updated
}

pub(super) fn update_download_task_in_memory(task: &DownloadTask) {
    let _ = update_download_task_in_memory_if_status(task, &[DownloadStatus::Downloading]);
}

/// Persists `task` only if the task has not been removed and its current DB/memory status
/// matches `allowed` (CAS guard preventing exiting workers from overwriting a retried row).
pub(super) async fn persist_download_task_cas_async(
    task: &DownloadTask,
    allowed: &'static [DownloadStatus],
) -> bool {
    if DOWNLOAD_ENGINE.lock().is_task_removed(&task.id) {
        return false;
    }
    if !update_download_task_in_memory_if_status(task, allowed) {
        return false;
    }
    if let Some(db_arc) = current_db() {
        let task_bg = task.clone();
        return blocking(move || {
            let g = db_arc.lock();
            if let Ok(Some(existing)) = operations::get_download(
                &g,
                task_bg.content_type,
                &task_bg.path_word,
                &task_bg.chapter_id,
            ) && allowed.contains(&existing.status)
            {
                return operations::upsert_download(&g, &task_bg).is_ok();
            }
            false
        })
        .await
        .unwrap_or(false);
    }
    true
}

pub(super) async fn persist_download_task_async(task: &DownloadTask) {
    let _ = persist_download_task_cas_async(task, &[DownloadStatus::Downloading]).await;
}

pub fn enqueue_download_chapters(
    ct: ContentType,
    path_word: String,
    work_title: String,
    work_cover: String,
    chapters: Vec<ChapterItem>,
) {
    if chapters.is_empty() {
        return;
    }
    let Some(db_arc) = current_db() else {
        return;
    };
    let mut added = 0usize;
    let now = chrono::Utc::now().to_rfc3339();
    {
        let g = db_arc.lock();
        for ch in chapters {
            let key = DownloadTask::task_key(ct, &path_word, &ch.id);
            if let Ok(Some(existing)) = operations::get_download(&g, ct, &path_word, &ch.id)
                && matches!(
                    existing.status,
                    DownloadStatus::Queued
                        | DownloadStatus::Downloading
                        | DownloadStatus::Completed
                )
            {
                continue;
            }
            let task = DownloadTask {
                id: key,
                content_type: ct,
                path_word: path_word.clone(),
                work_title: work_title.clone(),
                work_cover: work_cover.clone(),
                chapter_id: ch.id,
                chapter_name: ch.name,
                status: DownloadStatus::Queued,
                progress: 0,
                total: 0,
                local_dir: String::new(),
                local_files: Vec::new(),
                novel_blocks_path: None,
                total_bytes: 0,
                error: None,
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            if operations::upsert_download(&g, &task).is_ok() {
                added += 1;
            }
        }
    }
    reload_downloads();
    if added > 0 {
        let added_s = added.to_string();
        notices().notify_ok(i18n::tf(
            locale(),
            "NoticeQueuedDownloads",
            &[("count", &added_s)],
        ));
        kick_download_worker();
    } else {
        notices().notify_info(i18n::t(locale(), "NoticeAlreadyDownloaded"));
    }
}

pub fn downloads_paused() -> bool {
    global::<DownloadPausedState>().get().0
}

pub fn download_engine_mode() -> super::engine::DownloadEngineMode {
    global::<DownloadEngineModeState>().get().0
}

pub fn exporting_downloads() -> bool {
    global::<ExportingState>().get().0
}

pub fn cancel_download(task_id: String) {
    if let Some(ctrl) = DOWNLOAD_ENGINE.lock().control_for(&task_id) {
        ctrl.signal_stop(STOP_CANCEL);
    }
    DOWNLOAD_ENGINE.lock().clear_retry_state(&task_id);
    if let Some(mut task) =
        global::<DownloadsState>().with_untracked(|d| d.0.iter().find(|t| t.id == task_id).cloned())
        && matches!(
            task.status,
            DownloadStatus::Queued | DownloadStatus::Downloading
        )
    {
        task.status = DownloadStatus::Cancelled;
        task.updated_at = chrono::Utc::now().to_rfc3339();
        save_download_task(&task);
    }
    kick_download_worker();
}

pub fn retry_download(task_id: String) {
    if let Some(mut task) =
        global::<DownloadsState>().with_untracked(|d| d.0.iter().find(|t| t.id == task_id).cloned())
    {
        task.status = DownloadStatus::Queued;
        task.error = None;
        task.updated_at = chrono::Utc::now().to_rfc3339();
        save_download_task(&task);
        let mut engine = DOWNLOAD_ENGINE.lock();
        engine.clear_retry_state(&task_id);
        engine.set_user_paused(false);
        drop(engine);
        global::<DownloadPausedState>().set(DownloadPausedState(false));
        kick_download_worker();
    }
}

pub fn delete_download(task_id: String, delete_files: bool) {
    delete_downloads_batch(vec![task_id], delete_files);
}

pub fn clear_finished_downloads() {
    let Some(db_arc) = current_db() else {
        return;
    };
    let tasks = global::<DownloadsState>().get_untracked().0;
    {
        let g = db_arc.lock();
        for t in tasks {
            if matches!(
                t.status,
                DownloadStatus::Completed | DownloadStatus::Failed | DownloadStatus::Cancelled
            ) {
                let _ = operations::remove_download(&g, &t.id);
            }
        }
    }
    reload_downloads();
}

pub fn open_downloaded_task(task: DownloadTask) {
    let mut chapters: Vec<ChapterItem> = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .filter(|t| {
                t.content_type == task.content_type
                    && t.path_word == task.path_word
                    && t.status == DownloadStatus::Completed
            })
            .enumerate()
            .map(|(idx, t)| ChapterItem {
                id: t.chapter_id.clone(),
                name: t.chapter_name.clone(),
                index: idx as i64,
                size: t.total as i64,
                group_path_word: "local".to_owned(),
                prev_id: None,
                next_id: None,
                updated_at: t.updated_at.clone(),
            })
            .collect()
    });
    if chapters.is_empty() {
        chapters.push(ChapterItem {
            id: task.chapter_id.clone(),
            name: task.chapter_name.clone(),
            ..Default::default()
        });
    }
    match task.content_type {
        ContentType::Manga => open_manga_reader(
            task.path_word,
            task.work_title,
            task.work_cover,
            chapters,
            task.chapter_id,
            0,
        ),
        ContentType::Novel => open_novel_reader(
            task.path_word,
            task.work_title,
            task.work_cover,
            chapters,
            task.chapter_id,
            0,
        ),
    }
}
