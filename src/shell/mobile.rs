//! Mobile / Android adaptive shell:
//! - Edge-to-Edge compact top bar extending naturally behind the status bar & display cutout
//! - Clean 4-Tab floating capsule dock (`Bookshelf / Discover / Downloads / Settings`)
//!   with concentric display R-corner clearance, gesture-bar inset, and scroll auto-hide
//! - Explore underline subtabs (`Discover / Category / Rank`) with horizontal swipe gesture
//! - Zero redundant hamburger drawer

use bento::shell::about_icon_button;
use bento::updater::UpdateStatus;
use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;
use nsh_core::PanActivation;

use crate::store::{self, Route};
use crate::ui::{
    color, focus_ring, icons, safe_insets, search_input_with_submit, t, view_mode_toggle_button,
    MOTION_FAST_MS,
};

use super::{content_type_switcher, workspace};

fn mobile_touch_icon(
    icon_svg: &'static str,
    a11y_label: &'static str,
    active: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    base_button()
        .on_press(on_press)
        .accessibility_label(a11y_label)
        .w(px(40.0))
        .h(px(40.0))
        .rounded_full()
        .items_center()
        .justify_center()
        .style_when(active, |s| s.bg(move || theme().accent))
        .active(|s| s.bg(move || theme().muted).scale(0.95))
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_FAST_MS })
        .focus_visible(focus_ring)
        .child(icons::svg_icon(icon_svg, 19.0, move || {
            if active() {
                theme().primary
            } else {
                theme().foreground
            }
        }))
}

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
    view()
        .w_full()
        .bg(move || theme().sidebar)
        .border_b_1()
        .border_color(move || color("sidebar-border"))
        .pt(move || px(safe_insets().top + 4.0))
        .pb_2()
        .pl(move || px(safe_insets().horizontal_safe_margin(12.0).0))
        .pr(move || px(safe_insets().horizontal_safe_margin(12.0).1))
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    when(
                        || store::route().is_explore(),
                        content_type_switcher,
                    )
                    .otherwise(|| {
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
                                    .text_color(move || theme().foreground),
                            )
                    }),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_0p5()
                        .child(when(
                            || matches!(store::route(), Route::Discover),
                            || {
                                base_button()
                                    .test_id("mobile-discover-refresh")
                                    .on_press(store::refresh_discover)
                                    .disabled(store::discover_loading)
                                    .accessibility_label(move || {
                                        Some(SharedString::from(if store::discover_loading() {
                                            t("Refreshing")
                                        } else {
                                            t("Refresh")
                                        }))
                                    })
                                    .w(px(40.0))
                                    .h(px(40.0))
                                    .rounded_full()
                                    .items_center()
                                    .justify_center()
                                    .style_when(store::discover_loading, |s| {
                                        s.bg(move || theme().accent)
                                    })
                                    .active(|s| {
                                        s.bg(move || theme().muted).scale(move || {
                                            if reduce_motion() { 1.0_f32 } else { 0.95_f32 }
                                        })
                                    })
                                    .transition_colors()
                                    .duration(move || {
                                        if reduce_motion() { 0.0 } else { MOTION_FAST_MS }
                                    })
                                    .focus_visible(focus_ring)
                                    .child(
                                        view()
                                            .size(px(20.0))
                                            .items_center()
                                            .justify_center()
                                            .style_when(
                                                || store::discover_loading() && !reduce_motion(),
                                                |s| s.animate_spin(),
                                            )
                                            .child(icons::svg_icon(
                                                icons::REFRESH,
                                                19.0,
                                                move || {
                                                    if store::discover_loading() {
                                                        theme().primary
                                                    } else {
                                                        theme().foreground
                                                    }
                                                },
                                            )),
                                    )
                            },
                        ))
                        .child(view_mode_toggle_button())
                        .child(mobile_touch_icon(
                            icons::SEARCH,
                            "Search",
                            move || search_open.get() || matches!(store::route(), Route::Search),
                            move || search_open.update(|v| *v = !*v),
                        ))
                        .child(mobile_touch_icon(
                            icons::CLOCK,
                            "History",
                            || matches!(store::route(), Route::History),
                            || store::navigate(Route::History),
                        ))
                        .child(when(
                            || matches!(store::route(), Route::Settings),
                            || {
                                about_icon_button(
                                    crate::APP_META,
                                    || match store::update_status() {
                                        UpdateStatus::Available(info) => Some(info.version),
                                        _ => None,
                                    },
                                    || store::set_about_open(true),
                                )
                            },
                        )),
                ),
        )
        .child(when(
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
        ))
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

