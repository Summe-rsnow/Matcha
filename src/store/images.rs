//! Fine-grained per-URL reactive image cache.
//!
//! Each remote image URL owns an isolated `Signal<Option<ImageSrc>>` allocated
//! under the root [`Owner`]. Completing one image download updates **only** the
//! matching image slot instead of cloning a global `HashMap` and rebuilding every
//! cover card currently on screen.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::LazyLock;

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use parking_lot::Mutex;

use crate::image_loader;

use super::state::{root_owner, spawn_root, SettingsState};

const MAX_UI_IMAGE_CACHE_ENTRIES: usize = 240;

static IN_FLIGHT_IMAGES: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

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
    });
    IN_FLIGHT_IMAGES.lock().clear();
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
        if let Some(pos) = reg.lru.iter().position(|k| k == &url) {
            reg.lru.remove(pos);
        }
        reg.lru.push_back(url.clone());
        while reg.lru.len() > MAX_UI_IMAGE_CACHE_ENTRIES {
            if let Some(old_url) = reg.lru.pop_front()
                && old_url != url
            {
                if let Some(&old_sig) = reg.signals.get(&old_url) {
                    to_clear.push(old_sig);
                }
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
    request_image_with_kind(url, image_loader::CacheImageKind::Cover);
}

pub fn request_content_image(url: &str) {
    request_image_with_kind(url, image_loader::CacheImageKind::Content);
}

fn request_image_with_kind(url: &str, kind: image_loader::CacheImageKind) {
    if url.trim().is_empty() {
        return;
    }
    let Some(sig) = ensure_signal_for(url) else {
        return;
    };
    if matches!(sig.get_untracked(), ImageLoadState::Ready(_)) {
        return;
    }
    {
        let mut inflight = IN_FLIGHT_IMAGES.lock();
        if !inflight.insert(url.to_owned()) {
            return;
        }
    }
    if matches!(sig.get_untracked(), ImageLoadState::Failed) {
        sig.set(ImageLoadState::Loading);
    }
    let u = url.to_owned();
    let cfg = global::<SettingsState>().get_untracked().0;
    spawn_root(async move {
        let u_bg = u.clone();
        let res = blocking(move || image_loader::fetch_image_src_with_kind(&cfg, &u_bg, kind)).await;
        IN_FLIGHT_IMAGES.lock().remove(&u);
        match res {
            Ok(Ok(src)) => insert_ui_image_cache(u, src),
            _ => {
                if let Some(s) = ensure_signal_for(&u)
                    && !matches!(s.get_untracked(), ImageLoadState::Ready(_))
                {
                    s.set(ImageLoadState::Failed);
                }
            }
        }
    });
}
