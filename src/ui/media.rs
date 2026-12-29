//! Async remote cover image views with per-URL reactive state and RAII leases.

use nsh_core::prelude::*;

use crate::store;

use super::{
    BorderRole, MotionToken, RadiusTier, SurfaceRole, TextRole, border_color,
    effective_duration_for, icons, radius_tier, surface_color, text_color_role,
};

/// Renders an asynchronously fetched remote cover image with distinct loading vs
/// empty/failed fallback placeholders and zero layout shift.
pub fn remote_cover_image(url: String, fit: ResizeMode) -> impl IntoElement {
    if !url.is_empty() {
        store::request_image(&url);
    }
    remote_cover_image_reactive(move || url.clone(), fit)
}

/// Reactive cover image safe for recycled `list()` cells: subscribes to both
/// `url()` and the per-URL image state without creating per-row local signals.
pub fn remote_cover_image_reactive(
    url: impl Fn() -> String + Send + Sync + 'static,
    fit: ResizeMode,
) -> impl IntoElement {
    let url = std::sync::Arc::new(url);
    let lease = stored(store::UiImageLease::empty());
    view()
        .w_full()
        .h_full()
        .bg(move || surface_color(SurfaceRole::Inset))
        .child(dynamic(move || {
            let u = url();
            lease.with(|l| l.set_url(&u));
            if !u.is_empty() {
                untracked(|| store::request_image(&u));
            }
            let url_load = url.clone();
            let url_err = url.clone();
            match store::image_state_for(&u) {
                store::ImageLoadState::Ready(src) => image(src)
                    .w_full()
                    .h_full()
                    .object_fit(fit)
                    .fade_duration(move || effective_duration_for(MotionToken::Swap))
                    .on_load(move |_: &Size<DevicePixels>| {
                        store::clear_image_failed(&url_load());
                    })
                    .on_error(move |_: &str| {
                        store::mark_image_failed(&url_err());
                    })
                    .into_element(),
                store::ImageLoadState::Loading => view()
                    .w_full()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .bg(move || surface_color(SurfaceRole::Inset))
                    .child(
                        view()
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(move || radius_tier(RadiusTier::Full))
                            .bg(move || border_color(BorderRole::Subtle).opacity(0.45))
                            .items_center()
                            .justify_center()
                            .child(icons::svg_icon(icons::IMAGE, 14.0, move || {
                                text_color_role(TextRole::Secondary).opacity(0.6)
                            })),
                    )
                    .into_element(),
                store::ImageLoadState::Failed => view()
                    .w_full()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .bg(move || surface_color(SurfaceRole::Inset))
                    .child(icons::svg_icon(icons::BOOK_OPEN, 22.0, move || {
                        text_color_role(TextRole::Secondary).opacity(0.7)
                    }))
                    .into_element(),
            }
        }))
}
