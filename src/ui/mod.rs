//! Matcha's styled UI layer built on `bento::ui`, `bento::motion`, and semantic `theme()` tokens.

pub mod icons;
pub mod page;
mod skeletons;
mod work_card;

pub use skeletons::*;
pub use work_card::*;

pub use bento::motion::{
    DRAG_RELEASE_MAX_MS, MotionToken, NAVIGATION_MS, NAVIGATION_SHIFT_PT, OVERLAY_ENTER_MS,
    OVERLAY_EXIT_MS, OVERLAY_SHIFT_PT, PRESS_ICON_SCALE, PRESS_SCALE, effective_duration_for,
    effective_scale, is_reduced_motion, layout_animation, shared_element_slot,
    shared_element_transition, trigger_layout_animation,
};
pub use bento::ui::{
    ActionSheetItem, ActionSheetTone, BorderRole, ButtonKind, ControlRole, IconKind, RadiusTier,
    SurfaceRole, TextRole, ValueTone, accent_color_picker, action, action_busy, action_disabled,
    action_sheet, action_sm, action_sm_disabled, action_with_icon, border_color, bottom_nav_item,
    button, card, card_interactive, checkbox, checkbox_labeled, color, concentric_radius,
    confirm_dialog, control_color, divider, empty_state, empty_state_with_action, external_link,
    external_link_button, filter_chip, focus_ring, hint_tooltip, hotkey_badge, icon_action,
    icon_action_disabled, icon_action_spinning_with_tip, icon_action_with_tip,
    interactive_card_border, meta_row, modal_dialog, mono_font, notice_toast, progress_bar,
    progress_modal_dialog, radio_option, radio_option_labeled, radius, radius_tier, search_input,
    search_input_reactive, search_input_with_submit, section_header, section_title_with_icon,
    segmented_icon, segmented_icon_reactive, segmented_text_group, segmented_text_item,
    setting_row, sidebar_nav_item, sidebar_nav_item_reactive, slider, status_badge,
    styled_context_menu, styled_menu, styled_menu_item, styled_menu_item_checked,
    styled_menu_separator, styled_popover, surface_color, tag_input, text_color_role, text_field,
    text_field_reactive, textarea, toggle_switch, toggle_switch_labeled, toolbar_separator,
};
pub use page::{
    async_state_shell, bottom_scroll_clearance, metrics, open_work_summary_sheet,
    page_horizontal_padding, paged_work_scroll_container, paged_work_scroll_container_with_header,
    safe_insets, screen_toolbar, work_scroll_container, work_scroll_container_with_header,
};

use nsh_base::{button as base_button, theme};
use nsh_core::element::IntoProp;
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

fn content_type_badge_icon(ct: ContentType, box_size: f32, icon_size: f32) -> impl IntoElement {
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
        .rounded(move || radius_tier(RadiusTier::Sm))
        .items_center()
        .justify_center()
        .bg(move || color("reader-overlay"))
        .border_1()
        .border_color(move || color("reader-overlay-border"))
        .tooltip(hint_tooltip(tip))
        .child(icons::svg_icon(
            content_type_icon(ct),
            icon_size,
            move || color("reader-overlay-foreground"),
        ))
}

/// Compact icon-only badge for media card covers (with tooltip).
pub fn content_type_badge_icon_only(ct: ContentType) -> impl IntoElement {
    content_type_badge_icon(ct, 22.0, 12.0)
}

/// Small icon-only corner badge sized for compact list cover thumbnails (e.g. History).
pub fn content_type_badge_icon_only_sm(ct: ContentType) -> impl IntoElement {
    content_type_badge_icon(ct, 18.0, 10.0)
}

/// Reactive 18×18 icon-only corner badge safe for recycled `list()` cells.
pub fn content_type_badge_icon_only_sm_reactive(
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
        .w(px(18.0))
        .h(px(18.0))
        .rounded(move || radius_tier(RadiusTier::Sm))
        .items_center()
        .justify_center()
        .bg(move || color("reader-overlay"))
        .border_1()
        .border_color(move || color("reader-overlay-border"))
        .tooltip(hint_tooltip(tip))
        .child(dynamic(move || {
            icons::svg_icon(content_type_icon(ct()), 10.0, move || {
                color("reader-overlay-foreground")
            })
            .into_element()
        }))
}

/// Compact icon + text pill badge for headers, details, and list rows.
pub fn content_type_badge_with_text(ct: ContentType) -> impl IntoElement {
    content_type_badge_with_text_reactive(move || ct)
}

