//! Reusable responsive manga & light-novel work cards (grid and list layouts)
//! with Bento 2.0 semantic roles and §06 Shared Element (`X`) cover hooks.

use std::sync::Arc;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{WorkSummary, WorkViewMode};
use crate::store;

use super::{
    BorderRole, ControlRole, MotionToken, RadiusTier, SurfaceRole, TextRole, border_color,
    card_long_press_region, color, concentric_radius, content_type_badge_icon_only, control_color,
    effective_duration_for, format_short_datetime, hint_tooltip, icons, open_work_summary_sheet,
    radius_tier, remote_cover_image, shared_element_slot, shared_element_transition,
    styled_context_menu, styled_menu_item, styled_menu_separator, surface_color, t,
    text_color_role, work_status_badge,
};

/// Optional §06 Shared Element scope descriptor `(scope_name, item_index, duplicate_count)`.
pub type SharedCardScope = (&'static str, usize, usize);

/// Reusable responsive work card with bookshelf badge, icon-only content-type marker,
/// and right-click context menu.
pub fn work_card(work: WorkSummary, rank_badge: Option<usize>) -> impl IntoElement {
    work_card_sized(work, rank_badge, || 164.0)
}

/// Responsive variant of [`work_card`] whose width reacts to container layout measurements.
pub fn work_card_sized(
    work: WorkSummary,
    rank_badge: Option<usize>,
    card_w: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    work_card_sized_scoped(work, rank_badge, card_w, None)
}

pub fn work_card_sized_scoped(
    work: WorkSummary,
    rank_badge: Option<usize>,
    card_w: impl Fn() -> f32 + Copy + 'static,
    shared_scope: Option<SharedCardScope>,
) -> impl IntoElement {
    let ct = work.content_type;
    let pw_shelf = work.path_word.clone();
    let pw_menu_check = work.path_word.clone();
    let work_for_open = work.clone();
    let work_for_menu_open = work.clone();
    let work_for_menu = work.clone();
    let title = work.title.clone();
    let a11y_title = work.title.clone();
    let cover = work.cover.clone();
    let subtitle = if !work.authors.is_empty() {
        work.authors.join(" / ")
    } else if !work.status_display.is_empty() {
        work.status_display.clone()
    } else {
        work.last_chapter_name.clone().unwrap_or_default()
    };

    let is_mobile = bento::shell::is_mobile_platform();
    let work_for_sheet = work.clone();
    let title_for_confirm = work.title.clone();
    let ct_confirm = work.content_type;
    let pw_confirm = work.path_word.clone();

    let pw_lift = work.path_word.clone();
    let is_lifted = move || {
        shared_scope.is_some_and(|(scope, _, _)| store::is_shared_cover_lifted(scope, ct, &pw_lift))
    };
    let pw_shared = work.path_word.clone();
    let cover_shared = cover.clone();
    let shared_key = Arc::new(move || -> Option<Arc<str>> {
        let (scope, _, dup_count) = shared_scope?;
        store::card_shared_element_key_for_mode(
            scope,
            WorkViewMode::Grid,
            ct,
            &pw_shared,
            &cover_shared,
            dup_count,
        )
    });
    let cover_radius = move || px(concentric_radius(theme().radius.0 * 1.5, 1.0).max(4.0));

    let cover_inner = view()
        .w_full()
        .h(move || px((card_w() * 1.32).round()))
        .relative()
        .overflow_hidden()
        .bg(move || surface_color(SurfaceRole::Inset))
        .child(shared_element_slot(when(
            move || !is_lifted(),
            move || {
                let c = cover.clone();
                let sk = shared_key.clone();
                view()
                    .w_full()
                    .h_full()
                    .rounded_t(cover_radius)
                    .overflow_hidden()
                    .shared_element(move || sk())
                    .shared_resize(nsh_core::SharedResize::Scale)
                    .shared_transition(shared_element_transition)
                    .child(remote_cover_image(c, ResizeMode::Cover))
            },
        )))
        .child(when(
            move || rank_badge.is_some(),
            move || {
                let n = rank_badge.unwrap_or(1);
                view()
                    .absolute()
                    .top(px(6.0))
                    .left(px(6.0))
                    .px_2()
                    .py_0p5()
                    .rounded(move || radius_tier(RadiusTier::Full))
                    .bg(move || {
                        if n <= 3 {
                            theme().primary
                        } else {
                            color("reader-overlay")
                        }
                    })
                    .child(
                        text(format!("#{n}"))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .tabular_nums()
                            .text_color(move || {
                                if n <= 3 {
                                    theme().primary_foreground
                                } else {
                                    color("reader-overlay-foreground")
                                }
                            }),
                    )
            },
        ))
        .child(when(
            move || store::is_in_bookshelf(ct, &pw_shelf),
            || {
                view()
                    .absolute()
                    .top(px(6.0))
                    .right(px(6.0))
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(move || radius_tier(RadiusTier::Full))
                    .items_center()
                    .justify_center()
                    .bg(move || theme().primary)
                    .tooltip(hint_tooltip(move || {
                        SharedString::from(t("BookshelfAdded"))
                    }))
                    .child(icons::svg_icon(icons::BOOKMARK, 12.0, move || {
                        theme().primary_foreground
                    }))
            },
        ))
        .child(when(
            || {
                !matches!(
                    store::route(),
                    store::Route::Discover | store::Route::Category | store::Route::Rank
                )
            },
            move || {
                view()
                    .absolute()
                    .bottom(px(6.0))
                    .right(px(6.0))
                    .child(content_type_badge_icon_only(ct))
            },
        ));

    let footer_row = view()
        .p(if is_mobile { px(6.0) } else { px(10.0) })
        .flex_row()
        .items_center()
        .gap_1()
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap_0p5()
                .child(
                    text(title)
                        .number_of_lines(1)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || text_color_role(TextRole::Primary)),
                )
                .child(
                    text(subtitle)
                        .number_of_lines(1)
                        .text_xs()
                        .text_color(move || text_color_role(TextRole::Secondary)),
                ),
        );

    let card_body = card_long_press_region(
        move || a11y_title.clone(),
        move || {
            if let Some((scope, idx, dup)) = shared_scope {
                store::open_detail_from_card(work_for_open.clone(), scope, idx, dup);
            } else {
                store::open_detail_with_preview(work_for_open.clone());
            }
        },
        move || open_work_summary_sheet(work_for_sheet.clone()),
        is_mobile,
    )
    .w(move || px(card_w()))
    .flex_shrink_0()
    .rounded(move || radius_tier(RadiusTier::Lg))
    .border_1()
    .border_color(move || border_color(BorderRole::Subtle))
    .bg(move || surface_color(SurfaceRole::Raised))
    .overflow_hidden()
    .hover(|s| {
        s.bg(move || control_color(ControlRole::Hover).opacity(0.28))
            .border_color(move || border_color(BorderRole::Focus))
    })
    .transition_colors()
    .duration(move || effective_duration_for(MotionToken::Hover))
    .child(cover_inner)
    .child(footer_row);

    let card_el = if is_mobile {
        card_body.into_element()
    } else {
        styled_context_menu()
            .trigger(card_body)
            .child(styled_menu_item(
                move || SharedString::from(t("ContextOpenDetail")),
                move || {
                    if let Some((scope, idx, dup)) = shared_scope {
                        store::open_detail_from_card(work_for_menu_open.clone(), scope, idx, dup);
                    } else {
                        store::open_detail_with_preview(work_for_menu_open.clone());
                    }
                },
            ))
            .child(styled_menu_separator())
            .child(styled_menu_item(
                move || {
                    SharedString::from(if store::is_in_bookshelf(ct, &pw_menu_check) {
                        t("BookshelfRemove")
                    } else {
                        t("BookshelfAdd")
                    })
                },
                move || {
                    if store::is_in_bookshelf(ct_confirm, &pw_confirm) {
                        let title_s = title_for_confirm.clone();
                        let pw_rm = pw_confirm.clone();
                        store::open_confirm_dialog(
                            t("BookshelfRemoveConfirmTitle"),
                            crate::ui::tf("BookshelfRemoveConfirmDesc", &[("title", &title_s)]),
                            t("BookshelfRemove"),
                            crate::ui::ButtonKind::Destructive,
                            true,
                            move || store::remove_from_bookshelf(ct_confirm, pw_rm.clone()),
                        );
                    } else {
                        store::toggle_bookshelf_for_summary(work_for_menu.clone());
                    }
                },
            ))
            .into_element()
    };

    if let Some((scope, _, _)) = shared_scope
        && scope != "discover"
    {
        let pw_lay = work.path_word;
        view()
            .on_layout(move |b: &Bounds<Points>| {
                store::set_card_layout_y(scope, ct, &pw_lay, b.origin.y.0, b.size.height.0);
            })
            .child(card_el)
            .into_element()
    } else {
        card_el
    }
}

