//! Fine-grained per-URL reactive image cache.
//!
//! Each remote image URL owns an isolated `Signal<Option<ImageSrc>>` allocated
//! under the root [`Owner`]. Completing one image download updates **only** the
//! matching image slot instead of cloning a global `HashMap` and rebuilding every
//! cover card currently on screen.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::LazyLock;
use std::sync::atomic::Ordering;

use crate::SyncMutex as Mutex;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::image_loader;

use super::state::{
    CHAPTER_GATE, FAILED_IMAGES, FailedImagesVersionState, HOOK_STALE_CANCELS,
    READER_PREFETCH_PAUSED, SettingsState, root_owner, spawn_root,
};

const MAX_UI_IMAGE_CACHE_ENTRIES: usize = 240;
const MAX_CONCURRENT_UI_IMAGES: usize = 10;
const MAX_CONCURRENT_PREFETCH_IMAGES: usize = 8;

struct PendingImageRequest {
    url: String,
    kind: image_loader::CacheImageKind,
    is_visible: bool,
    gate_epoch: Option<u64>,
}

#[derive(Default)]
struct ImageFetchScheduler {
    in_flight: HashSet<String>,
    queued: HashSet<String>,
    queue: VecDeque<PendingImageRequest>,
}

static IMAGE_SCHEDULER: LazyLock<Mutex<ImageFetchScheduler>> =
    LazyLock::new(|| Mutex::new(ImageFetchScheduler::default()));

/// Fine-grained loading state for a single remote image URL.
#[derive(Clone, PartialEq)]
pub enum ImageLoadState {
    Loading,
    Ready(ImageSrc),
    Failed,
}

#[derive(Default)]
struct PerUrlImageRegistry {
    signals: HashMap<String, Signal<ImageLoadState>>,
    lru: VecDeque<String>,
    active_refs: HashMap<String, usize>,
}

impl PerUrlImageRegistry {
    fn is_leased(&self, url: &str) -> bool {
        self.active_refs.get(url).copied().unwrap_or(0) > 0
    }

    fn touch_and_evict_unleased(&mut self, url: &str, max_entries: usize) -> Vec<String> {
        if let Some(pos) = self.lru.iter().position(|k| k == url) {
            self.lru.remove(pos);
        }
        self.lru.push_back(url.to_owned());
        let mut excess = self.lru.len().saturating_sub(max_entries);
        if excess == 0 {
            return Vec::new();
        }
        let mut evicted = Vec::with_capacity(excess);
        let mut kept = VecDeque::with_capacity(self.lru.len());
        while let Some(old_url) = self.lru.pop_front() {
            if excess > 0 && old_url != url && !self.is_leased(&old_url) {
                evicted.push(old_url);
                excess -= 1;
            } else {
                kept.push_back(old_url);
            }
        }
        self.lru = kept;
        evicted
    }
}

/// RAII lease held by mounted UI image slots (e.g. `remote_cover_image_reactive`).
///
/// While at least one lease is alive for a URL, `insert_ui_image_cache` and background
/// trimming will not reset that URL's signal back to `ImageLoadState::Loading`, preventing
/// an eviction-reload thrashing loop when >240 covers are mounted across kept-alive tabs.
#[derive(Default)]
pub struct UiImageLease {
    url: RefCell<String>,
}

impl UiImageLease {
    pub fn empty() -> Self {
        Self {
            url: RefCell::new(String::new()),
        }
    }

    pub fn set_url(&self, next: &str) {
        let mut cur = self.url.borrow_mut();
        if cur.as_str() == next {
            return;
        }
        if !cur.is_empty() {
            release_ui_image(&cur);
        }
        cur.clear();
        if !next.is_empty() {
            cur.push_str(next);
            retain_ui_image(next);
        }
    }
}

impl Drop for UiImageLease {
    fn drop(&mut self) {
        let url = self.url.get_mut();
        if !url.is_empty() {
            release_ui_image(url);
        }
    }
}

fn retain_ui_image(url: &str) {
    IMAGE_SIGNALS.with(|cell| {
        let mut reg = cell.borrow_mut();
        *reg.active_refs.entry(url.to_owned()).or_insert(0) += 1;
    });
}

fn release_ui_image(url: &str) {
    IMAGE_SIGNALS.with(|cell| {
        let mut reg = cell.borrow_mut();
        if let Some(count) = reg.active_refs.get_mut(url) {
            if *count <= 1 {
                reg.active_refs.remove(url);
            } else {
                *count -= 1;
            }
        }
    });
}

