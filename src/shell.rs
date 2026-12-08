//! Main desktop shell for Matcha:
//! - 48px hidden title bar (`title_bar_shell`) with Manga/Novel switch + global search + theme
//! - 208px sidebar (`发现 / 分类 / 排行 / 书架 / 历史 / 设置`)
//! - Full-bleed frameless immersive Manga & Novel readers

use bento::shell::{
    about_icon_button, autostart_tray_item, bind_close_handler, close_behavior_submenu,
    confirm_close_dialog, is_mobile_platform, remember_window_placement, restore_and_focus_window,
    title_bar_brand_clickable, title_bar_right_with_theme, title_bar_shell,
};
use bento::updater::{about_dialog_with_tagline, UpdateStatus};
use nsh_base::{button as base_button, theme};
use nsh_core::desktop::{
    TitleBarOptions, TitleBarStyle, WindowAttributes, WindowFrame, WindowFrameStyle, WindowMode,
};
use nsh_core::element::desktop::{current_window, quit, set_tray, tray, MenuItem, WindowRef};
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use crate::db::models::ContentType;
use crate::store::{self, Route};
use crate::ui::{
    color, content_type_icon, focus_ring, icon_action, icons, search_input_with_submit,
    segmented_text_group, sidebar_nav_item_reactive, t, IconKind, MOTION_FAST_MS,
};
use crate::views;

fn toggle_window_visibility(win: &WindowRef) {
    let visible_unminimized =
        untracked(|| win.state()).is_some_and(|st| st.visible && !st.minimized);
    if visible_unminimized {
        win.hide();
    } else {
        restore_and_focus_window(win);
    }
}

