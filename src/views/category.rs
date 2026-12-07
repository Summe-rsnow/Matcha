//! Category browser screen with theme/region/ordering filters and paginated grid.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{action, filter_chip, t, work_card, ButtonKind};

pub fn category_screen() -> impl IntoElement {
    view()
        .flex_1()
        .h_full()
        .p_5()
        .gap_3()
        .child(
            text(move || t("NavCategory"))
                .role(AccessibilityRole::Header)
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        // Filter bars
        .child(
            view()
                .gap_2()
                .child(scroll().horizontal().child(dynamic(|| {
                    let opts = store::filter_options();
                    let cur = store::cat_theme();
                    let mut row = view().flex_row().items_center().gap_1p5();
                    for tag in opts.themes {
                        let pw = tag.path_word.clone();
                        let active = cur == pw;
                        row = row.child(filter_chip(
                            move || active,
                            tag.name,
                            move || store::set_cat_theme(pw.clone()),
                        ));
                    }
                    row
                })))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(dynamic(|| {
                            let opts = store::filter_options();
                            let cur = store::cat_region();
                            let mut row = view().flex_row().items_center().gap_1p5();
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
                            let mut row = view().flex_row().items_center().gap_1p5();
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
        .child(scroll().flex_1().child(dynamic(|| {
            let paged = store::cat_works();
            let loading = store::cat_loading();
            if loading && paged.items.is_empty() {
                return view()
                    .py_12()
                    .items_center()
                    .child(text(move || t("Loading")).text_sm().text_color(move || theme().muted_foreground))
                    .into_element();
            }
            if paged.items.is_empty() {
                return view()
                    .py_12()
                    .items_center()
                    .child(text(move || t("NoResults")).text_sm().text_color(move || theme().muted_foreground))
                    .into_element();
            }
            let has_more = paged.items.len() < paged.total;
            let mut grid = view().w_full().flex_row().flex_wrap().gap_3();
            for item in paged.items {
                grid = grid.child(work_card(item, None));
            }
            view()
                .w_full()
                .gap_4()
                .pb_6()
                .child(grid)
                .child(when(move || has_more, || {
                    view().w_full().items_center().child(action(
                        ButtonKind::Secondary,
                        move || SharedString::from(t("LoadMore")),
                        || store::load_category_works(true),
                    ))
                }))
                .into_element()
        })))
}