/// Horizontal full-width list card for works (cover on left, title/authors/badges/brief/meta on right).
pub fn work_list_card(work: WorkSummary, rank_badge: Option<usize>) -> impl IntoElement {
    work_list_card_scoped(work, rank_badge, None)
}

pub fn work_list_card_scoped(
    work: WorkSummary,
    rank_badge: Option<usize>,
    shared_scope: Option<SharedCardScope>,
) -> impl IntoElement {
    let ct = work.content_type;
    let pw_shelf = work.path_word.clone();
    let pw_menu_check = work.path_word.clone();
    let work_for_open = work.clone();
    let work_for_menu_open = work.clone();
    let work_for_menu = work.clone();
    let title = work.title.clone();
    let a11y_title = work.title.clone();
    let cover = work.cover.clone();
    let authors = work.authors.join(" / ");
    let status = work.status_display.clone();
    let brief = work.brief.clone();
    let is_mobile = bento::shell::is_mobile_platform();
    let work_for_sheet = work.clone();
    let title_for_confirm = work.title.clone();
    let ct_confirm = work.content_type;
    let pw_confirm = work.path_word.clone();
    let last_ch = work.last_chapter_name.clone().unwrap_or_default();
    let updated_at = format_short_datetime(&work.updated_at);

    let pw_lift = work.path_word.clone();
    let is_lifted = move || {
        shared_scope.is_some_and(|(scope, _, _)| store::is_shared_cover_lifted(scope, ct, &pw_lift))
    };
    let pw_shared = work.path_word.clone();
    let cover_shared = cover.clone();
    let shared_key = Arc::new(move || -> Option<Arc<str>> {
        let (scope, _, dup_count) = shared_scope?;
        store::card_shared_element_key_for_mode(
            scope,
            WorkViewMode::List,
            ct,
            &pw_shared,
            &cover_shared,
            dup_count,
        )
    });

    let row_main = card_long_press_region(
        move || a11y_title.clone(),
        move || {
            if let Some((scope, idx, dup)) = shared_scope {
                store::open_detail_from_card(work_for_open.clone(), scope, idx, dup);
            } else {
                store::open_detail_with_preview(work_for_open.clone());
            }
        },
        move || open_work_summary_sheet(work_for_sheet.clone()),
        is_mobile,
    )
    .flex_1()
    .min_w(px(0.0))
    .flex_row()
    .child(
        view()
            .w(px(100.0))
            .min_h(px(138.0))
            .flex_shrink_0()
            .relative()
            .overflow_hidden()
            .bg(move || surface_color(SurfaceRole::Inset))
            .child(view().absolute().inset_0().child(shared_element_slot(when(
                move || !is_lifted(),
                move || {
                    let c = cover.clone();
                    let sk = shared_key.clone();
                    view()
                        .w_full()
                        .h_full()
                        .shared_element(move || sk())
                        .shared_resize(nsh_core::SharedResize::Scale)
                        .shared_transition(shared_element_transition)
                        .child(remote_cover_image(c, ResizeMode::Cover))
                },
            ))))
            .child(when(
                move || rank_badge.is_some(),
                move || {
                    let n = rank_badge.unwrap_or(1);
                    view()
                        .absolute()
                        .top(px(6.0))
                        .left(px(6.0))
                        .px_2()
                        .py_0p5()
                        .rounded(move || radius_tier(RadiusTier::Full))
                        .bg(move || {
                            if n <= 3 {
                                theme().primary
                            } else {
                                color("reader-overlay")
                            }
                        })
                        .child(
                            text(format!("#{n}"))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .tabular_nums()
                                .text_color(move || {
                                    if n <= 3 {
                                        theme().primary_foreground
                                    } else {
                                        color("reader-overlay-foreground")
                                    }
                                }),
                        )
                },
            ))
            .child(when(
                move || store::is_in_bookshelf(ct, &pw_shelf),
                || {
                    view()
                        .absolute()
                        .top(px(6.0))
                        .right(px(6.0))
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(move || radius_tier(RadiusTier::Full))
                        .items_center()
                        .justify_center()
                        .bg(move || theme().primary)
                        .child(icons::svg_icon(icons::BOOKMARK, 12.0, move || {
                            theme().primary_foreground
                        }))
                },
            ))
            .child(when(
                || {
                    !matches!(
                        store::route(),
                        store::Route::Discover | store::Route::Category | store::Route::Rank
                    )
                },
                move || {
                    view()
                        .absolute()
                        .bottom(px(6.0))
                        .right(px(6.0))
                        .child(content_type_badge_icon_only(ct))
                },
            )),
    )
    .child(
        view()
            .flex_1()
            .min_w(px(0.0))
            .p_3()
            .justify_between()
            .gap_1p5()
            .child(
                view()
                    .gap_1()
                    .child(
                        text(title)
                            .number_of_lines(2)
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || text_color_role(TextRole::Primary)),
                    )
                    .child(when(
                        {
                            let a = authors.clone();
                            move || !a.is_empty()
                        },
                        {
                            let a = authors.clone();
                            move || {
                                text(a.clone())
                                    .w_full()
                                    .min_w(px(0.0))
                                    .number_of_lines(1)
                                    .text_xs()
                                    .text_color(move || text_color_role(TextRole::Secondary))
                            }
                        },
                    ))
                    .child(when(
                        {
                            let s = status.clone();
                            move || !s.is_empty()
                        },
                        {
                            let s = status.clone();
                            move || {
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1()
                                    .child(work_status_badge(s.clone()))
                            }
                        },
                    ))
                    .child(when(
                        {
                            let b = brief.clone();
                            move || !b.trim().is_empty()
                        },
                        {
                            let b = brief.clone();
                            move || {
                                text(b.clone())
                                    .number_of_lines(2)
                                    .text_xs()
                                    .text_color(move || text_color_role(TextRole::Secondary))
                            }
                        },
                    )),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        text(last_ch)
                            .flex_1()
                            .min_w(px(0.0))
                            .number_of_lines(1)
                            .text_xs()
                            .text_color(move || text_color_role(TextRole::Secondary)),
                    )
                    .child(
                        text(updated_at)
                            .flex_shrink_0()
                            .text_xs()
                            .tabular_nums()
                            .text_color(move || text_color_role(TextRole::Secondary)),
                    ),
            ),
    );

    let row_body = view()
        .w_full()
        .flex_row()
        .rounded(move || radius_tier(RadiusTier::Lg))
        .border_1()
        .border_color(move || border_color(BorderRole::Subtle))
        .bg(move || surface_color(SurfaceRole::Raised))
        .overflow_hidden()
        .hover(|s| {
            s.bg(move || control_color(ControlRole::Hover).opacity(0.28))
                .border_color(move || border_color(BorderRole::Focus))
        })
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .child(row_main);

    let row_el = if is_mobile {
        row_body.into_element()
    } else {
        styled_context_menu()
            .trigger(row_body)
            .child(styled_menu_item(
                move || SharedString::from(t("ContextOpenDetail")),
                move || {
                    if let Some((scope, idx, dup)) = shared_scope {
                        store::open_detail_from_card(work_for_menu_open.clone(), scope, idx, dup);
                    } else {
                        store::open_detail_with_preview(work_for_menu_open.clone());
                    }
                },
            ))
            .child(styled_menu_separator())
            .child(styled_menu_item(
                move || {
                    SharedString::from(if store::is_in_bookshelf(ct, &pw_menu_check) {
                        t("BookshelfRemove")
                    } else {
                        t("BookshelfAdd")
                    })
                },
                move || {
                    if store::is_in_bookshelf(ct_confirm, &pw_confirm) {
                        let title_s = title_for_confirm.clone();
                        let pw_rm = pw_confirm.clone();
                        store::open_confirm_dialog(
                            t("BookshelfRemoveConfirmTitle"),
                            crate::ui::tf("BookshelfRemoveConfirmDesc", &[("title", &title_s)]),
                            t("BookshelfRemove"),
                            crate::ui::ButtonKind::Destructive,
                            true,
                            move || store::remove_from_bookshelf(ct_confirm, pw_rm.clone()),
                        );
                    } else {
                        store::toggle_bookshelf_for_summary(work_for_menu.clone());
                    }
                },
            ))
            .into_element()
    };

    if let Some((scope, _, _)) = shared_scope
        && scope != "discover"
    {
        let pw_lay = work.path_word;
        view()
            .w_full()
            .on_layout(move |b: &Bounds<Points>| {
                store::set_card_layout_y(scope, ct, &pw_lay, b.origin.y.0, b.size.height.0);
            })
            .child(row_el)
            .into_element()
    } else {
        row_el
    }
}

/// Renders a work as either a grid card or a full-width list card based on [`store::work_view_mode`].
pub fn work_item_view(
    work: WorkSummary,
    rank_badge: Option<usize>,
    card_w: impl Fn() -> f32 + Copy + 'static,
) -> AnyElement {
    work_item_view_scoped(work, rank_badge, card_w, None)
}

pub fn work_item_view_scoped(
    work: WorkSummary,
    rank_badge: Option<usize>,
    card_w: impl Fn() -> f32 + Copy + 'static,
    shared_scope: Option<SharedCardScope>,
) -> AnyElement {
    match store::work_view_mode() {
        WorkViewMode::Grid => {
            work_card_sized_scoped(work, rank_badge, card_w, shared_scope).into_element()
        }
        WorkViewMode::List => work_list_card_scoped(work, rank_badge, shared_scope).into_element(),
    }
}
