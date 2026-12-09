//! Offline download queue, worker orchestration, and batch actions.
#[allow(unused_imports)]
use std::collections::{HashMap, HashSet};
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[allow(unused_imports)]
use std::sync::{Arc, LazyLock};

#[allow(unused_imports)]
use bento::shell::{open_directory, NoticeCenter, ThemeMode};
#[allow(unused_imports)]
use bento::updater::{check_latest_release, UpdateStatus};
#[allow(unused_imports)]
use bento::{set_bento_locale, AppMeta, BentoLocale};
#[allow(unused_imports)]
use nsh_core::element::ImageSrc;
#[allow(unused_imports)]
use nsh_core::prelude::*;
#[allow(unused_imports)]
use parking_lot::Mutex;
#[allow(unused_imports)]
use redb::Database;

#[allow(unused_imports)]
use crate::db::models::{
    AppSettings, AudienceType, BookshelfItem, CachedWorkMeta, ChapterItem, ContentType,
    DownloadStatus, DownloadTask, FilterOptions, FitMode, HistoryItem, HomeFeed, NodeSpeedResult,
    PageLayout, PagedWorks, ProxyMode, RankDateType, ReadingMode, WorkDetail,
};
#[allow(unused_imports)]
use crate::db::{self, operations};
#[allow(unused_imports)]
use crate::downloader;
#[allow(unused_imports)]
use crate::i18n::{self, Locale};
#[allow(unused_imports)]
use crate::image_loader;
#[allow(unused_imports)]
use crate::novel::{NovelBlock, NovelColumns, NovelPageMode, NovelThemePreset};
#[allow(unused_imports)]
use crate::source;
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use super::settings::locale;
#[allow(unused_imports)]
use super::state::*;

// ── Downloads & Offline Reader Support ───────────────────────────────────────

pub fn downloads() -> Vec<DownloadTask> {
    global::<DownloadsState>().get().0
}