pub fn screen() -> impl IntoElement {
    let is_mobile = is_mobile_platform();
    let win = current_window();
    let viewport_w = signal(if is_mobile { 400.0_f32 } else { 1160.0_f32 });
    let compact_nav = move || {
        let w = viewport_w.get();
        if is_mobile { w < 760.0 } else { w > 0.0 && w < 680.0 }
    };
    let mobile_search_open = signal(false);
    let mobile_drawer_open = signal(false);

    store::notices().install_auto_dismiss();
    let close_confirm_open = signal(false);

    if !is_mobile {
        remember_window_placement(win.clone(), 960.0, 640.0);
        bind_close_handler(win.clone(), store::close_behavior_untracked, move || {
            close_confirm_open.set(true);
        });
    }

    // Android / mobile hardware back button & swipe-back hierarchical navigation
    if is_mobile {
        on_back_press(move || {
            if mobile_drawer_open.get_untracked() {
                mobile_drawer_open.set(false);
                return true;
            }
            if store::about_open() {
                store::set_about_open(false);
                return true;
            }
            match store::route() {
                Route::MangaReader { .. } | Route::NovelReader { .. } => {
                    if !store::close_reader_popovers() {
                        store::go_back_from_reader();
                    }
                    true
                }
                Route::Detail { .. } => {
                    store::go_back_from_detail();
                    true
                }
                Route::Search | Route::History => {
                    store::navigate(Route::Bookshelf);
                    true
                }
                Route::Discover | Route::Category | Route::Rank | Route::Downloads | Route::Settings => {
                    store::navigate(Route::Bookshelf);
                    true
                }
                Route::Bookshelf => false,
            }
        });
    }

    // System tray reflecting live downloads, CloseBehavior, and AutoStart (desktop only)
    if !is_mobile {
        let win_tray = win.clone();
        let active_dls = computed(store::active_download_count);
        effect(move || {
            let behavior = store::close_behavior();
            let loc = store::locale();
            let is_zh = loc == crate::i18n::Locale::ZhCn;
            let dl_count = active_dls.get();

            let win_click = win_tray.clone();
            let win_toggle = win_tray.clone();
            let win_shelf = win_tray.clone();
            let win_dls = win_tray.clone();
            let win_about = win_tray.clone();

            let tooltip = if is_zh {
                if dl_count > 0 {
                    format!("Matcha v{} — 正在下载 {dl_count} 个任务", crate::APP_VERSION)
                } else {
                    format!("Matcha v{} — 在线漫画与轻小说阅读器", crate::APP_VERSION)
                }
            } else if dl_count > 0 {
                format!("Matcha v{} — Downloading {dl_count} item(s)", crate::APP_VERSION)
            } else {
                format!("Matcha v{} — Online Manga & Light Novel Reader", crate::APP_VERSION)
            };

            set_tray(
                tray()
                    .icon(icons::tray_icon_src())
                    .tooltip(tooltip)
                    .on_click(move |_| toggle_window_visibility(&win_click))
                    .menu([
                        MenuItem::new(if is_zh { "显示/隐藏窗口" } else { "Show / Hide Window" })
                            .on_select(move || toggle_window_visibility(&win_toggle)),
                        MenuItem::new(if is_zh { "本地书架" } else { "Bookshelf" }).on_select(
                            move || {
                                restore_and_focus_window(&win_shelf);
                                store::navigate(Route::Bookshelf);
                            },
                        ),
                        MenuItem::new(if is_zh { "本地下载" } else { "Downloads" }).on_select(
                            move || {
                                restore_and_focus_window(&win_dls);
                                store::navigate(Route::Downloads);
                            },
                        ),
                        MenuItem::new(if is_zh { "检查书架追更" } else { "Check Updates" })
                            .on_select(store::check_bookshelf_updates),
                        MenuItem::separator(),
                        autostart_tray_item(),
                        close_behavior_submenu(behavior, store::set_close_behavior),
                        MenuItem::separator(),
                        MenuItem::new(if is_zh { "关于 Matcha" } else { "About Matcha" }).on_select(
                            move || {
                                restore_and_focus_window(&win_about);
                                store::set_about_open(true);
                            },
                        ),
                        MenuItem::new(if is_zh { "退出 Matcha" } else { "Quit Matcha" })
                            .on_select(quit),
                    ]),
            );
        });
        cleanup(|| set_tray(None));
    }

    // Frameless chrome while in Manga/Novel reader (desktop only)
    if !is_mobile {
        let win_chrome = win.clone();
        let reader_chrome_active = stored(false);
        effect(move || {
            let in_reader = matches!(
                store::route(),
                Route::MangaReader { .. } | Route::NovelReader { .. }
            );
            if in_reader == reader_chrome_active.get() {
                return;
            }
            reader_chrome_active.replace(in_reader);
            let prev_bounds = untracked(|| win_chrome.state())
                .filter(|st| st.mode == WindowMode::Normal && !st.minimized)
                .map(|st| st.bounds);

            let mut tb = TitleBarOptions::default();
            let mut attrs = WindowAttributes::default();
            if in_reader {
                tb.style = TitleBarStyle::Default;
                tb.height = None;
                attrs.frame = Some(WindowFrameStyle::None);
            } else {
                tb.style = TitleBarStyle::Hidden;
                tb.height = Some(px(48.0));
                attrs.frame = Some(WindowFrameStyle::Default);
            }
            attrs.title_bar = Some(tb);
            win_chrome.set(attrs);
            if let Some(b) = prev_bounds {
                win_chrome.set_bounds(WindowFrame {
                    x: Some(b.origin.x),
                    y: Some(b.origin.y),
                    width: Some(b.size.width),
                    height: Some(b.size.height),
                    animated: None,
                });
            }
        });
    }

    // Non-reader global shortcuts (registered once; branches on untracked route)
    on_key_with(
        "escape",
        KeyOptions { when: When::Always, ..Default::default() },
        move |_| {
            let route = untracked(store::route);
            if matches!(route, Route::MangaReader { .. } | Route::NovelReader { .. }) {
                return;
            }
            if close_confirm_open.get_untracked() {
                close_confirm_open.set(false);
            } else if mobile_search_open.get_untracked() {
                mobile_search_open.set(false);
            } else if mobile_drawer_open.get_untracked() {
                mobile_drawer_open.set(false);
            } else if untracked(store::about_open) {
                store::set_about_open(false);
            } else if matches!(route, Route::Detail { .. }) {
                store::go_back_from_detail();
            }
        },
    );

    let is_reader = move || {
        matches!(
            store::route(),
            Route::MangaReader { .. } | Route::NovelReader { .. }
        )
    };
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
        .child(
            view()
                .flex_1()
                .w_full()
                .h_full()
                .p_safe_area()
                .pointer_events(move || {
                    if is_reader() {
                        PointerEvents::None
                    } else {
                        PointerEvents::Auto
                    }
                })
                .child(
                    when(compact_nav, move || {
                        let show_top_bar =
                            move || !matches!(store::route(), Route::Detail { .. });
                        let show_bottom_bar =
                            move || !matches!(store::route(), Route::Detail { .. });
                        let show_explore_subtabs = move || {
                            matches!(
                                store::route(),
                                Route::Discover | Route::Category | Route::Rank
                            )
                        };
                        view()
                            .flex_1()
                            .relative()
                            .child(when(show_top_bar, move || {
                                mobile_top_bar(mobile_search_open, mobile_drawer_open)
                            }))
                            .child(when(show_explore_subtabs, mobile_explore_subtabs))
                            .child({
                                let swipe_start_x = std::rc::Rc::new(std::cell::Cell::new(None::<f32>));
                                let swipe_last_x = std::rc::Rc::new(std::cell::Cell::new(None::<f32>));
                                let sx_g = std::rc::Rc::clone(&swipe_start_x);
                                let lx_g = std::rc::Rc::clone(&swipe_last_x);
                                let lx_m = std::rc::Rc::clone(&swipe_last_x);
                                let sx_r = std::rc::Rc::clone(&swipe_start_x);
                                let lx_r = std::rc::Rc::clone(&swipe_last_x);
                                let sx_t = std::rc::Rc::clone(&swipe_start_x);
                                let lx_t = std::rc::Rc::clone(&swipe_last_x);

                                view()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .claim_touches(TouchClaim::on_move().capture().ask(
                                        move |req: &ClaimRequest| {
                                            if !matches!(
                                                untracked(store::route),
                                                Route::Discover | Route::Category | Route::Rank
                                            ) {
                                                return;
                                            }
                                            let dx = req.event.gesture.delta.x.0.abs();
                                            let dy = req.event.gesture.delta.y.0.abs();
                                            if dx > 8.0 && dx > dy * 1.15 {
                                                req.claim();
                                            }
                                        },
                                    ))
                                    .keep_touches(true)
                                    .on_responder_grant(move |e: &ResponderEvent| {
                                        sx_g.set(Some(e.page.x.0));
                                        lx_g.set(Some(e.page.x.0));
                                    })
                                    .on_responder_move(move |e: &ResponderEvent| {
                                        lx_m.set(Some(e.page.x.0));
                                    })
                                    .on_responder_release(move |e: &ResponderEvent| {
                                        let fallback_dx = match (sx_r.take(), lx_r.take()) {
                                            (Some(s), Some(l)) => l - s,
                                            _ => 0.0,
                                        };
                                        let cur = untracked(store::route);
                                        if !matches!(
                                            cur,
                                            Route::Discover | Route::Category | Route::Rank
                                        ) {
                                            return;
                                        }
                                        let dx = if e.gesture.delta.x.0.abs() > fallback_dx.abs() {
                                            e.gesture.delta.x.0
                                        } else {
                                            fallback_dx
                                        };
                                        let dy = e.gesture.delta.y.0;
                                        let vx = e.gesture.vx;
                                        if (dx.abs() >= 36.0 || vx.abs() >= 300.0)
                                            && dx.abs() > dy.abs() * 1.1
                                        {
                                            let next = if dx < 0.0 {
                                                match cur {
                                                    Route::Discover => Some(Route::Category),
                                                    Route::Category => Some(Route::Rank),
                                                    _ => None,
                                                }
                                            } else {
                                                match cur {
                                                    Route::Rank => Some(Route::Category),
                                                    Route::Category => Some(Route::Discover),
                                                    _ => None,
                                                }
                                            };
                                            if let Some(target) = next {
                                                spawn(async move { store::navigate(target) });
                                            }
                                        }
                                    })
                                    .on_responder_terminate(move |_: &ResponderEvent| {
                                        sx_t.set(None);
                                        lx_t.set(None);
                                    })
                                    .child(workspace())
                            })
                            .child(when(show_bottom_bar, mobile_bottom_bar))
                    })
                    .otherwise(move || {
                        view()
                            .flex_1()
                            .child(when(move || !is_mobile, title_bar))
                            .child(when(
                                move || is_mobile && !matches!(store::route(), Route::Detail { .. }),
                                move || mobile_top_bar(mobile_search_open, mobile_drawer_open),
                            ))
                            .child(
                                view()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .flex_row()
                                    .child(sidebar())
                                    .child(workspace()),
                            )
                    }),
                ),
        )
        .child(when(
            move || mobile_drawer_open.get() && !is_reader(),
            move || mobile_drawer(mobile_drawer_open),
        ))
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
        .child(
            view()
                .absolute()
                .inset_0()
                .z_index(60)
                .pointer_events(PointerEvents::BoxNone)
                .child(store::notices().overlay(move || {
                    !close_confirm_open.get() && !store::about_open()
                })),
        )
        .child(when(store::about_open, || {
            about_dialog_with_tagline(
                crate::APP_META,
                move || SharedString::from(t("AppTagline")),
                store::update_status,
                || store::check_for_updates(crate::APP_META),
                || store::set_about_open(false),
            )
        }))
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

fn content_type_tab(ct: ContentType, label_key: &'static str) -> impl IntoElement {
    let active = move || store::content_type() == ct;
    base_button()
        .on_press(move || store::set_content_type(ct))
        .selected(active)
        .h(px(26.0))
        .px_2p5()
        .flex_row()
        .items_center()
        .gap_1p5()
        .rounded(px(6.0))
        .style_when(active, |s| s.bg(move || theme().card))
        .hover(move |s| {
            s.bg(move || {
                if active() {
                    theme().card
                } else {
                    theme().accent
                }
            })
        })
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
                        s.font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().foreground)
                    } else {
                        s.text_color(move || theme().muted_foreground)
                    }
                }),
        )
}

