//! Unit tests for [super::MatchaCache].

use super::policy::url_hash_64_hex;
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

    assert_eq!(
        cache.get_api(&k1),
        ApiCacheLookup::Fresh(b"{\"a\":1}".to_vec())
    );
    assert_eq!(cache.stats().api_count, 2);

    // Overwrite must not inflate count
    cache.put_api("home", &k1, b"{\"a\":1234}");
    assert_eq!(cache.stats().api_count, 2);
    assert_eq!(
        cache.get_api(&k1),
        ApiCacheLookup::Fresh(b"{\"a\":1234}".to_vec())
    );

    // Header-only method invalidation removes only "home"
    let removed = cache.invalidate_api_methods(&["home"]);
    assert_eq!(removed, 1);
    assert_eq!(cache.get_api(&k1), ApiCacheLookup::Miss);
    assert_eq!(
        cache.get_api(&k2),
        ApiCacheLookup::Fresh(b"{\"b\":22}".to_vec())
    );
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
    assert_eq!(
        cache.get_api(key),
        ApiCacheLookup::Stale(b"old-data".to_vec())
    );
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
    std::fs::write(
        legacy_dir.join(format!("{}.img", url_hash_64_hex(shelf_url))),
        b"shelf",
    )
    .unwrap();
    std::fs::write(legacy_dir.join("untracked.img"), b"junk").unwrap();

    // Plant a stale orphan file in covers_lru (backdated past the 60s concurrent-put grace window)
    let orphan = paths::covers_lru_dir(tmp.path()).join("orphan.img");
    std::fs::write(&orphan, b"orphan").unwrap();
    if let Ok(f) = std::fs::File::options().write(true).open(&orphan) {
        let _ = f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(120));
    }

    // Plant a cover entry then delete its backing file (dead link)
    cache.put_cover("https://img.example.com/dead.jpg", b"alive-bytes");
    for entry in std::fs::read_dir(paths::covers_lru_dir(tmp.path()))
        .unwrap()
        .flatten()
    {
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
    cache.touch_record(
        API_CACHE_TABLE,
        "k-race",
        old_epoch,
        &cache.api_epoch,
        0,
        now_ms(),
    );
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
    assert_eq!(
        cache.get_api("k-keep"),
        ApiCacheLookup::Stale(b"keep".to_vec())
    );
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

#[test]
fn reconcile_disk_tier_keeps_future_mtime_and_removes_stale_orphans() {
    let tmp = tempdir().unwrap();
    let cache = MatchaCache::open(tmp.path().to_path_buf()).unwrap();

    let covers_dir = paths::covers_lru_dir(tmp.path());
    std::fs::create_dir_all(&covers_dir).unwrap();

    let future_orphan = covers_dir.join("future_concurrent.img");
    std::fs::write(&future_orphan, b"brand-new").unwrap();
    let f = std::fs::File::options()
        .write(true)
        .open(&future_orphan)
        .unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(300))
        .unwrap();

    let stale_orphan = covers_dir.join("stale_old.img");
    std::fs::write(&stale_orphan, b"old-junk").unwrap();
    let f2 = std::fs::File::options()
        .write(true)
        .open(&stale_orphan)
        .unwrap();
    f2.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(120))
        .unwrap();

    let (_dead, orphans) = cache.reconcile_with_disk();
    assert_eq!(orphans, 1);
    assert!(
        future_orphan.exists(),
        "orphan with mtime after now_sys must be treated as recent and kept"
    );
    assert!(!stale_orphan.exists(), "stale orphan should be removed");
}
