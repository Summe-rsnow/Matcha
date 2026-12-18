//! Re-exports Bento's shared 24×24 vector icons and provides Matcha's brand mark and tray icon.

pub use bento::ui::icons::*;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

pub const MATCHA_BRAND_MARK: &str = include_str!("../../assets/logo-mark.svg");
static TRAY_ICON: CachedTrayIcon =
    CachedTrayIcon::new(include_bytes!("../../assets/tray-icon.png"));

pub fn brand_mark(size: f32) -> impl IntoElement {
    bento::ui::icons::brand_mark_svg(MATCHA_BRAND_MARK, size)
}

/// Returns the cached full-color 64x64 data URI for the system tray icon.
pub fn tray_icon_src() -> ImageSrc {
    TRAY_ICON.get()
}
