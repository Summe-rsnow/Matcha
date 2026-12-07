//! Main desktop shell for Matcha:
//! - 48px hidden title bar (`title_bar_shell`) with Manga/Novel switch + global search + theme
//! - 208px sidebar (`发现 / 分类 / 排行 / 书架 / 历史 / 设置`)
//! - Full-bleed frameless immersive Manga & Novel readers

use bento::shell::{
    about_icon_button, autostart_tray_item, bind_close_handler, close_behavior_submenu,
    confirm_close_dialog, remember_window_placement, restore_and_focus_window,
    title_bar_brand_clickable, title_bar_right_with_theme, title_bar_shell,
};
use bento::updater::{about_dialog, UpdateStatus};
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
    color, content_type_icon, focus_ring, icons, search_input_with_submit, segmented_text_group,
    sidebar_nav_item_reactive, t, MOTION_FAST_MS,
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
    let win = current_window();
    remember_window_placement(win.clone(), 960.0, 640.0);
    store::notices().install_auto_dismiss();
    let close_confirm_open = signal(false);

    bind_close_handler(win.clone(), store::close_behavior_untracked, move || {
        close_confirm_open.set(true);
    });

    // System tray reflecting live downloads, CloseBehavior, and AutoStart
    {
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

    // Frameless chrome while in Manga/Novel reader
    {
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

    // Non-reader global shortcuts
    effect(move || {
        if matches!(
            store::route(),
            Route::MangaReader { .. } | Route::NovelReader { .. }
        ) {
            return;
        }
        on_key_with(
            "escape",
            KeyOptions { when: When::Always, ..Default::default() },
            move |_| {
                if close_confirm_open.get_untracked() {
                    close_confirm_open.set(false);
                } else if store::about_open() {
                    store::set_about_open(false);
                } else if matches!(store::route(), Route::Detail { .. }) {
                    store::go_back_from_detail();
                }
            },
        );
    });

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
        .bg(move || {
            if is_novel() {
                color(store::settings().novel_theme.bg_token())
            } else if is_reader() {
                color("reader-canvas")
            } else {
                theme().background
            }
        })
        .text_color(move || theme().foreground)
        .child(
            when(is_reader, move || {
                let wn = win_r.clone();
                let wm = win_r.clone();
                when(is_novel, move || views::novel_reader_screen(wn.clone()))
                    .otherwise(move || views::manga_reader_screen(wm.clone()))
            })
            .otherwise(|| {
                view()
                    .flex_1()
                    .child(title_bar())
                    .child(
                        view()
                            .flex_1()
                            .min_h(px(0.0))
                            .flex_row()
                            .child(sidebar())
                            .child(workspace()),
                    )
            }),
        )
        .child(store::notices().overlay(move || {
            !close_confirm_open.get() && !store::about_open() && !is_reader()
        }))
        .child(when(store::about_open, || {
            about_dialog(
                crate::APP_META,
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

fn title_bar() -> impl IntoElement {
    let left = title_bar_brand_clickable(crate::APP_META, || store::set_about_open(true));

    let center = view()
        .window_drag(false)
        .flex_row()
        .items_center()
        .gap_3()
        .child(
            segmented_text_group()
                .child(content_type_tab(ContentType::Manga, "TypeManga"))
                .child(content_type_tab(ContentType::Novel, "TypeNovel")),
        )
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

    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .relative()
        .child(
            view()
                .w_full()
                .h_full()
                .child(dynamic(move || match active_tab.get() {
                    Route::Discover => views::discover_screen().into_element(),
                    Route::Category => views::category_screen().into_element(),
                    Route::Rank => views::rank_screen().into_element(),
                    Route::Bookshelf => views::bookshelf_screen().into_element(),
                    Route::Downloads => views::downloads_screen().into_element(),
                    Route::History => views::history_screen().into_element(),
                    Route::Search => views::search_screen().into_element(),
                    Route::Settings => views::settings_screen().into_element(),
                    Route::Detail { .. }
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
