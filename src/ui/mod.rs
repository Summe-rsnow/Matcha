//! Matcha's styled UI layer re-exporting Bento controls plus online cover card helpers.

pub mod icons;
pub mod page;
mod skeletons;
mod work_card;

pub use skeletons::*;
pub use work_card::*;

pub use bento::ui::{
    accent_color_picker, action, action_busy, action_disabled, action_sheet, action_sm,
    action_sm_disabled, action_with_icon, bottom_nav_item, button, card, checkbox,
    checkbox_labeled, color, confirm_dialog, divider, empty_state, external_link,
    external_link_button, filter_chip, focus_ring, hint_tooltip, icon_action,
    icon_action_disabled, icon_action_spinning_with_tip, icon_action_with_tip, meta_row,
    modal_dialog, mono_font, notice_toast, progress_bar, progress_modal_dialog, radio_option,
    radio_option_labeled, radius, search_input, search_input_reactive, search_input_with_submit,
    section_header, section_title_with_icon, segmented_icon, segmented_icon_reactive,
    segmented_text_group, segmented_text_item, setting_row, sidebar_nav_item,
    sidebar_nav_item_reactive, slider, status_badge, styled_context_menu, styled_menu,
    styled_menu_item, styled_menu_item_checked, styled_menu_separator, styled_popover, tag_input,
    text_field, textarea, toggle_switch, toggle_switch_labeled, toolbar_separator,
    ActionSheetItem, ActionSheetTone, ButtonKind, IconKind, ValueTone, MOTION_BASE_MS,
    MOTION_FAST_MS, MOTION_INSTANT_MS, MOTION_SLOW_MS,
};
pub use page::{
    async_state_shell, bottom_scroll_clearance, metrics, open_work_summary_sheet,
    page_horizontal_padding, paged_work_scroll_container, paged_work_scroll_container_with_header,
    safe_insets, screen_toolbar, work_scroll_container,
};

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkViewMode};
use crate::i18n;
use crate::store;

pub fn t(key: &'static str) -> &'static str {
    i18n::t(store::locale(), key)
}

pub fn tf(key: &'static str, args: &[(&str, &str)]) -> String {
    i18n::tf(store::locale(), key, args)
}

/// Returns the semantic icon SVG markup for Manga vs Light Novel.
pub fn content_type_icon(ct: ContentType) -> &'static str {
    match ct {
        ContentType::Manga => icons::IMAGE,
        ContentType::Novel => icons::FILE_TEXT,
    }
}

fn content_type_badge_icon(
    ct: ContentType,
    box_size: f32,
    icon_size: f32,
    corner_radius: f32,
) -> impl IntoElement {
    let tip = move || {
        SharedString::from(if ct == ContentType::Novel {
            t("TypeNovel")
        } else {
            t("TypeManga")
        })
    };
    view()
        .w(px(box_size))
        .h(px(box_size))
        .rounded(px(corner_radius))
        .items_center()
        .justify_center()
        .bg(move || color("reader-overlay"))
        .border_1()
        .border_color(move || color("reader-overlay-border"))
        .tooltip(hint_tooltip(tip))
        .child(icons::svg_icon(content_type_icon(ct), icon_size, move || {
            color("reader-overlay-foreground")
        }))
}

/// Compact icon-only badge for media card covers (with tooltip).
pub fn content_type_badge_icon_only(ct: ContentType) -> impl IntoElement {
    content_type_badge_icon(ct, 22.0, 12.0, 6.0)
}

/// Small icon-only corner badge sized for compact list cover thumbnails (e.g. History).
pub fn content_type_badge_icon_only_sm(ct: ContentType) -> impl IntoElement {
    content_type_badge_icon(ct, 18.0, 10.0, 4.0)
}

/// Compact icon + text pill badge for headers, details, and list rows.
pub fn content_type_badge_with_text(ct: ContentType) -> impl IntoElement {
    content_type_badge_with_text_reactive(move || ct)
}

/// Reactive icon + text pill badge safe for recycled `virtual_list` cells.
pub fn content_type_badge_with_text_reactive(
    ct: impl Fn() -> ContentType + Copy + 'static,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(move || theme().accent)
        .child(dynamic(move || {
            icons::svg_icon(content_type_icon(ct()), 12.0, move || {
                theme().accent_foreground
            })
            .into_element()
        }))
        .child(
            text(move || {
                if ct() == ContentType::Novel {
                    t("TypeNovel")
                } else {
                    t("TypeManga")
                }
            })
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || theme().accent_foreground),
        )
}

