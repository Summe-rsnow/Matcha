//! Async HTTP image loader with bounded LRU cache, persistent disk cover cache,
//! and natural dimension detection, delegating caching and decoding helpers to [`mochi::image_cache`].

use std::path::PathBuf;
use std::sync::LazyLock;

use mochi::image_cache::{cached_image_from_bytes, ImageLruCache};
use nsh_core::element::ImageSrc;
use parking_lot::Mutex;

use crate::db::models::AppSettings;
use crate::source;

const CACHE_MAX_ENTRIES: usize = 160;
const CACHE_MAX_BYTES: usize = 128 * 1024 * 1024;

static CACHE: LazyLock<Mutex<ImageLruCache>> =
    LazyLock::new(|| Mutex::new(ImageLruCache::new(CACHE_MAX_ENTRIES, CACHE_MAX_BYTES)));

fn cover_cache_dir() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Matcha").join("cache").join("covers")
}

fn url_hash_hex(url: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in url.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn cover_cache_path(url: &str) -> PathBuf {
    cover_cache_dir().join(format!("{}.img", url_hash_hex(url)))
}

fn read_disk_cover(url: &str) -> Option<ImageSrc> {
    let path = cover_cache_path(url);
    let bytes = std::fs::read(&path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let cached = cached_image_from_bytes(&bytes);
    let src = cached.to_image_src();
    CACHE.lock().insert(url.to_owned(), cached);
    Some(src)
}

/// Fetches a remote image URL or local file path (checking memory LRU then disk cover cache first)
/// and returns an [`ImageSrc`] carrying its natural dimensions.
pub fn fetch_image_src(settings: &AppSettings, url: &str) -> Result<ImageSrc, String> {
    if url.trim().is_empty() {
        return Err("Empty image URL".to_owned());
    }
    if let Some(hit) = CACHE.lock().get(url) {
        return Ok(hit.to_image_src());
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        let local_path = std::path::Path::new(url);
        if local_path.exists() {
            let bytes = std::fs::read(local_path)
                .map_err(|e| format!("Failed to read local image: {e}"))?;
            let cached = cached_image_from_bytes(&bytes);
            let src = cached.to_image_src();
            CACHE.lock().insert(url.to_owned(), cached);
            return Ok(src);
        }
    }
    if let Some(disk_hit) = read_disk_cover(url) {
        return Ok(disk_hit);
    }
    let bytes = source::fetch_bytes(settings, url)?;
    let cached = cached_image_from_bytes(&bytes);
    let src = cached.to_image_src();
    CACHE.lock().insert(url.to_owned(), cached);
    Ok(src)
}

/// Persists a bookshelf work's cover image to disk cache (and memory LRU).
/// When `force_refresh` is false, returns the existing disk-cached image if present.
pub fn cache_cover_to_disk(
    settings: &AppSettings,
    url: &str,
    force_refresh: bool,
) -> Result<ImageSrc, String> {
    if url.trim().is_empty() {
        return Err("Empty image URL".to_owned());
    }
    if !force_refresh {
        if let Some(disk_hit) = read_disk_cover(url) {
            return Ok(disk_hit);
        }
    }
    let bytes = source::fetch_bytes(settings, url)?;
    let dir = cover_cache_dir();
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(cover_cache_path(url), &bytes);
    }
    let cached = cached_image_from_bytes(&bytes);
    let src = cached.to_image_src();
    CACHE.lock().insert(url.to_owned(), cached);
    Ok(src)
}

/// Deletes a persisted cover image from disk cache when a work is removed or its cover URL changes.
pub fn remove_cached_cover(url: &str) {
    if url.trim().is_empty() {
        return;
    }
    let _ = std::fs::remove_file(cover_cache_path(url));
}