fn mobile_top_bar(search_open: Signal<bool>, drawer_open: Signal<bool>) -> impl IntoElement {
    view()
        .w_full()
        .bg(move || theme().sidebar)
        .border_b_1()
        .border_color(move || color("sidebar-border"))
        .px_2p5()
        .py_1()
        .gap_1p5()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(icon_action(
                            IconKind::Subtle,
                            icons::LIST,
                            "Menu",
                            move || drawer_open.set(true),
                        ))
                        .child(when(
                            || {
                                matches!(
                                    store::route(),
                                    Route::Discover | Route::Category | Route::Rank
                                )
                            },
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
                                .gap_1p5()
                                .child(icons::brand_mark(18.0))
                                .child(
                                    text("Matcha")
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                )
                        })),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(icon_action(
                            IconKind::Subtle,
                            icons::SEARCH,
                            "Search",
                            move || search_open.update(|v| *v = !*v),
                        ))
                        .child(icon_action(
                            IconKind::Subtle,
                            icons::CLOCK,
                            "History",
                            || store::navigate(Route::History),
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

fn mobile_drawer(drawer_open: Signal<bool>) -> impl IntoElement {
    let nav_to = move |r: Route| {
        drawer_open.set(false);
        store::navigate(r);
    };

    view()
        .absolute()
        .inset_0()
        .z_index(35)
        .flex_row()
        .child(
            view()
                .w(px(252.0))
                .h_full()
                .bg(move || theme().sidebar)
                .border_r_1()
                .border_color(move || color("sidebar-border"))
                .p_3()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .pb_2()
                        .border_b_1()
                        .border_color(move || color("sidebar-border"))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(icons::brand_mark(22.0))
                                .child(
                                    text("Matcha")
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                ),
                        )
                        .child(icon_action(
                            IconKind::Subtle,
                            icons::CLOSE,
                            "Close",
                            move || drawer_open.set(false),
                        )),
                )
                .child(sidebar_nav_item_reactive(
                    || matches!(store::route(), Route::Bookshelf),
                    icons::BOOKMARK,
                    move || SharedString::from(t("NavBookshelf")),
                    || {
                        let u = store::bookshelf_update_count();
                        if u > 0 {
                            Some(u)
                        } else {
                            let total = store::bookshelf().len();
                            if total > 0 { Some(total) } else { None }
                        }
                    },
                    move || nav_to(Route::Bookshelf),
                ))
                .child(sidebar_nav_item_reactive(
                    || matches!(store::route(), Route::Discover),
                    icons::COMPASS,
                    move || SharedString::from(t("NavDiscover")),
                    || None,
                    move || nav_to(Route::Discover),
                ))
                .child(sidebar_nav_item_reactive(
                    || matches!(store::route(), Route::Category),
                    icons::LAYOUT_GRID,
                    move || SharedString::from(t("NavCategory")),
                    || None,
                    move || nav_to(Route::Category),
                ))
                .child(sidebar_nav_item_reactive(
                    || matches!(store::route(), Route::Rank),
                    icons::FLAME,
                    move || SharedString::from(t("NavRank")),
                    || None,
                    move || nav_to(Route::Rank),
                ))
                .child(sidebar_nav_item_reactive(
                    || matches!(store::route(), Route::Downloads),
                    icons::DOWNLOAD,
                    move || SharedString::from(t("NavDownloads")),
                    || {
                        let active = store::active_download_count();
                        if active > 0 {
                            Some(active)
                        } else {
                            let total = store::downloads().len();
                            if total > 0 { Some(total) } else { None }
                        }
                    },
                    move || nav_to(Route::Downloads),
                ))
                .child(sidebar_nav_item_reactive(
                    || matches!(store::route(), Route::History),
                    icons::CLOCK,
                    move || SharedString::from(t("NavHistory")),
                    || None,
                    move || nav_to(Route::History),
                ))
                .child(view().flex_1())
                .child(sidebar_nav_item_reactive(
                    || matches!(store::route(), Route::Settings),
                    icons::SETTINGS,
                    move || SharedString::from(t("NavSettings")),
                    || None,
                    move || nav_to(Route::Settings),
                ))
                .child(
                    view()
                        .pt_2()
                        .border_t_1()
                        .border_color(move || color("sidebar-border"))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(format!("v{}", crate::APP_VERSION))
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(about_icon_button(
                            crate::APP_META,
                            || match store::update_status() {
                                UpdateStatus::Available(info) => Some(info.version),
                                _ => None,
                            },
                            move || {
                                drawer_open.set(false);
                                store::set_about_open(true);
                            },
                        )),
                ),
        )
        .child(
            view()
                .flex_1()
                .h_full()
                .bg(move || color("scrim"))
                .on_press(move || drawer_open.set(false)),
        )
}