/// Reactive icon + text pill badge safe for recycled `list()` cells.
pub fn content_type_badge_with_text_reactive(
    ct: impl Fn() -> ContentType + Copy + 'static,
) -> impl IntoElement {
    view()
        .flex_shrink_0()
        .h(px(22.0))
        .flex_row()
        .items_center()
        .gap_1()
        .px_2()
        .rounded(move || radius_tier(RadiusTier::Full))
        .bg(move || control_color(ControlRole::Selected))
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

/// Maps a work serialization status label (e.g. "连载中", "已完结") to its semantic tone.
pub fn work_status_tone(status: &str) -> ValueTone {
    let s = status.trim();
    let lower = s.to_ascii_lowercase();
    if s.contains("完结")
        || s.contains("完結")
        || lower.contains("finish")
        || lower.contains("complet")
    {
        ValueTone::Info
    } else if s.contains("连载") || s.contains("連載") || lower.contains("ongoing") {
        ValueTone::Ok
    } else if s.contains("停") || s.contains("休") || lower.contains("hiatus") {
        ValueTone::Warn
    } else {
        ValueTone::Neutral
    }
}

/// Compact text-only colored pill for work status ("连载中" / "已完结").
/// Uses semantic color without a leading icon so badge rows stay compact and single-line.
pub fn work_status_badge(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    let label = label.into_reactive();
    let label_bg = label.clone();
    let label_fg = label.clone();
    view()
        .flex_shrink_0()
        .px_2()
        .h(px(22.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(move || work_status_tone(label_bg.get().as_ref()).surface_color())
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Swap))
        .child(
            text(move || label.get())
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || work_status_tone(label_fg.get().as_ref()).foreground_color()),
        )
}

/// Reactive icon-only badge safe for recycled `list()` cells.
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
        .rounded(move || radius_tier(RadiusTier::Sm))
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

/// Shared horizontal & vertical gap for work grids (delegated to `bento::responsive::CardGridSpec`).
pub fn grid_gap() -> f32 {
    bento::responsive::CardGridSpec::media(bento::shell::is_mobile_platform()).gap
}

/// Computes `(columns, card_width)` via `bento::responsive::CardGridSpec::media_sized`.
pub fn grid_columns_and_width(container_w: f32) -> (usize, f32) {
    let is_mobile = bento::shell::is_mobile_platform();
    bento::responsive::grid_columns_and_width_for(
        container_w,
        bento::responsive::CardGridSpec::media_sized(is_mobile, store::card_size()),
    )
}

/// Computes a responsive card width via `bento::responsive::CardGridSpec::media`.
pub fn compute_card_width(container_w: f32) -> f32 {
    grid_columns_and_width(container_w).1
}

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

/// Manga / Light-Novel concentric segmented pill switcher used in Desktop title bar
/// and Mobile explore top bar (`S` selection + `H`/`P` + `focus_ring`).
pub fn content_type_switcher() -> impl IntoElement {
    view()
        .test_id("content-type-switcher")
        .flex_row()
        .self_start()
        .flex_shrink_0()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(move || radius_tier(RadiusTier::Full))
        .overflow_hidden()
        .border_1()
        .border_color(move || border_color(BorderRole::Subtle))
        .bg(move || surface_color(SurfaceRole::Inset))
        .child(content_type_tab_button(ContentType::Manga, "TypeManga"))
        .child(content_type_tab_button(ContentType::Novel, "TypeNovel"))
}

fn content_type_tab_button(ct: ContentType, label_key: &'static str) -> impl IntoElement {
    let active = move || store::content_type() == ct;
    let is_mobile = bento::shell::is_mobile_platform();
    base_button()
        .on_press(move || store::set_content_type(ct))
        .selected(active)
        .accessibility_label(move || Some(SharedString::from(t(label_key))))
        .h(px(if is_mobile { 32.0 } else { 26.0 }))
        .px(px(if is_mobile { 9.0 } else { 10.0 }))
        .rounded(move || radius_tier(RadiusTier::Full))
        .flex_row()
        .items_center()
        .gap(px(if is_mobile { 3.0 } else { 4.0 }))
        .style_when(active, |s| {
            s.bg(move || surface_color(SurfaceRole::Raised)).shadow_xs()
        })
        .hover(move |s| {
            s.bg(move || {
                if active() {
                    surface_color(SurfaceRole::Raised)
                } else {
                    control_color(ControlRole::Hover).opacity(0.55)
                }
            })
        })
        .active(|s| s.scale(move || effective_scale(PRESS_SCALE)))
        .transition()
        .ease_in_out()
        .duration(move || effective_duration_for(MotionToken::Selection))
        .focus_visible(focus_ring)
        .child(icons::svg_icon(content_type_icon(ct), 13.0, move || {
            if active() {
                theme().primary
            } else {
                text_color_role(TextRole::Secondary)
            }
        }))
        .child(text(move || t(label_key)).text_xs().style_with(move |s| {
            if active() {
                s.font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || text_color_role(TextRole::Primary))
            } else {
                s.text_color(move || text_color_role(TextRole::Secondary))
            }
        }))
}

