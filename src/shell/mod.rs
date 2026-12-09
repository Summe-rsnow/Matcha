//! Dual-platform adaptive root shell for Matcha.
//!
//! - [`desktop`]: 48px hidden title bar, 208px Bookshelf-first sidebar, system tray & frameless reader chrome
//! - [`mobile`]: Edge-to-Edge notch-aware top bar, Explore underline subtabs + swipe, floating capsule 4-Tab dock
//!   with display R-corner & gesture-bar protection, and real hardware back-stack handling
//! - [`workspace`]: Kept-alive tab surfaces and full-screen Detail overlay

mod desktop;
mod mobile;
mod workspace;

use bento::shell::{confirm_close_dialog, is_mobile_platform, ViewportClass};
use bento::updater::about_dialog_with_tagline;
use nsh_base::{button as base_button, theme};
use nsh_core::element::desktop::current_window;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use crate::db::models::ContentType;
use crate::store::{self, Route};
use crate::ui::{
    action_sheet, color, content_type_icon, focus_ring, icons, safe_insets, t, MOTION_FAST_MS,
};
use crate::views;

/// Shared Manga / Light-Novel segmented toggle button used by both Desktop title bar
/// and Mobile explore top bar.
pub(super) fn content_type_tab(ct: ContentType, label_key: &'static str) -> impl IntoElement {
    let active = move || store::content_type() == ct;
    let is_mobile = is_mobile_platform();
    base_button()
        .on_press(move || store::set_content_type(ct))
        .selected(active)
        .h(px(if is_mobile { 30.0 } else { 26.0 }))
        .px(px(if is_mobile { 12.0 } else { 10.0 }))
        .rounded_full()
        .flex_row()
        .items_center()
        .gap_1()
        .style_when(active, |s| s.bg(move || theme().card).shadow_xs())
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_FAST_MS })
        .focus_visible(focus_ring)
        .child(icons::svg_icon(content_type_icon(ct), 13.0, move || {
            if active() {
                theme().primary
            } else {
                theme().muted_foreground
            }
        }))
        .child(
            text(move || t(label_key))
                .text_xs()
                .style_with(move |s| {
                    if active() {
                        s.font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground)
                    } else {
                        s.text_color(move || theme().muted_foreground)
                    }
                }),
        )
}

/// Concentric pill switcher housing Manga & Light Novel tabs (`rounded_full` outer + inner).
///
/// Built directly on `view().rounded_full()` instead of `segmented_text_group()` so Bento's
/// reactive `.rounded(radius)` binding never overwrites the outer full-pill corner radius.
pub(super) fn content_type_switcher() -> impl IntoElement {
    view()
        .test_id("content-type-switcher")
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded_full()
        .overflow_hidden()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().muted)
        .child(content_type_tab(ContentType::Manga, "TypeManga"))
        .child(content_type_tab(ContentType::Novel, "TypeNovel"))
}

