//! Matcha's styled UI layer re-exporting Bento controls plus online cover card helpers.

pub mod icons;

pub use bento::ui::{
    action, action_busy, action_disabled, action_sm, action_sm_disabled, action_with_icon,
    bottom_nav_item, button,
    card, checkbox, checkbox_labeled, color, confirm_dialog, divider, empty_state, external_link,
    external_link_button, filter_chip, focus_ring, hint_tooltip, icon_action, icon_action_disabled,
    icon_action_spinning_with_tip, icon_action_with_tip, meta_row, modal_dialog, mono_font,
    notice_toast, progress_bar, progress_modal_dialog, radio_option, radio_option_labeled, radius,
    search_input, search_input_reactive, search_input_with_submit, section_header, segmented_icon,
    segmented_icon_reactive,
    segmented_text_group, segmented_text_item, sidebar_nav_item, sidebar_nav_item_reactive,
    slider, status_badge, styled_context_menu, styled_menu, styled_menu_item,
    styled_menu_item_checked,
    styled_menu_separator, styled_popover, tag_input, text_field, textarea, toggle_switch,
    toggle_switch_labeled, toolbar_separator, ButtonKind, IconKind, ValueTone, MOTION_BASE_MS,
    MOTION_FAST_MS, MOTION_INSTANT_MS, MOTION_SLOW_MS,
};

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkSummary, WorkViewMode};
use crate::i18n;
use crate::store;

pub fn t(key: &'static str) -> &'static str {
    i18n::t(store::locale(), key)
}

/// Returns the semantic icon SVG markup for Manga vs Light Novel.
pub fn content_type_icon(ct: ContentType) -> &'static str {
    match ct {
        ContentType::Manga => icons::IMAGE,
        ContentType::Novel => icons::FILE_TEXT,
    }
}

