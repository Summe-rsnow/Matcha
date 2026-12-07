//! Re-exports Bento's shared 24×24 vector icons and provides Matcha's brand mark.

pub use bento::ui::icons::*;
use nsh_core::prelude::*;

pub const MATCHA_BRAND_MARK: &str = include_str!("../../assets/logo-mark.svg");

pub fn brand_mark(size: f32) -> impl IntoElement {
    bento::ui::icons::brand_mark_svg(MATCHA_BRAND_MARK, size)
}
