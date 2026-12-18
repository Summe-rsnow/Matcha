//! Three-tier `redb`-backed cache engine for Matcha (inspired by `muyu-cache`).
//!
//! Manages:
//! 1. **API metadata cache** (`api_cache` table, entry-count LRU + categorized TTL + Stale-If-Error)
//! 2. **Cover/thumbnail disk cache** (`cover_cache` table + `cache/covers_lru/`, MB-based LRU)
//! 3. **Online reading content disk cache** (`content_cache` table + `cache/content/`, MB-based LRU)
//!
//! Bookshelf covers are kept in a separate `cache/covers_pinned/` directory and are
//! never evicted by LRU or cleared by normal cache wipes.
//!
//! Every `redb` value carries a fixed 24-byte header (`MTC1` + `last_access_ms` +
//! `method_fp` + `size_bytes`) so startup counting, LRU eviction, and method-level
//! invalidation scan only the header without deserializing payloads or calling `fs::metadata`.

mod codec;
mod disk;
pub mod policy;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::SyncMutex as Mutex;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};

use crate::paths;
use policy::{
    API_LIMIT_DEFAULT, API_LIMIT_MAX, API_LIMIT_MIN, CONTENT_MB_DEFAULT, CONTENT_MB_MAX,
    CONTENT_MB_MIN, COVER_MB_DEFAULT, COVER_MB_MAX, COVER_MB_MIN, CacheCategory, method_fp,
};

pub(super) const API_CACHE_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("api_cache");
pub(super) const COVER_CACHE_TABLE: TableDefinition<&str, &[u8]> =
    TableDefinition::new("cover_cache");
pub(super) const CONTENT_CACHE_TABLE: TableDefinition<&str, &[u8]> =
    TableDefinition::new("content_cache");
pub(super) const CACHE_CONFIG_TABLE: TableDefinition<&str, &str> =
    TableDefinition::new("cache_config");

const CFG_API_LIMIT: &str = "api_limit";
const CFG_COVER_MB_LIMIT: &str = "cover_mb_limit";
const CFG_CONTENT_MB_LIMIT: &str = "content_mb_limit";

/// Fixed 24-byte header: `[MTC1(4)][last_access_ms(8)][method_fp(4)][size_bytes(8)]`.
pub(super) const HEADER_MAGIC: &[u8; 4] = b"MTC1";
pub(super) const HEADER_LEN: usize = 24;

/// Throttle `last_access` touch writes to at most once every 3 minutes per entry.
pub(super) const MIN_ACCESS_INTERVAL_MS: u64 = 3 * 60 * 1000;

/// Retention window for expired API entries before startup maintenance purges them (48 hours),
/// allowing Stale-If-Error fallback during transient CopyManga mirror outages even for 12h Stable entries.
pub const STALE_RETENTION_MS: u64 = 48 * 60 * 60 * 1000;

pub(super) const BYTES_PER_MB: u64 = 1024 * 1024;

static GLOBAL_CACHE: LazyLock<Mutex<Option<Arc<MatchaCache>>>> = LazyLock::new(|| Mutex::new(None));

/// Initializes (or reuses if already open at the same root) the process-wide cache instance.
pub fn init_global(cache_root: PathBuf) -> Result<Arc<MatchaCache>, String> {
    let mut guard = GLOBAL_CACHE.lock();
    if let Some(existing) = guard.as_ref()
        && existing.cache_root() == cache_root
    {
        return Ok(Arc::clone(existing));
    }
    let instance = Arc::new(MatchaCache::open(cache_root)?);
    *guard = Some(Arc::clone(&instance));
    Ok(instance)
}

/// Returns the active global cache instance if initialized.
pub fn global() -> Option<Arc<MatchaCache>> {
    GLOBAL_CACHE.lock().clone()
}

