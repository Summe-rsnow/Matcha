//! Mobile / Android adaptive shell:
//! - Edge-to-Edge compact top bar extending naturally behind the status bar & display cutout
//! - Clean 4-Tab floating capsule dock (`Bookshelf / Discover / Downloads / Settings`)
//!   with concentric display R-corner clearance, gesture-bar inset, and scroll auto-hide
//! - Explore underline subtabs (`Discover / Category / Rank`) with horizontal swipe gesture
//! - Minimum 48dp touch targets and zero redundant hamburger drawer

use bento::motion::drag_release_spring;
use bento::shell::{
    floating_dock, floating_dock_item, mobile_top_bar_with_below, mobile_touch_icon,
};
use nsh_base::theme;
use nsh_core::PanActivation;
use nsh_core::prelude::*;

use crate::store::{self, Route};
use crate::ui::{
    BorderRole, RadiusTier, SurfaceRole, TextRole, border_color, content_type_switcher,
    explore_subtab_button, icons, is_reduced_motion, mobile_refresh_button, radius_tier,
    safe_insets, search_input_with_submit, surface_color, t, text_color_role,
    view_mode_toggle_button,
};

use super::workspace;

fn mobile_header_title() -> &'static str {
    match store::route() {
        Route::Bookshelf => t("NavBookshelf"),
        Route::Downloads => t("NavDownloads"),
        Route::History => t("NavHistory"),
        Route::Search => t("SearchTitle"),
        Route::Settings => t("NavSettings"),
        Route::Discover | Route::Category | Route::Rank => t("NavDiscover"),
        Route::Detail { .. } | Route::MangaReader { .. } | Route::NovelReader { .. } => "Matcha",
    }
}

/// Edge-to-Edge compact top bar whose surface flows behind the status bar/notch.
pub(super) fn mobile_top_bar(search_open: Signal<bool>) -> impl IntoElement {
    let left = when(|| store::route().is_explore(), content_type_switcher).otherwise(|| {
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(icons::brand_mark(20.0))
            .child(
                text(mobile_header_title)
                    .role(AccessibilityRole::Header)
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || text_color_role(TextRole::Primary)),
            )
    });

    // Keep top-right icon count <= 3 at all times (`ISSUE-012` / `PLAN-003`)
    // Avoid empty placeholder slots on Downloads / Settings by building the row reactively.
    let right = vec![
        dynamic(move || {
            let route = store::route();
            let mut row = view().flex_row().items_center().gap_0p5();
            if matches!(route, Route::Discover) {
                row = row.child(mobile_refresh_button(
                    store::discover_loading,
                    store::refresh_discover,
                ));
            } else if matches!(
                route,
                Route::Bookshelf | Route::Category | Route::Rank | Route::Search
            ) {
                row = row.child(view_mode_toggle_button());
            }
            row.child(mobile_touch_icon(
                icons::SEARCH,
                move || SharedString::from(t("MobileSearchLabel")),
                move || search_open.get() || matches!(store::route(), Route::Search),
                move || search_open.update(|v| *v = !*v),
            ))
            .child(mobile_touch_icon(
                icons::CLOCK,
                move || SharedString::from(t("MobileHistoryLabel")),
                || matches!(store::route(), Route::History),
                || store::navigate(Route::History),
            ))
            .into_element()
        })
        .into_element(),
    ];

    let below = when(
        move || search_open.get() || matches!(store::route(), Route::Search),
        move || {
            search_input_with_submit(
                store::search_query,
                move || t("SearchPlaceholder").to_owned(),
                move || SharedString::from(t("SearchPlaceholder")),
                |v: &str| store::set_search_query(v),
                move |_: &str| {
                    store::submit_search();
                    search_open.set(false);
                },
                || store::set_search_query(""),
            )
        },
    );

    mobile_top_bar_with_below(left, right, below)
}

