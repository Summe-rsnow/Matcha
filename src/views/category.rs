//! Category browser screen with theme/region/ordering filters and paginated grid.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{action, compute_card_width, filter_chip, t, work_card_sized, ButtonKind};

const DEFAULT_VISIBLE_THEMES: usize = 16;

pub fn category_screen() -> impl IntoElement {
    let card_w = signal(168.0_f32);
    let scroll_ref = element_ref();
    let restored = stored(false);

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
        // Multi-row filter bars (no horizontal scrollbar)
        .child(
            view()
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
        .child(
            scroll()
                .element_ref(&scroll_ref)
                .flex_1()
                .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("category", e.offset.y.0))
                .on_layout(move |b: &Bounds<Points>| {
                    let next = compute_card_width(b.size.width.0);
                    if (card_w.get_untracked() - next).abs() > 1.5 {
                        card_w.set(next);
                    }
                    if !restored.get() {
                        restored.replace(true);
                        let y = store::scroll_offset("category");
                        if y > 0.5 {
                            scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                        }
                    }
                })
                .child(dynamic(move || {
                    let paged = store::cat_works();
                    let loading = store::cat_loading();
                    if loading && paged.items.is_empty() {
                        return view()
                            .py_12()
                            .items_center()
                            .child(
                                text(move || t("Loading"))
                                    .text_sm()
                                    .text_color(move || theme().muted_foreground),
                            )
                            .into_element();
                    }
                    if paged.items.is_empty() {
                        return view()
                            .py_12()
                            .items_center()
                            .child(
                                text(move || t("NoResults"))
                                    .text_sm()
                                    .text_color(move || theme().muted_foreground),
                            )
                            .into_element();
                    }
                    let has_more = paged.items.len() < paged.total;
                    let mut grid = view().w_full().flex_row().flex_wrap().gap_3();
                    for item in paged.items {
                        grid = grid.child(work_card_sized(item, None, move || card_w.get()));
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
                })),
        )
}
