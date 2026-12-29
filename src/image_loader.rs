//! Async HTTP image loader with L1 memory LRU (`mochi::image_cache`),
//! L2 `MatchaCache` disk tiers (`covers_lru` & `content`), and permanently
//! pinned bookshelf covers (`covers_pinned/`).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use mochi::image_cache::cached_image_from_bytes;
pub use mochi::{BoundedImageCache, ImageCacheStats};
use nsh_core::element::ImageSrc;

use crate::cache;
use crate::cache::policy::{content_image_cache_key, url_hash_64_hex};
use crate::db::models::AppSettings;
use crate::paths;
use crate::source;

static CACHE: LazyLock<BoundedImageCache> = LazyLock::new(BoundedImageCache::standard);

fn is_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        || trimmed
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
}

fn has_allowed_image_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "img"
            )
        })
}

fn is_allowed_local_image_path(settings: &AppSettings, raw: &str) -> Option<PathBuf> {
    if raw.contains('\0') {
        return None;
    }
    let path = Path::new(raw);
    if !has_allowed_image_extension(path) {
        return None;
    }
    let canon_target = std::fs::canonicalize(path).ok()?;
    if !canon_target.is_file() {
        return None;
    }
    let mut allowed_roots = vec![
        crate::downloader::resolve_download_dir(settings),
        paths::default_cache_root_dir(),
    ];
    if let Some(c) = cache::global() {
        allowed_roots.push(c.cache_root().to_path_buf());
    }
    for root in allowed_roots {
        if let Ok(canon_root) = std::fs::canonicalize(&root)
            && canon_target.starts_with(&canon_root)
        {
            return Some(canon_target);
        }
    }
    None
}

fn write_bytes_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    static NONCE: AtomicU64 = AtomicU64::new(1);
    let parent = dest
        .parent()
        .ok_or_else(|| "Destination path has no parent directory".to_owned())?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let fname = dest.file_name().and_then(|s| s.to_str()).unwrap_or("cover");
    let nonce = NONCE.fetch_add(1, Ordering::Relaxed);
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

/// Clears the L1 in-memory decoded image LRU cache (e.g. when user clears disk cache).
pub fn clear_memory_cache() {
    CACHE.clear();
}

/// Trims the L1 in-memory image cache down to one-third of its current footprint on backgrounding.
pub fn trim_on_background() {
    CACHE.trim_on_background();
}

/// Returns a snapshot of current L1 image cache entries, encoded bytes, and estimated decoded RGBA bytes.
pub fn cache_stats() -> ImageCacheStats {
    CACHE.stats()
}

/// Returns the number of cached entries in the L1 image cache.
pub fn cache_len() -> usize {
    CACHE.len()
}

