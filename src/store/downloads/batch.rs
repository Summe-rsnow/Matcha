//! Batch pause/resume/retry/cancel/delete and local folder export actions.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use nsh_core::prelude::*;

use crate::db::models::{DownloadStatus, DownloadTask};
use crate::db::operations;
use crate::downloader;
use crate::i18n;

use super::super::settings::locale;
use super::super::state::*;
use super::engine::DOWNLOAD_ENGINE;
use super::queue::reload_downloads;
use super::worker::kick_download_worker;

fn format_export_display_dir(path: &Path) -> String {
    let raw = path.display().to_string();
    for prefix in ["/storage/emulated/0/", "/sdcard/"] {
        if let Some(rest) = raw.strip_prefix(prefix) {
            return rest.to_owned();
        }
    }
    raw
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
    Err(i18n::tf(
        bento::bento_locale_untracked(),
        "ErrMobileExportPermission",
        &[("err", &last_err)],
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

    let loc = locale();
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
            nsh_core::prelude::file_dialog().open_folder().await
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
                let chapters_s = summary.exported_chapters.to_string();
                let files_s = summary.exported_files.to_string();
                let dir_s = format_export_display_dir(&summary.dest_dir);
                notices().notify_ok(i18n::tf(
                    loc,
                    "NoticeExportedChapters",
                    &[
                        ("chapters", &chapters_s),
                        ("files", &files_s),
                        ("dir", &dir_s),
                    ],
                ));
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
    let controls = {
        let mut engine = DOWNLOAD_ENGINE.lock();
        engine.set_user_paused(true);
        engine.all_controls()
    };
    global::<DownloadPausedState>().set(DownloadPausedState(true));
    for ctrl in controls {
        ctrl.signal_stop(STOP_PAUSE);
    }
    kick_download_worker();
}

pub fn resume_all_downloads() {
    DOWNLOAD_ENGINE.lock().set_user_paused(false);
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
    let mut changed_ids = Vec::new();
    {
        let g = db_arc.lock();
        for mut t in tasks {
            if id_set.contains(&t.id)
                && matches!(t.status, DownloadStatus::Failed | DownloadStatus::Cancelled)
            {
                t.status = DownloadStatus::Queued;
                t.error = None;
                t.updated_at = now.clone();
                if operations::upsert_download(&g, &t).is_ok() {
                    changed_ids.push(t.id);
                }
            }
        }
    }
    if !changed_ids.is_empty() {
        {
            let mut engine = DOWNLOAD_ENGINE.lock();
            for id in &changed_ids {
                engine.clear_retry_state(id);
            }
            engine.set_user_paused(false);
        }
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
        let mut engine = DOWNLOAD_ENGINE.lock();
        for id in &id_set {
            if let Some(ctrl) = engine.control_for(id) {
                ctrl.signal_stop(STOP_CANCEL);
            }
            engine.clear_retry_state(id);
        }
    }
    let now = chrono::Utc::now().to_rfc3339();
    let tasks = global::<DownloadsState>().get_untracked().0;
    {
        let g = db_arc.lock();
        for mut t in tasks {
            if id_set.contains(&t.id)
                && matches!(
                    t.status,
                    DownloadStatus::Queued | DownloadStatus::Downloading
                )
            {
                t.status = DownloadStatus::Cancelled;
                t.updated_at = now.clone();
                let _ = operations::upsert_download(&g, &t);
            }
        }
    }
    reload_downloads();
    kick_download_worker();
}

pub fn delete_downloads_batch(task_ids: Vec<String>, delete_files: bool) {
    if task_ids.is_empty() {
        return;
    }
    let Some(db_arc) = current_db() else {
        return;
    };
    let id_set: HashSet<String> = task_ids.into_iter().collect();
    let stop_signal = if delete_files {
        STOP_DELETE
    } else {
        STOP_REMOVE
    };
    {
        let mut engine = DOWNLOAD_ENGINE.lock();
        for id in &id_set {
            if let Some(ctrl) = engine.control_for(id) {
                ctrl.signal_stop(stop_signal);
            }
            engine.clear_retry_state(id);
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
        let cfg = global::<SettingsState>().get_untracked().0;
        spawn_root(async move {
            let _ = blocking(move || {
                for t in to_delete_files {
                    downloader::delete_task_files(&cfg, &t);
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
