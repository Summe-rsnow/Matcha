//! Chapter/volume directory preparation, resilient page/illustration downloads, and atomic writes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::Duration;

use bento::sanitize_filename_segment;
use mochi::image_cache::ext_from_bytes;

use crate::db::models::AppSettings;
use crate::image_loader::{self, CacheImageKind};
use crate::novel::NovelBlock;

use super::{is_app_in_background, is_transient_network_error, resolve_download_dir};

const MAX_GLOBAL_IMAGE_SLOTS: usize = 10;
const PAGE_RETRY_DELAYS_MS: [u64; 4] = [600, 1500, 3000, 5000];

static IMAGE_SLOT_GATE: LazyLock<(Mutex<usize>, Condvar)> =
    LazyLock::new(|| (Mutex::new(0), Condvar::new()));

struct ImageSlotGuard;

impl ImageSlotGuard {
    fn acquire() -> Self {
        let (lock, cvar) = &*IMAGE_SLOT_GATE;
        let mut active = lock.lock().unwrap_or_else(|e| e.into_inner());
        while *active >= MAX_GLOBAL_IMAGE_SLOTS {
            active = cvar.wait(active).unwrap_or_else(|e| e.into_inner());
        }
        *active += 1;
        Self
    }
}

impl Drop for ImageSlotGuard {
    fn drop(&mut self) {
        let (lock, cvar) = &*IMAGE_SLOT_GATE;
        let mut active = lock.lock().unwrap_or_else(|e| e.into_inner());
        *active = active.saturating_sub(1);
        cvar.notify_one();
    }
}

fn find_existing_page_file(dir: &Path, page_num: usize) -> Option<String> {
    for ext in ["jpg", "png", "webp", "gif"] {
        let candidate = dir.join(format!("{page_num:03}.{ext}"));
        if let Ok(meta) = std::fs::metadata(&candidate)
            && meta.is_file()
            && meta.len() > 128
        {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

/// Counts valid already-downloaded manga pages on disk (`1..=total`) for accurate checkpoint resume.
pub fn count_existing_manga_pages(chapter_dir: &Path, total: usize) -> usize {
    (1..=total)
        .filter(|&num| find_existing_page_file(chapter_dir, num).is_some())
        .count()
}

/// Counts valid already-downloaded light-novel illustrations on disk (`1..=total`) for resume.
pub fn count_existing_novel_illustrations(
    work_dir: &Path,
    volume_name: &str,
    total: usize,
) -> usize {
    let vol_safe = sanitize_filename_segment(volume_name);
    let assets_dir = work_dir.join(format!("{vol_safe}_assets"));
    if !assets_dir.is_dir() {
        return 0;
    }
    (1..=total)
        .filter(|&num| find_existing_page_file(&assets_dir, num).is_some())
        .count()
}

fn sleep_with_cancel(cancel: &Arc<AtomicBool>, total_ms: u64) -> bool {
    let mut remaining = total_ms;
    while remaining > 0 {
        if cancel.load(Ordering::Relaxed) {
            return true;
        }
        let step = remaining.min(100);
        std::thread::sleep(Duration::from_millis(step));
        remaining -= step;
    }
    cancel.load(Ordering::Relaxed)
}

pub(super) fn write_file_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    static TMP_NONCE: AtomicU64 = AtomicU64::new(1);
    let parent = dest
        .parent()
        .ok_or_else(|| "Destination path has no parent directory".to_owned())?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let fname = dest.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let nonce = TMP_NONCE.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{fname}.{}.{nonce}.tmp", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    if let Err(e) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

pub fn ensure_work_cover(settings: &AppSettings, work_dir: &Path, cover_url: &str) {
    if cover_url.trim().is_empty() {
        return;
    }
    let has_cover = ["jpg", "png", "webp", "gif"]
        .iter()
        .any(|ext| work_dir.join(format!("cover.{ext}")).exists());
    if has_cover {
        return;
    }
    if let Ok(bytes) = image_loader::fetch_cached_bytes(settings, cover_url, CacheImageKind::Cover)
    {
        let ext = ext_from_bytes(&bytes);
        let _ = write_file_atomic(&work_dir.join(format!("cover.{ext}")), &bytes);
    }
}

pub fn prepare_manga_chapter_dir(
    settings: &AppSettings,
    work_title: &str,
    work_cover: &str,
    chapter_name: &str,
) -> Result<PathBuf, String> {
    let root = resolve_download_dir(settings);
    let work_dir = root.join(sanitize_filename_segment(work_title));
    let chapter_dir = work_dir.join(sanitize_filename_segment(chapter_name));
    std::fs::create_dir_all(&chapter_dir)
        .map_err(|e| format!("Failed to create chapter dir: {e}"))?;
    ensure_work_cover(settings, &work_dir, work_cover);
    Ok(chapter_dir)
}

pub fn download_single_manga_page(
    settings: &AppSettings,
    chapter_dir: &Path,
    page_num: usize,
    url: &str,
) -> Result<String, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    download_single_manga_page_resilient(settings, chapter_dir, page_num, url, &cancel)
}

/// Downloads a single manga page with checkpoint resume (skips already-saved valid files),
/// global CDN slot throttling, exponential backoff retries, and atomic writes.
pub fn download_single_manga_page_resilient(
    settings: &AppSettings,
    chapter_dir: &Path,
    page_num: usize,
    url: &str,
    cancel: &Arc<AtomicBool>,
) -> Result<String, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".to_owned());
    }
    if let Some(existing) = find_existing_page_file(chapter_dir, page_num) {
        return Ok(existing);
    }

    let mut last_err = String::new();
    for attempt in 0..=PAGE_RETRY_DELAYS_MS.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        let _slot = ImageSlotGuard::acquire();
        match image_loader::fetch_cached_bytes(settings, url, CacheImageKind::Content) {
            Ok(bytes) if bytes.len() > 64 => {
                let ext = ext_from_bytes(&bytes);
                let file_path = chapter_dir.join(format!("{page_num:03}.{ext}"));
                write_file_atomic(&file_path, &bytes)
                    .map_err(|e| format!("Failed to write page {page_num}: {e}"))?;
                return Ok(file_path.to_string_lossy().into_owned());
            }
            Ok(_) => {
                last_err = format!("Empty image payload on page {page_num}");
            }
            Err(e) => {
                last_err = e;
            }
        }
        drop(_slot);
        // While backgrounded on mobile (e.g. ColorOS freezer / screen-off),
        // don't burn all retries against frozen sockets; let the worker park
        // the task as Queued and auto-resume once the app returns foreground.
        if is_app_in_background() && is_transient_network_error(&last_err) {
            break;
        }
        if let Some(&delay_ms) = PAGE_RETRY_DELAYS_MS.get(attempt)
            && sleep_with_cancel(cancel, delay_ms)
        {
            return Err("Cancelled".to_owned());
        }
    }
    Err(last_err)
}