fn explore_underline_tab(
    active: impl Fn() -> bool + Copy + 'static,
    label_key: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    base_button()
        .on_press(on_press)
        .selected(active)
        .w(px(EXPLORE_TAB_W))
        .min_h(px(40.0))
        .pt_1p5()
        .pb_2()
        .rounded_md()
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || theme().muted.opacity(0.6)))
        .active(|s| {
            s.bg(move || theme().accent)
                .scale(move || if reduce_motion() { 1.0_f32 } else { 0.96_f32 })
        })
        .transition_all()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_FAST_MS })
        .focus_visible(focus_ring)
        .child(
            text(move || t(label_key))
                .text_sm()
                .style_with(move |s| {
                    if active() {
                        s.font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().primary)
                    } else {
                        s.font_weight(FontWeight::NORMAL)
                            .text_color(move || theme().muted_foreground)
                    }
                }),
        )
}

fn mobile_explore_subtabs(indicator_x: AnimatedNode) -> impl IntoElement {
    let strip_w = EXPLORE_TAB_W * 3.0 + EXPLORE_TAB_GAP * 2.0;
    view()
        .w_full()
        .items_center()
        .justify_center()
        .pl(move || px(safe_insets().horizontal_safe_margin(12.0).0))
        .pr(move || px(safe_insets().horizontal_safe_margin(12.0).1))
        .bg(move || theme().background)
        .border_b_1()
        .border_color(move || theme().border)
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
                        .child(explore_underline_tab(
                            || matches!(store::route(), Route::Discover),
                            "NavDiscover",
                            || store::on_explore_tab_tap(Route::Discover),
                        ))
                        .child(explore_underline_tab(
                            || matches!(store::route(), Route::Category),
                            "NavCategory",
                            || store::on_explore_tab_tap(Route::Category),
                        ))
                        .child(explore_underline_tab(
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
                        .rounded_full()
                        .bg(move || theme().primary)
                        .pointer_events(PointerEvents::None)
                        .bind_translate_x(&indicator_x),
                ),
        )
}

fn floating_dock_item(
    active: impl Fn() -> bool + Copy + 'static,
    icon_svg: &'static str,
    label_key: &'static str,
    badge: impl Fn() -> Option<usize> + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    base_button()
        .on_press(on_press)
        .selected(active)
        .min_w(px(62.0))
        .min_h(px(48.0))
        .px_3p5()
        .py_1p5()
        .rounded_full()
        .items_center()
        .justify_center()
        .gap_0p5()
        .style_when(active, |s| s.bg(move || theme().accent))
        .active(|s| s.scale(0.96))
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_FAST_MS })
        .focus_visible(focus_ring)
        .child(
            view()
                .relative()
                .items_center()
                .justify_center()
                .child(icons::svg_icon(icon_svg, 19.0, move || {
                    if active() {
                        theme().primary
                    } else {
                        theme().muted_foreground
                    }
                }))
                .child(when(
                    move || badge().is_some(),
                    move || {
                        view()
                            .absolute()
                            .top(px(-4.0))
                            .right(px(-10.0))
                            .px_1()
                            .rounded_full()
                            .bg(move || theme().primary)
                            .child(
                                text(move || {
                                    let n = badge().unwrap_or(0);
                                    if n > 99 { "99+".to_owned() } else { n.to_string() }
                                })
                                .text_xs()
                                .tabular_nums()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().primary_foreground),
                            )
                    },
                )),
        )
        .child(
            text(move || t(label_key))
                .text_xs()
                .style_with(move |s| {
                    if active() {
                        s.font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().primary)
                    } else {
                        s.text_color(move || theme().muted_foreground)
                    }
                }),
        )
}