/// Mobile-safe small action button (`>=48dp` touch target on mobile, compact on desktop)
/// with an explicit accessibility label independent of its visible glyph.
pub fn responsive_action_sm_a11y(
    kind: ButtonKind,
    label: impl Fn() -> SharedString + 'static,
    a11y_label: impl Fn() -> SharedString + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let is_destructive = matches!(kind, ButtonKind::Destructive);
    let mut btn = base_button()
        .on_press(on_press)
        .accessibility_label(move || Some(a11y_label()))
        .rounded(move || {
            radius_tier(if is_mobile {
                RadiusTier::Md
            } else {
                RadiusTier::Sm
            })
        })
        .items_center()
        .justify_center()
        .bg(move || surface_color(SurfaceRole::Raised))
        .border_1()
        .border_color(move || {
            if is_destructive {
                theme().destructive.opacity(0.45)
            } else {
                border_color(BorderRole::Subtle)
            }
        })
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Press))
        .focus_visible(focus_ring)
        .child(
            text(label)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if is_destructive {
                        theme().destructive
                    } else {
                        text_color_role(TextRole::Primary)
                    }
                }),
        );
    btn = if is_mobile {
        btn.min_w(px(48.0)).min_h(px(48.0)).px_3()
    } else {
        btn.min_w(px(28.0)).h(px(28.0)).px_2p5()
    };
    btn
}

/// Mobile-safe action button with genuine `>=48dp` clickable hitbox on mobile and
/// standard button sizing on desktop, supporting reactive `disabled` state.
pub fn responsive_action_disabled(
    kind: ButtonKind,
    label: impl Fn() -> SharedString + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let label = std::sync::Arc::new(label);
    let label_a11y = label.clone();
    base_button()
        .on_press(on_press)
        .disabled(disabled)
        .accessibility_label(move || Some(label_a11y()))
        .min_h(px(if is_mobile { 48.0 } else { 36.0 }))
        .min_w(px(if is_mobile { 48.0 } else { 36.0 }))
        .px(px(14.0))
        .rounded(move || radius_tier(RadiusTier::Md))
        .items_center()
        .justify_center()
        .bg(move || {
            if disabled() {
                surface_color(SurfaceRole::Inset)
            } else {
                match kind {
                    ButtonKind::Primary => theme().primary,
                    ButtonKind::Destructive => theme().destructive,
                    ButtonKind::Secondary => surface_color(SurfaceRole::Raised),
                    ButtonKind::Ghost => Hsla::transparent_black().into(),
                }
            }
        })
        .border_1()
        .border_color(move || {
            if disabled() {
                border_color(BorderRole::Subtle)
            } else {
                match kind {
                    ButtonKind::Primary => theme().primary,
                    ButtonKind::Destructive => theme().destructive,
                    ButtonKind::Secondary => border_color(BorderRole::Subtle),
                    ButtonKind::Ghost => Hsla::transparent_black().into(),
                }
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if disabled() {
                    surface_color(SurfaceRole::Inset)
                } else {
                    match kind {
                        ButtonKind::Primary => theme().primary.opacity(0.9),
                        ButtonKind::Destructive => theme().destructive.opacity(0.9),
                        ButtonKind::Secondary | ButtonKind::Ghost => {
                            control_color(ControlRole::Hover)
                        }
                    }
                }
            })
        })
        .active(move |s| {
            s.style_when(
                move || !disabled(),
                |st| st.scale(move || effective_scale(PRESS_SCALE)),
            )
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Press))
        .focus_visible(focus_ring)
        .child(
            text(move || label())
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if disabled() {
                        text_color_role(TextRole::Disabled)
                    } else {
                        match kind {
                            ButtonKind::Primary => theme().primary_foreground,
                            ButtonKind::Destructive => color("destructive-foreground"),
                            ButtonKind::Secondary | ButtonKind::Ghost => {
                                text_color_role(TextRole::Primary)
                            }
                        }
                    }
                }),
        )
}

