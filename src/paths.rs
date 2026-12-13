//! Cross-platform storage path resolution for Matcha.
//!
//! Centralizing data, cache, and download directories here ensures desktop
//! platforms (`dirs`) and future mobile targets (Android `filesDir` / `cacheDir`)
//! share a single source of truth.

use std::path::{Path, PathBuf};

/// Root application data directory (`matcha.redb` lives here).
pub fn data_dir() -> PathBuf {
    #[cfg(not(target_os = "android"))]
    {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Matcha")
    }
    #[cfg(target_os = "android")]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/data/data/com.xcmm.matcha/files"))
            .join("Matcha")
    }
}

/// Default `redb` database file for user data (bookshelf, history, downloads, settings).
pub fn default_db_path() -> PathBuf {
    data_dir().join("matcha.redb")
}

/// Root cache directory (`cache.redb`, `covers_pinned/`, `covers_lru/`, `content/`).
pub fn default_cache_root_dir() -> PathBuf {
    #[cfg(not(target_os = "android"))]
    {
        data_dir().join("cache")
    }
    #[cfg(target_os = "android")]
    {
        let app_cache = PathBuf::from("/data/data/com.xcmm.matcha/cache");
        if app_cache.is_dir() || std::fs::create_dir_all(&app_cache).is_ok() {
            app_cache.join("MatchaCache")
        } else {
            data_dir().join("cache")
        }
    }
}

/// Derives an isolated cache root beside an explicit database path (used by tests),
/// or returns [`default_cache_root_dir`] when `db_path` is `None`.
pub fn cache_root_for_db(db_path: Option<&Path>) -> PathBuf {
    match db_path {
        Some(p) => p
            .parent()
            .map(|parent| parent.join("cache"))
            .unwrap_or_else(default_cache_root_dir),
        None => default_cache_root_dir(),
    }
}

/// Legacy v1 cover cache directory (`cache/covers/`), used for one-time migration.
pub fn legacy_covers_dir(cache_root: &Path) -> PathBuf {
    cache_root.join("covers")
}

/// Pinned bookshelf cover directory (never evicted by LRU or normal cache clear).
pub fn covers_pinned_dir(cache_root: &Path) -> PathBuf {
    cache_root.join("covers_pinned")
}

/// LRU-managed cover & thumbnail disk cache directory.
pub fn covers_lru_dir(cache_root: &Path) -> PathBuf {
    cache_root.join("covers_lru")
}

/// LRU-managed online reading content disk cache directory (manga pages, novel volumes & illustrations).
pub fn content_cache_dir(cache_root: &Path) -> PathBuf {
    cache_root.join("content")
}

/// Default local download directory (Mango-compatible layout on desktop, private storage on Android).
pub fn default_download_dir() -> PathBuf {
    #[cfg(not(target_os = "android"))]
    {
        dirs::download_dir()
            .or_else(dirs::data_local_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Matcha")
    }
    #[cfg(target_os = "android")]
    {
        data_dir().join("downloads")
    }
}