/// Downloads a batch of `(page_num, url)` pairs concurrently using `std::thread::scope`.
pub fn download_manga_page_batch(
    settings: &AppSettings,
    chapter_dir: &Path,
    batch: &[(usize, String)],
    cancel: &Arc<AtomicBool>,
) -> Result<Vec<String>, String> {
    if batch.len() <= 1 {
        let mut out = Vec::with_capacity(batch.len());
        for (page_num, url) in batch {
            out.push(download_single_manga_page_resilient(
                settings,
                chapter_dir,
                *page_num,
                url,
                cancel,
            )?);
        }
        return Ok(out);
    }

    let results: Vec<Result<String, String>> = std::thread::scope(|s| {
        let handles: Vec<_> = batch
            .iter()
            .map(|(page_num, url)| {
                let page_num = *page_num;
                let url = url.as_str();
                s.spawn(move || {
                    download_single_manga_page_resilient(
                        settings,
                        chapter_dir,
                        page_num,
                        url,
                        cancel,
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err("Worker thread panicked".to_owned()))
            })
            .collect()
    });

    let mut out = Vec::with_capacity(results.len());
    for r in results {
        out.push(r?);
    }
    Ok(out)
}

pub fn prepare_novel_work_dir(
    settings: &AppSettings,
    work_title: &str,
    work_cover: &str,
) -> Result<PathBuf, String> {
    let root = resolve_download_dir(settings);
    let work_dir = root.join(sanitize_filename_segment(work_title));
    std::fs::create_dir_all(&work_dir).map_err(|e| format!("Failed to create work dir: {e}"))?;
    ensure_work_cover(settings, &work_dir, work_cover);
    Ok(work_dir)
}

pub fn download_novel_illustration(
    settings: &AppSettings,
    work_dir: &Path,
    volume_name: &str,
    illus_num: usize,
    url: &str,
) -> Result<String, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    download_novel_illustration_resilient(settings, work_dir, volume_name, illus_num, url, &cancel)
}

/// Downloads a light-novel illustration with checkpoint resume (skips valid files already on disk)
/// and cancellation awareness.
pub fn download_novel_illustration_resilient(
    settings: &AppSettings,
    work_dir: &Path,
    volume_name: &str,
    illus_num: usize,
    url: &str,
    cancel: &Arc<AtomicBool>,
) -> Result<String, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".to_owned());
    }
    let vol_safe = sanitize_filename_segment(volume_name);
    let assets_dir = work_dir.join(format!("{vol_safe}_assets"));
    std::fs::create_dir_all(&assets_dir)
        .map_err(|e| format!("Failed to create assets dir: {e}"))?;
    if let Some(existing) = find_existing_page_file(&assets_dir, illus_num) {
        return Ok(existing);
    }
    let _slot = ImageSlotGuard::acquire();
    let bytes = image_loader::fetch_cached_bytes(settings, url, CacheImageKind::Content)?;
    let ext = ext_from_bytes(&bytes);
    let img_path = assets_dir.join(format!("{illus_num:03}.{ext}"));
    write_file_atomic(&img_path, &bytes)
        .map_err(|e| format!("Failed to write illustration {illus_num}: {e}"))?;
    Ok(img_path.to_string_lossy().into_owned())
}

pub fn save_novel_volume_files(
    work_dir: &Path,
    volume_name: &str,
    local_blocks: &[NovelBlock],
) -> Result<(String, String), String> {
    let vol_safe = sanitize_filename_segment(volume_name);
    let mut txt_out = String::new();
    for block in local_blocks {
        match block {
            NovelBlock::Heading { text, .. } | NovelBlock::Paragraph { text, .. } => {
                if !txt_out.is_empty() {
                    txt_out.push_str("\n\n");
                }
                txt_out.push_str(text);
            }
            NovelBlock::Illustration { .. } => {}
        }
    }
    let txt_path = work_dir.join(format!("{vol_safe}.txt"));
    write_file_atomic(&txt_path, txt_out.as_bytes())
        .map_err(|e| format!("Failed to write novel txt: {e}"))?;
    let blocks_json_path = work_dir.join(format!(".matcha_blocks_{vol_safe}.json"));
    let blocks_json = serde_json::to_string(local_blocks)
        .map_err(|e| format!("Failed to serialize novel blocks: {e}"))?;
    write_file_atomic(&blocks_json_path, blocks_json.as_bytes())
        .map_err(|e| format!("Failed to write novel blocks cache: {e}"))?;
    Ok((
        txt_path.to_string_lossy().into_owned(),
        blocks_json_path.to_string_lossy().into_owned(),
    ))
}
