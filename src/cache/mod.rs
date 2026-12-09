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

pub mod policy;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};

use crate::paths;
use policy::{
    method_fp, url_hash_64_hex, CacheCategory, API_LIMIT_DEFAULT, API_LIMIT_MAX, API_LIMIT_MIN,
    CONTENT_MB_DEFAULT, CONTENT_MB_MAX, CONTENT_MB_MIN, COVER_MB_DEFAULT, COVER_MB_MAX,
    COVER_MB_MIN,
};

const API_CACHE_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("api_cache");
const COVER_CACHE_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("cover_cache");
const CONTENT_CACHE_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("content_cache");
const CACHE_CONFIG_TABLE: TableDefinition<&str, &str> = TableDefinition::new("cache_config");

const CFG_API_LIMIT: &str = "api_limit";
const CFG_COVER_MB_LIMIT: &str = "cover_mb_limit";
const CFG_CONTENT_MB_LIMIT: &str = "content_mb_limit";

/// Fixed 24-byte header: `[MTC1(4)][last_access_ms(8)][method_fp(4)][size_bytes(8)]`.
const HEADER_MAGIC: &[u8; 4] = b"MTC1";
const HEADER_LEN: usize = 24;

/// Throttle `last_access` touch writes to at most once every 3 minutes per entry.
const MIN_ACCESS_INTERVAL_MS: u64 = 3 * 60 * 1000;

/// Retention window for expired API entries before startup maintenance purges them (48 hours),
/// allowing Stale-If-Error fallback during transient CopyManga mirror outages even for 12h Stable entries.
pub const STALE_RETENTION_MS: u64 = 48 * 60 * 60 * 1000;

const BYTES_PER_MB: u64 = 1024 * 1024;

static GLOBAL_CACHE: LazyLock<Mutex<Option<Arc<MatchaCache>>>> = LazyLock::new(|| Mutex::new(None));

