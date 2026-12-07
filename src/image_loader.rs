//! Async HTTP image loader with bounded LRU cache and natural dimension detection.

use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;

use base64::Engine;
use nsh_core::element::ImageSrc;
use nsh_core::geometry::{px, size};
use parking_lot::Mutex;

use crate::db::models::AppSettings;
use crate::source;

const FALLBACK_SIZE: (f32, f32) = (600.0, 900.0);
const CACHE_MAX_ENTRIES: usize = 128;
const CACHE_MAX_BYTES: usize = 96 * 1024 * 1024;

#[derive(Clone)]
struct CachedImage {
    data_url: String,
    width: f32,
    height: f32,
}

struct ImageLru {
    entries: HashMap<String, CachedImage>,
    order: VecDeque<String>,
    total_bytes: usize,
}

impl ImageLru {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
        }
    }

    fn get(&mut self, key: &str) -> Option<CachedImage> {
        let v = self.entries.get(key)?.clone();
        self.touch(key);
        Some(v)
    }

    fn insert(&mut self, key: String, value: CachedImage) {
        let len = value.data_url.len();
        if len > CACHE_MAX_BYTES {
            return;
        }
        if let Some(old) = self.entries.insert(key.clone(), value) {
            self.total_bytes = self.total_bytes.saturating_sub(old.data_url.len());
        }
        self.total_bytes += len;
        self.touch(&key);
        while self.entries.len() > CACHE_MAX_ENTRIES || self.total_bytes > CACHE_MAX_BYTES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(rm) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(rm.data_url.len());
            }
        }
    }

    fn touch(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.to_owned());
    }
}

static CACHE: LazyLock<Mutex<ImageLru>> = LazyLock::new(|| Mutex::new(ImageLru::new()));

fn mime_from_bytes(data: &[u8]) -> &'static str {
    if data.starts_with(b"\x89PNG") {
        "image/png"
    } else if data.starts_with(b"GIF8") {
        "image/gif"
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "image/webp"
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else {
        "image/webp"
    }
}

/// Fetches a remote image URL and returns an [`ImageSrc`] carrying its natural dimensions.
pub fn fetch_image_src(settings: &AppSettings, url: &str) -> Result<ImageSrc, String> {
    if url.trim().is_empty() {
        return Err("Empty image URL".to_owned());
    }
    if let Some(hit) = CACHE.lock().get(url) {
        return Ok(ImageSrc::from(hit.data_url).size(size(px(hit.width), px(hit.height))));
    }
    let bytes = source::fetch_bytes(settings, url)?;
    let (w, h) = imagesize::blob_size(&bytes)
        .map(|d| (d.width as f32, d.height as f32))
        .unwrap_or(FALLBACK_SIZE);
    let mime = mime_from_bytes(&bytes);
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let data_url = format!("data:{mime};base64,{b64}");
    CACHE.lock().insert(
        url.to_owned(),
        CachedImage {
            data_url: data_url.clone(),
            width: w,
            height: h,
        },
    );
    Ok(ImageSrc::from(data_url).size(size(px(w), px(h))))
}
