//! Reactive worker bridge for [`DownloadEngine`], manga/novel checkpoint downloads, and OS notifications.

use std::sync::Arc;

use nsh_core::prelude::*;

use crate::db::models::{AppSettings, ContentType, DownloadStatus, DownloadTask};
use crate::downloader;
use crate::i18n;
use crate::novel::NovelBlock;
use crate::source;

use super::super::settings::locale;
use super::super::state::*;
use super::engine::{
    BG_RESUME_SETTLE_MS, DOWNLOAD_ENGINE, DispatchDecision, DownloadEngineMode,
    STARTUP_RESUME_DELAY_MS, TaskFinishOutcome, unix_now_ms,
};
use super::queue::{
    active_download_count, persist_download_task_async, persist_download_task_cas_async,
    update_download_task_in_memory, update_download_task_in_memory_if_status,
};

fn sync_engine_mode_signal() {
    let queued = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .filter(|t| t.status == DownloadStatus::Queued)
            .count()
    });
    let mode = DOWNLOAD_ENGINE.lock().mode_for(queued, unix_now_ms());
    let sig = global::<DownloadEngineModeState>();
    if sig.get_untracked().0 != mode {
        sig.set(DownloadEngineModeState(mode));
    }
}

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
    let (completed, failed) = DOWNLOAD_ENGINE.lock().take_session_summary();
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

pub(in crate::store) fn reset_engine_for_new_session() {
    DOWNLOAD_ENGINE.lock().reset_for_new_session();
    downloader::set_app_in_background(false);
    global::<DownloadPausedState>().set(DownloadPausedState(false));
    global::<DownloadEngineModeState>().set(DownloadEngineModeState(DownloadEngineMode::Idle));
}

pub(in crate::store) fn schedule_startup_resume() {
    set_timeout_root(
        std::time::Duration::from_millis(STARTUP_RESUME_DELAY_MS),
        move || {
            let (paused, in_bg, running) = {
                let e = DOWNLOAD_ENGINE.lock();
                (
                    e.is_user_paused(),
                    e.is_in_background(),
                    e.active_worker_count(),
                )
            };
            if paused || in_bg {
                sync_engine_mode_signal();
                return;
            }
            let queued = global::<DownloadsState>().with_untracked(|d| {
                d.0.iter()
                    .filter(|t| t.status == DownloadStatus::Queued)
                    .count()
            });
            if queued > 0 && running == 0 {
                let count_s = queued.to_string();
                notices().notify_info(i18n::tf(
                    locale(),
                    "NoticeResumingStartupDownloads",
                    &[("count", &count_s)],
                ));
            }
            if queued > 0 {
                kick_download_worker();
            }
        },
    );
}

/// Idempotent self-healing entry point invoked when opening the Downloads screen.
pub fn ensure_download_scheduler_running() {
    let should_kick = {
        let e = DOWNLOAD_ENGINE.lock();
        !e.is_user_paused() && !e.is_in_background()
    };
    if should_kick {
        kick_download_worker();
    } else {
        sync_engine_mode_signal();
    }
}

pub fn on_app_lifecycle_change(state: nsh_core::platform::Lifecycle) {
    handle_download_lifecycle_transition(bento::shell::is_mobile_platform(), state);
}

fn handle_download_lifecycle_transition(is_mobile: bool, state: nsh_core::platform::Lifecycle) {
    if !is_mobile {
        return;
    }
    match state {
        nsh_core::platform::Lifecycle::Background => {
            downloader::set_app_in_background(true);
            DOWNLOAD_ENGINE.lock().on_lifecycle_background();
            sync_engine_mode_signal();
        }
        _ => {
            downloader::set_app_in_background(false);
            let (was_bg, was_bg_paused, seq) = DOWNLOAD_ENGINE
                .lock()
                .on_lifecycle_foreground(unix_now_ms());
            if !was_bg {
                return;
            }
            sync_engine_mode_signal();
            set_timeout_root(
                std::time::Duration::from_millis(BG_RESUME_SETTLE_MS),
                move || {
                    let (seq_ok, in_bg, user_paused, running) = {
                        let e = DOWNLOAD_ENGINE.lock();
                        (
                            e.lifecycle_seq() == seq,
                            e.is_in_background(),
                            e.is_user_paused(),
                            e.active_worker_count(),
                        )
                    };
                    if !seq_ok || in_bg || user_paused {
                        sync_engine_mode_signal();
                        return;
                    }
                    let queued = global::<DownloadsState>().with_untracked(|d| {
                        d.0.iter()
                            .filter(|t| t.status == DownloadStatus::Queued)
                            .count()
                    });
                    if queued > 0 {
                        if was_bg_paused || running == 0 {
                            let count_s = queued.to_string();
                            notices().notify_info(i18n::tf(
                                locale(),
                                "NoticeResumingDownloads",
                                &[("count", &count_s)],
                            ));
                        }
                        kick_download_worker();
                    } else {
                        sync_engine_mode_signal();
                    }
                },
            );
        }
    }
}

