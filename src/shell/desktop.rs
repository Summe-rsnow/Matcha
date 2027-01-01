//! Desktop shell: hidden 48px title bar, 208px Bookshelf-first sidebar, system tray,
//! window placement persistence, desktop keymap, and frameless reader window chrome.

use bento::hotkey::toggle_window_visibility;
use bento::keymap::{actions as keymap_actions, bind_desktop_keymap};
use bento::shell::{
    about_icon_button, autostart_tray_item, bind_close_handler, close_behavior_submenu,
    effective_safe_insets, remember_window_placement, restore_and_focus_window,
    title_bar_brand_clickable, title_bar_right_with_theme, title_bar_shell,
    toggle_window_fullscreen,
};
use bento::updater::UpdateStatus;
use mochi::hud::bind_frameless_reader_chrome;
use nsh_base::theme;
use nsh_core::element::desktop::{MenuItem, Tray, WindowRef, quit, set_tray, tray};
use nsh_core::prelude::*;

use crate::store::{self, Route};
use crate::ui::{
    color, content_type_switcher, icons, search_input_with_submit, sidebar_nav_item_reactive, t,
    view_mode_toggle_button,
};

use super::{mobile, workspace};

pub(super) fn install_desktop_hooks(
    win: WindowRef,
    close_confirm_open: Signal<bool>,
    any_modal_open: impl Fn() -> bool + Copy + 'static,
) {
    remember_window_placement(win.clone(), 960.0, 640.0);
    bind_close_handler(win.clone(), store::close_behavior_untracked, move || {
        close_confirm_open.set(true);
    });

    // System tray: rebuild menu dynamically on `on_menu_open`; only react to locale and
    // coarse download count for tooltip text so `CloseBehavior` updates never interrupt open menus.
    let win_tray = win.clone();
    let active_dls = computed(store::active_download_count);
    effect(move || {
        let _ = store::locale();
        let _ = active_dls.get();
        set_tray(build_matcha_tray(win_tray.clone()));
    });
    cleanup(|| set_tray(None));

    // Frameless window chrome while inside Manga/Novel reader
    bind_frameless_reader_chrome(win.clone(), || store::route().is_reader());

    // Scoped Desktop Keymap (`matcha.keymap.v1`, `When::Auto` IME safety, NO `F11`).
    let win_keymap = win;
    bind_desktop_keymap(
        store::desktop_keymap(),
        || {
            if store::route().is_reader() {
                vec!["reader".to_owned()]
            } else {
                vec!["main".to_owned()]
            }
        },
        any_modal_open,
        move |action_id| match action_id {
            keymap_actions::APP_SETTINGS => {
                if !store::route().is_reader() {
                    let _ = store::close_action_sheet();
                    store::set_about_open(false);
                    store::navigate(Route::Settings);
                }
            }
            keymap_actions::SEARCH_FOCUS => {
                if !store::route().is_reader() {
                    store::request_search_focus();
                }
            }
            keymap_actions::APP_REFRESH => {
                if !store::route().is_reader() {
                    store::refresh_current_view();
                }
            }
            keymap_actions::NAVIGATION_BACK => match store::route() {
                Route::MangaReader { .. } | Route::NovelReader { .. } => {
                    store::go_back_from_reader()
                }
                Route::Detail { .. } => store::go_back_from_detail(),
                Route::Bookshelf => {}
                _ => store::navigate(Route::Bookshelf),
            },
            keymap_actions::WINDOW_FULLSCREEN => {
                toggle_window_fullscreen(&win_keymap);
            }
            keymap_actions::READER_NEXT_PAGE => match store::route() {
                Route::MangaReader { .. } => store::manga_step_page(1),
                Route::NovelReader { .. } => store::novel_step_page(1),
                _ => {}
            },
            keymap_actions::READER_PREVIOUS_PAGE => match store::route() {
                Route::MangaReader { .. } => store::manga_step_page(-1),
                Route::NovelReader { .. } => store::novel_step_page(-1),
                _ => {}
            },
            keymap_actions::READER_TOGGLE_HUD if store::route().is_reader() => {
                store::toggle_reader_hud();
            }
            _ => {}
        },
    );
}