const EXPLORE_TAB_W: f32 = 88.0;
const EXPLORE_TAB_GAP: f32 = 8.0;
const EXPLORE_TAB_STEP: f32 = EXPLORE_TAB_W + EXPLORE_TAB_GAP;
const EXPLORE_INDICATOR_W: f32 = 28.0;
const EXPLORE_INDICATOR_BASE_X: f32 = (EXPLORE_TAB_W - EXPLORE_INDICATOR_W) * 0.5;

fn explore_tab_index(route: &Route) -> usize {
    match route {
        Route::Category => 1,
        Route::Rank => 2,
        _ => 0,
    }
}

fn explore_indicator_target_x(index: usize) -> f32 {
    EXPLORE_INDICATOR_BASE_X + (index as f32) * EXPLORE_TAB_STEP
}

fn mobile_explore_subtabs(indicator_x: AnimatedNode) -> impl IntoElement {
    let strip_w = EXPLORE_TAB_W * 3.0 + EXPLORE_TAB_GAP * 2.0;
    view()
        .w_full()
        .items_center()
        .justify_center()
        .pl(move || px(safe_insets().horizontal_safe_margin(12.0).0))
        .pr(move || px(safe_insets().horizontal_safe_margin(12.0).1))
        .bg(move || surface_color(SurfaceRole::Base))
        .border_b_1()
        .border_color(move || border_color(BorderRole::Subtle))
        .child(
            view()
                .w(px(strip_w))
                .relative()
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(EXPLORE_TAB_GAP))
                        .child(explore_subtab_button(
                            EXPLORE_TAB_W,
                            || matches!(store::route(), Route::Discover),
                            "NavDiscover",
                            || store::on_explore_tab_tap(Route::Discover),
                        ))
                        .child(explore_subtab_button(
                            EXPLORE_TAB_W,
                            || matches!(store::route(), Route::Category),
                            "NavCategory",
                            || store::on_explore_tab_tap(Route::Category),
                        ))
                        .child(explore_subtab_button(
                            EXPLORE_TAB_W,
                            || matches!(store::route(), Route::Rank),
                            "NavRank",
                            || store::on_explore_tab_tap(Route::Rank),
                        )),
                )
                // Single shared compositor-animated flowing underline indicator
                .child(
                    view()
                        .test_id("explore-flowing-indicator")
                        .absolute()
                        .bottom(px(2.0))
                        .left_0()
                        .w(px(EXPLORE_INDICATOR_W))
                        .h(px(3.0))
                        .rounded(move || radius_tier(RadiusTier::Full))
                        .bg(move || theme().primary)
                        .pointer_events(PointerEvents::None)
                        .bind_translate_x(&indicator_x),
                ),
        )
}

/// Floating capsule 4-Tab dock positioned above the system gesture bar and centered
/// with generous horizontal inset to remain concentric with modern display R-corners.
fn mobile_bottom_bar() -> impl IntoElement {
    floating_dock(
        store::mobile_bottom_bar_visible,
        vec![
            floating_dock_item(
                || matches!(store::route(), Route::Bookshelf),
                icons::BOOKMARK,
                move || SharedString::from(t("NavBookshelf")),
                || {
                    let u = store::bookshelf_update_count();
                    if u > 0 { Some(u) } else { None }
                },
                || store::navigate(Route::Bookshelf),
            )
            .into_element(),
            floating_dock_item(
                || store::route().is_explore(),
                icons::COMPASS,
                move || SharedString::from(t("NavDiscover")),
                || None,
                || store::on_explore_tab_tap(Route::Discover),
            )
            .into_element(),
            floating_dock_item(
                || matches!(store::route(), Route::Downloads),
                icons::DOWNLOAD,
                move || SharedString::from(t("NavDownloads")),
                || {
                    let active = store::active_download_count();
                    if active > 0 { Some(active) } else { None }
                },
                || store::navigate(Route::Downloads),
            )
            .into_element(),
            floating_dock_item(
                || matches!(store::route(), Route::Settings),
                icons::SETTINGS,
                move || SharedString::from(t("NavSettings")),
                || None,
                || store::navigate(Route::Settings),
            )
            .into_element(),
        ],
    )
}