/// Reconciles the global cache against the actual filesystem (recovering cleanly when
/// external tools such as Android system "Clear Cache" wipe `cache.redb` or cache files
/// while the process is running).
///
/// Returns `(updated_stats, externally_wiped)`.
pub fn reconcile_global() -> Option<(CacheStats, bool)> {
    let existing = { GLOBAL_CACHE.lock().clone() }?;
    let root = existing.cache_root().to_path_buf();
    let db_path = root.join("cache.redb");

    if !db_path.is_file() {
        // External cleaner deleted `cache.redb` while our FD remained open to an unlinked inode.
        // Re-open a fresh database on disk preserving user-configured limits.
        let prev_stats = existing.stats();
        drop(existing);
        let mut guard = GLOBAL_CACHE.lock();
        *guard = None;
        if let Ok(fresh) = MatchaCache::open(root) {
            fresh.set_limits(
                prev_stats.api_limit,
                prev_stats.cover_limit_mb,
                prev_stats.content_limit_mb,
            );
            let arc = Arc::new(fresh);
            let stats = arc.stats();
            *guard = Some(arc);
            return Some((stats, true));
        }
        return Some((CacheStats::default(), true));
    }

    existing.reconcile_with_disk();
    Some((existing.stats(), false))
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiCacheLookup {
    /// Entry exists and is within its TTL.
    Fresh(Vec<u8>),
    /// Entry exists but TTL has elapsed (usable for Stale-If-Error fallback).
    Stale(Vec<u8>),
    /// Entry not found.
    Miss,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheStats {
    pub api_count: u64,
    pub api_bytes: u64,
    pub api_limit: u64,
    pub cover_count: u64,
    pub cover_bytes: u64,
    pub cover_limit_mb: u64,
    pub content_count: u64,
    pub content_bytes: u64,
    pub content_limit_mb: u64,
    pub pinned_cover_count: u64,
    pub pinned_cover_bytes: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MaintenanceReport {
    pub migrated_pinned: usize,
    pub purged_expired_api: usize,
    pub removed_orphan_files: usize,
    pub removed_dead_entries: usize,
}

use codec::{
    decode_api_record, decode_header, encode_api_record, read_config_u64, saturating_sub_atomic,
    scan_dir_totals, scan_table_totals,
};

pub struct MatchaCache {
    db: Database,
    cache_root: PathBuf,
    api_count: AtomicU64,
    api_bytes: AtomicU64,
    cover_count: AtomicU64,
    cover_bytes: AtomicU64,
    content_count: AtomicU64,
    content_bytes: AtomicU64,
    api_limit: AtomicU64,
    cover_limit_mb: AtomicU64,
    content_limit_mb: AtomicU64,
    api_epoch: AtomicU64,
    cover_epoch: AtomicU64,
    content_epoch: AtomicU64,
}

impl MatchaCache {
    pub fn open(cache_root: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&cache_root)
            .map_err(|e| format!("Failed to create cache root dir: {e}"))?;
        let _ = std::fs::create_dir_all(paths::covers_pinned_dir(&cache_root));
        let _ = std::fs::create_dir_all(paths::covers_lru_dir(&cache_root));
        let _ = std::fs::create_dir_all(paths::content_cache_dir(&cache_root));

        let db_path = cache_root.join("cache.redb");
        let db = match Database::create(&db_path) {
            Ok(d) => d,
            Err(first_err) => {
                // Cache DB is rebuildable: if corrupted, recreate cleanly.
                log::warn!("cache.redb open failed ({first_err}); recreating clean cache db");
                let _ = std::fs::remove_file(&db_path);
                Database::create(&db_path)
                    .map_err(|e| format!("Failed to recreate cache.redb: {e}"))?
            }
        };

        let tx = db
            .begin_write()
            .map_err(|e| format!("Failed to begin cache init tx: {e}"))?;
        {
            let _ = tx.open_table(API_CACHE_TABLE);
            let _ = tx.open_table(COVER_CACHE_TABLE);
            let _ = tx.open_table(CONTENT_CACHE_TABLE);
            let _ = tx.open_table(CACHE_CONFIG_TABLE);
        }
        tx.commit()
            .map_err(|e| format!("Failed to commit cache init tx: {e}"))?;

        let (api_count, api_bytes) = scan_table_totals(&db, API_CACHE_TABLE);
        let (cover_count, cover_bytes) = scan_table_totals(&db, COVER_CACHE_TABLE);
        let (content_count, content_bytes) = scan_table_totals(&db, CONTENT_CACHE_TABLE);

        let api_limit = read_config_u64(
            &db,
            CFG_API_LIMIT,
            API_LIMIT_DEFAULT,
            API_LIMIT_MIN,
            API_LIMIT_MAX,
        );
        let cover_limit_mb = read_config_u64(
            &db,
            CFG_COVER_MB_LIMIT,
            COVER_MB_DEFAULT,
            COVER_MB_MIN,
            COVER_MB_MAX,
        );
        let content_limit_mb = read_config_u64(
            &db,
            CFG_CONTENT_MB_LIMIT,
            CONTENT_MB_DEFAULT,
            CONTENT_MB_MIN,
            CONTENT_MB_MAX,
        );

        Ok(Self {
            db,
            cache_root,
            api_count: AtomicU64::new(api_count),
            api_bytes: AtomicU64::new(api_bytes),
            cover_count: AtomicU64::new(cover_count),
            cover_bytes: AtomicU64::new(cover_bytes),
            content_count: AtomicU64::new(content_count),
            content_bytes: AtomicU64::new(content_bytes),
            api_limit: AtomicU64::new(api_limit),
            cover_limit_mb: AtomicU64::new(cover_limit_mb),
            content_limit_mb: AtomicU64::new(content_limit_mb),
            api_epoch: AtomicU64::new(0),
            cover_epoch: AtomicU64::new(0),
            content_epoch: AtomicU64::new(0),
        })
    }

    pub fn cache_root(&self) -> &Path {
        &self.cache_root
    }

    pub fn pinned_covers_dir(&self) -> PathBuf {
        paths::covers_pinned_dir(&self.cache_root)
    }

    pub fn stats(&self) -> CacheStats {
        let (pinned_cover_count, pinned_cover_bytes) =
            scan_dir_totals(&paths::covers_pinned_dir(&self.cache_root));
        CacheStats {
            api_count: self.api_count.load(Ordering::Relaxed),
            api_bytes: self.api_bytes.load(Ordering::Relaxed),
            api_limit: self.api_limit.load(Ordering::Relaxed),
            cover_count: self.cover_count.load(Ordering::Relaxed),
            cover_bytes: self.cover_bytes.load(Ordering::Relaxed),
            cover_limit_mb: self.cover_limit_mb.load(Ordering::Relaxed),
            content_count: self.content_count.load(Ordering::Relaxed),
            content_bytes: self.content_bytes.load(Ordering::Relaxed),
            content_limit_mb: self.content_limit_mb.load(Ordering::Relaxed),
            pinned_cover_count,
            pinned_cover_bytes,
        }
    }

    pub fn set_limits(&self, api_limit: u64, cover_limit_mb: u64, content_limit_mb: u64) {
        let api_limit = api_limit.clamp(API_LIMIT_MIN, API_LIMIT_MAX);
        let cover_limit_mb = cover_limit_mb.clamp(COVER_MB_MIN, COVER_MB_MAX);
        let content_limit_mb = content_limit_mb.clamp(CONTENT_MB_MIN, CONTENT_MB_MAX);

        self.api_limit.store(api_limit, Ordering::Relaxed);
        self.cover_limit_mb.store(cover_limit_mb, Ordering::Relaxed);
        self.content_limit_mb
            .store(content_limit_mb, Ordering::Relaxed);

        if let Ok(tx) = self.db.begin_write() {
            if let Ok(mut table) = tx.open_table(CACHE_CONFIG_TABLE) {
                let _ = table.insert(CFG_API_LIMIT, api_limit.to_string().as_str());
                let _ = table.insert(CFG_COVER_MB_LIMIT, cover_limit_mb.to_string().as_str());
                let _ = table.insert(CFG_CONTENT_MB_LIMIT, content_limit_mb.to_string().as_str());
            }
            let _ = tx.commit();
        }

        self.evict_api_to_limit(api_limit);
        self.evict_disk_table_to_bytes(
            COVER_CACHE_TABLE,
            &paths::covers_lru_dir(&self.cache_root),
            &self.cover_count,
            &self.cover_bytes,
            &self.cover_epoch,
            cover_limit_mb.saturating_mul(BYTES_PER_MB),
        );
        self.evict_disk_table_to_bytes(
            CONTENT_CACHE_TABLE,
            &paths::content_cache_dir(&self.cache_root),
            &self.content_count,
            &self.content_bytes,
            &self.content_epoch,
            content_limit_mb.saturating_mul(BYTES_PER_MB),
        );
    }

    // ── Tier 1: API Metadata Cache ───────────────────────────────────────────

    pub fn get_api(&self, key: &str) -> ApiCacheLookup {
        let now = now_ms();
        let epoch_before = self.api_epoch.load(Ordering::Acquire);
        let Ok(tx) = self.db.begin_read() else {
            return ApiCacheLookup::Miss;
        };
        let Ok(table) = tx.open_table(API_CACHE_TABLE) else {
            return ApiCacheLookup::Miss;
        };
        let Ok(Some(guard)) = table.get(key) else {
            return ApiCacheLookup::Miss;
        };
        let raw = guard.value();
        let Some((hdr, meta, payload)) = decode_api_record(raw) else {
            return ApiCacheLookup::Miss;
        };
        let payload_vec = payload.to_vec();
        let is_fresh = now <= meta.expires_ms;
        let should_touch =
            is_fresh && now.saturating_sub(hdr.last_access) >= MIN_ACCESS_INTERVAL_MS;
        drop(guard);
        drop(table);
        drop(tx);

        if should_touch {
            self.touch_record(
                API_CACHE_TABLE,
                key,
                epoch_before,
                &self.api_epoch,
                hdr.last_access,
                now,
            );
        }

        if is_fresh {
            ApiCacheLookup::Fresh(payload_vec)
        } else {
            ApiCacheLookup::Stale(payload_vec)
        }
    }

    pub fn put_api(&self, method: &str, key: &str, payload: &[u8]) {
        let limit = self.api_limit.load(Ordering::Relaxed);
        let ttl = CacheCategory::from_method(method).ttl_ms();
        if limit == 0 || ttl == 0 {
            return;
        }
        let now = now_ms();
        let record = encode_api_record(now, method, now, now.saturating_add(ttl), payload);
        self.api_epoch.fetch_add(1, Ordering::AcqRel);

        if let Ok(tx) = self.db.begin_write() {
            let mut old_size = None;
            if let Ok(mut table) = tx.open_table(API_CACHE_TABLE)
                && let Ok(Some(prev)) = table.insert(key, record.as_slice())
            {
                old_size = decode_header(prev.value()).map(|h| h.size_bytes);
            }
            if tx.commit().is_ok() {
                let new_size = payload.len() as u64;
                match old_size {
                    Some(prev_sz) => {
                        saturating_sub_atomic(&self.api_bytes, prev_sz);
                        self.api_bytes.fetch_add(new_size, Ordering::Relaxed);
                    }
                    None => {
                        self.api_count.fetch_add(1, Ordering::Relaxed);
                        self.api_bytes.fetch_add(new_size, Ordering::Relaxed);
                    }
                }
            }
        }

        if self.api_count.load(Ordering::Relaxed) > limit {
            self.evict_api_to_limit(limit);
        }
    }

    /// Invalidates all API entries whose header `method_fp` matches any listed method.
    pub fn invalidate_api_methods(&self, methods: &[&str]) -> usize {
        if methods.is_empty() {
            return 0;
        }
        let fps: HashSet<u32> = methods.iter().map(|m| method_fp(m)).collect();
        let mut to_remove: Vec<String> = Vec::new();
        if let Ok(tx) = self.db.begin_read()
            && let Ok(table) = tx.open_table(API_CACHE_TABLE)
            && let Ok(iter) = table.iter()
        {
            for item in iter.flatten() {
                if let Some(hdr) = decode_header(item.1.value())
                    && fps.contains(&hdr.method_fp)
                {
                    to_remove.push(item.0.value().to_owned());
                }
            }
        }
        if to_remove.is_empty() {
            return 0;
        }
        self.api_epoch.fetch_add(1, Ordering::AcqRel);
        let mut removed = 0usize;
        let mut freed_bytes = 0u64;
        if let Ok(tx) = self.db.begin_write() {
            if let Ok(mut table) = tx.open_table(API_CACHE_TABLE) {
                for key in &to_remove {
                    if let Ok(Some(prev)) = table.remove(key.as_str()) {
                        removed += 1;
                        if let Some(hdr) = decode_header(prev.value()) {
                            freed_bytes = freed_bytes.saturating_add(hdr.size_bytes);
                        }
                    }
                }
            }
            if tx.commit().is_ok() {
                saturating_sub_atomic(&self.api_count, removed as u64);
                saturating_sub_atomic(&self.api_bytes, freed_bytes);
            }
        }
        removed
    }

    pub fn clear_api(&self) {
        self.api_epoch.fetch_add(1, Ordering::AcqRel);
        if let Ok(tx) = self.db.begin_write() {
            let _ = tx.delete_table(API_CACHE_TABLE);
            let _ = tx.open_table(API_CACHE_TABLE);
            if tx.commit().is_ok() {
                self.api_count.store(0, Ordering::Relaxed);
                self.api_bytes.store(0, Ordering::Relaxed);
            }
        }
    }

    fn evict_api_to_limit(&self, limit: u64) {
        if limit == 0 {
            self.clear_api();
            return;
        }
        let mut entries: Vec<(u64, String)> = Vec::new();
        if let Ok(tx) = self.db.begin_read()
            && let Ok(table) = tx.open_table(API_CACHE_TABLE)
            && let Ok(iter) = table.iter()
        {
            for item in iter.flatten() {
                let ts = decode_header(item.1.value())
                    .map(|h| h.last_access)
                    .unwrap_or(0);
                entries.push((ts, item.0.value().to_owned()));
            }
        }
        if (entries.len() as u64) <= limit {
            return;
        }
        entries.sort_unstable_by_key(|(ts, _)| *ts);
        let to_evict = entries.len() - limit as usize;
        self.api_epoch.fetch_add(1, Ordering::AcqRel);
        let mut removed = 0u64;
        let mut freed_bytes = 0u64;
        if let Ok(tx) = self.db.begin_write() {
            if let Ok(mut table) = tx.open_table(API_CACHE_TABLE) {
                for (_, key) in entries.into_iter().take(to_evict) {
                    if let Ok(Some(prev)) = table.remove(key.as_str()) {
                        removed += 1;
                        if let Some(hdr) = decode_header(prev.value()) {
                            freed_bytes = freed_bytes.saturating_add(hdr.size_bytes);
                        }
                    }
                }
            }
            if tx.commit().is_ok() {
                saturating_sub_atomic(&self.api_count, removed);
                saturating_sub_atomic(&self.api_bytes, freed_bytes);
            }
        }
    }
}
