//! Tab-preserving workspace container and full-screen Detail overlay.

use bento::motion::{shared_screen_animation, slide_screen_animation};
use bento::shell::{bind_aux_navigation, is_mobile_platform};
use nsh_base::{nav_page, nav_stack};
use nsh_core::prelude::*;

use crate::store::{self, DetailTransitionKind, Route};
use crate::ui::{SurfaceRole, surface_color};
use crate::views;

pub(super) fn workspace() -> impl IntoElement {
    let active_tab = computed(store::active_tab_route);
    let is_detail = move || matches!(store::route(), Route::Detail { .. });

    // Keep Bookshelf / Discover / Category / Rank mounted once visited so switching
    // between core tabs never unmounts heavy cover grids or drops scroll/image state.
    let visited_discover = signal(false);
    let visited_cat = signal(false);
    let visited_rank = signal(false);
    effect(move || match active_tab.get() {
        Route::Discover => visited_discover.set(true),
        Route::Category => visited_cat.set(true),
        Route::Rank => visited_rank.set(true),
        _ => {}
    });

    let is_kept_alive = move || {
        matches!(
            active_tab.get(),
            Route::Bookshelf | Route::Discover | Route::Category | Route::Rank
        )
    };

    let tabs_root = view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .relative()
        .bg(move || surface_color(SurfaceRole::Base))
        .child(
            view()
                .w_full()
                .h_full()
                .style_when(move || active_tab.get() != Route::Bookshelf, |s| s.hidden())
                .child(views::bookshelf_screen()),
        )
        .child(when(
            move || visited_discover.get(),
            move || {
                view()
                    .w_full()
                    .h_full()
                    .style_when(move || active_tab.get() != Route::Discover, |s| s.hidden())
                    .child(views::discover_screen())
            },
        ))
        .child(when(
            move || visited_cat.get(),
            move || {
                view()
                    .w_full()
                    .h_full()
                    .style_when(move || active_tab.get() != Route::Category, |s| s.hidden())
                    .child(views::category_screen())
            },
        ))
        .child(when(
            move || visited_rank.get(),
            move || {
                view()
                    .w_full()
                    .h_full()
                    .style_when(move || active_tab.get() != Route::Rank, |s| s.hidden())
                    .child(views::rank_screen())
            },
        ))
        .child(
            view()
                .w_full()
                .h_full()
                .style_when(is_kept_alive, |s| s.hidden())
                .child(dynamic(move || match active_tab.get() {
                    Route::Downloads => views::downloads_screen().into_element(),
                    Route::History => views::history_screen().into_element(),
                    Route::Search => views::search_screen().into_element(),
                    Route::Settings => views::settings_screen().into_element(),
                    Route::Bookshelf
                    | Route::Discover
                    | Route::Category
                    | Route::Rank
                    | Route::Detail { .. }
                    | Route::MangaReader { .. }
                    | Route::NovelReader { .. } => view().into_element(),
                })),
        );

    let stack = nav_stack()
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .child(
            nav_page()
                .key("workspace-root")
                .header_visible(false)
                .child(tabs_root),
        )
        .child(when(is_detail, || {
            nav_page()
                .key("detail")
                .header_visible(false)
                .animation(move || match store::detail_transition_kind() {
                    DetailTransitionKind::Instant => ScreenAnimation::None,
                    DetailTransitionKind::SharedElement => shared_screen_animation(),
                    DetailTransitionKind::Navigation => slide_screen_animation(),
                })
                .on_dismiss(|| {
                    if matches!(untracked(store::route), Route::Detail { .. }) {
                        store::go_back_from_detail();
                    }
                })
                .child(
                    view()
                        .flex_1()
                        .w_full()
                        .h_full()
                        .bg(move || surface_color(SurfaceRole::Base))
                        .child(views::detail_screen()),
                )
        }));

    if is_mobile_platform() {
        stack.into_element()
    } else {
        bind_aux_navigation(
            view().flex_1().min_w(px(0.0)).h_full().child(stack),
            store::navigate_back,
            || {},
        )
        .into_element()
    }
}
