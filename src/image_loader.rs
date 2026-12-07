//! Async HTTP image loader with bounded LRU cache and natural dimension detection,
//! delegating caching and decoding helpers to [`mochi::image_cache`].

use std::sync::LazyLock;

use mochi::image_cache::{cached_image_from_bytes, ImageLruCache};
use nsh_core::element::ImageSrc;
use parking_lot::Mutex;

use crate::db::models::AppSettings;
use crate::source;

const CACHE_MAX_ENTRIES: usize = 128;
const CACHE_MAX_BYTES: usize = 96 * 1024 * 1024;

static CACHE: LazyLock<Mutex<ImageLruCache>> =
    LazyLock::new(|| Mutex::new(ImageLruCache::new(CACHE_MAX_ENTRIES, CACHE_MAX_BYTES)));

/// Fetches a remote image URL and returns an [`ImageSrc`] carrying its natural dimensions.
pub fn fetch_image_src(settings: &AppSettings, url: &str) -> Result<ImageSrc, String> {
    if url.trim().is_empty() {
        return Err("Empty image URL".to_owned());
    }
    if let Some(hit) = CACHE.lock().get(url) {
        return Ok(hit.to_image_src());
    }
    let bytes = source::fetch_bytes(settings, url)?;
    let cached = cached_image_from_bytes(&bytes);
    let src = cached.to_image_src();
    CACHE.lock().insert(url.to_owned(), cached);
    Ok(src)
}