fn build_matcha_tray(win_tray: WindowRef) -> Tray {
    let behavior = untracked(store::close_behavior);
    let loc = untracked(store::locale);
    let dl_count = untracked(store::active_download_count);

    let win_click = win_tray.clone();
    let win_toggle = win_tray.clone();
    let win_shelf = win_tray.clone();
    let win_dls = win_tray.clone();
    let win_about = win_tray.clone();
    let win_open = win_tray;

    let dl_count_s = dl_count.to_string();
    let tooltip = if dl_count > 0 {
        crate::i18n::tf(
            loc,
            "TrayTooltipDownloading",
            &[("version", crate::APP_VERSION), ("count", &dl_count_s)],
        )
    } else {
        crate::i18n::tf(loc, "TrayTooltipIdle", &[("version", crate::APP_VERSION)])
    };

    tray()
        .icon(icons::tray_icon_src())
        .tooltip(tooltip)
        .on_click(move |_| toggle_window_visibility(&win_click))
        .on_menu_open(move || {
            set_tray(build_matcha_tray(win_open.clone()));
        })
        .menu([
            MenuItem::new(crate::i18n::t(loc, "TrayShowHide"))
                .on_select(move || toggle_window_visibility(&win_toggle)),
            MenuItem::new(crate::i18n::t(loc, "TrayBookshelf")).on_select(move || {
                restore_and_focus_window(&win_shelf);
                store::navigate(Route::Bookshelf);
            }),
            MenuItem::new(crate::i18n::t(loc, "TrayDownloads")).on_select(move || {
                restore_and_focus_window(&win_dls);
                store::navigate(Route::Downloads);
            }),
            MenuItem::new(crate::i18n::t(loc, "TrayCheckUpdates"))
                .on_select(store::check_bookshelf_updates),
            MenuItem::separator(),
            autostart_tray_item(),
            close_behavior_submenu(behavior, store::set_close_behavior),
            MenuItem::separator(),
            MenuItem::new(crate::i18n::t(loc, "TrayAbout")).on_select(move || {
                restore_and_focus_window(&win_about);
                store::set_about_open(true);
            }),
            MenuItem::new(crate::i18n::t(loc, "TrayQuit")).on_select(quit),
        ])
}

fn title_bar() -> impl IntoElement {
    let left = title_bar_brand_clickable(crate::APP_META, || store::set_about_open(true));
    let search_ref = element_ref();
    let sr_effect = search_ref;
    effect(move || {
        if store::search_focus_seq() > 0 {
            let sr = sr_effect;
            spawn(async move {
                sr.focus();
            });
        }
    });

    let center = view()
        .window_drag(false)
        .flex_row()
        .items_center()
        .gap_3()
        .child(when(|| store::route().is_explore(), content_type_switcher))
        .child(when(
            || {
                matches!(
                    store::route(),
                    Route::Bookshelf
                        | Route::Discover
                        | Route::Category
                        | Route::Rank
                        | Route::Search
                )
            },
            view_mode_toggle_button,
        ))
        .child(
            view().w(px(260.0)).child(
                search_input_with_submit(
                    store::search_query,
                    move || t("SearchPlaceholder").to_owned(),
                    move || SharedString::from(t("SearchPlaceholder")),
                    |v: &str| store::set_search_query(v),
                    |_: &str| store::submit_search(),
                    || store::set_search_query(""),
                )
                .element_ref(&search_ref)
                .test_id("desktop-search-input"),
            ),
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

fn sidebar(is_mobile: bool) -> impl IntoElement {
    let is_detail = store::is_detail_mounted;
    view()
        .w(px(208.0))
        .flex_shrink_0()
        .h_full()
        .bg(move || theme().sidebar)
        .border_r_1()
        .border_color(move || color("sidebar-border"))
        // On mobile/tablet expanded layouts, `mobile_top_bar` hides on Detail; pad the sidebar
        // below the status bar / cutout (and keep bottom & left safe-area clearance).
        .pt(move || {
            if is_mobile && is_detail() {
                px(effective_safe_insets().top + 12.0)
            } else {
                px(12.0)
            }
        })
        .pr_3()
        .pb(move || {
            if is_mobile {
                px(effective_safe_insets().bottom.max(12.0))
            } else {
                px(12.0)
            }
        })
        .pl(move || {
            if is_mobile {
                px(effective_safe_insets().horizontal_safe_margin(12.0).0)
            } else {
                px(12.0)
            }
        })
        .gap_1()
        // Bookshelf first — matches unified root-screen mental model
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Bookshelf),
            icons::BOOKMARK,
            move || SharedString::from(t("NavBookshelf")),
            || {
                let u = store::bookshelf_update_count();
                if u > 0 {
                    Some(u)
                } else {
                    let total = store::bookshelf_count();
                    if total > 0 { Some(total) } else { None }
                }
            },
            || store::navigate(Route::Bookshelf),
        ))
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Discover),
            icons::COMPASS,
            move || SharedString::from(t("NavDiscover")),
            || None,
            || store::on_explore_tab_tap(Route::Discover),
        ))
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Category),
            icons::LAYOUT_GRID,
            move || SharedString::from(t("NavCategory")),
            || None,
            || store::on_explore_tab_tap(Route::Category),
        ))
        .child(sidebar_nav_item_reactive(
            || matches!(store::route(), Route::Rank),
            icons::FLAME,
            move || SharedString::from(t("NavRank")),
            || None,
            || store::on_explore_tab_tap(Route::Rank),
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
                    let total = store::downloads_count();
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

pub(super) fn expanded_shell(
    is_mobile: bool,
    mobile_search_open: Signal<bool>,
) -> impl IntoElement {
    let is_detail = store::is_detail_mounted;
    view()
        .flex_1()
        .child(when(move || !is_mobile, title_bar))
        .child(when(
            move || is_mobile && !is_detail(),
            move || mobile::mobile_top_bar(mobile_search_open),
        ))
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .flex_row()
                .child(sidebar(is_mobile))
                .child(workspace::workspace()),
        )
}
