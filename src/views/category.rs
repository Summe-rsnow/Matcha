//! Category browser screen with theme/region/ordering filters and paginated grid.

use bento::shell::horizontal_fading_scroll;
use bento::ui::bottom_sheet;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    ButtonKind, TextRole, action_sm, filter_chip, filter_chips_skeleton, metrics,
    page_horizontal_padding, paged_work_scroll_container_with_header, screen_toolbar, t,
    text_color_role,
};

const DEFAULT_VISIBLE_THEMES: usize = 16;

pub fn category_screen() -> impl IntoElement {
    let m = metrics();
    let card_w = signal(if m.is_mobile { 112.0_f32 } else { 168.0_f32 });
    let theme_tags = computed(|| store::filter_options().themes);
    let region_tags = computed(|| store::filter_options().regions);
    let ordering_tags = computed(|| store::filter_options().orderings);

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
                .text_color(move || text_color_role(TextRole::Primary)),
            view(),
            true,
        ));
    }

    let filter_sheet_open = signal(false);

    // On mobile, collapse multi-row filters behind a compact horizontal fading strip + bottom sheet.
    let filter_bars = if m.is_mobile {
        view()
            .w_full()
            .gap_1p5()
            .child(
                horizontal_fading_scroll(14.0).w_full().child(
                    view()
                        .pl(move || px(page_horizontal_padding().0))
                        .pr(move || px(page_horizontal_padding().1))
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(filter_chip(
                            move || {
                                !store::cat_theme().is_empty() || !store::cat_region().is_empty()
                            },
                            move || SharedString::from(t("FilterButton")),
                            move || filter_sheet_open.set(true),
                        ))
                        .child(dynamic(move || {
                            let tags = ordering_tags.get();
                            let mut row = view().flex_row().items_center().gap_1p5();
                            for tag in tags {
                                let pw = tag.path_word.clone();
                                let pw_sel = pw.clone();
                                let selected = computed(move || store::cat_ordering() == pw_sel);
                                row = row.child(filter_chip(
                                    move || selected.get(),
                                    tag.name,
                                    move || store::set_cat_ordering(pw.clone()),
                                ));
                            }
                            row
                        })),
                ),
            )
            .child(bottom_sheet(
                move || filter_sheet_open.get(),
                move |open| filter_sheet_open.set(open),
                move || SharedString::from(t("FilterButton")),
                None,
                0.78,
                move || {
                    view()
                        .w_full()
                        .gap_3()
                        .child(dynamic(move || {
                            let themes = theme_tags.get();
                            if themes.is_empty() && store::filter_opts_loading() {
                                return filter_chips_skeleton().into_element();
                            }
                            let expanded = store::cat_themes_expanded();
                            let total_themes = themes.len();
                            let limit = if expanded || total_themes <= DEFAULT_VISIBLE_THEMES {
                                total_themes
                            } else {
                                DEFAULT_VISIBLE_THEMES
                            };
                            let mut row = view()
                                .w_full()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5();
                            for tag in themes.into_iter().take(limit) {
                                let pw = tag.path_word.clone();
                                let pw_sel = pw.clone();
                                let selected = computed(move || store::cat_theme() == pw_sel);
                                row = row.child(filter_chip(
                                    move || selected.get(),
                                    tag.name,
                                    move || store::set_cat_theme(pw.clone()),
                                ));
                            }
                            if total_themes > DEFAULT_VISIBLE_THEMES {
                                row =
                                    row.child(filter_chip(
                                        || false,
                                        move || {
                                            SharedString::from(if expanded {
                                                t("CategoryCollapseThemes")
                                            } else {
                                                t("CategoryExpandThemes")
                                            })
                                        },
                                        move || {
                                            store::set_cat_themes_expanded(
                                                !store::cat_themes_expanded(),
                                            )
                                        },
                                    ));
                            }
                            row.into_element()
                        }))
                        .child(dynamic(move || {
                            let regions = region_tags.get();
                            let mut row = view().flex_row().flex_wrap().items_center().gap_1p5();
                            for tag in regions {
                                let pw = tag.path_word.clone();
                                let pw_sel = pw.clone();
                                let selected = computed(move || store::cat_region() == pw_sel);
                                row = row.child(filter_chip(
                                    move || selected.get(),
                                    tag.name,
                                    move || store::set_cat_region(pw.clone()),
                                ));
                            }
                            row
                        }))
                },
            ))
            .into_element()
    } else {
        // Multi-row filter bars scroll naturally with the works list instead of staying pinned
        view()
            .pl(move || px(page_horizontal_padding().0))
            .pr(move || px(page_horizontal_padding().1))
            .gap_2()
            .child(dynamic(move || {
                let themes = theme_tags.get();
                let opts_loading = store::filter_opts_loading();
                let opts_err = store::filter_opts_error();
                if themes.is_empty() && opts_loading {
                    return filter_chips_skeleton().into_element();
                }
                if themes.is_empty()
                    && let Some(err) = opts_err
                {
                    return view()
                        .test_id("category-options-error")
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            text(err)
                                .flex_1()
                                .min_w(px(0.0))
                                .number_of_lines(1)
                                .text_xs()
                                .text_color(move || theme().destructive),
                        )
                        .child(action_sm(
                            ButtonKind::Secondary,
                            move || SharedString::from(t("Retry")),
                            store::retry_category_options,
                        ))
                        .into_element();
                }
                let expanded = store::cat_themes_expanded();
                let total_themes = themes.len();
                let limit = if expanded || total_themes <= DEFAULT_VISIBLE_THEMES {
                    total_themes
                } else {
                    DEFAULT_VISIBLE_THEMES
                };
                let mut row = view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5();
                for tag in themes.into_iter().take(limit) {
                    let pw = tag.path_word.clone();
                    let pw_sel = pw.clone();
                    let selected = computed(move || store::cat_theme() == pw_sel);
                    row = row.child(filter_chip(
                        move || selected.get(),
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
                row.into_element()
            }))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(dynamic(move || {
                        let regions = region_tags.get();
                        let mut row = view().flex_row().flex_wrap().items_center().gap_1p5();
                        for tag in regions {
                            let pw = tag.path_word.clone();
                            let pw_sel = pw.clone();
                            let selected = computed(move || store::cat_region() == pw_sel);
                            row = row.child(filter_chip(
                                move || selected.get(),
                                tag.name,
                                move || store::set_cat_region(pw.clone()),
                            ));
                        }
                        row
                    }))
                    .child(dynamic(move || {
                        let orderings = ordering_tags.get();
                        let mut row = view().flex_row().flex_wrap().items_center().gap_1p5();
                        for tag in orderings {
                            let pw = tag.path_word.clone();
                            let pw_sel = pw.clone();
                            let selected = computed(move || store::cat_ordering() == pw_sel);
                            row = row.child(filter_chip(
                                move || selected.get(),
                                tag.name,
                                move || store::set_cat_ordering(pw.clone()),
                            ));
                        }
                        row
                    })),
            )
            .into_element()
    };

    page.child(paged_work_scroll_container_with_header(
        "category",
        Some(filter_bars),
        store::cat_works,
        store::cat_loading,
        store::cat_error,
        store::retry_category_works,
        None,
        false,
        card_w,
        || store::load_category_works(true),
    ))
}