/// Mobile-safe small action button (`>=48dp` touch target on mobile, `action_sm` on desktop).
pub fn responsive_action_sm_disabled(
    kind: ButtonKind,
    label: impl Fn() -> SharedString + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    if bento::shell::is_mobile_platform() {
        responsive_action_disabled(kind, label, disabled, on_press).into_element()
    } else {
        action_sm_disabled(kind, label, disabled, on_press).into_element()
    }
}

/// Mobile-safe small action button (`>=48dp` touch target on mobile, `action_sm` on desktop).
pub fn responsive_action_sm(
    kind: ButtonKind,
    label: impl Fn() -> SharedString + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    if bento::shell::is_mobile_platform() {
        let is_destructive = matches!(kind, ButtonKind::Destructive);
        let label = std::sync::Arc::new(label);
        let label_a11y = label.clone();
        base_button()
            .on_press(on_press)
            .accessibility_label(move || Some(label_a11y()))
            .min_w(px(48.0))
            .min_h(px(48.0))
            .px_3()
            .rounded(move || radius_tier(RadiusTier::Md))
            .items_center()
            .justify_center()
            .bg(move || surface_color(SurfaceRole::Raised))
            .border_1()
            .border_color(move || {
                if is_destructive {
                    theme().destructive.opacity(0.45)
                } else {
                    border_color(BorderRole::Subtle)
                }
            })
            .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
            .active(|s| {
                s.bg(move || control_color(ControlRole::Pressed))
                    .scale(move || effective_scale(PRESS_SCALE))
            })
            .transition()
            .ease_out()
            .duration(move || effective_duration_for(MotionToken::Press))
            .focus_visible(focus_ring)
            .child(
                text(move || label())
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || {
                        if is_destructive {
                            theme().destructive
                        } else {
                            text_color_role(TextRole::Primary)
                        }
                    }),
            )
            .into_element()
    } else {
        action_sm(kind, label, on_press).into_element()
    }
}

/// Shared top-bar icon button that toggles globally between Grid view and List view.
/// Ensures `>=48dp` touch target on mobile.
pub fn view_mode_toggle_button() -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let sz = if is_mobile { 48.0 } else { 28.0 };
    let icon_sz = if is_mobile { 20.0 } else { 15.0 };
    base_button()
        .test_id("global-view-mode-toggle")
        .on_press(store::toggle_work_view_mode)
        .accessibility_label(move || Some(SharedString::from(t("ToggleViewMode"))))
        .w(px(sz))
        .h(px(sz))
        .items_center()
        .justify_center()
        .rounded(move || radius_tier(RadiusTier::Full))
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_ICON_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(dynamic(move || {
            let icon = match store::work_view_mode() {
                WorkViewMode::Grid => icons::LIST,
                WorkViewMode::List => icons::LAYOUT_GRID,
            };
            icons::svg_icon(icon, icon_sz, move || text_color_role(TextRole::Primary))
                .into_element()
        }))
}

/// Mobile top-bar Discover refresh button (`48dp` touch target, reactive `B` spin).
pub fn mobile_refresh_button(
    busy: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    base_button()
        .test_id("mobile-discover-refresh")
        .on_press(on_press)
        .disabled(busy)
        .accessibility_label(move || {
            Some(SharedString::from(if busy() {
                t("Refreshing")
            } else {
                t("Refresh")
            }))
        })
        .w(px(48.0))
        .h(px(48.0))
        .rounded(move || radius_tier(RadiusTier::Full))
        .items_center()
        .justify_center()
        .style_when(busy, |s| s.bg(move || control_color(ControlRole::Selected)))
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_ICON_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(
            view()
                .size(px(20.0))
                .items_center()
                .justify_center()
                .style_when(move || busy() && !is_reduced_motion(), |s| s.animate_spin())
                .child(icons::svg_icon(icons::REFRESH, 19.0, move || {
                    if busy() {
                        theme().primary
                    } else {
                        text_color_role(TextRole::Primary)
                    }
                })),
        )
}

/// Mobile Explore subtab button (`Discover / Category / Rank`) with `48dp` touch target.
pub fn explore_subtab_button(
    width: f32,
    active: impl Fn() -> bool + Copy + 'static,
    label_key: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    base_button()
        .on_press(on_press)
        .selected(active)
        .accessibility_label(move || Some(SharedString::from(t(label_key))))
        .w(px(width))
        .min_h(px(48.0))
        .pt_1p5()
        .pb_2()
        .rounded(move || radius_tier(RadiusTier::Md))
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || control_color(ControlRole::Hover).opacity(0.6)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(text(move || t(label_key)).text_sm().style_with(move |s| {
            if active() {
                s.font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().primary)
            } else {
                s.font_weight(FontWeight::NORMAL)
                    .text_color(move || text_color_role(TextRole::Secondary))
            }
        }))
}