pub(super) fn compact_shell(mobile_search_open: Signal<bool>) -> impl IntoElement {
    let show_top_bar = move || !matches!(store::route(), Route::Detail { .. });
    let show_bottom_bar = move || {
        !matches!(store::route(), Route::Detail { .. })
            && !(matches!(store::route(), Route::Downloads) && store::downloads_manage_mode())
    };
    let show_explore_subtabs = move || store::route().is_explore();

    effect(move || {
        if store::search_focus_seq() > 0 {
            mobile_search_open.set(true);
        }
    });

    // Native UI-thread pan + compositor-driven flowing underline & page-follow feedback
    let init_idx = explore_tab_index(&untracked(store::route));
    let indicator_base_x = animated_value(explore_indicator_target_x(init_idx));
    let raw_pan_x = animated_value(0.0);

    let indicator_drag_dx = raw_pan_x.interpolate(
        &[-240.0, 0.0, 240.0],
        &[EXPLORE_TAB_STEP, 0.0, -EXPLORE_TAB_STEP],
    );
    let indicator_x = indicator_base_x.add(&indicator_drag_dx);
    let swipe_content_x = raw_pan_x.interpolate(
        &[-260.0, -100.0, 0.0, 100.0, 260.0],
        &[-52.0, -28.0, 0.0, 28.0, 52.0],
    );

    let pan_reduced = raw_pan_x;
    effect(move || {
        if is_reduced_motion() {
            pan_reduced.set(0.0);
        }
    });

    // Smoothly spring the flowing underline whenever the active Explore tab changes
    {
        let ind = indicator_base_x;
        effect(move || {
            let r = store::route();
            if !r.is_explore() {
                return;
            }
            let target = explore_indicator_target_x(explore_tab_index(&r));
            if is_reduced_motion() {
                ind.set(target);
            } else {
                ind.spring(target, drag_release_spring());
            }
        });
    }

    let ind_subtabs = indicator_x;
    let ind_end = indicator_base_x;
    let pan_end = raw_pan_x;

    let content_inner = view()
        .flex_1()
        .w_full()
        .h_full()
        .bind_translate_x(&swipe_content_x)
        .child(workspace::workspace());

    view()
        .flex_1()
        .relative()
        .child(when(show_top_bar, move || {
            mobile_top_bar(mobile_search_open)
        }))
        .child(when(show_explore_subtabs, move || {
            mobile_explore_subtabs(ind_subtabs)
        }))
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .overflow_hidden()
                .pan_enabled(move || store::route().is_explore())
                .pan_activation(PanActivation::horizontal(px(8.0), px(28.0)))
                .pan_values(Some(&raw_pan_x), None)
                .on_pan_end(move |e: &PanEvent| {
                    let cur = untracked(store::route);
                    if !cur.is_explore() {
                        pan_end.set(0.0);
                        return;
                    }
                    let dx = e.translation.x.0;
                    let vx = e.velocity_x;
                    let next = if e.cancelled {
                        None
                    } else if dx <= -28.0 || vx <= -200.0 {
                        match cur {
                            Route::Discover => Some(Route::Category),
                            Route::Category => Some(Route::Rank),
                            _ => None,
                        }
                    } else if dx >= 28.0 || vx >= 200.0 {
                        match cur {
                            Route::Rank => Some(Route::Category),
                            Route::Category => Some(Route::Discover),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    if let Some(target) = next {
                        let idx = explore_tab_index(&cur);
                        let progress = (-dx / 240.0).clamp(-1.0, 1.0);
                        let visual_x =
                            explore_indicator_target_x(idx) + progress * EXPLORE_TAB_STEP;
                        ind_end.set(visual_x);
                        pan_end.set(0.0);
                        spawn(async move { store::navigate(target) });
                    } else if is_reduced_motion() {
                        pan_end.set(0.0);
                    } else {
                        pan_end.spring(0.0, drag_release_spring());
                    }
                })
                .child(content_inner),
        )
        .child(when(show_bottom_bar, mobile_bottom_bar))
}