fn explore_underline_tab(
    active: impl Fn() -> bool + Copy + 'static,
    label_key: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    base_button()
        .on_press(on_press)
        .px_3p5()
        .pt_1p5()
        .pb_1()
        .items_center()
        .gap_1()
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
        .child(
            view()
                .w(px(22.0))
                .h(px(2.5))
                .rounded_full()
                .bg(move || {
                    if active() {
                        theme().primary
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                }),
        )
}

fn mobile_explore_subtabs() -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_center()
        .gap_4()
        .px_3()
        .bg(move || theme().background)
        .border_b_1()
        .border_color(move || theme().border)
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
        ))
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
        .px_4()
        .py_1p5()
        .rounded_full()
        .items_center()
        .justify_center()
        .gap_0p5()
        .style_when(active, |s| s.bg(move || theme().accent))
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

fn mobile_bottom_bar() -> impl IntoElement {
    let vis = store::mobile_bottom_bar_visible;
    view()
        .absolute()
        .bottom(px(14.0))
        .left_0()
        .right_0()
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
                .translate_y(move || if vis() { px(0.0) } else { px(96.0) })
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
                    || {
                        matches!(
                            store::route(),
                            Route::Discover | Route::Category | Route::Rank
                        )
                    },
                    icons::COMPASS,
                    "NavDiscover",
                    || None,
                    || {
                        if !matches!(
                            store::route(),
                            Route::Discover | Route::Category | Route::Rank
                        ) {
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

fn title_bar() -> impl IntoElement {
    let left = title_bar_brand_clickable(crate::APP_META, || store::set_about_open(true));

    let center = view()
        .window_drag(false)
        .flex_row()
        .items_center()
        .gap_3()
        .child(when(
            || {
                matches!(
                    store::route(),
                    Route::Discover | Route::Category | Route::Rank
                )
            },
            || {
                segmented_text_group()
                    .child(content_type_tab(ContentType::Manga, "TypeManga"))
                    .child(content_type_tab(ContentType::Novel, "TypeNovel"))
            },
        ))
        .child(
            view().w(px(260.0)).child(search_input_with_submit(
                store::search_query,
                move || t("SearchPlaceholder").to_owned(),
                move || SharedString::from(t("SearchPlaceholder")),
                |v: &str| store::set_search_query(v),
                |_: &str| store::submit_search(),
                || store::set_search_query(""),
            )),
        );

    let right_actions = view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(about_icon_button(
            crate::APP_META,
            || match store::update_status() {
                UpdateStatus::Available(info) => Some(info.version),
                _ => None,
            },
            || store::set_about_open(true),
        ));

    let right = title_bar_right_with_theme(right_actions, store::theme_mode, store::set_theme_mode);
    title_bar_shell(48.0, left, center, right).bg(move || theme().sidebar)
}

fn sidebar() -> impl IntoElement {
    view()
        .w(px(208.0))
        .flex_shrink_0()
        .h_full()
        .bg(move || theme().sidebar)
        .border_r_1()
        .border_color(move || color("sidebar-border"))
        .p_3()
        .gap_1()
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Discover),
            icons::COMPASS,
            move || SharedString::from(t("NavDiscover")),
            || None,
            || store::navigate(Route::Discover),
        ))
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Category),
            icons::LAYOUT_GRID,
            move || SharedString::from(t("NavCategory")),
            || None,
            || store::navigate(Route::Category),
        ))
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Rank),
            icons::FLAME,
            move || SharedString::from(t("NavRank")),
            || None,
            || store::navigate(Route::Rank),
        ))
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Bookshelf),
            icons::BOOKMARK,
            move || SharedString::from(t("NavBookshelf")),
            || {
                let u = store::bookshelf_update_count();
                if u > 0 {
                    Some(u)
                } else {
                    let total = store::bookshelf().len();
                    if total > 0 { Some(total) } else { None }
                }
            },
            || store::navigate(Route::Bookshelf),
        ))
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Downloads),
            icons::DOWNLOAD,
            move || SharedString::from(t("NavDownloads")),
            || {
                let active = store::active_download_count();
                if active > 0 {
                    Some(active)
                } else {
                    let total = store::downloads().len();
                    if total > 0 { Some(total) } else { None }
                }
            },
            || store::navigate(Route::Downloads),
        ))
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::History),
            icons::CLOCK,
            move || SharedString::from(t("NavHistory")),
            || None,
            || store::navigate(Route::History),
        ))
        .child(view().flex_1())
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Settings),
            icons::SETTINGS,
            move || SharedString::from(t("NavSettings")),
            || None,
            || store::navigate(Route::Settings),
        ))
}