thread_local! {
    static IMAGE_SIGNALS: RefCell<PerUrlImageRegistry> = RefCell::new(PerUrlImageRegistry::default());
}

/// Drops thread-local signal references when a fresh root owner is initialized
/// (for example between isolated headless tests).
pub(super) fn reset_image_signals_for_new_owner() {
    IMAGE_SIGNALS.with(|cell| {
        let mut reg = cell.borrow_mut();
        reg.signals.clear();
        reg.lru.clear();
        reg.active_refs.clear();
    });
    let mut sched = IMAGE_SCHEDULER.lock();
    sched.in_flight.clear();
    sched.queued.clear();
    sched.queue.clear();
}

fn ensure_signal_for(url: &str) -> Option<Signal<ImageLoadState>> {
    IMAGE_SIGNALS.with(|cell| {
        let mut reg = cell.borrow_mut();
        if let Some(&sig) = reg.signals.get(url) {
            return Some(sig);
        }
        let owner = root_owner()?;
        let sig = owner.run(|| signal(ImageLoadState::Loading));
        reg.signals.insert(url.to_owned(), sig);
        Some(sig)
    })
}

pub(super) fn insert_ui_image_cache(url: String, src: ImageSrc) {
    let mut to_clear: Vec<Signal<ImageLoadState>> = Vec::new();
    let target_sig = IMAGE_SIGNALS.with(|cell| {
        let mut reg = cell.borrow_mut();
        let sig = if let Some(&s) = reg.signals.get(&url) {
            Some(s)
        } else {
            let owner = root_owner()?;
            let s = owner.run(|| signal(ImageLoadState::Loading));
            reg.signals.insert(url.clone(), s);
            Some(s)
        };
        let sig = sig?;
        for old_url in reg.touch_and_evict_unleased(&url, MAX_UI_IMAGE_CACHE_ENTRIES) {
            if let Some(old_sig) = reg.signals.remove(&old_url) {
                to_clear.push(old_sig);
            }
        }
        Some(sig)
    });

    let Some(target_sig) = target_sig else {
        return;
    };

    batch(|| {
        for old_sig in to_clear {
            old_sig.set(ImageLoadState::Loading);
        }
        target_sig.set(ImageLoadState::Ready(src));
    });
}

pub(super) fn clear_ui_image_cache() {
    let all_sigs: Vec<Signal<ImageLoadState>> = IMAGE_SIGNALS.with(|cell| {
        let mut reg = cell.borrow_mut();
        reg.lru.clear();
        reg.signals.values().copied().collect()
    });
    batch(|| {
        for sig in all_sigs {
            if !matches!(sig.get_untracked(), ImageLoadState::Loading) {
                sig.set(ImageLoadState::Loading);
            }
        }
    });
}

/// Trims non-retained entries from the per-URL UI image signal cache while keeping
/// active covers and visible reader pages (`§06` background memory pressure trim).
pub(super) fn trim_ui_image_cache_keeping(keep_urls: &HashSet<String>) {
    let to_reset: Vec<Signal<ImageLoadState>> = IMAGE_SIGNALS.with(|cell| {
        let mut reg = cell.borrow_mut();
        if reg.lru.len() <= 24 {
            return Vec::new();
        }
        let target_keep = (reg.lru.len() / 3).max(8);
        let mut kept = VecDeque::new();
        let mut reset = Vec::new();
        while let Some(url) = reg.lru.pop_front() {
            if keep_urls.contains(&url) || reg.is_leased(&url) || reg.lru.len() < target_keep {
                kept.push_back(url);
            } else if let Some(sig) = reg.signals.remove(&url) {
                reset.push(sig);
            }
        }
        reg.lru = kept;
        reset
    });
    if !to_reset.is_empty() {
        batch(|| {
            for sig in to_reset {
                if !matches!(sig.get_untracked(), ImageLoadState::Loading) {
                    sig.set(ImageLoadState::Loading);
                }
            }
        });
    }
}

pub fn mark_image_failed(url: &str) {
    if url.trim().is_empty() {
        return;
    }
    let inserted = FAILED_IMAGES.lock().insert(url.to_owned());
    if inserted {
        global::<FailedImagesVersionState>().update(|s| s.0 = s.0.wrapping_add(1));
    }
    if let Some(sig) = ensure_signal_for(url)
        && !matches!(sig.get_untracked(), ImageLoadState::Ready(_))
    {
        sig.set(ImageLoadState::Failed);
    }
}

