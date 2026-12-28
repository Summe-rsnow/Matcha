//! Mango-compatible local downloader for Manga chapters and Light Novel volumes.
//!
//! Layout on disk:
//! - Manga: `<download_dir>/<work_title>/<chapter_name>/001.jpg`, `002.webp`, ... (+ `<work_title>/cover.<ext>`)
//! - Novel: `<download_dir>/<work_title>/<volume_name>.txt` + `<volume_name>_assets/001.<ext>`
//!   plus a hidden `.matcha_blocks_<volume_name>.json` for rich offline rendering in Matcha.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::Duration;

const MAX_GLOBAL_IMAGE_SLOTS: usize = 10;
const PAGE_RETRY_DELAYS_MS: [u64; 4] = [600, 1500, 3000, 5000];

static APP_IN_BACKGROUND: AtomicBool = AtomicBool::new(false);

/// Updates whether the app is currently backgrounded (used on mobile to avoid
/// burning retry budgets while the OS freezes sockets and threads).
pub fn set_app_in_background(in_background: bool) {
    APP_IN_BACKGROUND.store(in_background, Ordering::Release);
}

/// Returns whether the app is currently marked as backgrounded.
pub fn is_app_in_background() -> bool {
    APP_IN_BACKGROUND.load(Ordering::Acquire)
}

/// Classifies whether a download error is likely caused by transient network /
/// mobile sleep interruption rather than a fatal content, config, or disk error.
pub fn is_transient_network_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    const FATAL_MARKERS: &[&str] = &[
        "cancelled",
        "no images",
        "invalid",
        "blocked",
        "ssrf",
        "unsafe",
        "forbidden",
        "unauthorized",
        "not found",
        "http 400",
        "http 401",
        "http 403",
        "http 404",
        "permission denied",
        "disk full",
        "no space",
        "too large",
        "exceeds",
        "failed to write page",
        "代理配置无效",
        "json 解析失败",
        "json parse failed",
        "解密后",
        "decrypted chapter json",
        "接口返回错误",
        "接口返回空",
        "api returned",
        "网页缺少",
        "missing key cct",
        "missing ciphertext",
        "未能获取漫画章节图片",
        "failed to retrieve manga chapter images",
        "暂不可用或需要登录解锁",
        "unavailable or requires sign-in",
    ];
    if FATAL_MARKERS.iter().any(|m| lower.contains(m)) {
        return false;
    }

    const TRANSIENT_MARKERS: &[&str] = &[
        "timed out",
        "timeout",
        "超时",
        "connection",
        "连接",
        "reset",
        "aborted",
        "refused",
        "broken pipe",
        "unexpected eof",
        "early eof",
        "eof",
        "dns",
        "resolve",
        "unreachable",
        "不可达",
        "无法访问",
        "unable to reach",
        "network",
        "网络",
        "transport",
        "socket",
        "http 429",
        "http 500",
        "http 502",
        "http 503",
        "http 504",
        "限流",
        "rate-limited",
        "读取响应失败",
        "failed to read response:",
        "下载失败:",
        "download failed:",
        "os error 10054",
        "os error 10053",
        "os error 104",
        "os error 110",
        "os error 111",
        "os error 113",
        "os error 32",
        "tls",
        "io error",
        "empty image payload",
    ];
    TRANSIENT_MARKERS.iter().any(|m| lower.contains(m))
}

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

fn write_file_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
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

pub use mochi::image_cache::ext_from_bytes;

use crate::db::models::{AppSettings, ContentType, DownloadStatus, DownloadTask};
use crate::image_loader::{self, CacheImageKind};
use crate::novel::NovelBlock;

pub fn default_download_dir() -> PathBuf {
    crate::paths::default_download_dir()
}

pub fn resolve_download_dir(settings: &AppSettings) -> PathBuf {
    let custom = settings.download_dir.trim();
    if custom.is_empty() {
        default_download_dir()
    } else {
        PathBuf::from(custom)
    }
}

use bento::sanitize_filename_segment;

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

/// Result summary returned by [`export_tasks_to_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportSummary {
    pub exported_chapters: usize,
    pub exported_files: usize,
    pub dest_dir: PathBuf,
}

fn copy_work_cover_if_present(src_work_dir: &Path, dest_work_dir: &Path) -> usize {
    for ext in ["jpg", "png", "webp", "gif"] {
        let src = src_work_dir.join(format!("cover.{ext}"));
        if src.is_file() {
            let dest = dest_work_dir.join(format!("cover.{ext}"));
            if !dest.exists() && std::fs::copy(&src, &dest).is_ok() {
                return 1;
            }
            return 0;
        }
    }
    0
}