fn schedule_backoff_wake(delay_ms: u64) {
    let wake_at = unix_now_ms().saturating_add(delay_ms.max(250));
    let claimed = DOWNLOAD_ENGINE.lock().claim_backoff_wake(wake_at);
    if !claimed {
        return;
    }
    set_timeout_root(
        std::time::Duration::from_millis(delay_ms.max(250)),
        move || {
            DOWNLOAD_ENGINE.lock().clear_backoff_wake();
            kick_download_worker();
        },
    );
}

fn ordered_queued_ids() -> Vec<String> {
    global::<DownloadsState>().with_untracked(|d| {
        let mut queued: Vec<&DownloadTask> =
            d.0.iter()
                .filter(|t| t.status == DownloadStatus::Queued)
                .collect();
        // Download in oldest-enqueued (natural chapter) order.
        queued.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.chapter_name.cmp(&b.chapter_name))
        });
        queued.into_iter().map(|t| t.id.clone()).collect()
    })
}

/// Deterministic scheduler pump: derives its entire dispatch decision from
/// `(user_paused, bg_socket_paused, running_tasks, queued_ids, now_ms)`.
pub(in crate::store) fn kick_download_worker() {
    let max_workers = global::<SettingsState>()
        .get_untracked()
        .0
        .download_chapter_concurrency
        .clamp(1, 6) as usize;
    let now_ms = unix_now_ms();
    let queued_ids = ordered_queued_ids();

    let decision = DOWNLOAD_ENGINE
        .lock()
        .plan_dispatch(&queued_ids, max_workers, now_ms);

    let task_ids = match decision {
        DispatchDecision::UserPaused
        | DispatchDecision::BackgroundPaused
        | DispatchDecision::Full => {
            sync_engine_mode_signal();
            return;
        }
        DispatchDecision::WaitBackoff { wake_in_ms } => {
            sync_engine_mode_signal();
            schedule_backoff_wake(wake_in_ms);
            return;
        }
        DispatchDecision::Idle => {
            sync_engine_mode_signal();
            notify_download_batch_finished();
            return;
        }
        DispatchDecision::Dispatch { task_ids } => task_ids,
    };

    for task_id in task_ids {
        let Some(mut task) = global::<DownloadsState>()
            .with_untracked(|d| d.0.iter().find(|t| t.id == task_id).cloned())
        else {
            continue;
        };
        if task.status != DownloadStatus::Queued {
            continue;
        }

        let ctrl = DownloadTaskControl::new();
        let cancel = Arc::clone(&ctrl.cancel);
        let dispatch_gen = DOWNLOAD_ENGINE
            .lock()
            .record_task_started(task.id.clone(), ctrl.clone());

        task.status = DownloadStatus::Downloading;
        task.error = None;
        task.updated_at = chrono::Utc::now().to_rfc3339();
        if !update_download_task_in_memory_if_status(&task, &[DownloadStatus::Queued]) {
            DOWNLOAD_ENGINE
                .lock()
                .release_task_slot(&task.id, dispatch_gen);
            continue;
        }
        notify_download_progress(
            &task.work_title,
            &task.chapter_name,
            task.progress,
            task.total,
        );

        spawn_root(async move {
            let cfg = global::<SettingsState>().get_untracked().0;
            let result = if ctrl.is_removed() {
                Err("Cancelled".to_owned())
            } else {
                let claimed = persist_download_task_cas_async(
                    &task,
                    &[DownloadStatus::Queued, DownloadStatus::Downloading],
                )
                .await;
                if !claimed || ctrl.is_removed() {
                    Err("Cancelled".to_owned())
                } else {
                    match task.content_type {
                        ContentType::Manga => run_manga_download_task(&cfg, &mut task, &ctrl).await,
                        ContentType::Novel => run_novel_download_task(&cfg, &mut task, &ctrl).await,
                    }
                }
            };

            let stop_reason = ctrl.stop_reason();
            let cancelled_flag = cancel.load(std::sync::atomic::Ordering::Acquire);
            let is_transient = result
                .as_ref()
                .err()
                .is_some_and(|e| downloader::is_transient_network_error(e));

            let outcome = DOWNLOAD_ENGINE.lock().finish_task(
                &task.id,
                dispatch_gen,
                result,
                stop_reason,
                cancelled_flag,
                bento::shell::is_mobile_platform(),
                is_transient,
                unix_now_ms(),
            );

            match outcome {
                TaskFinishOutcome::RemovedKeepFiles => {}
                TaskFinishOutcome::Deleted => {
                    let task_cleanup = task.clone();
                    let cfg_cleanup = cfg.clone();
                    let _ = blocking(move || {
                        downloader::delete_task_files(&cfg_cleanup, &task_cleanup)
                    })
                    .await;
                    DOWNLOAD_ENGINE
                        .lock()
                        .release_task_slot(&task.id, dispatch_gen);
                }
                TaskFinishOutcome::Completed => {
                    task.status = DownloadStatus::Completed;
                    task.error = None;
                    let files_for_size = task.local_files.clone();
                    let blocks_for_size = task.novel_blocks_path.clone();
                    task.total_bytes = blocking(move || {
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
                    task.updated_at = chrono::Utc::now().to_rfc3339();
                    let _ = persist_download_task_cas_async(&task, &[DownloadStatus::Downloading])
                        .await;
                }
                TaskFinishOutcome::RequeueImmediate { reason } => {
                    log::info!("Re-queuing download {} ({reason:?})", task.id);
                    task.status = DownloadStatus::Queued;
                    task.error = None;
                    task.updated_at = chrono::Utc::now().to_rfc3339();
                    let _ = persist_download_task_cas_async(&task, &[DownloadStatus::Downloading])
                        .await;
                }
                TaskFinishOutcome::RequeueWithBackoff {
                    error,
                    delay_ms,
                    attempt,
                } => {
                    log::info!(
                        "Transient error on download {} (attempt {attempt}, retrying in {delay_ms}ms): {error}",
                        task.id
                    );
                    task.status = DownloadStatus::Queued;
                    task.error = None;
                    task.updated_at = chrono::Utc::now().to_rfc3339();
                    let _ = persist_download_task_cas_async(&task, &[DownloadStatus::Downloading])
                        .await;
                }
                TaskFinishOutcome::Cancelled => {
                    task.status = DownloadStatus::Cancelled;
                    task.error = None;
                    task.updated_at = chrono::Utc::now().to_rfc3339();
                    // CAS guard: never overwrite a concurrently retried `Queued` row back to `Cancelled`.
                    let _ = persist_download_task_cas_async(&task, &[DownloadStatus::Downloading])
                        .await;
                }
                TaskFinishOutcome::Failed { error } => {
                    task.status = DownloadStatus::Failed;
                    task.error = Some(error);
                    task.updated_at = chrono::Utc::now().to_rfc3339();
                    let _ = persist_download_task_cas_async(&task, &[DownloadStatus::Downloading])
                        .await;
                }
            }

            kick_download_worker();
        });
    }

    sync_engine_mode_signal();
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

    // Persist `local_dir` immediately so deleting a partially downloaded task cleans up disk files.
    task.local_dir = chapter_dir.to_string_lossy().into_owned();
    if !ctrl.is_removed() {
        persist_download_task_async(task).await;
    }

    // Fetch chapter page list with up to 3 retries for mobile network hiccups.
    let mut page_urls_res = Err("Not started".to_owned());
    for attempt in 0..3 {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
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
            Ok(Err(e)) => {
                if downloader::is_app_in_background() && downloader::is_transient_network_error(&e)
                {
                    return Err(e);
                }
                page_urls_res = Err(e);
            }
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

    let total_pages = page_urls.len();
    let dir_count = chapter_dir.clone();
    let existing_count =
        blocking(move || downloader::count_existing_manga_pages(&dir_count, total_pages))
            .await
            .unwrap_or(0);
    task.total = total_pages;
    task.progress = existing_count.min(total_pages);
    if !ctrl.is_removed() {
        persist_download_task_async(task).await;
    }

    let img_conc = cfg.download_image_concurrency.clamp(1, 6) as usize;
    let indexed: Vec<(usize, String)> = page_urls
        .into_iter()
        .enumerate()
        .map(|(i, u)| (i + 1, u))
        .collect();
    let mut local_files = Vec::with_capacity(indexed.len());
    let mut last_persist = std::time::Instant::now();

    for chunk in indexed.chunks(img_conc) {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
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
        task.progress = local_files.len().max(existing_count).min(total_pages);
        task.updated_at = chrono::Utc::now().to_rfc3339();
        if !ctrl.is_removed() {
            if last_persist.elapsed() >= std::time::Duration::from_millis(350)
                || task.progress == task.total
            {
                persist_download_task_async(task).await;
                last_persist = std::time::Instant::now();
            } else {
                update_download_task_in_memory(task);
            }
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

    // Persist `local_dir` immediately so deleting a partially downloaded task cleans up disk files.
    task.local_dir = work_dir.to_string_lossy().into_owned();
    if !ctrl.is_removed() {
        persist_download_task_async(task).await;
    }

    // Fetch novel volume content with up to 3 retries for mobile network hiccups.
    let mut blocks_res = Err("Not started".to_owned());
    for attempt in 0..3 {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        let cfg_content = cfg.clone();
        let pw = task.path_word.clone();
        let vid = task.chapter_id.clone();
        match blocking(move || source::get_novel_volume_content(&cfg_content, &pw, &vid)).await {
            Ok(Ok(b)) => {
                blocks_res = Ok(b);
                break;
            }
            Ok(Err(e)) => {
                if downloader::is_app_in_background() && downloader::is_transient_network_error(&e)
                {
                    return Err(e);
                }
                blocks_res = Err(e);
            }
            Err(e) => blocks_res = Err(e.to_string()),
        }
        if attempt < 2 {
            timer(std::time::Duration::from_millis(800 * (attempt as u64 + 1))).await;
        }
    }
    let blocks = blocks_res?;

    let illus_total = blocks
        .iter()
        .filter(|b| matches!(b, NovelBlock::Illustration { .. }))
        .count();
    let dir_count = work_dir.clone();
    let vname_count = task.chapter_name.clone();
    let existing_illus = blocking(move || {
        downloader::count_existing_novel_illustrations(&dir_count, &vname_count, illus_total)
    })
    .await
    .unwrap_or(0);
    task.total = illus_total + 1;
    task.progress = existing_illus.min(illus_total);
    if !ctrl.is_removed() {
        persist_download_task_async(task).await;
    }

    let mut local_blocks = Vec::with_capacity(blocks.len());
    let mut illus_idx = 0usize;
    let mut last_persist = std::time::Instant::now();
    for block in blocks {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        match block {
            NovelBlock::Illustration { src, char_offset } => {
                illus_idx += 1;
                let mut saved_res = Err("Not started".to_owned());
                for attempt in 0..3 {
                    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err("Cancelled".to_owned());
                    }
                    let cfg_i = cfg.clone();
                    let dir_i = work_dir.clone();
                    let vname = task.chapter_name.clone();
                    let url_i = src.clone();
                    let cancel_i = Arc::clone(cancel);
                    match blocking(move || {
                        downloader::download_novel_illustration_resilient(
                            &cfg_i, &dir_i, &vname, illus_idx, &url_i, &cancel_i,
                        )
                    })
                    .await
                    {
                        Ok(Ok(path)) => {
                            saved_res = Ok(path);
                            break;
                        }
                        Ok(Err(e)) => {
                            if downloader::is_app_in_background()
                                && downloader::is_transient_network_error(&e)
                            {
                                return Err(e);
                            }
                            saved_res = Err(e);
                        }
                        Err(e) => saved_res = Err(e.to_string()),
                    }
                    if attempt < 2 {
                        timer(std::time::Duration::from_millis(800 * (attempt as u64 + 1))).await;
                    }
                }
                let saved = saved_res
                    .map_err(|e| format!("Failed to download illustration {illus_idx}: {e}"))?;
                local_blocks.push(NovelBlock::Illustration {
                    src: saved,
                    char_offset,
                });
                task.progress = illus_idx.max(existing_illus).min(illus_total);
                task.updated_at = chrono::Utc::now().to_rfc3339();
                if !ctrl.is_removed() {
                    if last_persist.elapsed() >= std::time::Duration::from_millis(350)
                        || task.progress == task.total
                    {
                        persist_download_task_async(task).await;
                        last_persist = std::time::Instant::now();
                    } else {
                        update_download_task_in_memory(task);
                    }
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
