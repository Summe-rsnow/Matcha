//! Category browser screen with theme/region/ordering filters and paginated grid.

use bento::ui::bottom_sheet;
use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    ButtonKind, MotionToken, PRESS_ICON_SCALE, TextRole, action_sm, effective_duration_for,
    effective_scale, filter_chip, filter_chips_skeleton, focus_ring, icons, metrics,
    page_horizontal_padding, paged_work_scroll_container_with_header, screen_toolbar,
    segmented_text_group, segmented_text_item, t, text_color_role,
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
        .relative()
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

    // On mobile, collapse multi-row filters behind a pure-icon trigger on the left
    // and a right-aligned mutually exclusive ordering toggle.
    let has_active_filter =
        move || !store::cat_theme().is_empty() || !store::cat_region().is_empty();
    let filter_bars = if m.is_mobile {
        let filter_icon_btn = base_button()
            .test_id("category-filter-button")
            .on_press(|| store::set_category_filter_sheet_open(true))
            .selected(has_active_filter)
            .accessibility_label(move || Some(SharedString::from(t("FilterButton"))))
            .w(px(32.0))
            .h(px(32.0))
            .hit_slop(Points(8.0))
            .flex_shrink_0()
            .relative()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(move || {
                if has_active_filter() {
                    theme().primary
                } else {
                    theme().border
                }
            })
            .bg(move || {
                if has_active_filter() {
                    theme().accent
                } else {
                    theme().background
                }
            })
            .hover(move |s| {
                s.bg(move || {
                    if has_active_filter() {
                        theme().accent
                    } else {
                        theme().muted
                    }
                })
            })
            .active(|s| s.scale(move || effective_scale(PRESS_ICON_SCALE)))
            .transition()
            .ease_out()
            .duration(move || effective_duration_for(MotionToken::Hover))
            .focus_visible(focus_ring)
            .child(icons::svg_icon(icons::FILTER, 15.0, move || {
                if has_active_filter() {
                    theme().primary
                } else {
                    theme().muted_foreground
                }
            }))
            .child(when(has_active_filter, || {
                view()
                    .absolute()
                    .top(px(5.0))
                    .right(px(5.0))
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded_full()
                    .bg(move || theme().primary)
            }));

        view()
            .w_full()
            .pl(move || px(page_horizontal_padding().0))
            .pr(move || px(page_horizontal_padding().1))
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .child(filter_icon_btn)
            .child(dynamic(move || {
                let tags = ordering_tags.get();
                if tags.is_empty() {
                    return view().into_element();
                }
                let mut group = segmented_text_group();
                for tag in tags {
                    let pw = tag.path_word.clone();
                    let pw_sel = pw.clone();
                    let selected = computed(move || store::cat_ordering() == pw_sel);
                    group = group.child(segmented_text_item(
                        move || selected.get(),
                        tag.name,
                        move || store::set_cat_ordering(pw.clone()),
                    ));
                }
                group.into_element()
            }))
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
                        if orderings.is_empty() {
                            return view().into_element();
                        }
                        let mut group = segmented_text_group();
                        for tag in orderings {
                            let pw = tag.path_word.clone();
                            let pw_sel = pw.clone();
                            let selected = computed(move || store::cat_ordering() == pw_sel);
                            group = group.child(segmented_text_item(
                                move || selected.get(),
                                tag.name,
                                move || store::set_cat_ordering(pw.clone()),
                            ));
                        }
                        group.into_element()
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
    .child(when(
        move || m.is_mobile,
        move || {
            bottom_sheet(
                store::category_filter_sheet_open,
                store::set_category_filter_sheet_open,
                move || SharedString::from(t("FilterButton")),
                None,
                0.78,
                move || {
                    view()
                        .w_full()
                        .gap_4()
                        .pb_2()
                        .child(
                            view()
                                .w_full()
                                .gap_2()
                                .child(
                                    text(move || t("CategoryThemesSection"))
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || text_color_role(TextRole::Secondary)),
                                )
                                .child(dynamic(move || {
                                    let themes = theme_tags.get();
                                    if themes.is_empty() && store::filter_opts_loading() {
                                        return filter_chips_skeleton().into_element();
                                    }
                                    if themes.is_empty()
                                        && let Some(err) = store::filter_opts_error()
                                    {
                                        return view()
                                            .w_full()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                text(err)
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .number_of_lines(2)
                                                    .text_xs()
                                                    .text_color(move || theme().destructive),
                                            )
                                            .child(crate::ui::responsive_action_sm(
                                                ButtonKind::Secondary,
                                                move || SharedString::from(t("Retry")),
                                                store::retry_category_options,
                                            ))
                                            .into_element();
                                    }
                                    let expanded = store::cat_themes_expanded();
                                    let total_themes = themes.len();
                                    let limit =
                                        if expanded || total_themes <= DEFAULT_VISIBLE_THEMES {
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
                                        let selected =
                                            computed(move || store::cat_theme() == pw_sel);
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
                                            move || {
                                                store::set_cat_themes_expanded(
                                                    !store::cat_themes_expanded(),
                                                )
                                            },
                                        ));
                                    }
                                    row.into_element()
                                })),
                        )
                        .child(
                            view()
                                .w_full()
                                .gap_2()
                                .child(
                                    text(move || t("CategoryRegionsSection"))
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || text_color_role(TextRole::Secondary)),
                                )
                                .child(dynamic(move || {
                                    let regions = region_tags.get();
                                    let mut row =
                                        view().flex_row().flex_wrap().items_center().gap_1p5();
                                    for tag in regions {
                                        let pw = tag.path_word.clone();
                                        let pw_sel = pw.clone();
                                        let selected =
                                            computed(move || store::cat_region() == pw_sel);
                                        row = row.child(filter_chip(
                                            move || selected.get(),
                                            tag.name,
                                            move || store::set_cat_region(pw.clone()),
                                        ));
                                    }
                                    row
                                })),
                        )
                        .child(when(has_active_filter, || {
                            view().w_full().flex_row().justify_end().child(
                                crate::ui::responsive_action_sm(
                                    ButtonKind::Secondary,
                                    move || SharedString::from(t("CategoryResetFilters")),
                                    || {
                                        store::set_cat_theme(String::new());
                                        store::set_cat_region(String::new());
                                    },
                                ),
                            )
                        }))
                },
            )
        },
    ))
}