fn workspace() -> impl IntoElement {
    let active_tab = computed(store::active_tab_route);
    let is_detail = move || matches!(store::route(), Route::Detail { .. });

    // Keep Discover / Category / Rank mounted once visited so swiping between them
    // (发现 ↔ 分类 ↔ 排行) never unmounts/remounts heavy image grids or triggers layout storms.
    let visited_cat = signal(false);
    let visited_rank = signal(false);
    effect(move || match active_tab.get() {
        Route::Category => visited_cat.set(true),
        Route::Rank => visited_rank.set(true),
        _ => {}
    });

    let is_explore = move || {
        matches!(
            active_tab.get(),
            Route::Discover | Route::Category | Route::Rank
        )
    };

    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .relative()
        .child(
            view()
                .w_full()
                .h_full()
                .style_when(move || active_tab.get() != Route::Discover, |s| s.hidden())
                .child(views::discover_screen()),
        )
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
                .style_when(is_explore, |s| s.hidden())
                .child(dynamic(move || match active_tab.get() {
                    Route::Bookshelf => views::bookshelf_screen().into_element(),
                    Route::Downloads => views::downloads_screen().into_element(),
                    Route::History => views::history_screen().into_element(),
                    Route::Search => views::search_screen().into_element(),
                    Route::Settings => views::settings_screen().into_element(),
                    Route::Discover
                    | Route::Category
                    | Route::Rank
                    | Route::Detail { .. }
                    | Route::MangaReader { .. }
                    | Route::NovelReader { .. } => view().into_element(),
                })),
        )
        .child(when(is_detail, || {
            view()
                .absolute()
                .inset_0()
                .z_index(10)
                .bg(move || theme().background)
                .child(views::detail_screen())
        }))
}
