//! Page export, network settings persistence, and Mochi §06 `ReaderImageHooks` wiring.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;

use mochi::ReaderImageHooks;
use nsh_core::prelude::*;

use crate::db::models::ProxyMode;
use crate::downloader;
use crate::i18n;
use crate::image_loader;
use crate::source;

use super::prefetch::prefetch_manga_around;
use crate::store::settings::locale;
use crate::store::state::*;
use crate::store::*;

pub fn save_manga_page_image(page_idx: usize) {
    let pages = global::<MangaPagesState>().get_untracked().0;
    let Some(url_or_path) = pages.get(page_idx).cloned() else {
        return;
    };
    let work_title = global::<ReaderWorkTitleState>().get_untracked().0;
    let ch_idx = global::<ReaderChapterIdxState>().get_untracked().0;
    let ch_name = global::<ReaderChaptersState>()
        .with_untracked(|c| c.0.get(ch_idx).map(|x| x.name.clone()).unwrap_or_default());
    let cfg = global::<SettingsState>().get_untracked().0;
    let loc = locale();

    spawn_root(async move {
        let src_bg = url_or_path.clone();
        let cfg_bg = cfg.clone();
        let bytes_res = blocking(move || {
            let p = Path::new(&src_bg);
            if p.exists() && p.is_file() {
                std::fs::read(p).map_err(|e| e.to_string())
            } else {
                image_loader::fetch_cached_bytes(
                    &cfg_bg,
                    &src_bg,
                    image_loader::CacheImageKind::Content,
                )
            }
        })
        .await;

        let bytes = match bytes_res {
            Ok(Ok(b)) if !b.is_empty() => b,
            Ok(Err(e)) => {
                notices().notify_bad(i18n::tf(loc, "NoticeSaveFailed", &[("err", &e)]));
                return;
            }
            _ => {
                notices().notify_bad(i18n::t(loc, "NoticeImageNotLoaded"));
                return;
            }
        };

        if bento::shell::is_mobile_platform() {
            let filename = mochi::image_cache::suggested_page_filename(
                &work_title,
                &ch_name,
                page_idx,
                &bytes,
            );
            let mut candidates: Vec<PathBuf> = Vec::new();
            #[cfg(target_os = "android")]
            {
                candidates.push(PathBuf::from("/storage/emulated/0/Pictures/Matcha"));
                candidates.push(PathBuf::from("/sdcard/Pictures/Matcha"));
            }
            if let Some(pic) = dirs::picture_dir() {
                candidates.push(pic.join("Matcha"));
            }
            candidates.push(downloader::resolve_download_dir(&cfg).join("saved_images"));

            match mochi::image_cache::save_page_bytes_to_dirs(&filename, &bytes, &candidates) {
                Ok(dest) => {
                    let path_s = dest.display().to_string();
                    notices().notify_ok(i18n::tf(loc, "NoticeSavedImage", &[("path", &path_s)]));
                }
                Err(last_err) => {
                    notices().notify_bad(i18n::tf(loc, "NoticeSaveFailed", &[("err", &last_err)]));
                }
            }
        } else {
            match mochi::image_cache::save_page_bytes_dialog(
                &work_title,
                &ch_name,
                page_idx,
                &bytes,
            )
            .await
            {
                Ok(mochi::image_cache::SavePageOutcome::Saved(path)) => {
                    let path_s = path.display().to_string();
                    notices().notify_ok(i18n::tf(loc, "NoticeSavedTo", &[("path", &path_s)]));
                }
                Ok(mochi::image_cache::SavePageOutcome::Cancelled) => {}
                Err(mochi::image_cache::SavePageError::WriteFailed(err_s)) => {
                    notices().notify_bad(i18n::tf(loc, "NoticeSaveFailed", &[("err", &err_s)]));
                }
                Err(mochi::image_cache::SavePageError::DialogFailed(err_s)) => {
                    notices().notify_bad(i18n::tf(
                        loc,
                        "NoticeSaveDialogFailed",
                        &[("err", &err_s)],
                    ));
                }
            }
        }
    });
}

pub fn save_network_settings(
    api_host: String,
    web_host: String,
    cdn_region: u8,
    proxy_mode: ProxyMode,
    proxy_host: String,
    proxy_port: u16,
) {
    let prev_cdn = global::<SettingsState>().get_untracked().0.cdn_region;
    update_settings(|s| {
        if !api_host.trim().is_empty() {
            s.api_host = api_host.trim().to_owned();
        }
        if !web_host.trim().is_empty() {
            s.web_host = web_host.trim().to_owned();
        }
        s.cdn_region = cdn_region;
        s.proxy_mode = proxy_mode;
        s.proxy_host = proxy_host.trim().to_owned();
        s.proxy_port = proxy_port;
    });
    if prev_cdn != cdn_region {
        CHAPTER_PAGES_CACHE.lock().clear();
    }
    source::reset_host_health();
    notices().notify_ok(i18n::t(locale(), "NoticeNetSaved"));
}

