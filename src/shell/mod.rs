//! Dual-platform adaptive root shell for Matcha.
//!
//! - [`desktop`]: 48px hidden title bar, 208px Bookshelf-first sidebar, system tray & frameless reader chrome
//! - [`mobile`]: Edge-to-Edge notch-aware top bar, Explore underline subtabs + swipe, floating capsule 4-Tab dock
//!   with display R-corner & gesture-bar protection, and real hardware back-stack handling
//! - [`workspace`]: Kept-alive tab surfaces and full-screen Detail overlay

mod desktop;
mod mobile;
mod workspace;

use bento::shell::{
    ViewportClass, confirm_close_dialog, is_mobile_platform, mobile_aware_notice_overlay,
};
use bento::updater::about_dialog_with_tagline;
use nsh_core::element::desktop::current_window;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use crate::store::{self, Route};
use crate::ui::{
    SurfaceRole, TextRole, action_sheet, color, confirm_dialog, surface_color, t, text_color_role,
};
use crate::views;

pub fn screen() -> impl IntoElement {
    let is_mobile = is_mobile_platform();
    let win = current_window();
    let viewport_w = signal(if is_mobile { 400.0_f32 } else { 1160.0_f32 });
    let compact_nav = move || ViewportClass::from_width(viewport_w.get(), is_mobile).is_compact();
    let mobile_search_open = signal(false);
    let close_confirm_open = signal(false);

    let any_modal_open = move || {
        close_confirm_open.get()
            || store::about_open()
            || store::active_confirm_dialog().is_some()
            || store::active_action_sheet().is_some()
            || store::detail_more_sheet_open()
            || store::category_filter_sheet_open()
    };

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
        desktop::install_desktop_hooks(win.clone(), close_confirm_open, any_modal_open);
    }

    // Global Escape shortcut (recording isolation first, then sheets/modals/search/detail)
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
            if store::is_keymap_recording() {
                store::set_keymap_recording(false);
                return;
            }
            if store::close_confirm_dialog() {
                return;
            }
            if store::close_action_sheet() {
                return;
            }
            if store::close_detail_more_sheet() {
                return;
            }
            if store::close_category_filter_sheet() {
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
                surface_color(SurfaceRole::Base)
            }
        })
        .text_color(move || text_color_role(TextRole::Primary))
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
                    when(compact_nav, move || {
                        mobile::compact_shell(mobile_search_open)
                    })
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
                .child(dynamic(move || {
                    let lock = store::reader_orientation_lock();
                    nsh_base::nav_page()
                        .key(lock.as_key())
                        .hidden()
                        .status_bar(move || {
                            let light_fg = !is_novel() || store::settings().novel_theme.is_dark();
                            mochi::reader_immersive_status_bar(
                                store::reader_hud_visible(),
                                light_fg,
                                bento::motion::is_reduced_motion(),
                            )
                        })
                        .supported_orientations(lock.supported_orientations())
                }))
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
        // Global destructive-action confirmation dialog layer
        .child(dynamic(move || {
            if let Some(dlg) = store::active_confirm_dialog() {
                let on_confirm = std::rc::Rc::clone(&dlg.on_confirm);
                confirm_dialog(
                    400.0,
                    dlg.danger_icon,
                    dlg.title,
                    dlg.description,
                    None,
                    move || SharedString::from(t("Cancel")),
                    dlg.confirm_label,
                    dlg.confirm_kind,
                    || {
                        store::close_confirm_dialog();
                    },
                    move || {
                        store::close_confirm_dialog();
                        on_confirm();
                    },
                )
                .into_element()
            } else {
                view().into_element()
            }
        }))
        // Floating notices overlay (defaults to top-anchored via Bento NoticePosition::Top)
        .child(mobile_aware_notice_overlay(&store::notices(), move || {
            !any_modal_open() && !is_reader()
        }))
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
