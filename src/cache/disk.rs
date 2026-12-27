//! Disk-backed cover & content cache tiers, LRU eviction, startup maintenance, and reconciliation.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use redb::{ReadableDatabase, ReadableTable, TableDefinition};

use crate::paths;

use super::codec::{
    DiskEntryMeta, decode_api_record, decode_disk_record, decode_header, encode_disk_record,
    patch_header_last_access, saturating_sub_atomic, scan_table_totals,
};
use super::policy::{self, url_hash_64_hex};
use super::{
    API_CACHE_TABLE, BYTES_PER_MB, CONTENT_CACHE_TABLE, COVER_CACHE_TABLE, MIN_ACCESS_INTERVAL_MS,
    MaintenanceReport, MatchaCache, STALE_RETENTION_MS, now_ms,
};

impl MatchaCache {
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
                    self.touch_record(
                        table_def,
                        key,
                        epoch_before,
                        epoch_atom,
                        hdr.last_access,
                        now,
                    );
                }
                Some(data)
            }
            _ => {
                // Dead link: disk file missing or empty; remove stale index entry.
                self.remove_dead_disk_key(
                    table_def,
                    key,
                    epoch_before,
                    epoch_atom,
                    count_atom,
                    bytes_atom,
                );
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
            if let Ok(mut table) = tx.open_table(table_def)
                && let Ok(Some(prev)) = table.insert(key, record.as_slice())
                && let Some((prev_hdr, prev_meta)) = decode_disk_record(prev.value())
            {
                old_info = Some((prev_hdr.size_bytes, prev_meta.file_name));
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

    pub(super) fn evict_disk_table_to_bytes(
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
        if let Ok(tx) = self.db.begin_read()
            && let Ok(table) = tx.open_table(table_def)
            && let Ok(iter) = table.iter()
        {
            for item in iter.flatten() {
                let (ts, sz) = decode_header(item.1.value())
                    .map(|h| (h.last_access, h.size_bytes))
                    .unwrap_or((0, 0));
                total_bytes = total_bytes.saturating_add(sz);
                entries.push((ts, sz, item.0.value().to_owned()));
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

    pub(super) fn touch_record(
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
            let current = table.get(key).ok().flatten().map(|g| g.value().to_vec());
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
            if let Ok(mut table) = tx.open_table(table_def)
                && let Ok(Some(prev)) = table.remove(key)
            {
                removed_sz = Some(
                    decode_header(prev.value())
                        .map(|h| h.size_bytes)
                        .unwrap_or(0),
                );
            }
            if let Some(sz) = removed_sz
                && tx.commit().is_ok()
            {
                saturating_sub_atomic(count_atom, 1);
                saturating_sub_atomic(bytes_atom, sz);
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
        if let Ok(tx) = self.db.begin_read()
            && let Ok(table) = tx.open_table(API_CACHE_TABLE)
            && let Ok(iter) = table.iter()
        {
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
                    .is_some_and(|mt| match now_sys.duration_since(mt) {
                        Ok(age) => age < std::time::Duration::from_secs(60),
                        // Concurrent write after `now_sys` snapshot or forward clock skew.
                        Err(_) => true,
                    });
                if is_recent {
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
