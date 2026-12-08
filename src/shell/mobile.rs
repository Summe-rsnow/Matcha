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

use crate::db::models::ContentType;
use crate::store::{self, Route};
use crate::ui::{
    color, focus_ring, icons, safe_insets, search_input_with_submit, segmented_text_group, t,
    view_mode_toggle_button, MOTION_FAST_MS,
};

use super::{content_type_tab, workspace};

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
                        || {
                            segmented_text_group()
                                .child(content_type_tab(ContentType::Manga, "TypeManga"))
                                .child(content_type_tab(ContentType::Novel, "TypeNovel"))
                        },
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
                                mobile_touch_icon(
                                    icons::REFRESH,
                                    "Refresh",
                                    store::discover_loading,
                                    store::refresh_discover,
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
        .w(px(EXPLORE_TAB_W))
        .min_h(px(40.0))
        .pt_1p5()
        .pb_2()
        .items_center()
        .justify_center()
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

fn mobile_explore_subtabs(indicator_x: AnimatedValue) -> impl IntoElement {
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
                            || store::navigate(Route::Discover),
                        ))
                        .child(explore_underline_tab(
                            || matches!(store::route(), Route::Category),
                            "NavCategory",
                            || store::navigate(Route::Category),
                        ))
                        .child(explore_underline_tab(
                            || matches!(store::route(), Route::Rank),
                            "NavRank",
                            || store::navigate(Route::Rank),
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
                    || {
                        if !store::route().is_explore() {
                            store::navigate(Route::Discover);
                        }
                    },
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

    // Compositor-driven flowing underline & subtle page-follow feedback for Explore tabs
    let init_idx = explore_tab_index(&untracked(store::route));
    let indicator_x = animated_value(explore_indicator_target_x(init_idx));
    let swipe_content_x = animated_value(0.0);
    let dragging_explore = std::rc::Rc::new(std::cell::Cell::new(false));
    let swipe_start_x = std::rc::Rc::new(std::cell::Cell::new(None::<f32>));
    let swipe_last_x = std::rc::Rc::new(std::cell::Cell::new(None::<f32>));

    // Smoothly spring the flowing underline whenever the active Explore tab changes
    {
        let ind = indicator_x.clone();
        let drag_flag = std::rc::Rc::clone(&dragging_explore);
        effect(move || {
            let r = store::route();
            if !r.is_explore() || drag_flag.get() {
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

    let ind_subtabs = indicator_x.clone();
    let ind_move = indicator_x.clone();
    let ind_rel = indicator_x.clone();
    let ind_term = indicator_x;
    let cx_move = swipe_content_x.clone();
    let cx_rel = swipe_content_x.clone();
    let cx_term = swipe_content_x.clone();

    let drag_g = std::rc::Rc::clone(&dragging_explore);
    let drag_r = std::rc::Rc::clone(&dragging_explore);
    let drag_t = std::rc::Rc::clone(&dragging_explore);
    let sx_g = std::rc::Rc::clone(&swipe_start_x);
    let lx_g = std::rc::Rc::clone(&swipe_last_x);
    let sx_m = std::rc::Rc::clone(&swipe_start_x);
    let lx_m = std::rc::Rc::clone(&swipe_last_x);
    let sx_r = std::rc::Rc::clone(&swipe_start_x);
    let lx_r = std::rc::Rc::clone(&swipe_last_x);
    let sx_t = std::rc::Rc::clone(&swipe_start_x);
    let lx_t = std::rc::Rc::clone(&swipe_last_x);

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
                // Native platform pan recognizer: claims horizontal swipes at 7dp on the main
                // thread while tolerating up to 24dp vertical drift so diagonal thumb swipes
                // reliably switch Explore tabs instead of scrolling the page vertically.
                .claim_touches(
                    TouchClaim::on_pan(PanActivation::horizontal(px(7.0), px(24.0)))
                        .capture()
                        .ask(move |req: &ClaimRequest| {
                            if untracked(store::route).is_explore() {
                                req.claim();
                            }
                        }),
                )
                .keep_touches(true)
                .on_responder_grant(move |e: &ResponderEvent| {
                    drag_g.set(true);
                    sx_g.set(Some(e.page.x.0));
                    lx_g.set(Some(e.page.x.0));
                })
                .on_responder_move(move |e: &ResponderEvent| {
                    lx_m.set(Some(e.page.x.0));
                    let cur = untracked(store::route);
                    if !cur.is_explore() {
                        return;
                    }
                    let fallback_dx = sx_m.get().map(|s| e.page.x.0 - s).unwrap_or(0.0);
                    let dx = if e.gesture.delta.x.0.abs() > fallback_dx.abs() {
                        e.gesture.delta.x.0
                    } else {
                        fallback_dx
                    };
                    let idx = explore_tab_index(&cur);
                    let at_edge = (idx == 0 && dx > 0.0) || (idx == 2 && dx < 0.0);
                    let effective_dx = if at_edge { dx * 0.22 } else { dx };
                    let progress = (-effective_dx / 240.0).clamp(-1.0, 1.0);
                    let target_x = explore_indicator_target_x(idx) + progress * EXPLORE_TAB_STEP;
                    ind_move.set(target_x);
                    if !reduce_motion() {
                        cx_move.set((effective_dx * 0.14).clamp(-42.0, 42.0));
                    }
                })
                .on_responder_release(move |e: &ResponderEvent| {
                    drag_r.set(false);
                    let fallback_dx = match (sx_r.take(), lx_r.take()) {
                        (Some(s), Some(l)) => l - s,
                        _ => 0.0,
                    };
                    let cur = untracked(store::route);
                    if reduce_motion() {
                        cx_rel.set(0.0);
                    } else {
                        cx_rel.spring(0.0, Spring::new(240.0).damping_ratio(0.9));
                    }
                    if !cur.is_explore() {
                        return;
                    }
                    let dx = if e.gesture.delta.x.0.abs() > fallback_dx.abs() {
                        e.gesture.delta.x.0
                    } else {
                        fallback_dx
                    };
                    let vx = e.gesture.vx;
                    let next = if dx <= -24.0 || vx <= -180.0 {
                        match cur {
                            Route::Discover => Some(Route::Category),
                            Route::Category => Some(Route::Rank),
                            _ => None,
                        }
                    } else if dx >= 24.0 || vx >= 180.0 {
                        match cur {
                            Route::Rank => Some(Route::Category),
                            Route::Category => Some(Route::Discover),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    let settle_idx = next
                        .as_ref()
                        .map(explore_tab_index)
                        .unwrap_or_else(|| explore_tab_index(&cur));
                    let settle_x = explore_indicator_target_x(settle_idx);
                    if reduce_motion() {
                        ind_rel.set(settle_x);
                    } else {
                        ind_rel.spring(settle_x, Spring::new(260.0).damping_ratio(0.84));
                    }
                    if let Some(target) = next {
                        spawn(async move { store::navigate(target) });
                    }
                })
                .on_responder_terminate(move |_: &ResponderEvent| {
                    drag_t.set(false);
                    sx_t.set(None);
                    lx_t.set(None);
                    let settle_x = explore_indicator_target_x(explore_tab_index(&untracked(store::route)));
                    if reduce_motion() {
                        ind_term.set(settle_x);
                        cx_term.set(0.0);
                    } else {
                        ind_term.spring(settle_x, Spring::new(260.0).damping_ratio(0.84));
                        cx_term.spring(0.0, Spring::new(240.0).damping_ratio(0.9));
                    }
                })
                .child(
                    view()
                        .flex_1()
                        .w_full()
                        .h_full()
                        .bind_translate_x(&swipe_content_x)
                        .child(workspace::workspace()),
                ),
        )
        .child(when(show_bottom_bar, mobile_bottom_bar))
}
