//! Matcha: 轻量纯净原生在线漫画与轻小说阅读器

pub mod db;
pub mod i18n;
pub mod image_loader;
pub mod novel;
pub mod shell;
pub mod source;
pub mod store;
pub mod ui;
pub mod views;

use bento::AppMeta;
use nsh_base::theme;
use nsh_core::prelude::*;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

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

    bento::shell::desktop_window("Matcha", 960.0, 640.0, 48.0, || {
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
            .p_safe_area()
            .child(shell::screen())
    })
}