/// Floating capsule 4-Tab dock positioned above the system gesture bar and centered
/// with generous horizontal inset to remain concentric with modern display R-corners.
fn mobile_bottom_bar() -> impl IntoElement {
    let vis = store::mobile_bottom_bar_visible;
    view()
        .test_id("mobile-bottom-dock")
        .absolute()
        .bottom(move || px(safe_insets().floating_dock_bottom_offset()))
        .left_0()
        .right_0()
        .pl(move || px(safe_insets().bottom_corner_horizontal().0))
        .pr(move || px(safe_insets().bottom_corner_horizontal().1))
        .z_index(25)
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .p_1p5()
                .rounded_full()
                .bg(move || theme().card)
                .border_1()
                .border_color(move || theme().border)
                .shadow_lg()
                .pointer_events(move || {
                    if vis() {
                        PointerEvents::Auto
                    } else {
                        PointerEvents::None
                    }
                })
                .translate_y(move || if vis() { px(0.0) } else { px(112.0) })
                .opacity(move || if vis() { 1.0_f32 } else { 0.0_f32 })
                .transition_all()
                .duration(move || if reduce_motion() { 0.0_f32 } else { 200.0_f32 })
                .child(floating_dock_item(
                    || matches!(store::route(), Route::Bookshelf),
                    icons::BOOKMARK,
                    "NavBookshelf",
                    || {
                        let u = store::bookshelf_update_count();
                        if u > 0 { Some(u) } else { None }
                    },
                    || store::navigate(Route::Bookshelf),
                ))
                .child(floating_dock_item(
                    || store::route().is_explore(),
                    icons::COMPASS,
                    "NavDiscover",
                    || None,
                    || store::on_explore_tab_tap(Route::Discover),
                ))
                .child(floating_dock_item(
                    || matches!(store::route(), Route::Downloads),
                    icons::DOWNLOAD,
                    "NavDownloads",
                    || {
                        let active = store::active_download_count();
                        if active > 0 { Some(active) } else { None }
                    },
                    || store::navigate(Route::Downloads),
                ))
                .child(floating_dock_item(
                    || matches!(store::route(), Route::Settings),
                    icons::SETTINGS,
                    "NavSettings",
                    || None,
                    || store::navigate(Route::Settings),
                )),
        )
}

pub(super) fn compact_shell(mobile_search_open: Signal<bool>) -> impl IntoElement {
    let show_top_bar = move || !matches!(store::route(), Route::Detail { .. });
    let show_bottom_bar = move || !matches!(store::route(), Route::Detail { .. });
    let show_explore_subtabs = move || store::route().is_explore();

    // Native UI-thread pan + compositor-driven flowing underline & page-follow feedback
    // Using native `pan_values` + `pan_activation` + `on_pan_end` makes Android's Box.pannable()
    // true so inner vertical ScrollBoxes yield horizontal swipes immediately without stealing them.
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

    // Smoothly spring the flowing underline whenever the active Explore tab changes
    {
        let ind = indicator_base_x.clone();
        effect(move || {
            let r = store::route();
            if !r.is_explore() {
                return;
            }
            let target = explore_indicator_target_x(explore_tab_index(&r));
            if reduce_motion() {
                ind.set(target);
            } else {
                ind.spring(target, Spring::new(260.0).damping_ratio(0.84));
            }
        });
    }

    let ind_subtabs = indicator_x;
    let ind_end = indicator_base_x;
    let pan_end = raw_pan_x.clone();

    let content_inner = view()
        .flex_1()
        .w_full()
        .h_full()
        .child(workspace::workspace());
    let content_inner = if reduce_motion() {
        content_inner
    } else {
        content_inner.bind_translate_x(&swipe_content_x)
    };

    view()
        .flex_1()
        .relative()
        .child(when(show_top_bar, move || mobile_top_bar(mobile_search_open)))
        .child(when(show_explore_subtabs, move || {
            mobile_explore_subtabs(ind_subtabs.clone())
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
                        let visual_x = explore_indicator_target_x(idx) + progress * EXPLORE_TAB_STEP;
                        // Anchor base indicator at its current dragged position before zeroing pan_x
                        // so the spring glides seamlessly to the new tab without snapping back.
                        ind_end.set(visual_x);
                        pan_end.set(0.0);
                        spawn(async move { store::navigate(target) });
                    } else if reduce_motion() {
                        pan_end.set(0.0);
                    } else {
                        pan_end.spring(0.0, Spring::new(240.0).damping_ratio(0.88));
                    }
                })
                .child(content_inner),
        )
        .child(when(show_bottom_bar, mobile_bottom_bar))
}