pub fn active_download_count() -> usize {
    global::<DownloadsState>().with(|d| {
        d.0.iter()
            .filter(|t| matches!(t.status, DownloadStatus::Queued | DownloadStatus::Downloading))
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

fn reload_downloads() {
    if let Some(db_arc) = current_db() {
        let list = operations::get_downloads(&db_arc.lock()).unwrap_or_default();
        global::<DownloadsState>().set(DownloadsState(list));
    }
}

fn save_download_task(task: &DownloadTask) {
    if let Some(db_arc) = current_db() {
        let _ = operations::upsert_download(&db_arc.lock(), task);
    }
    reload_downloads();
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
            if let Ok(Some(existing)) = operations::get_download(&g, ct, &path_word, &ch.id) {
                if matches!(
                    existing.status,
                    DownloadStatus::Queued | DownloadStatus::Downloading | DownloadStatus::Completed
                ) {
                    continue;
                }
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
        let msg = if locale() == Locale::ZhCn {
            format!("已添加 {added} 个章节到下载队列")
        } else {
            format!("Queued {added} chapter(s) for download")
        };
        notices().notify_ok(msg);
        kick_download_worker();
    } else {
        notices().notify_info(i18n::t(locale(), "NoticeAlreadyDownloaded"));
    }
}

pub fn downloads_paused() -> bool {
    global::<DownloadPausedState>().get().0
}

pub fn exporting_downloads() -> bool {
    global::<ExportingState>().get().0
}

fn resolve_mobile_export_dir() -> Result<PathBuf, String> {
    let candidates = [
        PathBuf::from("/storage/emulated/0/Download/Matcha"),
        PathBuf::from("/sdcard/Download/Matcha"),
        PathBuf::from("/storage/emulated/0/Documents/Matcha"),
        PathBuf::from("/storage/emulated/0/Pictures/Matcha"),
    ];
    let mut last_err = String::new();
    for dir in &candidates {
        if let Err(e) = std::fs::create_dir_all(dir) {
            last_err = format!("{} ({e})", dir.display());
            continue;
        }
        let probe = dir.join(".matcha_write_probe");
        match std::fs::write(&probe, b"ok") {
            Ok(()) => {
                let _ = std::fs::remove_file(&probe);
                return Ok(dir.clone());
            }
            Err(e) => {
                last_err = format!("{} ({e})", dir.display());
            }
        }
    }
    Err(format!(
        "无法写入系统公共存储目录（可能受 Android 存储权限限制），最后尝试：{last_err}"
    ))
}

/// Exports completed download tasks identified by `task_ids` to a user-visible local folder
/// (Desktop: native folder picker; Android: public `Download/Matcha` with safe fallbacks).
pub fn export_downloads_to_local(task_ids: Vec<String>) {
    if task_ids.is_empty() || global::<ExportingState>().get_untracked().0 {
        return;
    }
    let id_set: HashSet<String> = task_ids.into_iter().collect();
    let tasks: Vec<DownloadTask> = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .filter(|t| id_set.contains(&t.id) && t.status == DownloadStatus::Completed)
            .cloned()
            .collect()
    });
    if tasks.is_empty() {
        notices().notify_info(i18n::t(locale(), "NoticeExportEmpty"));
        return;
    }

    let is_zh = locale() == Locale::ZhCn;
    let is_mobile = bento::shell::is_mobile_platform();
    global::<ExportingState>().set(ExportingState(true));

    spawn_root(async move {
        let dest_res: Result<Option<PathBuf>, String> = if is_mobile {
            match blocking(resolve_mobile_export_dir).await {
                Ok(Ok(dir)) => Ok(Some(dir)),
                Ok(Err(e)) => Err(e),
                Err(e) => Err(e.to_string()),
            }
        } else {
            match nsh_core::element::pick_paths(nsh_core::file_dialog::OpenDialog::folders()).await
            {
                Ok(Some(mut paths)) if !paths.is_empty() => Ok(Some(paths.remove(0))),
                Ok(_) => Ok(None),
                Err(e) => Err(e.to_string()),
            }
        };

        let dest_dir = match dest_res {
            Ok(Some(dir)) => dir,
            Ok(None) => {
                global::<ExportingState>().set(ExportingState(false));
                return;
            }
            Err(e) => {
                global::<ExportingState>().set(ExportingState(false));
                notices().notify_bad(format!("{}: {e}", i18n::t(locale(), "NoticeExportFailed")));
                return;
            }
        };

        let res = blocking(move || downloader::export_tasks_to_dir(&tasks, &dest_dir)).await;
        global::<ExportingState>().set(ExportingState(false));
        match res {
            Ok(Ok(summary)) => {
                let msg = if is_zh {
                    format!(
                        "已保存 {} 个章节（共 {} 个文件）到 {}",
                        summary.exported_chapters,
                        summary.exported_files,
                        summary.dest_dir.display()
                    )
                } else {
                    format!(
                        "Saved {} chapter(s) ({} files) to {}",
                        summary.exported_chapters,
                        summary.exported_files,
                        summary.dest_dir.display()
                    )
                };
                notices().notify_ok(msg);
            }
            Ok(Err(e)) => {
                notices().notify_bad(format!("{}: {e}", i18n::t(locale(), "NoticeExportFailed")));
            }
            Err(e) => {
                notices().notify_bad(format!("{}: {e}", i18n::t(locale(), "NoticeExportFailed")));
            }
        }
    });
}

pub fn pause_all_downloads() {
    DOWNLOAD_PAUSED.store(true, Ordering::SeqCst);
    global::<DownloadPausedState>().set(DownloadPausedState(true));
    let controls: Vec<DownloadTaskControl> =
        DOWNLOAD_CANCEL_FLAGS.lock().values().cloned().collect();
    for ctrl in controls {
        ctrl.signal_stop(STOP_PAUSE);
    }
}

pub fn resume_all_downloads() {
    DOWNLOAD_PAUSED.store(false, Ordering::SeqCst);
    global::<DownloadPausedState>().set(DownloadPausedState(false));
    kick_download_worker();
}

pub fn retry_downloads_batch(task_ids: Vec<String>) {
    if task_ids.is_empty() {
        return;
    }
    let Some(db_arc) = current_db() else {
        return;
    };
    let id_set: HashSet<String> = task_ids.into_iter().collect();
    let now = chrono::Utc::now().to_rfc3339();
    let tasks = global::<DownloadsState>().get_untracked().0;
    let mut changed = false;
    {
        let g = db_arc.lock();
        for mut t in tasks {
            if id_set.contains(&t.id)
                && matches!(t.status, DownloadStatus::Failed | DownloadStatus::Cancelled)
            {
                t.status = DownloadStatus::Queued;
                t.progress = 0;
                t.total = 0;
                t.error = None;
                t.updated_at = now.clone();
                if operations::upsert_download(&g, &t).is_ok() {
                    changed = true;
                }
            }
        }
    }
    if changed {
        DOWNLOAD_PAUSED.store(false, Ordering::SeqCst);
        global::<DownloadPausedState>().set(DownloadPausedState(false));
        reload_downloads();
        kick_download_worker();
    }
}

pub fn cancel_downloads_batch(task_ids: Vec<String>) {
    if task_ids.is_empty() {
        return;
    }
    let Some(db_arc) = current_db() else {
        return;
    };
    let id_set: HashSet<String> = task_ids.into_iter().collect();
    {
        let flags = DOWNLOAD_CANCEL_FLAGS.lock();
        for id in &id_set {
            if let Some(ctrl) = flags.get(id) {
                ctrl.signal_stop(STOP_CANCEL);
            }
        }
    }
    let now = chrono::Utc::now().to_rfc3339();
    let tasks = global::<DownloadsState>().get_untracked().0;
    {
        let g = db_arc.lock();
        for mut t in tasks {
            if id_set.contains(&t.id)
                && matches!(t.status, DownloadStatus::Queued | DownloadStatus::Downloading)
            {
                t.status = DownloadStatus::Cancelled;
                t.updated_at = now.clone();
                let _ = operations::upsert_download(&g, &t);
            }
        }
    }
    reload_downloads();
}

pub fn delete_downloads_batch(task_ids: Vec<String>, delete_files: bool) {
    if task_ids.is_empty() {
        return;
    }
    let Some(db_arc) = current_db() else {
        return;
    };
    let id_set: HashSet<String> = task_ids.into_iter().collect();
    {
        let flags = DOWNLOAD_CANCEL_FLAGS.lock();
        for id in &id_set {
            if let Some(ctrl) = flags.get(id) {
                ctrl.signal_stop(STOP_DELETE);
            }
        }
    }
    let tasks = global::<DownloadsState>().get_untracked().0;
    let mut to_delete_files: Vec<DownloadTask> = Vec::new();
    {
        let g = db_arc.lock();
        for t in tasks {
            if id_set.contains(&t.id) {
                let _ = operations::remove_download(&g, &t.id);
                if delete_files {
                    to_delete_files.push(t);
                }
            }
        }
    }
    reload_downloads();
    if !to_delete_files.is_empty() {
        spawn_root(async move {
            let _ = blocking(move || {
                for t in to_delete_files {
                    downloader::delete_task_files(&t);
                }
            })
            .await;
        });
    }
}

pub fn retry_all_failed_downloads() {
    let ids: Vec<String> = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .filter(|t| matches!(t.status, DownloadStatus::Failed | DownloadStatus::Cancelled))
            .map(|t| t.id.clone())
            .collect()
    });
    retry_downloads_batch(ids);
}