fn copy_dir_files(src_dir: &Path, dest_dir: &Path) -> Result<usize, String> {
    if !src_dir.is_dir() {
        return Ok(0);
    }
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create export dir {}: {e}", dest_dir.display()))?;
    let mut copied = 0usize;
    let entries = std::fs::read_dir(src_dir)
        .map_err(|e| format!("Failed to read dir {}: {e}", src_dir.display()))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname = entry.file_name();
        let name_str = fname.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let dest = dest_dir.join(&fname);
        std::fs::copy(&p, &dest).map_err(|e| format!("Failed to copy {}: {e}", p.display()))?;
        copied += 1;
    }
    Ok(copied)
}

/// Exports completed offline download tasks into `dest_root` using Mango-compatible layout:
/// - Manga: `<dest_root>/<work_title>/<chapter_name>/001.<ext>, ...` (+ `<work_title>/cover.<ext>`)
/// - Novel: `<dest_root>/<work_title>/<volume_name>.txt` + `<volume_name>_assets/` (+ cover,
///   skipping internal hidden `.matcha_blocks_*.json` files).
pub fn export_tasks_to_dir(
    tasks: &[DownloadTask],
    dest_root: &Path,
) -> Result<ExportSummary, String> {
    let loc = bento::bento_locale_untracked();
    std::fs::create_dir_all(dest_root).map_err(|e| {
        crate::i18n::tf(
            loc,
            "ErrExportCreateDir",
            &[
                ("path", &dest_root.display().to_string()),
                ("err", &e.to_string()),
            ],
        )
    })?;

    let mut exported_chapters = 0usize;
    let mut exported_files = 0usize;

    for task in tasks {
        if task.status != DownloadStatus::Completed {
            continue;
        }
        let work_dest = dest_root.join(sanitize_filename_segment(&task.work_title));
        std::fs::create_dir_all(&work_dest).map_err(|e| {
            crate::i18n::tf(
                loc,
                "ErrExportCreateWorkDir",
                &[
                    ("path", &work_dest.display().to_string()),
                    ("err", &e.to_string()),
                ],
            )
        })?;

        match task.content_type {
            ContentType::Manga => {
                if !task.local_dir.is_empty()
                    && let Some(src_work_dir) = Path::new(&task.local_dir).parent()
                {
                    exported_files += copy_work_cover_if_present(src_work_dir, &work_dest);
                }
                let chapter_dest = work_dest.join(sanitize_filename_segment(&task.chapter_name));
                std::fs::create_dir_all(&chapter_dest).map_err(|e| {
                    crate::i18n::tf(
                        loc,
                        "ErrExportCreateChapterDir",
                        &[
                            ("path", &chapter_dest.display().to_string()),
                            ("err", &e.to_string()),
                        ],
                    )
                })?;

                let mut ch_files = 0usize;
                for src_str in &task.local_files {
                    let src = Path::new(src_str);
                    if src.is_file()
                        && let Some(fname) = src.file_name()
                    {
                        let dest = chapter_dest.join(fname);
                        std::fs::copy(src, &dest).map_err(|e| {
                            crate::i18n::tf(
                                loc,
                                "ErrExportCopyFile",
                                &[
                                    ("path", &src.display().to_string()),
                                    ("err", &e.to_string()),
                                ],
                            )
                        })?;
                        ch_files += 1;
                    }
                }
                if ch_files == 0 && !task.local_dir.is_empty() {
                    ch_files += copy_dir_files(Path::new(&task.local_dir), &chapter_dest)?;
                }
                if ch_files > 0 {
                    exported_chapters += 1;
                    exported_files += ch_files;
                }
            }
            ContentType::Novel => {
                if !task.local_dir.is_empty() {
                    exported_files +=
                        copy_work_cover_if_present(Path::new(&task.local_dir), &work_dest);
                }
                let mut vol_files = 0usize;
                for src_str in &task.local_files {
                    let src = Path::new(src_str);
                    if !src.is_file() {
                        continue;
                    }
                    let Some(fname) = src.file_name() else {
                        continue;
                    };
                    let name_str = fname.to_string_lossy();
                    if name_str.starts_with(".matcha_blocks_") {
                        continue;
                    }
                    let dest = work_dest.join(fname);
                    std::fs::copy(src, &dest).map_err(|e| {
                        crate::i18n::tf(
                            loc,
                            "ErrExportCopyNovelFile",
                            &[
                                ("path", &src.display().to_string()),
                                ("err", &e.to_string()),
                            ],
                        )
                    })?;
                    vol_files += 1;

                    if let Some(stem) = src.file_stem().and_then(|s| s.to_str())
                        && let Some(parent) = src.parent()
                    {
                        let assets_src = parent.join(format!("{stem}_assets"));
                        if assets_src.is_dir() {
                            let assets_dest = work_dest.join(format!("{stem}_assets"));
                            vol_files += copy_dir_files(&assets_src, &assets_dest)?;
                        }
                    }
                }
                if vol_files > 0 {
                    exported_chapters += 1;
                    exported_files += vol_files;
                }
            }
        }
    }

    if exported_chapters == 0 {
        return Err(crate::i18n::t(loc, "ErrExportNoSourceFiles").to_owned());
    }

    Ok(ExportSummary {
        exported_chapters,
        exported_files,
        dest_dir: dest_root.to_path_buf(),
    })
}