/// Mobile card press region: tap opens the detail, long press opens the action sheet.
/// Replaces the old `⋯` button so titles get the full card width on phones.
/// NSH cancels the trailing `Press` of a `LongPress`, so no guard flag is needed
/// (a lingering flag would swallow the user's next tap).
pub fn card_long_press_region(
    a11y_label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
    on_long_press: impl Fn() + 'static,
    long_press_enabled: bool,
) -> nsh_core::element::View {
    view()
        .test_id("card-press-region")
        .role(AccessibilityRole::Button)
        .focusable(true)
        .label(move || SharedString::from(a11y_label()))
        .on_long_press(move || {
            if long_press_enabled {
                on_long_press();
            }
        })
        .on_press(on_press)
        .hover(|s| s.bg(move || control_color(ControlRole::Hover).opacity(0.22)))
        .active(|s| s.bg(move || control_color(ControlRole::Pressed).opacity(0.5)))
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
}

/// Interactive card button with Bento 2.0 `SurfaceRole::Raised`, `BorderRole`, `H` hover wash,
/// `focus_ring`, and zero grid-card scale.
pub fn work_card_button<M>(
    a11y_label: impl IntoProp<Option<SharedString>, M>,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    base_button()
        .on_press(on_press)
        .accessibility_label(a11y_label)
        .rounded(move || radius_tier(RadiusTier::Lg))
        .border_1()
        .border_color(move || border_color(BorderRole::Subtle))
        .bg(move || surface_color(SurfaceRole::Raised))
        .overflow_hidden()
        .hover(|s| {
            s.bg(move || control_color(ControlRole::Hover).opacity(0.28))
                .border_color(move || border_color(BorderRole::Focus))
        })
        .active(|s| s.bg(move || control_color(ControlRole::Pressed)))
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
}

/// Interactive press surface inside a card or virtualized row (borderless inner region).
pub fn card_region_button<M>(
    a11y_label: impl IntoProp<Option<SharedString>, M>,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    base_button()
        .on_press(on_press)
        .accessibility_label(a11y_label)
        .hover(|s| s.bg(move || control_color(ControlRole::Hover).opacity(0.22)))
        .active(|s| s.bg(move || control_color(ControlRole::Pressed).opacity(0.5)))
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
}

/// Spotlight carousel prev/next arrow button.
pub fn carousel_arrow_button(
    icon_markup: &'static str,
    a11y_label: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let sz = if bento::shell::is_mobile_platform() {
        48.0
    } else {
        28.0
    };
    base_button()
        .on_press(on_press)
        .accessibility_label(Some(SharedString::from(a11y_label)))
        .w(px(sz))
        .h(px(sz))
        .rounded(move || radius_tier(RadiusTier::Full))
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_ICON_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(icons::svg_icon(icon_markup, 14.0, move || {
            text_color_role(TextRole::Secondary)
        }))
}

/// Spotlight carousel pagination indicator dot button.
pub fn carousel_dot_button(
    is_cur: bool,
    slide_index: usize,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let idx_s = (slide_index + 1).to_string();
    let h = if bento::shell::is_mobile_platform() {
        16.0
    } else {
        8.0
    };
    base_button()
        .on_press(on_press)
        .selected(is_cur)
        .accessibility_label(Some(SharedString::from(tf(
            "CarouselSlideLabel",
            &[("index", &idx_s)],
        ))))
        .w(px(if is_cur { 20.0 } else { 8.0 }))
        .h(px(h))
        .rounded(move || radius_tier(RadiusTier::Full))
        .bg(move || {
            if is_cur {
                theme().primary
            } else {
                border_color(BorderRole::Strong)
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if is_cur {
                    theme().primary
                } else {
                    text_color_role(TextRole::Secondary)
                }
            })
        })
        .transition()
        .ease_in_out()
        .duration(move || effective_duration_for(MotionToken::Selection))
        .focus_visible(focus_ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_status_tone_distinguishes_ongoing_and_finished() {
        assert_eq!(work_status_tone("连载中"), ValueTone::Ok);
        assert_eq!(work_status_tone("連載中"), ValueTone::Ok);
        assert_eq!(work_status_tone("已完结"), ValueTone::Info);
        assert_eq!(work_status_tone("已完結"), ValueTone::Info);
        assert_eq!(work_status_tone("Completed"), ValueTone::Info);
        assert_eq!(work_status_tone("休刊"), ValueTone::Warn);
        assert_eq!(work_status_tone("短篇"), ValueTone::Neutral);
    }
}
