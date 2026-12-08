//! Async HTTP image loader with L1 memory LRU (`mochi::image_cache`),
//! L2 `MatchaCache` disk tiers (`covers_lru` & `content`), and permanently
//! pinned bookshelf covers (`covers_pinned/`).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use mochi::image_cache::{cached_image_from_bytes, mime_from_bytes, ImageLruCache};
use nsh_core::element::ImageSrc;
use parking_lot::Mutex;

use crate::cache;
use crate::cache::policy::{content_image_cache_key, url_hash_64_hex};
use crate::db::models::AppSettings;
use crate::paths;
use crate::source;

const CACHE_MAX_ENTRIES: usize = 160;
const CACHE_MAX_BYTES: usize = 128 * 1024 * 1024;

static CACHE: LazyLock<Mutex<ImageLruCache>> =
    LazyLock::new(|| Mutex::new(ImageLruCache::new(CACHE_MAX_ENTRIES, CACHE_MAX_BYTES)));

/// Classifies which disk cache tier an image belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheImageKind {
    /// Work cover / thumbnail (uses `covers_pinned/` first, then `cover_cache` LRU).
    Cover,
    /// Online manga page or light novel illustration (uses `content_cache` LRU).
    Content,
}

fn active_pinned_dir() -> PathBuf {
    if let Some(c) = cache::global() {
        c.pinned_covers_dir()
    } else {
        paths::covers_pinned_dir(&paths::default_cache_root_dir())
    }
}

fn pinned_cover_path(url: &str) -> PathBuf {
    active_pinned_dir().join(format!("{}.img", url_hash_64_hex(url)))
}

fn ext_from_bytes(bytes: &[u8]) -> &'static str {
    match mime_from_bytes(bytes) {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "jpg",
    }
}

/// Clears the L1 in-memory decoded image LRU cache (e.g. when user clears disk cache).
pub fn clear_memory_cache() {
    *CACHE.lock() = ImageLruCache::new(CACHE_MAX_ENTRIES, CACHE_MAX_BYTES);
}

/// Fetches raw image bytes using the unified cache hierarchy:
/// - Local file path -> read directly
/// - `Cover` -> `covers_pinned/` -> `cover_cache` -> network (writes `cover_cache`)
/// - `Content` -> `content_cache` -> network (writes `content_cache`)
///
/// Shared by both the reader/UI image loader and the offline downloader.
pub fn fetch_cached_bytes(
    settings: &AppSettings,
    url: &str,
    kind: CacheImageKind,
) -> Result<Vec<u8>, String> {
    if url.trim().is_empty() {
        return Err("Empty image URL".to_owned());
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        let local_path = Path::new(url);
        if local_path.exists() {
            return std::fs::read(local_path)
                .map_err(|e| format!("Failed to read local image: {e}"));
        }
    }

    match kind {
        CacheImageKind::Cover => {
            if let Ok(bytes) = std::fs::read(pinned_cover_path(url)) {
                if !bytes.is_empty() {
                    return Ok(bytes);
                }
            }
            if let Some(c) = cache::global() {
                if let Some(bytes) = c.get_cover(url) {
                    return Ok(bytes);
                }
            }
            let bytes = source::fetch_bytes(settings, url)?;
            if let Some(c) = cache::global() {
                c.put_cover(url, &bytes);
            }
            Ok(bytes)
        }
        CacheImageKind::Content => {
            let key = content_image_cache_key(url);
            if let Some(c) = cache::global() {
                if let Some(bytes) = c.get_content(&key) {
                    return Ok(bytes);
                }
            }
            let bytes = source::fetch_bytes(settings, url)?;
            if let Some(c) = cache::global() {
                c.put_content(&key, ext_from_bytes(&bytes), &bytes);
            }
            Ok(bytes)
        }
    }
}

/// Fetches a remote image URL or local file path with explicit cache tier classification.
pub fn fetch_image_src_with_kind(
    settings: &AppSettings,
    url: &str,
    kind: CacheImageKind,
) -> Result<ImageSrc, String> {
    if url.trim().is_empty() {
        return Err("Empty image URL".to_owned());
    }
    if let Some(hit) = CACHE.lock().get(url) {
        return Ok(hit.to_image_src());
    }
    let bytes = fetch_cached_bytes(settings, url, kind)?;
    let cached = cached_image_from_bytes(&bytes);
    let src = cached.to_image_src();
    CACHE.lock().insert(url.to_owned(), cached);
    Ok(src)
}

/// Fetches a cover/thumbnail image (L1 memory LRU -> pinned covers -> L2 cover cache -> network).
pub fn fetch_image_src(settings: &AppSettings, url: &str) -> Result<ImageSrc, String> {
    fetch_image_src_with_kind(settings, url, CacheImageKind::Cover)
}

/// Persists a bookshelf work's cover image into `covers_pinned/` (exempt from LRU eviction).
/// When `force_refresh` is false, reuses an existing pinned or LRU-cached copy if present.
pub fn cache_cover_to_disk(
    settings: &AppSettings,
    url: &str,
    force_refresh: bool,
) -> Result<ImageSrc, String> {
    if url.trim().is_empty() {
        return Err("Empty image URL".to_owned());
    }
    let pinned_path = pinned_cover_path(url);
    if !force_refresh {
        if let Ok(bytes) = std::fs::read(&pinned_path) {
            if !bytes.is_empty() {
                let cached = cached_image_from_bytes(&bytes);
                let src = cached.to_image_src();
                CACHE.lock().insert(url.to_owned(), cached);
                return Ok(src);
            }
        }
    }
    let bytes = if !force_refresh {
        if let Some(c) = cache::global() {
            match c.get_cover(url) {
                Some(hit) => hit,
                None => source::fetch_bytes(settings, url)?,
            }
        } else {
            source::fetch_bytes(settings, url)?
        }
    } else {
        source::fetch_bytes(settings, url)?
    };

    let dir = active_pinned_dir();
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(&pinned_path, &bytes);
    }
    let cached = cached_image_from_bytes(&bytes);
    let src = cached.to_image_src();
    CACHE.lock().insert(url.to_owned(), cached);
    Ok(src)
}

/// Deletes a persisted pinned bookshelf cover when a work is removed or its cover URL changes.
pub fn remove_cached_cover(url: &str) {
    if url.trim().is_empty() {
        return;
    }
    let _ = std::fs::remove_file(pinned_cover_path(url));
}

/// Rebuilds all pinned bookshelf covers in `covers_pinned/` (removes stale files, re-fetches current).
pub fn rebuild_pinned_covers(settings: &AppSettings, urls: &[String]) -> usize {
    let dir = active_pinned_dir();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut ok = 0usize;
    for url in urls {
        if !url.trim().is_empty() && cache_cover_to_disk(settings, url, true).is_ok() {
            ok += 1;
        }
    }
    ok
}