pub fn screen() -> impl IntoElement {
    let is_mobile = is_mobile_platform();
    let win = current_window();
    let viewport_w = signal(if is_mobile { 400.0_f32 } else { 1160.0_f32 });
    let compact_nav = move || ViewportClass::from_width(viewport_w.get(), is_mobile).is_compact();
    let mobile_search_open = signal(false);
    let close_confirm_open = signal(false);

    store::notices().install_auto_dismiss();

    if is_mobile {
        on_back_press(move || {
            if mobile_search_open.get_untracked() {
                mobile_search_open.set(false);
                return true;
            }
            store::handle_mobile_back()
        });
    } else {
        desktop::install_desktop_hooks(win.clone(), close_confirm_open);
    }

    // Global Escape shortcut for non-reader modals, search bars, and detail screens
    on_key_with(
        "escape",
        KeyOptions {
            when: When::Always,
            ..Default::default()
        },
        move |_| {
            let route = untracked(store::route);
            if route.is_reader() {
                return;
            }
            if store::close_action_sheet() {
                return;
            }
            if close_confirm_open.get_untracked() {
                close_confirm_open.set(false);
            } else if mobile_search_open.get_untracked() {
                mobile_search_open.set(false);
            } else if untracked(store::about_open) {
                store::set_about_open(false);
            } else if matches!(route, Route::Detail { .. }) {
                store::go_back_from_detail();
            }
        },
    );

    let is_reader = move || store::route().is_reader();
    let is_novel = move || matches!(store::route(), Route::NovelReader { .. });
    let win_r = win.clone();
    let win_close_dlg = win;

    view()
        .flex_1()
        .relative()
        .on_layout(move |bounds: &Bounds<Points>| {
            if bounds.size.width.0 > 0.0 {
                viewport_w.set(bounds.size.width.0);
            }
        })
        .bg(move || {
            if is_novel() {
                color(store::settings().novel_theme.bg_token())
            } else if is_reader() {
                AdaptiveColor::from(color("reader-canvas").dark)
            } else {
                theme().background
            }
        })
        .text_color(move || theme().foreground)
        // Main adaptive shell (Edge-to-Edge: top/bottom/side safe areas are handled per surface)
        .child(
            view()
                .flex_1()
                .w_full()
                .h_full()
                .pointer_events(move || {
                    if is_reader() {
                        PointerEvents::None
                    } else {
                        PointerEvents::Auto
                    }
                })
                .child(
                    when(compact_nav, move || mobile::compact_shell(mobile_search_open))
                        .otherwise(move || desktop::expanded_shell(is_mobile, mobile_search_open)),
                ),
        )
        // Full-bleed immersive reader overlay
        .child(when(is_reader, move || {
            let wn = win_r.clone();
            let wm = win_r.clone();
            view()
                .absolute()
                .inset_0()
                .z_index(40)
                .bg(move || {
                    if is_novel() {
                        color(store::settings().novel_theme.bg_token())
                    } else {
                        AdaptiveColor::from(color("reader-canvas").dark)
                    }
                })
                .child(
                    nsh_core::element::screen()
                        .hidden()
                        .status_bar(
                            StatusBarSetting::default()
                                .hidden(true)
                                .foreground(StatusBarStyle::Light),
                        ),
                )
                .child(
                    when(is_novel, move || views::novel_reader_screen(wn.clone()))
                        .otherwise(move || views::manga_reader_screen(wm.clone())),
                )
        }))
        // Global mobile action sheet layer
        .child(dynamic(move || {
            if let Some(sheet) = store::active_action_sheet() {
                let items = (sheet.items)();
                action_sheet(sheet.title, sheet.subtitle, items, || {
                    store::close_action_sheet();
                })
                .into_element()
            } else {
                view().into_element()
            }
        }))
        // Floating notices overlay (lifts clear of mobile floating dock and gesture bar)
        .child(
            view()
                .absolute()
                .inset_0()
                .pb(move || {
                    if is_mobile {
                        px(safe_insets().floating_dock_scroll_clearance())
                    } else {
                        px(0.0)
                    }
                })
                .z_index(60)
                .pointer_events(PointerEvents::BoxNone)
                .child(store::notices().overlay(move || {
                    !close_confirm_open.get()
                        && !store::about_open()
                        && store::active_action_sheet().is_none()
                })),
        )
        // About & updater dialog
        .child(when(store::about_open, || {
            about_dialog_with_tagline(
                crate::APP_META,
                move || SharedString::from(t("AppTagline")),
                store::update_status,
                || store::check_for_updates(crate::APP_META),
                || store::set_about_open(false),
            )
        }))
        // Desktop close-confirmation dialog
        .child(when(
            move || close_confirm_open.get(),
            move || {
                confirm_close_dialog(
                    close_confirm_open,
                    win_close_dlg.clone(),
                    crate::APP_META.name,
                    store::set_close_behavior,
                )
            },
        ))
}
