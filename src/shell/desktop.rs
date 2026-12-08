//! Desktop shell: hidden 48px title bar, 208px Bookshelf-first sidebar, system tray,
//! window placement persistence, and frameless reader window chrome.

use bento::shell::{
    about_icon_button, autostart_tray_item, bind_close_handler, close_behavior_submenu,
    remember_window_placement, restore_and_focus_window, title_bar_brand_clickable,
    title_bar_right_with_theme, title_bar_shell,
};
use bento::updater::UpdateStatus;
use nsh_base::theme;
use nsh_core::desktop::{
    TitleBarOptions, TitleBarStyle, WindowAttributes, WindowFrame, WindowFrameStyle, WindowMode,
};
use nsh_core::element::desktop::{quit, set_tray, tray, MenuItem, WindowRef};
use nsh_core::prelude::*;

use crate::db::models::ContentType;
use crate::store::{self, Route};
use crate::ui::{
    color, icons, search_input_with_submit, segmented_text_group, sidebar_nav_item_reactive, t,
    view_mode_toggle_button,
};

use super::{content_type_tab, mobile, workspace};

fn toggle_window_visibility(win: &WindowRef) {
    let visible_unminimized =
        untracked(|| win.state()).is_some_and(|st| st.visible && !st.minimized);
    if visible_unminimized {
        win.hide();
    } else {
        restore_and_focus_window(win);
    }
}

pub(super) fn install_desktop_hooks(win: WindowRef, close_confirm_open: Signal<bool>) {
    remember_window_placement(win.clone(), 960.0, 640.0);
    bind_close_handler(win.clone(), store::close_behavior_untracked, move || {
        close_confirm_open.set(true);
    });

    // System tray reflecting live downloads, CloseBehavior, and AutoStart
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
                    MenuItem::new(if is_zh { "退出 Matcha" } else { "Quit Matcha" }).on_select(quit),
                ]),
        );
    });
    cleanup(|| set_tray(None));

    // Frameless window chrome while inside Manga/Novel reader
    let win_chrome = win;
    let reader_chrome_active = stored(false);
    effect(move || {
        let in_reader = store::route().is_reader();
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

fn title_bar() -> impl IntoElement {
    let left = title_bar_brand_clickable(crate::APP_META, || store::set_about_open(true));

    let center = view()
        .window_drag(false)
        .flex_row()
        .items_center()
        .gap_3()
        .child(when(
            || store::route().is_explore(),
            || {
                segmented_text_group()
                    .child(content_type_tab(ContentType::Manga, "TypeManga"))
                    .child(content_type_tab(ContentType::Novel, "TypeNovel"))
            },
        ))
        .child(view_mode_toggle_button())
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
                    let total = store::bookshelf().len();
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

pub(super) fn expanded_shell(is_mobile: bool, mobile_search_open: Signal<bool>) -> impl IntoElement {
    view()
        .flex_1()
        .child(when(move || !is_mobile, title_bar))
        .child(when(
            move || is_mobile && !matches!(store::route(), Route::Detail { .. }),
            move || mobile::mobile_top_bar(mobile_search_open),
        ))
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .flex_row()
                .child(sidebar())
                .child(workspace::workspace()),
        )
}
