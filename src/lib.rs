//! Matcha: 轻量纯净原生在线漫画与轻小说阅读器

pub mod cache;
pub mod db;
pub mod downloader;
pub mod i18n;
pub mod image_loader;
pub mod novel;
pub mod paths;
pub mod shell;
pub mod source;
pub mod store;
pub mod ui;
pub mod views;

use bento::AppMeta;
use nsh_base::theme;
use nsh_core::prelude::*;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MATCHA_THEME_JSON: &str = include_str!("../theme.json");

/// Lightweight poison-recovering wrapper around [`std::sync::Mutex`] replacing `parking_lot`.
pub(crate) struct SyncMutex<T>(std::sync::Mutex<T>);

impl<T> SyncMutex<T> {
    pub(crate) const fn new(value: T) -> Self {
        Self(std::sync::Mutex::new(value))
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, T> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub const APP_META: AppMeta = AppMeta {
    name: "Matcha",
    version: APP_VERSION,
    tagline: "轻量纯净原生在线漫画与轻小说阅读器",
    github_repo: "Summe-rsnow/Matcha",
    license: "Apache-2.0",
    brand_mark: |size| ui::icons::brand_mark(size).into_element(),
};

#[native_module("matcha/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[component]
pub fn App() -> impl IntoElement {
    store::load();
    bento::theme_accent::bind_accent_theme(crate::MATCHA_THEME_JSON, || {
        store::settings().accent_color
    });
    effect(move || {
        store::on_app_lifecycle_change(lifecycle());
    });

    // Forward OS / Android share-sheet text (`Application.on("openText")`) directly into search
    spawn(async move {
        loop {
            let shared = nsh_core::prelude::next_open_text().await;
            let q = shared.text.trim().to_owned();
            if !q.is_empty() {
                store::set_search_query(&q);
                store::submit_search();
            }
        }
    });

    let root_content = || {
        view()
            .flex_1()
            .bg(move || match store::route() {
                store::Route::MangaReader { .. } => {
                    AdaptiveColor::from(bento::ui::color("reader-canvas").dark)
                }
                store::Route::NovelReader { .. } => {
                    bento::ui::color(store::settings().novel_theme.bg_token())
                }
                _ => theme().background,
            })
            .text_color(move || theme().foreground)
            .child(shell::screen())
    };

    if bento::shell::is_mobile_platform() {
        root_content().into_element()
    } else {
        bento::shell::desktop_window("Matcha", 960.0, 640.0, 48.0, root_content).into_element()
    }
}