/// Initializes (or reuses if already open at the same root) the process-wide cache instance.
pub fn init_global(cache_root: PathBuf) -> Result<Arc<MatchaCache>, String> {
    let mut guard = GLOBAL_CACHE.lock();
    if let Some(existing) = guard.as_ref() {
        if existing.cache_root() == cache_root {
            return Ok(Arc::clone(existing));
        }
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

#[derive(Serialize, Deserialize)]
struct ApiEntryMeta {
    method: String,
    created_ms: u64,
    expires_ms: u64,
}

#[derive(Serialize, Deserialize)]
struct DiskEntryMeta {
    file_name: String,
    created_ms: u64,
}

#[derive(Debug, Clone, Copy)]
struct EntryHeader {
    last_access: u64,
    method_fp: u32,
    size_bytes: u64,
}

fn encode_header(last_access: u64, method_fp: u32, size_bytes: u64) -> [u8; HEADER_LEN] {
    let mut buf = [0u8; HEADER_LEN];
    buf[0..4].copy_from_slice(HEADER_MAGIC);
    buf[4..12].copy_from_slice(&last_access.to_le_bytes());
    buf[12..16].copy_from_slice(&method_fp.to_le_bytes());
    buf[16..24].copy_from_slice(&size_bytes.to_le_bytes());
    buf
}

fn decode_header(bytes: &[u8]) -> Option<EntryHeader> {
    if bytes.len() < HEADER_LEN || &bytes[0..4] != HEADER_MAGIC {
        return None;
    }
    let last_access = u64::from_le_bytes(bytes[4..12].try_into().ok()?);
    let method_fp = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
    let size_bytes = u64::from_le_bytes(bytes[16..24].try_into().ok()?);
    Some(EntryHeader {
        last_access,
        method_fp,
        size_bytes,
    })
}

fn encode_api_record(
    last_access: u64,
    method: &str,
    created_ms: u64,
    expires_ms: u64,
    payload: &[u8],
) -> Vec<u8> {
    let meta = ApiEntryMeta {
        method: method.to_owned(),
        created_ms,
        expires_ms,
    };
    let meta_bytes = serde_json::to_vec(&meta).unwrap_or_default();
    let header = encode_header(last_access, method_fp(method), payload.len() as u64);
    let mut out = Vec::with_capacity(HEADER_LEN + 4 + meta_bytes.len() + payload.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&(meta_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&meta_bytes);
    out.extend_from_slice(payload);
    out
}

fn decode_api_record(bytes: &[u8]) -> Option<(EntryHeader, ApiEntryMeta, &[u8])> {
    let hdr = decode_header(bytes)?;
    if bytes.len() < HEADER_LEN + 4 {
        return None;
    }
    let meta_len = u32::from_le_bytes(bytes[HEADER_LEN..HEADER_LEN + 4].try_into().ok()?) as usize;
    let meta_start = HEADER_LEN + 4;
    let meta_end = meta_start.checked_add(meta_len)?;
    if meta_end > bytes.len() {
        return None;
    }
    let meta: ApiEntryMeta = serde_json::from_slice(&bytes[meta_start..meta_end]).ok()?;
    Some((hdr, meta, &bytes[meta_end..]))
}

fn encode_disk_record(last_access: u64, size_bytes: u64, meta: &DiskEntryMeta) -> Vec<u8> {
    let meta_bytes = serde_json::to_vec(meta).unwrap_or_default();
    let header = encode_header(last_access, 0, size_bytes);
    let mut out = Vec::with_capacity(HEADER_LEN + meta_bytes.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&meta_bytes);
    out
}

fn decode_disk_record(bytes: &[u8]) -> Option<(EntryHeader, DiskEntryMeta)> {
    let hdr = decode_header(bytes)?;
    let meta: DiskEntryMeta = serde_json::from_slice(&bytes[HEADER_LEN..]).ok()?;
    Some((hdr, meta))
}

fn patch_header_last_access(raw: &[u8], new_access: u64) -> Option<Vec<u8>> {
    if raw.len() < HEADER_LEN || &raw[0..4] != HEADER_MAGIC {
        return None;
    }
    let mut next = raw.to_vec();
    next[4..12].copy_from_slice(&new_access.to_le_bytes());
    Some(next)
}

fn saturating_sub_atomic(atom: &AtomicU64, delta: u64) {
    let _ = atom.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
        Some(cur.saturating_sub(delta))
    });
}

fn scan_table_totals(db: &Database, table_def: TableDefinition<&str, &[u8]>) -> (u64, u64) {
    let Ok(tx) = db.begin_read() else {
        return (0, 0);
    };
    let Ok(table) = tx.open_table(table_def) else {
        return (0, 0);
    };
    let Ok(iter) = table.iter() else {
        return (0, 0);
    };
    let mut count = 0u64;
    let mut bytes = 0u64;
    for item in iter.flatten() {
        count += 1;
        if let Some(hdr) = decode_header(item.1.value()) {
            bytes = bytes.saturating_add(hdr.size_bytes);
        }
    }
    (count, bytes)
}

fn scan_dir_totals(dir: &Path) -> (u64, u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut count = 0u64;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                count += 1;
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    (count, bytes)
}

fn read_config_u64(db: &Database, key: &str, default: u64, min: u64, max: u64) -> u64 {
    let Ok(tx) = db.begin_read() else {
        return default;
    };
    let Ok(table) = tx.open_table(CACHE_CONFIG_TABLE) else {
        return default;
    };
    table
        .get(key)
        .ok()
        .flatten()
        .and_then(|v| v.value().parse::<u64>().ok())
        .map(|v| v.clamp(min, max))
        .unwrap_or(default)
}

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

        let api_limit =
            read_config_u64(&db, CFG_API_LIMIT, API_LIMIT_DEFAULT, API_LIMIT_MIN, API_LIMIT_MAX);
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
        self.content_limit_mb.store(content_limit_mb, Ordering::Relaxed);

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
        let should_touch = is_fresh && now.saturating_sub(hdr.last_access) >= MIN_ACCESS_INTERVAL_MS;
        drop(guard);
        drop(table);
        drop(tx);

        if should_touch {
            self.touch_record(API_CACHE_TABLE, key, epoch_before, &self.api_epoch, hdr.last_access, now);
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
            if let Ok(mut table) = tx.open_table(API_CACHE_TABLE) {
                if let Ok(Some(prev)) = table.insert(key, record.as_slice()) {
                    old_size = decode_header(prev.value()).map(|h| h.size_bytes);
                }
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
        if let Ok(tx) = self.db.begin_read() {
            if let Ok(table) = tx.open_table(API_CACHE_TABLE) {
                if let Ok(iter) = table.iter() {
                    for item in iter.flatten() {
                        if let Some(hdr) = decode_header(item.1.value()) {
                            if fps.contains(&hdr.method_fp) {
                                to_remove.push(item.0.value().to_owned());
                            }
                        }
                    }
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
        if let Ok(tx) = self.db.begin_read() {
            if let Ok(table) = tx.open_table(API_CACHE_TABLE) {
                if let Ok(iter) = table.iter() {
                    for item in iter.flatten() {
                        let ts = decode_header(item.1.value())
                            .map(|h| h.last_access)
                            .unwrap_or(0);
                        entries.push((ts, item.0.value().to_owned()));
                    }
                }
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

    // ── Tier 2: Cover / Thumbnail Disk Cache ─────────────────────────────────

    pub fn get_cover(&self, url: &str) -> Option<Vec<u8>> {
        let key = url_hash_64_hex(url);
        self.get_disk_entry(
            COVER_CACHE_TABLE,
            &paths::covers_lru_dir(&self.cache_root),
            &key,
            &self.cover_count,
            &self.cover_bytes,
            &self.cover_epoch,
        )
    }

    pub fn put_cover(&self, url: &str, bytes: &[u8]) {
        let limit_bytes = self
            .cover_limit_mb
            .load(Ordering::Relaxed)
            .saturating_mul(BYTES_PER_MB);
        if limit_bytes == 0 || bytes.is_empty() {
            return;
        }
        let key = url_hash_64_hex(url);
        let file_name = format!("{key}.img");
        self.put_disk_entry(
            COVER_CACHE_TABLE,
            &paths::covers_lru_dir(&self.cache_root),
            &key,
            &file_name,
            bytes,
            &self.cover_count,
            &self.cover_bytes,
            &self.cover_epoch,
            limit_bytes,
        );
    }

    pub fn clear_covers(&self) {
        self.clear_disk_tier(
            COVER_CACHE_TABLE,
            &paths::covers_lru_dir(&self.cache_root),
            &self.cover_count,
            &self.cover_bytes,
            &self.cover_epoch,
        );
    }

    // ── Tier 3: Online Reading Content Disk Cache ────────────────────────────

    pub fn get_content(&self, key: &str) -> Option<Vec<u8>> {
        self.get_disk_entry(
            CONTENT_CACHE_TABLE,
            &paths::content_cache_dir(&self.cache_root),
            key,
            &self.content_count,
            &self.content_bytes,
            &self.content_epoch,
        )
    }

    pub fn put_content(&self, key: &str, ext: &str, bytes: &[u8]) {
        let limit_bytes = self
            .content_limit_mb
            .load(Ordering::Relaxed)
            .saturating_mul(BYTES_PER_MB);
        if limit_bytes == 0 || bytes.is_empty() {
            return;
        }
        let safe_ext = if ext.chars().all(|c| c.is_ascii_alphanumeric()) && !ext.is_empty() {
            ext
        } else {
            "bin"
        };
        let file_name = format!("{}.{safe_ext}", policy::hash_128_hex(key));
        self.put_disk_entry(
            CONTENT_CACHE_TABLE,
            &paths::content_cache_dir(&self.cache_root),
            key,
            &file_name,
            bytes,
            &self.content_count,
            &self.content_bytes,
            &self.content_epoch,
            limit_bytes,
        );
    }

    pub fn clear_content(&self) {
        self.clear_disk_tier(
            CONTENT_CACHE_TABLE,
            &paths::content_cache_dir(&self.cache_root),
            &self.content_count,
            &self.content_bytes,
            &self.content_epoch,
        );
    }

    /// Clears all three LRU cache tiers while preserving `covers_pinned/`.
    pub fn clear_all(&self) {
        self.clear_api();
        self.clear_covers();
        self.clear_content();
    }

    /// Reconciles disk-backed cache tables and in-memory atomic counters against the actual
    /// files on disk (used when refreshing cache stats after external cleanup).
    pub fn reconcile_with_disk(&self) -> (usize, usize) {
        let _ = std::fs::create_dir_all(paths::covers_pinned_dir(&self.cache_root));
        let _ = std::fs::create_dir_all(paths::covers_lru_dir(&self.cache_root));
        let _ = std::fs::create_dir_all(paths::content_cache_dir(&self.cache_root));

        let (dead_c, orphan_c) = self.reconcile_disk_tier(
            COVER_CACHE_TABLE,
            &paths::covers_lru_dir(&self.cache_root),
            &self.cover_epoch,
        );
        let (dead_r, orphan_r) = self.reconcile_disk_tier(
            CONTENT_CACHE_TABLE,
            &paths::content_cache_dir(&self.cache_root),
            &self.content_epoch,
        );

        let (ac, ab) = scan_table_totals(&self.db, API_CACHE_TABLE);
        self.api_count.store(ac, Ordering::Relaxed);
        self.api_bytes.store(ab, Ordering::Relaxed);
        let (cc, cb) = scan_table_totals(&self.db, COVER_CACHE_TABLE);
        self.cover_count.store(cc, Ordering::Relaxed);
        self.cover_bytes.store(cb, Ordering::Relaxed);
        let (rc, rb) = scan_table_totals(&self.db, CONTENT_CACHE_TABLE);
        self.content_count.store(rc, Ordering::Relaxed);
        self.content_bytes.store(rb, Ordering::Relaxed);

        (dead_c + dead_r, orphan_c + orphan_r)
    }

    // ── Shared Disk-Backed Tier Internals ────────────────────────────────────

    fn get_disk_entry(
        &self,
        table_def: TableDefinition<&str, &[u8]>,
        dir: &Path,
        key: &str,
        count_atom: &AtomicU64,
        bytes_atom: &AtomicU64,
        epoch_atom: &AtomicU64,
    ) -> Option<Vec<u8>> {
        let now = now_ms();
        let epoch_before = epoch_atom.load(Ordering::Acquire);
        let tx = self.db.begin_read().ok()?;
        let table = tx.open_table(table_def).ok()?;
        let guard = table.get(key).ok()??;
        let (hdr, meta) = decode_disk_record(guard.value())?;
        drop(guard);
        drop(table);
        drop(tx);

        let path = dir.join(&meta.file_name);
        match std::fs::read(&path) {
            Ok(data) if !data.is_empty() => {
                if now.saturating_sub(hdr.last_access) >= MIN_ACCESS_INTERVAL_MS {
                    self.touch_record(table_def, key, epoch_before, epoch_atom, hdr.last_access, now);
                }
                Some(data)
            }
            _ => {
                // Dead link: disk file missing or empty; remove stale index entry.
                self.remove_dead_disk_key(table_def, key, epoch_before, epoch_atom, count_atom, bytes_atom);
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn put_disk_entry(
        &self,
        table_def: TableDefinition<&str, &[u8]>,
        dir: &Path,
        key: &str,
        file_name: &str,
        bytes: &[u8],
        count_atom: &AtomicU64,
        bytes_atom: &AtomicU64,
        epoch_atom: &AtomicU64,
        limit_bytes: u64,
    ) {
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let target_path = dir.join(file_name);
        // Atomic-ish write via unique temp sibling to avoid concurrent clobbering or half-written files.
        static TMP_NONCE: AtomicU64 = AtomicU64::new(1);
        let nonce = TMP_NONCE.fetch_add(1, Ordering::Relaxed);
        let tmp_path = dir.join(format!(".{file_name}.{}.{nonce}.tmp", std::process::id()));
        if std::fs::write(&tmp_path, bytes).is_err() {
            return;
        }
        if std::fs::rename(&tmp_path, &target_path).is_err() {
            let _ = std::fs::remove_file(&tmp_path);
            if std::fs::write(&target_path, bytes).is_err() {
                return;
            }
        }

        let now = now_ms();
        let size_bytes = bytes.len() as u64;
        let meta = DiskEntryMeta {
            file_name: file_name.to_owned(),
            created_ms: now,
        };
        let record = encode_disk_record(now, size_bytes, &meta);
        epoch_atom.fetch_add(1, Ordering::AcqRel);

        if let Ok(tx) = self.db.begin_write() {
            let mut old_info: Option<(u64, String)> = None;
            if let Ok(mut table) = tx.open_table(table_def) {
                if let Ok(Some(prev)) = table.insert(key, record.as_slice()) {
                    if let Some((prev_hdr, prev_meta)) = decode_disk_record(prev.value()) {
                        old_info = Some((prev_hdr.size_bytes, prev_meta.file_name));
                    }
                }
            }
            if tx.commit().is_ok() {
                match old_info {
                    Some((prev_sz, prev_file)) => {
                        if prev_file != file_name {
                            let _ = std::fs::remove_file(dir.join(prev_file));
                        }
                        saturating_sub_atomic(bytes_atom, prev_sz);
                        bytes_atom.fetch_add(size_bytes, Ordering::Relaxed);
                    }
                    None => {
                        count_atom.fetch_add(1, Ordering::Relaxed);
                        bytes_atom.fetch_add(size_bytes, Ordering::Relaxed);
                    }
                }
            }
        }

        if bytes_atom.load(Ordering::Relaxed) > limit_bytes {
            self.evict_disk_table_to_bytes(
                table_def,
                dir,
                count_atom,
                bytes_atom,
                epoch_atom,
                limit_bytes,
            );
        }
    }

    fn clear_disk_tier(
        &self,
        table_def: TableDefinition<&str, &[u8]>,
        dir: &Path,
        count_atom: &AtomicU64,
        bytes_atom: &AtomicU64,
        epoch_atom: &AtomicU64,
    ) {
        epoch_atom.fetch_add(1, Ordering::AcqRel);
        if let Ok(tx) = self.db.begin_write() {
            let _ = tx.delete_table(table_def);
            let _ = tx.open_table(table_def);
            let _ = tx.commit();
        }
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::create_dir_all(dir);
        count_atom.store(0, Ordering::Relaxed);
        bytes_atom.store(0, Ordering::Relaxed);
    }

    fn evict_disk_table_to_bytes(
        &self,
        table_def: TableDefinition<&str, &[u8]>,
        dir: &Path,
        count_atom: &AtomicU64,
        bytes_atom: &AtomicU64,
        epoch_atom: &AtomicU64,
        limit_bytes: u64,
    ) {
        if limit_bytes == 0 {
            self.clear_disk_tier(table_def, dir, count_atom, bytes_atom, epoch_atom);
            return;
        }
        let mut entries: Vec<(u64, u64, String)> = Vec::new();
        let mut total_bytes = 0u64;
        if let Ok(tx) = self.db.begin_read() {
            if let Ok(table) = tx.open_table(table_def) {
                if let Ok(iter) = table.iter() {
                    for item in iter.flatten() {
                        let (ts, sz) = decode_header(item.1.value())
                            .map(|h| (h.last_access, h.size_bytes))
                            .unwrap_or((0, 0));
                        total_bytes = total_bytes.saturating_add(sz);
                        entries.push((ts, sz, item.0.value().to_owned()));
                    }
                }
            }
        }
        if total_bytes <= limit_bytes {
            return;
        }
        entries.sort_unstable_by_key(|(ts, _, _)| *ts);

        let mut victim_keys = Vec::new();
        let mut remaining = total_bytes;
        for (_, sz, key) in entries {
            if remaining <= limit_bytes {
                break;
            }
            remaining = remaining.saturating_sub(sz);
            victim_keys.push(key);
        }
        if victim_keys.is_empty() {
            return;
        }

        epoch_atom.fetch_add(1, Ordering::AcqRel);
        let mut removed_count = 0u64;
        let mut removed_bytes = 0u64;
        let mut files_to_delete = Vec::with_capacity(victim_keys.len());

        if let Ok(tx) = self.db.begin_write() {
            if let Ok(mut table) = tx.open_table(table_def) {
                for key in &victim_keys {
                    if let Ok(Some(prev)) = table.remove(key.as_str()) {
                        removed_count += 1;
                        if let Some((hdr, meta)) = decode_disk_record(prev.value()) {
                            removed_bytes = removed_bytes.saturating_add(hdr.size_bytes);
                            files_to_delete.push(meta.file_name);
                        }
                    }
                }
            }
            if tx.commit().is_ok() {
                saturating_sub_atomic(count_atom, removed_count);
                saturating_sub_atomic(bytes_atom, removed_bytes);
                for fname in files_to_delete {
                    let _ = std::fs::remove_file(dir.join(fname));
                }
            }
        }
    }

    fn touch_record(
        &self,
        table_def: TableDefinition<&str, &[u8]>,
        key: &str,
        expected_epoch: u64,
        epoch_atom: &AtomicU64,
        expected_last_access: u64,
        new_access: u64,
    ) {
        if epoch_atom.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        let Ok(tx) = self.db.begin_write() else {
            return;
        };
        if epoch_atom.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        let updated = if let Ok(mut table) = tx.open_table(table_def) {
            let current = table
                .get(key)
                .ok()
                .flatten()
                .map(|g| g.value().to_vec());
            match current {
                Some(raw)
                    if decode_header(&raw)
                        .is_some_and(|h| h.last_access == expected_last_access) =>
                {
                    if let Some(patched) = patch_header_last_access(&raw, new_access) {
                        table.insert(key, patched.as_slice()).is_ok()
                    } else {
                        false
                    }
                }
                _ => false,
            }
        } else {
            false
        };
        if updated {
            let _ = tx.commit();
        }
    }

    fn remove_dead_disk_key(
        &self,
        table_def: TableDefinition<&str, &[u8]>,
        key: &str,
        expected_epoch: u64,
        epoch_atom: &AtomicU64,
        count_atom: &AtomicU64,
        bytes_atom: &AtomicU64,
    ) {
        if epoch_atom.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        if let Ok(tx) = self.db.begin_write() {
            let mut removed_sz = None;
            if let Ok(mut table) = tx.open_table(table_def) {
                if let Ok(Some(prev)) = table.remove(key) {
                    removed_sz = Some(decode_header(prev.value()).map(|h| h.size_bytes).unwrap_or(0));
                }
            }
            if let Some(sz) = removed_sz {
                if tx.commit().is_ok() {
                    saturating_sub_atomic(count_atom, 1);
                    saturating_sub_atomic(bytes_atom, sz);
                }
            }
        }
    }

    // ── Startup Maintenance & Legacy Migration ───────────────────────────────

    /// Runs background self-check:
    /// 1. Migrates any legacy `cache/covers/*.img` belonging to bookshelf works into `covers_pinned/`.
    /// 2. Purges ancient expired API entries (older than `STALE_RETENTION_MS` past TTL).
    /// 3. Removes dead-link index entries whose disk files are missing.
    /// 4. Removes unindexed orphan files in `covers_lru/` and `content/`.
    /// 5. Reconciles in-memory `AtomicU64` counters with actual table contents.
    pub fn run_startup_maintenance(&self, bookshelf_cover_urls: &[String]) -> MaintenanceReport {
        let mut report = MaintenanceReport::default();

        // 1. One-time legacy cover migration
        let legacy_dir = paths::legacy_covers_dir(&self.cache_root);
        let pinned_dir = paths::covers_pinned_dir(&self.cache_root);
        if legacy_dir.exists() {
            let _ = std::fs::create_dir_all(&pinned_dir);
            let pinned_hashes: HashSet<String> = bookshelf_cover_urls
                .iter()
                .filter(|u| !u.trim().is_empty())
                .map(|u| format!("{}.img", url_hash_64_hex(u)))
                .collect();
            if let Ok(entries) = std::fs::read_dir(&legacy_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if !p.is_file() {
                        continue;
                    }
                    let fname = entry.file_name().to_string_lossy().into_owned();
                    if pinned_hashes.contains(&fname) {
                        let dest = pinned_dir.join(&fname);
                        if !dest.exists() && std::fs::rename(&p, &dest).is_ok() {
                            report.migrated_pinned += 1;
                        }
                    } else {
                        let _ = std::fs::remove_file(&p);
                        report.removed_orphan_files += 1;
                    }
                }
            }
            let _ = std::fs::remove_dir(&legacy_dir);
        }

        // 2. Purge ancient expired API entries (keep recent expired ones for Stale-If-Error)
        let now = now_ms();
        let mut expired_api_keys = Vec::new();
        if let Ok(tx) = self.db.begin_read() {
            if let Ok(table) = tx.open_table(API_CACHE_TABLE) {
                if let Ok(iter) = table.iter() {
                    for item in iter.flatten() {
                        match decode_api_record(item.1.value()) {
                            Some((_, meta, _))
                                if now > meta.expires_ms.saturating_add(STALE_RETENTION_MS) =>
                            {
                                expired_api_keys.push(item.0.value().to_owned());
                            }
                            None => expired_api_keys.push(item.0.value().to_owned()),
                            _ => {}
                        }
                    }
                }
            }
        }
        if !expired_api_keys.is_empty() {
            self.api_epoch.fetch_add(1, Ordering::AcqRel);
            if let Ok(tx) = self.db.begin_write() {
                if let Ok(mut table) = tx.open_table(API_CACHE_TABLE) {
                    for key in &expired_api_keys {
                        if table.remove(key.as_str()).ok().flatten().is_some() {
                            report.purged_expired_api += 1;
                        }
                    }
                }
                let _ = tx.commit();
            }
        }

        // 3 & 4. Reconcile covers_lru and content tiers
        let (dead_c, orphan_c) = self.reconcile_disk_tier(
            COVER_CACHE_TABLE,
            &paths::covers_lru_dir(&self.cache_root),
            &self.cover_epoch,
        );
        let (dead_r, orphan_r) = self.reconcile_disk_tier(
            CONTENT_CACHE_TABLE,
            &paths::content_cache_dir(&self.cache_root),
            &self.content_epoch,
        );
        report.removed_dead_entries += dead_c + dead_r;
        report.removed_orphan_files += orphan_c + orphan_r;

        // 5. Reconcile atomics
        let (ac, ab) = scan_table_totals(&self.db, API_CACHE_TABLE);
        self.api_count.store(ac, Ordering::Relaxed);
        self.api_bytes.store(ab, Ordering::Relaxed);
        let (cc, cb) = scan_table_totals(&self.db, COVER_CACHE_TABLE);
        self.cover_count.store(cc, Ordering::Relaxed);
        self.cover_bytes.store(cb, Ordering::Relaxed);
        let (rc, rb) = scan_table_totals(&self.db, CONTENT_CACHE_TABLE);
        self.content_count.store(rc, Ordering::Relaxed);
        self.content_bytes.store(rb, Ordering::Relaxed);

        report
    }

    fn reconcile_disk_tier(
        &self,
        table_def: TableDefinition<&str, &[u8]>,
        dir: &Path,
        epoch_atom: &AtomicU64,
    ) -> (usize, usize) {
        let start_epoch = epoch_atom.load(Ordering::Acquire);
        let mut live_files: HashSet<String> = HashSet::new();
        let mut dead_keys: Vec<String> = Vec::new();
        if let Ok(tx) = self.db.begin_read()
            && let Ok(table) = tx.open_table(table_def)
            && let Ok(iter) = table.iter()
        {
            for item in iter.flatten() {
                match decode_disk_record(item.1.value()) {
                    Some((_, meta)) => {
                        if dir.join(&meta.file_name).is_file() {
                            live_files.insert(meta.file_name);
                        } else {
                            dead_keys.push(item.0.value().to_owned());
                        }
                    }
                    None => dead_keys.push(item.0.value().to_owned()),
                }
            }
        }

        let mut removed_dead = 0usize;
        if !dead_keys.is_empty() && epoch_atom.load(Ordering::Acquire) == start_epoch {
            epoch_atom.fetch_add(1, Ordering::AcqRel);
            if let Ok(tx) = self.db.begin_write() {
                if let Ok(mut table) = tx.open_table(table_def) {
                    for key in &dead_keys {
                        if table.remove(key.as_str()).ok().flatten().is_some() {
                            removed_dead += 1;
                        }
                    }
                }
                let _ = tx.commit();
            }
        }

        let post_dead_epoch = epoch_atom.load(Ordering::Acquire);
        let mut removed_orphans = 0usize;
        if let Ok(entries) = std::fs::read_dir(dir) {
            let now_sys = std::time::SystemTime::now();
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().into_owned();
                // Skip in-flight temp files and recently written files to avoid racing concurrent puts.
                if fname.starts_with('.') {
                    continue;
                }
                if live_files.contains(&fname) {
                    continue;
                }
                let is_recent = path
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|mt| now_sys.duration_since(mt).ok())
                    .is_some_and(|age| age < std::time::Duration::from_secs(60));
                if is_recent && epoch_atom.load(Ordering::Acquire) != post_dead_epoch {
                    continue;
                }
                if std::fs::remove_file(&path).is_ok() {
                    removed_orphans += 1;
                }
            }
        }

        (removed_dead, removed_orphans)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn api_put_get_overwrite_and_method_invalidation() {
        let tmp = tempdir().unwrap();
        let cache = MatchaCache::open(tmp.path().to_path_buf()).unwrap();

        let k1 = policy::api_cache_key("home", &[("ct", "manga"), ("t2s", "1")]);
        let k2 = policy::api_cache_key("work_detail", &[("pw", "onepiece"), ("t2s", "1")]);
        cache.put_api("home", &k1, b"{\"a\":1}");
        cache.put_api("work_detail", &k2, b"{\"b\":22}");

        assert_eq!(cache.get_api(&k1), ApiCacheLookup::Fresh(b"{\"a\":1}".to_vec()));
        assert_eq!(cache.stats().api_count, 2);

        // Overwrite must not inflate count
        cache.put_api("home", &k1, b"{\"a\":1234}");
        assert_eq!(cache.stats().api_count, 2);
        assert_eq!(cache.get_api(&k1), ApiCacheLookup::Fresh(b"{\"a\":1234}".to_vec()));

        // Header-only method invalidation removes only "home"
        let removed = cache.invalidate_api_methods(&["home"]);
        assert_eq!(removed, 1);
        assert_eq!(cache.get_api(&k1), ApiCacheLookup::Miss);
        assert_eq!(cache.get_api(&k2), ApiCacheLookup::Fresh(b"{\"b\":22}".to_vec()));
        assert_eq!(cache.stats().api_count, 1);
    }

    #[test]
    fn api_stale_fallback_when_ttl_elapsed() {
        let tmp = tempdir().unwrap();
        let cache = MatchaCache::open(tmp.path().to_path_buf()).unwrap();
        let key = "expired-key";
        let past = now_ms().saturating_sub(60_000);
        let rec = encode_api_record(past, "home", past, past.saturating_add(1_000), b"old-data");
        {
            let tx = cache.db.begin_write().unwrap();
            {
                let mut t = tx.open_table(API_CACHE_TABLE).unwrap();
                t.insert(key, rec.as_slice()).unwrap();
            }
            tx.commit().unwrap();
        }
        assert_eq!(cache.get_api(key), ApiCacheLookup::Stale(b"old-data".to_vec()));
    }

    #[test]
    fn disk_cover_and_content_lru_eviction_and_pinned_protection() {
        let tmp = tempdir().unwrap();
        let cache = MatchaCache::open(tmp.path().to_path_buf()).unwrap();

        // Create a pinned cover
        let pinned_path = cache.pinned_covers_dir().join("pinned.img");
        std::fs::write(&pinned_path, vec![7u8; 4096]).unwrap();

        // Set 1 MB limit for content cache and insert two 600 KB blobs
        cache.set_limits(2000, 256, 1);
        let blob1 = vec![1u8; 600 * 1024];
        let blob2 = vec![2u8; 600 * 1024];
        cache.put_content("page:1", "jpg", &blob1);
        std::thread::sleep(std::time::Duration::from_millis(5));
        cache.put_content("page:2", "jpg", &blob2);

        // Total would be 1.2 MB > 1 MB => oldest (page:1) must be evicted
        assert!(cache.get_content("page:1").is_none());
        assert_eq!(cache.get_content("page:2"), Some(blob2));
        assert_eq!(cache.stats().content_count, 1);

        // Clear all must preserve pinned covers
        cache.clear_all();
        assert_eq!(cache.stats().content_count, 0);
        assert!(pinned_path.exists());
        assert_eq!(cache.stats().pinned_cover_count, 1);
    }

    #[test]
    fn startup_maintenance_cleans_orphans_dead_links_and_migrates_legacy() {
        let tmp = tempdir().unwrap();
        let cache = MatchaCache::open(tmp.path().to_path_buf()).unwrap();

        // Plant legacy bookshelf cover + non-bookshelf cover
        let shelf_url = "https://img.example.com/shelf.jpg";
        let legacy_dir = paths::legacy_covers_dir(tmp.path());
        std::fs::create_dir_all(&legacy_dir).unwrap();
        std::fs::write(legacy_dir.join(format!("{}.img", url_hash_64_hex(shelf_url))), b"shelf").unwrap();
        std::fs::write(legacy_dir.join("untracked.img"), b"junk").unwrap();

        // Plant an orphan file in covers_lru
        let orphan = paths::covers_lru_dir(tmp.path()).join("orphan.img");
        std::fs::write(&orphan, b"orphan").unwrap();

        // Plant a cover entry then delete its backing file (dead link)
        cache.put_cover("https://img.example.com/dead.jpg", b"alive-bytes");
        for entry in std::fs::read_dir(paths::covers_lru_dir(tmp.path())).unwrap().flatten() {
            if entry.file_name() != "orphan.img" {
                std::fs::remove_file(entry.path()).unwrap();
            }
        }

        let report = cache.run_startup_maintenance(&[shelf_url.to_owned()]);
        assert_eq!(report.migrated_pinned, 1);
        assert_eq!(report.removed_dead_entries, 1);
        assert_eq!(report.removed_orphan_files, 2); // untracked legacy + orphan.img
        assert!(!orphan.exists());
        assert_eq!(cache.stats().cover_count, 0);
        assert_eq!(cache.stats().pinned_cover_count, 1);
    }

    #[test]
    fn deferred_touch_does_not_resurrect_cleared_entry() {
        let tmp = tempdir().unwrap();
        let cache = MatchaCache::open(tmp.path().to_path_buf()).unwrap();
        cache.put_api("home", "k-race", b"v1");
        let old_epoch = cache.api_epoch.load(Ordering::Acquire);
        cache.clear_api();
        // Attempt stale touch with old epoch
        cache.touch_record(API_CACHE_TABLE, "k-race", old_epoch, &cache.api_epoch, 0, now_ms());
        assert_eq!(cache.get_api("k-race"), ApiCacheLookup::Miss);
    }

    #[test]
    fn stale_retention_48h_keeps_recent_expired_and_purges_old() {
        let tmp = tempdir().unwrap();
        let cache = MatchaCache::open(tmp.path().to_path_buf()).unwrap();
        let now = now_ms();

        // Expired 30 hours ago (within 48h retention window) -> must be preserved for Stale-If-Error
        let recent_exp = now.saturating_sub(30 * 60 * 60 * 1000);
        let rec_keep = encode_api_record(recent_exp, "ranks_total", recent_exp, recent_exp, b"keep");

        // Expired 50 hours ago (past 48h retention window) -> must be purged
        let old_exp = now.saturating_sub(50 * 60 * 60 * 1000);
        let rec_purge = encode_api_record(old_exp, "ranks_total", old_exp, old_exp, b"purge");

        {
            let tx = cache.db.begin_write().unwrap();
            {
                let mut t = tx.open_table(API_CACHE_TABLE).unwrap();
                t.insert("k-keep", rec_keep.as_slice()).unwrap();
                t.insert("k-purge", rec_purge.as_slice()).unwrap();
            }
            tx.commit().unwrap();
        }

        let report = cache.run_startup_maintenance(&[]);
        assert_eq!(report.purged_expired_api, 1);
        assert_eq!(cache.get_api("k-keep"), ApiCacheLookup::Stale(b"keep".to_vec()));
        assert_eq!(cache.get_api("k-purge"), ApiCacheLookup::Miss);
    }

    #[test]
    fn reconcile_with_disk_reflects_external_cache_file_deletion() {
        let tmp = tempdir().unwrap();
        let cache = MatchaCache::open(tmp.path().to_path_buf()).unwrap();
        cache.put_cover("https://img.example.com/a.jpg", b"cover-bytes");
        cache.put_content("page:1", "jpg", b"content-bytes");
        assert_eq!(cache.stats().cover_count, 1);
        assert_eq!(cache.stats().content_count, 1);

        // Simulate Android system "Clear Cache" deleting files externally
        let _ = std::fs::remove_dir_all(paths::covers_lru_dir(tmp.path()));
        let _ = std::fs::remove_dir_all(paths::content_cache_dir(tmp.path()));

        // Before reconcile, in-memory atomics are still stale
        assert_eq!(cache.stats().cover_count, 1);
        assert_eq!(cache.stats().content_count, 1);

        let (dead, _orphans) = cache.reconcile_with_disk();
        assert_eq!(dead, 2);
        let st = cache.stats();
        assert_eq!(st.cover_count, 0);
        assert_eq!(st.cover_bytes, 0);
        assert_eq!(st.content_count, 0);
        assert_eq!(st.content_bytes, 0);
    }
}