/// Reactive icon-only badge safe for recycled `virtual_list` cells.
pub fn content_type_badge_icon_only_reactive(
    ct: impl Fn() -> ContentType + Copy + 'static,
) -> impl IntoElement {
    let tip = move || {
        SharedString::from(if ct() == ContentType::Novel {
            t("TypeNovel")
        } else {
            t("TypeManga")
        })
    };
    view()
        .w(px(22.0))
        .h(px(22.0))
        .rounded(px(6.0))
        .items_center()
        .justify_center()
        .bg(move || color("reader-overlay"))
        .border_1()
        .border_color(move || color("reader-overlay-border"))
        .tooltip(hint_tooltip(tip))
        .child(dynamic(move || {
            icons::svg_icon(content_type_icon(ct()), 12.0, move || {
                color("reader-overlay-foreground")
            })
            .into_element()
        }))
}

/// Formats an RFC3339 or ISO date string into a compact local `YYYY-MM-DD HH:MM` label.
pub fn format_short_datetime(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return dt
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
    }
    if let Some((date_part, rest)) = trimmed.split_once('T') {
        let hm: String = rest.chars().take(5).collect();
        if !hm.is_empty() {
            return format!("{date_part} {hm}");
        }
        return date_part.to_owned();
    }
    trimmed.to_owned()
}

/// Shared horizontal & vertical gap for work grids (delegated to `bento::shell::LayoutMetrics`).
pub fn grid_gap() -> f32 {
    metrics().grid_gap
}

/// Computes a responsive card width via `bento::shell::LayoutMetrics`.
pub fn compute_card_width(container_w: f32) -> f32 {
    metrics().compute_card_width(container_w)
}

/// Renders an asynchronously fetched remote cover image with distinct loading vs
/// empty/failed fallback placeholders and zero layout shift.
pub fn remote_cover_image(url: String, fit: ResizeMode) -> impl IntoElement {
    if !url.is_empty() {
        store::request_image(&url);
    }
    remote_cover_image_reactive(move || url.clone(), fit)
}

/// Reactive cover image safe for recycled `virtual_list` cells: subscribes to both
/// `url()` and the per-URL image state without creating per-row local signals.
pub fn remote_cover_image_reactive(
    url: impl Fn() -> String + 'static,
    fit: ResizeMode,
) -> impl IntoElement {
    view()
        .w_full()
        .h_full()
        .bg(move || theme().muted)
        .child(dynamic(move || {
            let u = url();
            if !u.is_empty() {
                untracked(|| store::request_image(&u));
            }
            match store::image_state_for(&u) {
                store::ImageLoadState::Ready(src) => image(src)
                    .w_full()
                    .h_full()
                    .object_fit(fit)
                    .into_element(),
                store::ImageLoadState::Loading => view()
                    .w_full()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .bg(move || theme().muted)
                    .child(
                        view()
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded_full()
                            .bg(move || theme().border.opacity(0.45))
                            .items_center()
                            .justify_center()
                            .child(icons::svg_icon(icons::IMAGE, 14.0, move || {
                                theme().muted_foreground.opacity(0.6)
                            })),
                    )
                    .into_element(),
                store::ImageLoadState::Failed => view()
                    .w_full()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .bg(move || theme().muted)
                    .child(icons::svg_icon(icons::BOOK_OPEN, 22.0, move || {
                        theme().muted_foreground.opacity(0.7)
                    }))
                    .into_element(),
            }
        }))
}

/// Shared top-bar icon button that toggles globally between Grid view and List view.
pub fn view_mode_toggle_button() -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let sz = if is_mobile { 40.0 } else { 28.0 };
    let icon_sz = if is_mobile { 19.0 } else { 15.0 };
    base_button()
        .test_id("global-view-mode-toggle")
        .on_press(store::toggle_work_view_mode)
        .accessibility_label("Toggle Grid / List View")
        .w(px(sz))
        .h(px(sz))
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.bg(move || theme().muted).scale(0.95))
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_FAST_MS })
        .focus_visible(focus_ring)
        .child(dynamic(move || {
            let icon = match store::work_view_mode() {
                WorkViewMode::Grid => icons::LIST,
                WorkViewMode::List => icons::LAYOUT_GRID,
            };
            icons::svg_icon(icon, icon_sz, move || theme().foreground).into_element()
        }))
}