/// Snapshot of §06 [`ReaderImageHooks`] activity for diagnostics and tests.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReaderHookStats {
    pub chapter_change_count: u64,
    pub chapter_gate_epoch: u64,
    pub stale_cancels: u64,
    pub prioritize_calls: u64,
    pub last_prioritized_indices: Vec<usize>,
    pub prefetch_paused: bool,
    pub prefetch_pause_events: u64,
    pub background_trims: u64,
}

/// Returns a snapshot of Matcha's wired [`ReaderImageHooks`] lifecycle & image-budget state.
pub fn reader_hook_stats() -> ReaderHookStats {
    ReaderHookStats {
        chapter_change_count: HOOK_CHAPTER_CHANGES.load(Ordering::Acquire),
        chapter_gate_epoch: CHAPTER_GATE.current(),
        stale_cancels: HOOK_STALE_CANCELS.load(Ordering::Acquire),
        prioritize_calls: HOOK_PRIORITIZE_CALLS.load(Ordering::Acquire),
        last_prioritized_indices: HOOK_LAST_PRIORITIZED.lock().clone(),
        prefetch_paused: READER_PREFETCH_PAUSED.load(Ordering::Acquire),
        prefetch_pause_events: HOOK_PREFETCH_PAUSE_EVENTS.load(Ordering::Acquire),
        background_trims: HOOK_BACKGROUND_TRIMS.load(Ordering::Acquire),
    }
}

/// Builds Matcha's [`mochi::ReaderImageHooks`] connecting chapter-switch cancellation,
/// visible-first request priority, and `Lifecycle::Background` prefetch pause & cache trim.
pub fn reader_image_hooks() -> ReaderImageHooks {
    // Mochi's `on_chapter_change` effect runs once on mount with the initial
    // chapter index. That notification is not a chapter switch: advancing the
    // gate there would invalidate the in-flight chapter-page request started
    // by `open_manga_reader` and leave `ReaderLoadingState(true)` forever.
    let mounted = Rc::new(Cell::new(false));
    ReaderImageHooks {
        on_chapter_change: Some(Rc::new(move |_chapter_idx| {
            if !mounted.replace(true) {
                return;
            }
            CHAPTER_GATE.advance();
            READER_VISIBLE_PATHS.lock().clear();
            HOOK_CHAPTER_CHANGES.fetch_add(1, Ordering::AcqRel);
        })),
        prioritize_visible: Some(Rc::new(|visible| {
            HOOK_PRIORITIZE_CALLS.fetch_add(1, Ordering::AcqRel);
            *HOOK_LAST_PRIORITIZED.lock() = visible.to_vec();
            let pages = global::<MangaPagesState>().get_untracked().0;
            let mut vis_paths = READER_VISIBLE_PATHS.lock();
            vis_paths.clear();
            for &idx in visible {
                if let Some(p) = pages.get(idx) {
                    vis_paths.insert(p.clone());
                }
            }
            let prioritized: Vec<String> = visible
                .iter()
                .filter_map(|&idx| pages.get(idx).cloned())
                .collect();
            drop(vis_paths);
            for url in prioritized {
                request_content_image_visible(&url);
            }
        })),
        on_prefetch_paused: Some(Rc::new(|paused| {
            let prev = READER_PREFETCH_PAUSED.swap(paused, Ordering::AcqRel);
            if prev != paused {
                HOOK_PREFETCH_PAUSE_EVENTS.fetch_add(1, Ordering::AcqRel);
                if !paused
                    && matches!(
                        global::<RouteState>().get_untracked().0,
                        Route::MangaReader { .. }
                    )
                {
                    prefetch_manga_around(global::<MangaPageIdxState>().get_untracked().0);
                }
            }
        })),
        on_background_trim: Some(Rc::new(|| {
            HOOK_BACKGROUND_TRIMS.fetch_add(1, Ordering::AcqRel);
            image_loader::trim_on_background();
            let mut keep_urls: HashSet<String> = global::<BookshelfState>()
                .with_untracked(|b| b.0.iter().map(|x| x.cover.clone()).collect());
            for p in READER_VISIBLE_PATHS.lock().iter() {
                keep_urls.insert(p.clone());
            }
            trim_ui_image_cache_keeping(&keep_urls);
        })),
        orientation_lock: Some(Rc::new(|| {
            global::<SettingsState>()
                .get_untracked()
                .0
                .reader_orientation_lock
        })),
        on_orientation_lock_change: Some(Rc::new(
            super::super::settings::set_reader_orientation_lock,
        )),
    }
}
