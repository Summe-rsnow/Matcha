//! Concurrent download worker loop, manga/novel task execution, and OS notifications.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use nsh_core::prelude::*;

use crate::db::models::{AppSettings, ContentType, DownloadStatus, DownloadTask};
use crate::downloader;
use crate::i18n;
use crate::novel::NovelBlock;
use crate::source;

use super::super::settings::locale;
use super::super::state::*;
use super::queue::{active_download_count, save_download_task};

fn notify_download_progress(work_title: &str, chapter_name: &str, progress: usize, total: usize) {
    let cfg = global::<SettingsState>().get_untracked().0;
    let active = active_download_count();
    bento::notifications::set_app_badge(active as u32);
    if !cfg.download_notifications {
        return;
    }
    let active_s = active.to_string();
    let title = i18n::tf(locale(), "NotifyDownloadingTitle", &[("count", &active_s)]);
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
    let loc = locale();
    let completed_s = completed.to_string();
    let failed_s = failed.to_string();
    let (title, body) = if failed == 0 {
        (
            i18n::t(loc, "NotifyDownloadsDoneTitle").to_owned(),
            i18n::tf(loc, "NotifyDownloadsDoneBody", &[("count", &completed_s)]),
        )
    } else {
        (
            i18n::t(loc, "NotifyDownloadsFailedTitle").to_owned(),
            i18n::tf(
                loc,
                "NotifyDownloadsFailedBody",
                &[("completed", &completed_s), ("failed", &failed_s)],
            ),
        )
    };
    bento::notifications::notify("matcha-download", title, body, false);
}

pub(in crate::store) fn kick_download_worker() {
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
        notify_download_progress(
            &task.work_title,
            &task.chapter_name,
            task.progress,
            task.total,
        );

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
    let chapter_dir =
        blocking(move || downloader::prepare_manga_chapter_dir(&cfg_dir, &title, &cover, &ch_name))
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
        notify_download_progress(
            &task.work_title,
            &task.chapter_name,
            task.progress,
            task.total,
        );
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
                    downloader::download_novel_illustration(
                        &cfg_i, &dir_i, &vname, illus_idx, &url_i,
                    )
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
