//! Main desktop shell for Matcha:
//! - 48px hidden title bar (`title_bar_shell`) with Manga/Novel switch + global search + theme
//! - 208px sidebar (`发现 / 分类 / 排行 / 书架 / 历史 / 设置`)
//! - Full-bleed frameless immersive Manga & Novel readers

use bento::shell::{
    about_icon_button, bind_close_handler, remember_window_placement, title_bar_brand_clickable,
    title_bar_right_with_theme, title_bar_shell, CloseBehavior,
};
use bento::updater::{about_dialog, UpdateStatus};
use nsh_base::{input, theme};
use nsh_core::desktop::{
    TitleBarOptions, TitleBarStyle, WindowAttributes, WindowFrame, WindowFrameStyle, WindowMode,
};
use nsh_core::element::desktop::current_window;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use crate::db::models::ContentType;
use crate::store::{self, Route};
use crate::ui::{
    color, focus_ring, icons, radius, segmented_text_group, segmented_text_item,
    sidebar_nav_item_reactive, t,
};
use crate::views;

pub fn screen() -> impl IntoElement {
    let win = current_window();
    remember_window_placement(win.clone(), 960.0, 640.0);
    store::notices().install_auto_dismiss();
    bind_close_handler(win.clone(), || CloseBehavior::Exit, || {});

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
            |_| {
                if store::about_open() {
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

    view()
        .flex_1()
        .relative()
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
        .child(store::notices().overlay(move || !store::about_open() && !is_reader()))
        .child(when(store::about_open, || {
            about_dialog(
                crate::APP_META,
                store::update_status,
                || store::check_for_updates(crate::APP_META),
                || store::set_about_open(false),
            )
        }))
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
                .child(segmented_text_item(
                    || store::content_type() == ContentType::Manga,
                    move || SharedString::from(t("TypeManga")),
                    || store::set_content_type(ContentType::Manga),
                ))
                .child(segmented_text_item(
                    || store::content_type() == ContentType::Novel,
                    move || SharedString::from(t("TypeNovel")),
                    || store::set_content_type(ContentType::Novel),
                )),
        )
        .child(
            view()
                .w(px(260.0))
                .h(px(30.0))
                .px_2p5()
                .flex_row()
                .items_center()
                .gap_1p5()
                .rounded(radius)
                .border_1()
                .border_color(move || theme().input)
                .bg(move || theme().card)
                .child(icons::svg_icon(icons::SEARCH, 14.0, move || {
                    theme().muted_foreground
                }))
                .child(
                    input()
                        .flex_1()
                        .value(store::search_query)
                        .placeholder(move || t("SearchPlaceholder").to_owned())
                        .on_change(|v: &str| store::set_search_query(v))
                        .on_submit(|_: &str| store::submit_search())
                        .text_xs()
                        .text_color(move || theme().foreground)
                        .focus_visible(focus_ring),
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
    view().flex_1().min_w(px(0.0)).h_full().child(dynamic(|| match store::route() {
        Route::Discover => views::discover_screen().into_element(),
        Route::Category => views::category_screen().into_element(),
        Route::Rank => views::rank_screen().into_element(),
        Route::Bookshelf => views::bookshelf_screen().into_element(),
        Route::History => views::history_screen().into_element(),
        Route::Search => views::search_screen().into_element(),
        Route::Detail { .. } => views::detail_screen().into_element(),
        Route::Settings => views::settings_screen().into_element(),
        Route::MangaReader { .. } | Route::NovelReader { .. } => view().into_element(),
    }))
}