/// Compact icon-only badge for media card covers (with tooltip).
pub fn content_type_badge_icon_only(ct: ContentType) -> impl IntoElement {
    let tip = move || {
        SharedString::from(if ct == ContentType::Novel {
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
        .child(icons::svg_icon(content_type_icon(ct), 12.0, move || {
            color("reader-overlay-foreground")
        }))
}

/// Compact icon + text pill badge for headers, details, and list rows.
pub fn content_type_badge_with_text(ct: ContentType) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(move || theme().accent)
        .child(icons::svg_icon(content_type_icon(ct), 12.0, move || {
            theme().accent_foreground
        }))
        .child(
            text(move || {
                if ct == ContentType::Novel {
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

/// Shared horizontal & vertical gap for work grids (`8px` on mobile, `12px` on desktop).
pub fn grid_gap() -> f32 {
    if bento::shell::is_mobile_platform() {
        8.0
    } else {
        12.0
    }
}

/// Computes a responsive card width that evenly fills `container_w` without
/// leaving large empty gaps on the right edge (3 compact columns on phones,
/// responsive multi-column grid on tablets and desktops).
pub fn compute_card_width(container_w: f32) -> f32 {
    let gap = grid_gap();
    if container_w <= 100.0 {
        return if bento::shell::is_mobile_platform() {
            104.0
        } else {
            152.0
        };
    }
    let compact = bento::shell::is_mobile_platform() || container_w < 540.0;
    if compact {
        let cols = ((container_w + gap) / (112.0 + gap)).floor().max(3.0);
        (((container_w - gap * (cols - 1.0) - 4.0) / cols).floor()).clamp(80.0, 152.0)
    } else {
        let cols = ((container_w + gap) / (168.0 + gap)).floor().max(2.0);
        (((container_w - gap * (cols - 1.0) - 4.0) / cols).floor()).clamp(110.0, 224.0)
    }
}

/// Renders an asynchronously fetched remote cover image with a clean semantic placeholder.
pub fn remote_cover_image(url: String, fit: ResizeMode) -> impl IntoElement {
    if !url.is_empty() {
        store::request_image(&url);
    }
    let u = url;
    view().w_full().h_full().bg(move || theme().muted).child(dynamic(move || {
        if let Some(src) = store::image_src_for(&u) {
            image(src)
                .w_full()
                .h_full()
                .object_fit(fit)
                .into_element()
        } else {
            view()
                .w_full()
                .h_full()
                .items_center()
                .justify_center()
                .child(icons::svg_icon(icons::BOOK_OPEN, 24.0, move || {
                    theme().muted_foreground
                }))
                .into_element()
        }
    }))
}

/// Reusable responsive work card with bookshelf badge, icon-only content-type marker,
/// and right-click context menu.
pub fn work_card(work: WorkSummary, rank_badge: Option<usize>) -> impl IntoElement {
    work_card_sized(work, rank_badge, || 164.0)
}

/// Responsive variant of [`work_card`] whose width reacts to container layout measurements.
pub fn work_card_sized(
    work: WorkSummary,
    rank_badge: Option<usize>,
    card_w: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    let ct = work.content_type;
    let pw = work.path_word.clone();
    let pw_shelf = work.path_word.clone();
    let pw_menu_open = work.path_word.clone();
    let pw_menu_check = work.path_word.clone();
    let work_for_menu = work.clone();
    let title = work.title.clone();
    let cover = work.cover.clone();
    let subtitle = if !work.authors.is_empty() {
        work.authors.join(" / ")
    } else if !work.status_display.is_empty() {
        work.status_display.clone()
    } else {
        work.last_chapter_name.clone().unwrap_or_default()
    };

    let card_body = base_button()
        .on_press(move || store::open_detail(ct, pw.clone()))
        .w(move || px(card_w()))
        .flex_shrink_0()
        .rounded_xl()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .hover(|s| s.border_color(move || theme().primary))
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_INSTANT_MS })
        .focus_visible(focus_ring)
        .child(
            view()
                .w_full()
                .child(
                    view()
                        .w_full()
                        .h(move || px((card_w() * 1.32).round()))
                        .relative()
                        .overflow_hidden()
                        .child(remote_cover_image(cover, ResizeMode::Cover))
                        .child(when(
                            move || rank_badge.is_some(),
                            move || {
                                let n = rank_badge.unwrap_or(1);
                                view()
                                    .absolute()
                                    .top(px(6.0))
                                    .left(px(6.0))
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(move || {
                                        if n <= 3 {
                                            theme().primary
                                        } else {
                                            color("reader-overlay")
                                        }
                                    })
                                    .child(
                                        text(format!("#{n}"))
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .tabular_nums()
                                            .text_color(move || {
                                                if n <= 3 {
                                                    theme().primary_foreground
                                                } else {
                                                    color("reader-overlay-foreground")
                                                }
                                            }),
                                    )
                            },
                        ))
                        .child(when(
                            move || store::is_in_bookshelf(ct, &pw_shelf),
                            || {
                                view()
                                    .absolute()
                                    .top(px(6.0))
                                    .right(px(6.0))
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded_full()
                                    .items_center()
                                    .justify_center()
                                    .bg(move || theme().primary)
                                    .tooltip(hint_tooltip(move || {
                                        SharedString::from(t("BookshelfAdded"))
                                    }))
                                    .child(icons::svg_icon(icons::BOOKMARK, 12.0, move || {
                                        theme().primary_foreground
                                    }))
                            },
                        ))
                        .child(when(
                            || {
                                !matches!(
                                    store::route(),
                                    store::Route::Discover
                                        | store::Route::Category
                                        | store::Route::Rank
                                )
                            },
                            move || {
                                view()
                                    .absolute()
                                    .bottom(px(6.0))
                                    .right(px(6.0))
                                    .child(content_type_badge_icon_only(ct))
                            },
                        )),
                )
                .child(
                    view()
                        .p(if bento::shell::is_mobile_platform() {
                            px(6.0)
                        } else {
                            px(10.0)
                        })
                        .gap_0p5()
                        .child(
                            text(title)
                                .number_of_lines(1)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(subtitle)
                                .number_of_lines(1)
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                        ),
                ),
        );

    styled_context_menu()
        .trigger(card_body)
        .child(styled_menu_item(
            move || SharedString::from(t("ContextOpenDetail")),
            move || store::open_detail(ct, pw_menu_open.clone()),
        ))
        .child(styled_menu_separator())
        .child(styled_menu_item(
            move || {
                SharedString::from(if store::is_in_bookshelf(ct, &pw_menu_check) {
                    t("BookshelfRemove")
                } else {
                    t("BookshelfAdd")
                })
            },
            move || store::toggle_bookshelf_for_summary(work_for_menu.clone()),
        ))
}

/// Horizontal full-width list card for works (cover on left, title/authors/badges/brief/meta on right).
pub fn work_list_card(work: WorkSummary, rank_badge: Option<usize>) -> impl IntoElement {
    let ct = work.content_type;
    let pw = work.path_word.clone();
    let pw_shelf = work.path_word.clone();
    let pw_menu_open = work.path_word.clone();
    let pw_menu_check = work.path_word.clone();
    let work_for_menu = work.clone();
    let title = work.title.clone();
    let cover = work.cover.clone();
    let authors = work.authors.join(" / ");
    let status = work.status_display.clone();
    let brief = work.brief.clone();
    let last_ch = work.last_chapter_name.clone().unwrap_or_default();
    let updated_at = format_short_datetime(&work.updated_at);

    let row_body = base_button()
        .on_press(move || store::open_detail(ct, pw.clone()))
        .w_full()
        .flex_row()
        .rounded_xl()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .hover(|s| s.border_color(move || theme().primary))
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_INSTANT_MS })
        .focus_visible(focus_ring)
        .child(
            view()
                .w(px(100.0))
                .h(px(138.0))
                .flex_shrink_0()
                .relative()
                .overflow_hidden()
                .child(remote_cover_image(cover, ResizeMode::Cover))
                .child(when(
                    move || rank_badge.is_some(),
                    move || {
                        let n = rank_badge.unwrap_or(1);
                        view()
                            .absolute()
                            .top(px(6.0))
                            .left(px(6.0))
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(move || {
                                if n <= 3 {
                                    theme().primary
                                } else {
                                    color("reader-overlay")
                                }
                            })
                            .child(
                                text(format!("#{n}"))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .tabular_nums()
                                    .text_color(move || {
                                        if n <= 3 {
                                            theme().primary_foreground
                                        } else {
                                            color("reader-overlay-foreground")
                                        }
                                    }),
                            )
                    },
                ))
                .child(when(
                    move || store::is_in_bookshelf(ct, &pw_shelf),
                    || {
                        view()
                            .absolute()
                            .top(px(6.0))
                            .right(px(6.0))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .items_center()
                            .justify_center()
                            .bg(move || theme().primary)
                            .child(icons::svg_icon(icons::BOOKMARK, 12.0, move || {
                                theme().primary_foreground
                            }))
                    },
                )),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .p_3()
                .justify_between()
                .gap_1p5()
                .child(
                    view()
                        .gap_1()
                        .child(
                            text(title)
                                .number_of_lines(2)
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(when(
                            {
                                let a = authors.clone();
                                move || !a.is_empty()
                            },
                            {
                                let a = authors.clone();
                                move || {
                                    text(a.clone())
                                        .number_of_lines(1)
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground)
                                }
                            },
                        ))
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .child(when(
                                    || {
                                        !matches!(
                                            store::route(),
                                            store::Route::Discover
                                                | store::Route::Category
                                                | store::Route::Rank
                                        )
                                    },
                                    move || content_type_badge_with_text(ct),
                                ))
                                .child(when(
                                    {
                                        let s = status.clone();
                                        move || !s.is_empty()
                                    },
                                    {
                                        let s = status.clone();
                                        move || status_badge(s.clone(), ValueTone::Ok)
                                    },
                                )),
                        )
                        .child(when(
                            {
                                let b = brief.clone();
                                move || !b.trim().is_empty()
                            },
                            {
                                let b = brief.clone();
                                move || {
                                    text(b.clone())
                                        .number_of_lines(2)
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground)
                                }
                            },
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            text(last_ch)
                                .flex_1()
                                .min_w(px(0.0))
                                .number_of_lines(1)
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(updated_at)
                                .flex_shrink_0()
                                .text_xs()
                                .tabular_nums()
                                .text_color(move || theme().muted_foreground),
                        ),
                ),
        );

    styled_context_menu()
        .trigger(row_body)
        .child(styled_menu_item(
            move || SharedString::from(t("ContextOpenDetail")),
            move || store::open_detail(ct, pw_menu_open.clone()),
        ))
        .child(styled_menu_separator())
        .child(styled_menu_item(
            move || {
                SharedString::from(if store::is_in_bookshelf(ct, &pw_menu_check) {
                    t("BookshelfRemove")
                } else {
                    t("BookshelfAdd")
                })
            },
            move || store::toggle_bookshelf_for_summary(work_for_menu.clone()),
        ))
}

/// Renders a work as either a grid card or a full-width list card based on [`store::work_view_mode`].
pub fn work_item_view(
    work: WorkSummary,
    rank_badge: Option<usize>,
    card_w: impl Fn() -> f32 + Copy + 'static,
) -> AnyElement {
    match store::work_view_mode() {
        WorkViewMode::Grid => work_card_sized(work, rank_badge, card_w).into_element(),
        WorkViewMode::List => work_list_card(work, rank_badge).into_element(),
    }
}

/// Compact icon button that toggles between Grid view and List view across work screens.
pub fn view_mode_toggle_button() -> impl IntoElement {
    base_button()
        .on_press(store::toggle_work_view_mode)
        .accessibility_label("Toggle Grid / List View")
        .w(px(30.0))
        .h(px(30.0))
        .items_center()
        .justify_center()
        .rounded(radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.scale(0.95))
        .transition_transform()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_FAST_MS })
        .focus_visible(focus_ring)
        .child(dynamic(|| {
            let icon = match store::work_view_mode() {
                WorkViewMode::Grid => icons::LIST,
                WorkViewMode::List => icons::LAYOUT_GRID,
            };
            icons::svg_icon(icon, 15.0, move || theme().foreground).into_element()
        }))
}
