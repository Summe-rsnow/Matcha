//! Category browser screen with theme/region/ordering filters and paginated grid.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    filter_chip, metrics, page_horizontal_padding, paged_work_scroll_container, screen_toolbar, t,
};

const DEFAULT_VISIBLE_THEMES: usize = 16;

pub fn category_screen() -> impl IntoElement {
    let m = metrics();
    let card_w = signal(if m.is_mobile { 112.0_f32 } else { 168.0_f32 });
    let (pad_l, pad_r) = page_horizontal_padding();

    let mut page = view()
        .flex_1()
        .h_full()
        .pt(px(if m.is_mobile { 10.0 } else { m.page_padding }))
        .gap_3();

    if !m.is_mobile {
        page = page.child(screen_toolbar(
            text(move || t("NavCategory"))
                .role(AccessibilityRole::Header)
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
            view(),
            true,
        ));
    }

    page
        // Multi-row filter bars (no horizontal scrollbar)
        .child(
            view()
                .pl(px(pad_l))
                .pr(px(pad_r))
                .gap_2()
                .child(dynamic(move || {
                    let opts = store::filter_options();
                    let cur = store::cat_theme();
                    let expanded = store::cat_themes_expanded();
                    let total_themes = opts.themes.len();
                    let limit = if expanded || total_themes <= DEFAULT_VISIBLE_THEMES {
                        total_themes
                    } else {
                        DEFAULT_VISIBLE_THEMES
                    };
                    let mut row = view().w_full().flex_row().flex_wrap().items_center().gap_1p5();
                    for tag in opts.themes.into_iter().take(limit) {
                        let pw = tag.path_word.clone();
                        let active = cur == pw;
                        row = row.child(filter_chip(
                            move || active,
                            tag.name,
                            move || store::set_cat_theme(pw.clone()),
                        ));
                    }
                    if total_themes > DEFAULT_VISIBLE_THEMES {
                        row = row.child(filter_chip(
                            || false,
                            move || {
                                SharedString::from(if expanded {
                                    t("CategoryCollapseThemes")
                                } else {
                                    t("CategoryExpandThemes")
                                })
                            },
                            move || store::set_cat_themes_expanded(!store::cat_themes_expanded()),
                        ));
                    }
                    row
                }))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(dynamic(|| {
                            let opts = store::filter_options();
                            let cur = store::cat_region();
                            let mut row = view().flex_row().flex_wrap().items_center().gap_1p5();
                            for tag in opts.regions {
                                let pw = tag.path_word.clone();
                                let active = cur == pw;
                                row = row.child(filter_chip(
                                    move || active,
                                    tag.name,
                                    move || store::set_cat_region(pw.clone()),
                                ));
                            }
                            row
                        }))
                        .child(dynamic(|| {
                            let opts = store::filter_options();
                            let cur = store::cat_ordering();
                            let mut row = view().flex_row().flex_wrap().items_center().gap_1p5();
                            for tag in opts.orderings {
                                let pw = tag.path_word.clone();
                                let active = cur == pw;
                                row = row.child(filter_chip(
                                    move || active,
                                    tag.name,
                                    move || store::set_cat_ordering(pw.clone()),
                                ));
                            }
                            row
                        })),
                ),
        )
        .child(paged_work_scroll_container(
            "category",
            store::cat_works,
            store::cat_loading,
            None,
            false,
            card_w,
            || store::load_category_works(true),
        ))
}