pub fn clear_image_failed(url: &str) {
    if url.trim().is_empty() {
        return;
    }
    let removed = FAILED_IMAGES.lock().remove(url);
    if removed {
        global::<FailedImagesVersionState>().update(|s| s.0 = s.0.wrapping_add(1));
    }
}

pub fn is_image_failed(url: &str) -> bool {
    let _ = global::<FailedImagesVersionState>().get().0;
    if url.trim().is_empty() {
        return true;
    }
    if FAILED_IMAGES.lock().contains(url) {
        return true;
    }
    IMAGE_SIGNALS.with(|cell| {
        cell.borrow()
            .signals
            .get(url)
            .is_some_and(|s| matches!(s.get(), ImageLoadState::Failed))
    })
}

/// Subscribes only to the individual image signal for `url`, distinguishing Loading / Ready / Failed.
pub fn image_state_for(url: &str) -> ImageLoadState {
    if url.trim().is_empty() {
        return ImageLoadState::Failed;
    }
    ensure_signal_for(url).map_or(ImageLoadState::Loading, |s| s.get())
}

/// Subscribes only to the individual image signal for `url`.
pub fn image_src_for(url: &str) -> Option<ImageSrc> {
    match image_state_for(url) {
        ImageLoadState::Ready(src) => Some(src),
        _ => None,
    }
}

pub fn request_image(url: &str) {
    request_image_with_kind(url, image_loader::CacheImageKind::Cover, true);
}

pub fn request_content_image(url: &str) {
    request_image_with_kind(url, image_loader::CacheImageKind::Content, false);
}

pub fn request_content_image_visible(url: &str) {
    request_image_with_kind(url, image_loader::CacheImageKind::Content, true);
}

fn pop_next_image_request(sched: &mut ImageFetchScheduler) -> Option<PendingImageRequest> {
    let active = sched.in_flight.len();
    if active >= MAX_CONCURRENT_UI_IMAGES {
        return None;
    }
    let prefetch_paused = READER_PREFETCH_PAUSED.load(Ordering::Acquire);
    let allow_prefetch = active < MAX_CONCURRENT_PREFETCH_IMAGES && !prefetch_paused;

    let pos = sched.queue.iter().position(|req| {
        if let Some(epoch) = req.gate_epoch
            && !CHAPTER_GATE.is_current(epoch)
        {
            return true;
        }
        req.kind != image_loader::CacheImageKind::Content || req.is_visible || allow_prefetch
    })?;
    let req = sched.queue.remove(pos)?;
    sched.queued.remove(&req.url);
    if let Some(epoch) = req.gate_epoch
        && !CHAPTER_GATE.is_current(epoch)
    {
        HOOK_STALE_CANCELS.fetch_add(1, Ordering::AcqRel);
        return pop_next_image_request(sched);
    }
    sched.in_flight.insert(req.url.clone());
    Some(req)
}

fn spawn_image_request(req: PendingImageRequest) {
    let PendingImageRequest {
        url: u,
        kind,
        gate_epoch,
        ..
    } = req;
    let cfg = global::<SettingsState>().get_untracked().0;
    spawn_root(async move {
        let u_bg = u.clone();
        let res =
            blocking(move || image_loader::fetch_image_src_with_kind(&cfg, &u_bg, kind)).await;
        let next = {
            let mut sched = IMAGE_SCHEDULER.lock();
            sched.in_flight.remove(&u);
            pop_next_image_request(&mut sched)
        };
        if let Some(next_req) = next {
            spawn_image_request(next_req);
        }
        if let Some(epoch) = gate_epoch
            && !CHAPTER_GATE.is_current(epoch)
        {
            HOOK_STALE_CANCELS.fetch_add(1, Ordering::AcqRel);
            return;
        }
        match res {
            Ok(Ok(src)) => {
                clear_image_failed(&u);
                insert_ui_image_cache(u, src);
            }
            _ => {
                mark_image_failed(&u);
            }
        }
    });
}