pub fn cancel_download(task_id: String) {
    if let Some(ctrl) = DOWNLOAD_CANCEL_FLAGS.lock().get(&task_id) {
        ctrl.signal_stop(STOP_CANCEL);
    }
    if let Some(mut task) = global::<DownloadsState>()
        .with_untracked(|d| d.0.iter().find(|t| t.id == task_id).cloned())
    {
        if matches!(task.status, DownloadStatus::Queued | DownloadStatus::Downloading) {
            task.status = DownloadStatus::Cancelled;
            task.updated_at = chrono::Utc::now().to_rfc3339();
            save_download_task(&task);
        }
    }
}

pub fn retry_download(task_id: String) {
    if let Some(mut task) = global::<DownloadsState>()
        .with_untracked(|d| d.0.iter().find(|t| t.id == task_id).cloned())
    {
        task.status = DownloadStatus::Queued;
        task.progress = 0;
        task.total = 0;
        task.error = None;
        task.updated_at = chrono::Utc::now().to_rfc3339();
        save_download_task(&task);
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

fn notify_download_progress(work_title: &str, chapter_name: &str, progress: usize, total: usize) {
    let cfg = global::<SettingsState>().get_untracked().0;
    let active = active_download_count();
    bento::notifications::set_app_badge(active as u32);
    if !cfg.download_notifications {
        return;
    }
    let is_zh = locale() == Locale::ZhCn;
    let title = if is_zh {
        format!("正在下载 ({active} 个任务)")
    } else {
        format!("Downloading ({active} active)")
    };
    let body = if total > 0 {
        format!("{work_title} · {chapter_name} ({progress}/{total})")
    } else {
        format!("{work_title} · {chapter_name}")
    };
    bento::notifications::notify_progress("matcha-download", title, body, false);
}

fn notify_download_batch_finished() {
    bento::notifications::set_app_badge(0);
    let completed = DOWNLOAD_SESSION_COMPLETED.swap(0, Ordering::SeqCst);
    let failed = DOWNLOAD_SESSION_FAILED.swap(0, Ordering::SeqCst);
    if completed == 0 && failed == 0 {
        bento::notifications::dismiss_notification("matcha-download");
        return;
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    if !cfg.download_notifications {
        return;
    }
    let is_zh = locale() == Locale::ZhCn;
    let (title, body) = if failed == 0 {
        if is_zh {
            ("下载完成".to_owned(), format!("已完成 {completed} 个下载任务"))
        } else {
            ("Downloads Complete".to_owned(), format!("Completed {completed} download(s)"))
        }
    } else if is_zh {
        (
            "下载结束（含失败任务）".to_owned(),
            format!("完成 {completed} 个，失败 {failed} 个"),
        )
    } else {
        (
            "Downloads Finished with Errors".to_owned(),
            format!("{completed} completed, {failed} failed"),
        )
    };
    bento::notifications::notify("matcha-download", title, body, false);
}

pub(super) fn kick_download_worker() {
    if DOWNLOAD_PAUSED.load(Ordering::SeqCst) {
        return;
    }
    let max_workers = global::<SettingsState>()
        .get_untracked()
        .0
        .download_chapter_concurrency
        .clamp(1, 6) as usize;

    loop {
        if DOWNLOAD_PAUSED.load(Ordering::SeqCst) {
            break;
        }
        let running = ACTIVE_DOWNLOAD_WORKERS.load(Ordering::SeqCst);
        if running >= max_workers {
            break;
        }
        let next_task = global::<DownloadsState>().with_untracked(|d| {
            d.0.iter()
                .find(|t| t.status == DownloadStatus::Queued)
                .cloned()
        });
        let Some(mut task) = next_task else {
            break;
        };

        ACTIVE_DOWNLOAD_WORKERS.fetch_add(1, Ordering::SeqCst);
        let ctrl = DownloadTaskControl::new();
        let cancel = Arc::clone(&ctrl.cancel);
        DOWNLOAD_CANCEL_FLAGS
            .lock()
            .insert(task.id.clone(), ctrl.clone());

        task.status = DownloadStatus::Downloading;
        task.error = None;
        task.updated_at = chrono::Utc::now().to_rfc3339();
        save_download_task(&task);
        notify_download_progress(&task.work_title, &task.chapter_name, task.progress, task.total);

        spawn_root(async move {
            let cfg = global::<SettingsState>().get_untracked().0;
            let result = match task.content_type {
                ContentType::Manga => run_manga_download_task(&cfg, &mut task, &ctrl).await,
                ContentType::Novel => run_novel_download_task(&cfg, &mut task, &ctrl).await,
            };

            DOWNLOAD_CANCEL_FLAGS.lock().remove(&task.id);

            let stop_reason = ctrl.stop_reason();
            if stop_reason == STOP_DELETE {
                // Task was deleted while in-flight; do not resurrect it in DB.
                let task_cleanup = task.clone();
                let _ = blocking(move || downloader::delete_task_files(&task_cleanup)).await;
            } else {
                match result {
                    Ok(()) => {
                        task.status = DownloadStatus::Completed;
                        task.error = None;
                        let files_for_size = task.local_files.clone();
                        let blocks_for_size = task.novel_blocks_path.clone();
                        let total_bytes = blocking(move || {
                            let mut sum = 0u64;
                            for f in &files_for_size {
                                if let Ok(m) = std::fs::metadata(f) {
                                    sum = sum.saturating_add(m.len());
                                }
                            }
                            if let Some(bp) = blocks_for_size
                                && let Ok(m) = std::fs::metadata(bp)
                            {
                                sum = sum.saturating_add(m.len());
                            }
                            sum
                        })
                        .await
                        .unwrap_or(0);
                        task.total_bytes = total_bytes;
                        DOWNLOAD_SESSION_COMPLETED.fetch_add(1, Ordering::SeqCst);
                    }
                    Err(e) if cancel.load(Ordering::Acquire) || e == "Cancelled" => {
                        if stop_reason == STOP_PAUSE {
                            task.status = DownloadStatus::Queued;
                            task.error = None;
                        } else {
                            task.status = DownloadStatus::Cancelled;
                            task.error = None;
                        }
                    }
                    Err(e) => {
                        task.status = DownloadStatus::Failed;
                        task.error = Some(e);
                        DOWNLOAD_SESSION_FAILED.fetch_add(1, Ordering::SeqCst);
                    }
                }
                task.updated_at = chrono::Utc::now().to_rfc3339();
                save_download_task(&task);
            }

            let prev = ACTIVE_DOWNLOAD_WORKERS.fetch_sub(1, Ordering::SeqCst);
            let remaining_active = prev.saturating_sub(1);
            let has_queued = !DOWNLOAD_PAUSED.load(Ordering::SeqCst)
                && global::<DownloadsState>()
                    .with_untracked(|d| d.0.iter().any(|t| t.status == DownloadStatus::Queued));
            if has_queued {
                kick_download_worker();
            } else if remaining_active == 0 {
                notify_download_batch_finished();
            }
        });
    }
}

async fn run_manga_download_task(
    cfg: &AppSettings,
    task: &mut DownloadTask,
    ctrl: &DownloadTaskControl,
) -> Result<(), String> {
    let cancel = &ctrl.cancel;
    let cfg_dir = cfg.clone();
    let title = task.work_title.clone();
    let cover = task.work_cover.clone();
    let ch_name = task.chapter_name.clone();
    let chapter_dir = blocking(move || {
        downloader::prepare_manga_chapter_dir(&cfg_dir, &title, &cover, &ch_name)
    })
    .await
    .map_err(|e| e.to_string())??;

    // Fetch chapter page list with up to 3 retries for mobile network hiccups
    let mut page_urls_res = Err("Not started".to_owned());
    for attempt in 0..3 {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        let cfg_pages = cfg.clone();
        let pw = task.path_word.clone();
        let cid = task.chapter_id.clone();
        match blocking(move || source::get_manga_chapter_pages(&cfg_pages, &pw, &cid)).await {
            Ok(Ok(urls)) => {
                page_urls_res = Ok(urls);
                break;
            }
            Ok(Err(e)) => page_urls_res = Err(e),
            Err(e) => page_urls_res = Err(e.to_string()),
        }
        if attempt < 2 {
            timer(std::time::Duration::from_millis(800 * (attempt as u64 + 1))).await;
        }
    }
    let page_urls = page_urls_res?;

    if page_urls.is_empty() {
        return Err("Chapter contains no images".to_owned());
    }

    task.local_dir = chapter_dir.to_string_lossy().into_owned();
    task.total = page_urls.len();
    task.progress = 0;
    if !ctrl.is_deleted() {
        save_download_task(task);
    }

    let img_conc = cfg.download_image_concurrency.clamp(1, 6) as usize;
    let indexed: Vec<(usize, String)> = page_urls
        .into_iter()
        .enumerate()
        .map(|(i, u)| (i + 1, u))
        .collect();
    let mut local_files = Vec::with_capacity(indexed.len());

    for chunk in indexed.chunks(img_conc) {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        let cfg_b = cfg.clone();
        let dir_b = chapter_dir.clone();
        let chunk_vec = chunk.to_vec();
        let cancel_b = Arc::clone(cancel);
        let batch_files = blocking(move || {
            downloader::download_manga_page_batch(&cfg_b, &dir_b, &chunk_vec, &cancel_b)
        })
        .await
        .map_err(|e| e.to_string())??;
        local_files.extend(batch_files);
        task.progress = local_files.len();
        task.updated_at = chrono::Utc::now().to_rfc3339();
        if !ctrl.is_deleted() {
            save_download_task(task);
        }
        notify_download_progress(&task.work_title, &task.chapter_name, task.progress, task.total);
    }

    task.local_files = local_files;
    Ok(())
}

async fn run_novel_download_task(
    cfg: &AppSettings,
    task: &mut DownloadTask,
    ctrl: &DownloadTaskControl,
) -> Result<(), String> {
    let cancel = &ctrl.cancel;
    let cfg_dir = cfg.clone();
    let title = task.work_title.clone();
    let cover = task.work_cover.clone();
    let work_dir = blocking(move || downloader::prepare_novel_work_dir(&cfg_dir, &title, &cover))
        .await
        .map_err(|e| e.to_string())??;

    let cfg_content = cfg.clone();
    let pw = task.path_word.clone();
    let vid = task.chapter_id.clone();
    let blocks = blocking(move || source::get_novel_volume_content(&cfg_content, &pw, &vid))
        .await
        .map_err(|e| e.to_string())??;

    let illus_total = blocks
        .iter()
        .filter(|b| matches!(b, NovelBlock::Illustration { .. }))
        .count();
    task.local_dir = work_dir.to_string_lossy().into_owned();
    task.total = illus_total + 1;
    task.progress = 0;
    if !ctrl.is_deleted() {
        save_download_task(task);
    }

    let mut local_blocks = Vec::with_capacity(blocks.len());
    let mut illus_idx = 0usize;
    for block in blocks {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        match block {
            NovelBlock::Illustration { src, char_offset } => {
                illus_idx += 1;
                let cfg_i = cfg.clone();
                let dir_i = work_dir.clone();
                let vname = task.chapter_name.clone();
                let url_i = src.clone();
                let saved = blocking(move || {
                    downloader::download_novel_illustration(&cfg_i, &dir_i, &vname, illus_idx, &url_i)
                })
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or(src);
                local_blocks.push(NovelBlock::Illustration {
                    src: saved,
                    char_offset,
                });
                task.progress = illus_idx;
                task.updated_at = chrono::Utc::now().to_rfc3339();
                if !ctrl.is_deleted() {
                    save_download_task(task);
                }
            }
            other => local_blocks.push(other),
        }
    }

    let dir_s = work_dir.clone();
    let vname_s = task.chapter_name.clone();
    let (txt_path, blocks_path) =
        blocking(move || downloader::save_novel_volume_files(&dir_s, &vname_s, &local_blocks))
            .await
            .map_err(|e| e.to_string())??;

    task.local_files = vec![txt_path];
    task.novel_blocks_path = Some(blocks_path);
    task.progress = task.total;
    Ok(())
}