fn is_strictly_inside(root: &Path, candidate: &Path) -> Option<PathBuf> {
    let canon_root = std::fs::canonicalize(root).ok()?;
    let canon_target = std::fs::canonicalize(candidate).ok()?;
    if canon_target != canon_root && canon_target.starts_with(&canon_root) {
        Some(canon_target)
    } else {
        None
    }
}

/// Removes downloaded files on disk for a given task (best-effort), strictly refusing
/// to delete anything outside `resolve_download_dir(settings)`.
pub fn delete_task_files(settings: &AppSettings, task: &DownloadTask) {
    let root = resolve_download_dir(settings);
    if !root.exists() {
        return;
    }
    match task.content_type {
        ContentType::Manga => {
            if !task.local_dir.is_empty()
                && let Some(safe_dir) = is_strictly_inside(&root, Path::new(&task.local_dir))
                && safe_dir.is_dir()
            {
                let _ = std::fs::remove_dir_all(safe_dir);
            }
        }
        ContentType::Novel => {
            for f in &task.local_files {
                let p = Path::new(f);
                if let Some(safe_file) = is_strictly_inside(&root, p)
                    && safe_file.is_file()
                {
                    let _ = std::fs::remove_file(safe_file);
                }
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                    && let Some(parent) = p.parent()
                {
                    let assets = parent.join(format!("{stem}_assets"));
                    if let Some(safe_assets) = is_strictly_inside(&root, &assets)
                        && safe_assets.is_dir()
                    {
                        let _ = std::fs::remove_dir_all(safe_assets);
                    }
                }
            }
            if let Some(ref blocks_path) = task.novel_blocks_path
                && let Some(safe_blocks) = is_strictly_inside(&root, Path::new(blocks_path))
                && safe_blocks.is_file()
            {
                let _ = std::fs::remove_file(safe_blocks);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_illegal_path_chars() {
        assert_eq!(
            sanitize_filename_segment("第1话: 测试/标题?*"),
            "第1话_ 测试_标题__"
        );
        assert_eq!(sanitize_filename_segment("   ...   "), "untitled");
        assert_eq!(sanitize_filename_segment("CON"), "_CON");
    }

    #[test]
    fn export_tasks_copies_manga_and_novel_preserving_mango_layout() {
        let src_tmp = tempfile::tempdir().unwrap();
        let dest_tmp = tempfile::tempdir().unwrap();

        // Seed a downloaded manga chapter + cover
        let manga_work = src_tmp.path().join("测试漫画");
        let manga_ch = manga_work.join("第1话");
        std::fs::create_dir_all(&manga_ch).unwrap();
        std::fs::write(manga_work.join("cover.jpg"), b"cover-img").unwrap();
        let p1 = manga_ch.join("001.jpg");
        let p2 = manga_ch.join("002.webp");
        std::fs::write(&p1, b"page-1").unwrap();
        std::fs::write(&p2, b"page-2").unwrap();

        let manga_task = DownloadTask {
            id: DownloadTask::task_key(ContentType::Manga, "test-manga", "ch-1"),
            content_type: ContentType::Manga,
            path_word: "test-manga".to_owned(),
            work_title: "测试漫画".to_owned(),
            work_cover: String::new(),
            chapter_id: "ch-1".to_owned(),
            chapter_name: "第1话".to_owned(),
            status: DownloadStatus::Completed,
            progress: 2,
            total: 2,
            local_dir: manga_ch.to_string_lossy().into_owned(),
            local_files: vec![
                p1.to_string_lossy().into_owned(),
                p2.to_string_lossy().into_owned(),
            ],
            novel_blocks_path: None,
            total_bytes: 12,
            error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        // Seed a downloaded novel volume + illustrations + hidden blocks json
        let novel_work = src_tmp.path().join("测试轻小说");
        let novel_assets = novel_work.join("第一卷_assets");
        std::fs::create_dir_all(&novel_assets).unwrap();
        std::fs::write(novel_work.join("cover.png"), b"novel-cover").unwrap();
        let txt = novel_work.join("第一卷.txt");
        let hidden = novel_work.join(".matcha_blocks_第一卷.json");
        std::fs::write(&txt, "正文内容").unwrap();
        std::fs::write(&hidden, "[]").unwrap();
        std::fs::write(novel_assets.join("001.jpg"), b"illus-1").unwrap();

        let novel_task = DownloadTask {
            id: DownloadTask::task_key(ContentType::Novel, "test-novel", "vol-1"),
            content_type: ContentType::Novel,
            path_word: "test-novel".to_owned(),
            work_title: "测试轻小说".to_owned(),
            work_cover: String::new(),
            chapter_id: "vol-1".to_owned(),
            chapter_name: "第一卷".to_owned(),
            status: DownloadStatus::Completed,
            progress: 2,
            total: 2,
            local_dir: novel_work.to_string_lossy().into_owned(),
            local_files: vec![txt.to_string_lossy().into_owned()],
            novel_blocks_path: Some(hidden.to_string_lossy().into_owned()),
            total_bytes: 20,
            error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        let summary = export_tasks_to_dir(&[manga_task, novel_task], dest_tmp.path()).unwrap();
        assert_eq!(summary.exported_chapters, 2);
        assert_eq!(summary.exported_files, 6); // 2 manga pages + 1 manga cover + 1 novel txt + 1 novel illus + 1 novel cover

        assert!(dest_tmp.path().join("测试漫画/cover.jpg").is_file());
        assert!(dest_tmp.path().join("测试漫画/第1话/001.jpg").is_file());
        assert!(dest_tmp.path().join("测试漫画/第1话/002.webp").is_file());
        assert!(dest_tmp.path().join("测试轻小说/cover.png").is_file());
        assert!(dest_tmp.path().join("测试轻小说/第一卷.txt").is_file());
        assert!(
            dest_tmp
                .path()
                .join("测试轻小说/第一卷_assets/001.jpg")
                .is_file()
        );
        assert!(
            !dest_tmp
                .path()
                .join("测试轻小说/.matcha_blocks_第一卷.json")
                .exists()
        );
    }

    #[test]
    fn classifies_transient_vs_fatal_download_errors() {
        assert!(is_transient_network_error("request timed out after 20s"));
        assert!(is_transient_network_error(
            "transport error: Connection reset by peer (os error 10054)"
        ));
        assert!(is_transient_network_error("节点 foo 限流 (HTTP 429)"));
        assert!(is_transient_network_error("读取响应失败: unexpected eof"));
        assert!(is_transient_network_error("Empty image payload on page 3"));

        assert!(!is_transient_network_error("Cancelled"));
        assert!(!is_transient_network_error("Chapter contains no images"));
        assert!(!is_transient_network_error("下载失败 (HTTP 404)"));
        assert!(!is_transient_network_error(
            "Failed to write page 1: disk full"
        ));
        assert!(!is_transient_network_error("代理配置无效: bad port"));
        assert!(!is_transient_network_error(
            "该轻小说分卷暂不可用或需要登录解锁"
        ));
    }

    #[test]
    fn classifies_localized_zh_and_en_errors_consistently() {
        use crate::i18n::{self, Locale};

        for loc in [Locale::ZhCn, Locale::EnUs] {
            assert!(
                is_transient_network_error(i18n::t(loc, "ErrAllApiNodesDown")),
                "ErrAllApiNodesDown should be transient in {loc:?}"
            );
            assert!(
                is_transient_network_error(i18n::t(loc, "ErrAllHotMirrorsDown")),
                "ErrAllHotMirrorsDown should be transient in {loc:?}"
            );
            assert!(
                is_transient_network_error(i18n::t(loc, "ErrWebUnreachable")),
                "ErrWebUnreachable should be transient in {loc:?}"
            );
            assert!(
                is_transient_network_error(&i18n::tf(
                    loc,
                    "ErrDownloadFailed",
                    &[("err", "socket hangup")]
                )),
                "ErrDownloadFailed should be transient in {loc:?}"
            );
            assert!(
                is_transient_network_error(&i18n::tf(
                    loc,
                    "ErrReadResponse",
                    &[("err", "stream closed")]
                )),
                "ErrReadResponse should be transient in {loc:?}"
            );

            // Fatal errors must stay fatal even if the inner error contains "EOF".
            assert!(
                !is_transient_network_error(&i18n::tf(
                    loc,
                    "ErrJsonParse",
                    &[("err", "EOF while parsing a value at line 1 column 0")]
                )),
                "ErrJsonParse(EOF) must be fatal in {loc:?}"
            );
            assert!(
                !is_transient_network_error(&i18n::tf(
                    loc,
                    "ErrDecryptedChapterJson",
                    &[("err", "EOF while parsing")]
                )),
                "ErrDecryptedChapterJson(EOF) must be fatal in {loc:?}"
            );
            assert!(
                !is_transient_network_error(i18n::t(loc, "ErrApiError")),
                "ErrApiError must be fatal in {loc:?}"
            );
            assert!(
                !is_transient_network_error(i18n::t(loc, "ErrWebMissingCct")),
                "ErrWebMissingCct must be fatal in {loc:?}"
            );
            assert!(
                !is_transient_network_error(i18n::t(loc, "ErrWebMissingContentKey")),
                "ErrWebMissingContentKey must be fatal in {loc:?}"
            );
            assert!(
                !is_transient_network_error(i18n::t(loc, "ErrNoMangaImages")),
                "ErrNoMangaImages must be fatal in {loc:?}"
            );
            assert!(
                !is_transient_network_error(i18n::t(loc, "ErrNovelVolumeUnavailable")),
                "ErrNovelVolumeUnavailable must be fatal in {loc:?}"
            );
        }
    }

    #[test]
    fn write_file_atomic_creates_overwrites_and_leaves_no_tmp() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("nested").join("page.jpg");

        write_file_atomic(&target, b"first-version").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"first-version");

        write_file_atomic(&target, b"second-version-longer").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"second-version-longer");

        let leftover_tmp: Vec<_> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            leftover_tmp.is_empty(),
            "atomic write left stray .tmp files"
        );
    }

    #[test]
    fn delete_task_files_refuses_paths_outside_download_root() {
        let tmp = tempfile::tempdir().unwrap();
        let download_root = tmp.path().join("downloads");
        let outside_dir = tmp.path().join("outside_secret");
        std::fs::create_dir_all(&download_root).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();

        let outside_file = outside_dir.join("keep.txt");
        let outside_blocks = outside_dir.join(".matcha_blocks_keep.json");
        std::fs::write(&outside_file, b"important").unwrap();
        std::fs::write(&outside_blocks, b"[]").unwrap();

        let inside_chapter = download_root.join("WorkA").join("Ch1");
        std::fs::create_dir_all(&inside_chapter).unwrap();
        std::fs::write(inside_chapter.join("001.jpg"), b"img").unwrap();

        let settings = AppSettings {
            download_dir: download_root.to_string_lossy().into_owned(),
            ..Default::default()
        };

        let make_task = |content_type: ContentType,
                         local_dir: &Path,
                         local_files: Vec<String>,
                         novel_blocks_path: Option<String>| DownloadTask {
            id: "test-task".to_owned(),
            content_type,
            path_word: "work".to_owned(),
            work_title: "Work".to_owned(),
            work_cover: String::new(),
            chapter_id: "ch1".to_owned(),
            chapter_name: "Ch1".to_owned(),
            status: DownloadStatus::Completed,
            progress: 1,
            total: 1,
            local_dir: local_dir.to_string_lossy().into_owned(),
            local_files,
            novel_blocks_path,
            total_bytes: 0,
            error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        // Attempting to delete outside directory or the download root itself must be refused.
        let outside_manga = make_task(ContentType::Manga, &outside_dir, Vec::new(), None);
        delete_task_files(&settings, &outside_manga);
        assert!(outside_dir.is_dir());
        assert!(outside_file.is_file());

        let root_manga = make_task(ContentType::Manga, &download_root, Vec::new(), None);
        delete_task_files(&settings, &root_manga);
        assert!(download_root.is_dir());
        assert!(inside_chapter.is_dir());

        let outside_novel = make_task(
            ContentType::Novel,
            &outside_dir,
            vec![outside_file.to_string_lossy().into_owned()],
            Some(outside_blocks.to_string_lossy().into_owned()),
        );
        delete_task_files(&settings, &outside_novel);
        assert!(outside_file.is_file());
        assert!(outside_blocks.is_file());

        // Valid path strictly inside download_root IS deleted.
        let inside_manga = make_task(ContentType::Manga, &inside_chapter, Vec::new(), None);
        delete_task_files(&settings, &inside_manga);
        assert!(!inside_chapter.exists());
        assert!(download_root.is_dir());
    }
}