fn request_image_with_kind(url: &str, kind: image_loader::CacheImageKind, is_visible: bool) {
    if url.trim().is_empty() {
        return;
    }
    if kind == image_loader::CacheImageKind::Content
        && !is_visible
        && READER_PREFETCH_PAUSED.load(Ordering::Acquire)
    {
        return;
    }
    let Some(sig) = ensure_signal_for(url) else {
        return;
    };
    if matches!(sig.get_untracked(), ImageLoadState::Ready(_)) {
        return;
    }
    let gate_epoch =
        (kind == image_loader::CacheImageKind::Content).then(|| CHAPTER_GATE.current());
    let req = PendingImageRequest {
        url: url.to_owned(),
        kind,
        is_visible,
        gate_epoch,
    };
    let to_spawn = {
        let mut sched = IMAGE_SCHEDULER.lock();
        if sched.in_flight.contains(url) {
            return;
        }
        if sched.queued.contains(url) {
            // Promote visible request to the front if it was previously queued as prefetch.
            if is_visible
                && let Some(pos) = sched.queue.iter().position(|r| r.url == url)
                && let Some(mut existing) = sched.queue.remove(pos)
            {
                existing.is_visible = true;
                existing.gate_epoch = gate_epoch;
                sched.queue.push_front(existing);
            }
            return;
        }
        sched.queued.insert(req.url.clone());
        if is_visible {
            sched.queue.push_front(req);
        } else {
            sched.queue.push_back(req);
        }
        pop_next_image_request(&mut sched)
    };
    if matches!(sig.get_untracked(), ImageLoadState::Failed) {
        sig.set(ImageLoadState::Loading);
    }
    if let Some(next_req) = to_spawn {
        spawn_image_request(next_req);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leased_ui_images_are_not_evicted_while_mounted_and_evict_after_drop() {
        reset_image_signals_for_new_owner();

        let total = MAX_UI_IMAGE_CACHE_ENTRIES + 20;
        let mut leases = Vec::with_capacity(total);
        for i in 0..total {
            let url = format!("https://example.test/cover-{i}.jpg");
            let lease = UiImageLease::empty();
            lease.set_url(&url);
            leases.push((url.clone(), lease));
            let evicted = IMAGE_SIGNALS.with(|cell| {
                cell.borrow_mut()
                    .touch_and_evict_unleased(&url, MAX_UI_IMAGE_CACHE_ENTRIES)
            });
            assert!(
                evicted.is_empty(),
                "mounted covers must never be evicted while leased (evicted {evicted:?})"
            );
        }

        // Drop the first 30 leases (simulating unmounted/recycled cards) and insert one more URL.
        let dropped_urls: HashSet<String> = leases.drain(..30).map(|(u, _)| u).collect();
        let evicted = IMAGE_SIGNALS.with(|cell| {
            cell.borrow_mut().touch_and_evict_unleased(
                "https://example.test/cover-extra.jpg",
                MAX_UI_IMAGE_CACHE_ENTRIES,
            )
        });

        assert_eq!(evicted.len(), 21);
        for url in &evicted {
            assert!(
                dropped_urls.contains(url),
                "only unleased covers may be evicted, got {url}"
            );
        }

        drop(leases);
        reset_image_signals_for_new_owner();
    }

    #[test]
    fn image_scheduler_caps_concurrency_and_prioritizes_visible() {
        reset_image_signals_for_new_owner();
        let mut sched = ImageFetchScheduler::default();

        for i in 0..(MAX_CONCURRENT_UI_IMAGES + 4) {
            sched.queued.insert(format!("p-{i}"));
            sched.queue.push_back(PendingImageRequest {
                url: format!("p-{i}"),
                kind: image_loader::CacheImageKind::Content,
                is_visible: false,
                gate_epoch: None,
            });
        }
        let mut started_prefetch = 0usize;
        while pop_next_image_request(&mut sched).is_some() {
            started_prefetch += 1;
        }
        assert_eq!(started_prefetch, MAX_CONCURRENT_PREFETCH_IMAGES);

        // Visible requests still fill remaining reserved slots up to MAX_CONCURRENT_UI_IMAGES.
        for i in 0..4 {
            sched.queued.insert(format!("v-{i}"));
            sched.queue.push_front(PendingImageRequest {
                url: format!("v-{i}"),
                kind: image_loader::CacheImageKind::Content,
                is_visible: true,
                gate_epoch: None,
            });
        }
        let mut started_visible = 0usize;
        while let Some(req) = pop_next_image_request(&mut sched) {
            assert!(req.is_visible);
            started_visible += 1;
        }
        assert_eq!(
            started_visible,
            MAX_CONCURRENT_UI_IMAGES - MAX_CONCURRENT_PREFETCH_IMAGES
        );
        assert_eq!(sched.in_flight.len(), MAX_CONCURRENT_UI_IMAGES);
        reset_image_signals_for_new_owner();
    }
}