#[cfg(test)]
pub(crate) fn seed_test_cache_entry(key: &str, width: f32, height: f32, payload_bytes: usize) {
    let cached = mochi::image_cache::CachedImage {
        data_url: format!("data:image/png;base64,{}", "A".repeat(payload_bytes)),
        width,
        height,
    };
    CACHE.insert(key.to_owned(), cached);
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
    if !is_http_url(url) {
        let Some(safe_path) = is_allowed_local_image_path(settings, url) else {
            return Err("Blocked local image path outside allowed directories".to_owned());
        };
        return std::fs::read(safe_path).map_err(|e| format!("Failed to read local image: {e}"));
    }

    match kind {
        CacheImageKind::Cover => {
            if let Ok(bytes) = std::fs::read(pinned_cover_path(url))
                && !bytes.is_empty()
            {
                return Ok(bytes);
            }
            if let Some(c) = cache::global()
                && let Some(bytes) = c.get_cover(url)
            {
                return Ok(bytes);
            }
            let bytes = source::fetch_bytes(settings, url)?;
            if let Some(c) = cache::global() {
                c.put_cover(url, &bytes);
            }
            Ok(bytes)
        }
        CacheImageKind::Content => {
            let key = content_image_cache_key(url);
            if let Some(c) = cache::global()
                && let Some(bytes) = c.get_content(&key)
            {
                return Ok(bytes);
            }
            let bytes = source::fetch_bytes(settings, url)?;
            if let Some(c) = cache::global() {
                c.put_content(&key, crate::downloader::ext_from_bytes(&bytes), &bytes);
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
    if let Some(hit) = CACHE.get(url) {
        return Ok(hit.to_image_src());
    }
    let bytes = fetch_cached_bytes(settings, url, kind)?;
    let cached = cached_image_from_bytes(&bytes);
    let src = cached.to_image_src();
    CACHE.insert(url.to_owned(), cached);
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
    if !force_refresh
        && let Ok(bytes) = std::fs::read(&pinned_path)
        && !bytes.is_empty()
    {
        let cached = cached_image_from_bytes(&bytes);
        let src = cached.to_image_src();
        CACHE.insert(url.to_owned(), cached);
        return Ok(src);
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
        let _ = write_bytes_atomic(&pinned_path, &bytes);
    }
    let cached = cached_image_from_bytes(&bytes);
    let src = cached.to_image_src();
    CACHE.insert(url.to_owned(), cached);
    Ok(src)
}

/// Deletes a persisted pinned bookshelf cover when a work is removed or its cover URL changes.
pub fn remove_cached_cover(url: &str) {
    if url.trim().is_empty() {
        return;
    }
    let _ = std::fs::remove_file(pinned_cover_path(url));
}

/// Rebuilds all pinned bookshelf covers in `covers_pinned/` non-destructively:
/// existing pinned files are replaced atomically only on fetch success (offline/failed URLs keep
/// their previous copy), and stale files not belonging to `urls` are pruned only afterwards.
pub fn rebuild_pinned_covers(settings: &AppSettings, urls: &[String]) -> usize {
    let dir = active_pinned_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut keep_files = std::collections::HashSet::with_capacity(urls.len());
    let mut ok = 0usize;
    let mut any_failed = false;
    for url in urls {
        if url.trim().is_empty() {
            continue;
        }
        keep_files.insert(format!("{}.img", url_hash_64_hex(url)));
        if cache_cover_to_disk(settings, url, true).is_ok() {
            ok += 1;
        } else {
            any_failed = true;
        }
    }
    if !any_failed && let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                let fname = entry.file_name().to_string_lossy().into_owned();
                if !fname.starts_with('.') && !keep_files.contains(&fname) {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_lru_decoded_budget_and_background_trim() {
        clear_memory_cache();
        for idx in 0..6 {
            seed_test_cache_entry(
                &format!("https://example.test/page-{idx}.png"),
                100.0,
                200.0,
                64,
            );
        }
        let before = cache_stats();
        assert_eq!(before.entries, 6);
        assert_eq!(before.estimated_decoded_bytes, 6 * 100 * 200 * 4);
        trim_on_background();
        let after = cache_stats();
        assert_eq!(after.entries, 2);
        assert!(after.estimated_decoded_bytes <= 2 * 100 * 200 * 4);
        clear_memory_cache();
    }

    #[test]
    fn fetch_cached_bytes_blocks_arbitrary_local_paths() {
        let dl_tmp = tempfile::tempdir().unwrap();
        let outside_tmp = tempfile::tempdir().unwrap();
        let secret = outside_tmp.path().join("secret.jpg");
        std::fs::write(&secret, b"nope").unwrap();
        let db_file = dl_tmp.path().join("matcha.redb");
        std::fs::write(&db_file, b"db").unwrap();
        let allowed_img = dl_tmp.path().join("001.jpg");
        std::fs::write(&allowed_img, b"ok-img").unwrap();

        let settings = AppSettings {
            download_dir: dl_tmp.path().to_string_lossy().into_owned(),
            ..Default::default()
        };
        assert!(
            fetch_cached_bytes(
                &settings,
                &secret.to_string_lossy(),
                CacheImageKind::Content
            )
            .is_err()
        );
        assert!(
            fetch_cached_bytes(
                &settings,
                &db_file.to_string_lossy(),
                CacheImageKind::Content
            )
            .is_err()
        );
        assert!(
            fetch_cached_bytes(&settings, "file:///etc/passwd", CacheImageKind::Cover).is_err()
        );
        assert_eq!(
            fetch_cached_bytes(
                &settings,
                &allowed_img.to_string_lossy(),
                CacheImageKind::Content
            )
            .unwrap(),
            b"ok-img"
        );
    }

    #[test]
    fn rebuild_pinned_covers_preserves_existing_file_on_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let _ = crate::cache::init_global(tmp.path().to_path_buf());
        let url = "https://127.0.0.1/blocked-cover.jpg";
        let pinned = pinned_cover_path(url);
        std::fs::create_dir_all(pinned.parent().unwrap()).unwrap();
        std::fs::write(&pinned, b"cached-cover").unwrap();

        let settings = AppSettings::default();
        let ok = rebuild_pinned_covers(&settings, &[url.to_owned()]);
        assert_eq!(ok, 0);
        assert_eq!(std::fs::read(&pinned).unwrap(), b"cached-cover");
    }
}
