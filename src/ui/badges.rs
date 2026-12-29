//! Content-type and serialization-status badges safe for recycled `list()` cells.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::ContentType;

use super::{
    ControlRole, MotionToken, RadiusTier, ValueTone, color, control_color, effective_duration_for,
    hint_tooltip, icons, radius_tier, t,
};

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
