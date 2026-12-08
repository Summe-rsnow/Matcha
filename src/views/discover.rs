//! Online Discover Home screen: editorial banners & recommendation sections.

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::WorkViewMode;
use crate::store;
use crate::ui::{
    action_sm, async_state_shell, content_type_badge_with_text, focus_ring, grid_gap, hint_tooltip,
    icons, metrics, open_work_summary_sheet, page_horizontal_padding, remote_cover_image,
    screen_toolbar, status_badge, styled_context_menu, styled_menu_item, styled_menu_separator, t,
    work_item_view, work_scroll_container, ButtonKind, ValueTone, MOTION_FAST_MS,
};

pub fn discover_screen() -> impl IntoElement {
    let m = metrics();
    let is_mobile = m.is_mobile;
    let container_w = signal(if is_mobile { 336.0_f32 } else { 820.0_f32 });
    let card_w = signal(if is_mobile { 112.0_f32 } else { 168.0_f32 });

    let mut page = view()
        .flex_1()
        .h_full()
        .pt(px(if is_mobile { 10.0 } else { m.page_padding }))
        .gap_3();

    if !is_mobile {
        page = page.child(screen_toolbar(
            text(move || t("NavDiscover"))
                .role(AccessibilityRole::Header)
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
            action_sm(
                ButtonKind::Secondary,
                move || SharedString::from(t("Refresh")),
                store::refresh_discover,
            ),
            true,
        ));
    }

    page.child(async_state_shell(
            || store::discover_loading() && store::discover_feed().is_none(),
            || {
                if store::discover_feed().is_none() {
                    store::discover_error()
                } else {
                    None
                }
            },
            store::refresh_discover,
            move || {
                work_scroll_container(
                    "discover",
                    card_w,
                    Some(container_w),
                    dynamic(move || {
                        let Some(feed) = store::discover_feed() else {
                            return view().into_element();
                        };
                        let (pad_l, pad_r) = page_horizontal_padding();
                        let mut root = view().w_full().pl(px(pad_l)).pr(px(pad_r)).gap_5();

                            // Editorial spotlight carousel (portrait 3:4 cover on left + metadata on right)
                            if !feed.banners.is_empty() {
                                let banners: Vec<_> = feed.banners.into_iter().take(6).collect();
                                let card_h = if is_mobile { 148.0_f32 } else { 172.0_f32 };
                                let cover_w = if is_mobile { 108.0_f32 } else { 126.0_f32 };

                                root = root.child(dynamic(move || {
                                    let count = banners.len();
                                    let cw = container_w.get();
                                    let visible_slots = if cw >= 720.0 && count >= 2 {
                                        2usize
                                    } else {
                                        1usize
                                    };
                                    let slot_gap = 12.0_f32;
                                    let slot_w = ((cw
                                        - slot_gap * (visible_slots.saturating_sub(1) as f32)
                                        - 2.0)
                                        / (visible_slots as f32))
                                        .max(240.0)
                                        .floor();
                                    let active = store::discover_banner_idx() % count;

                                    let mut slides_row = view().w_full().flex_row().gap_3();
                                    for offset in 0..visible_slots {
                                        let b = &banners[(active + offset) % count];
                                        let ct = b.content_type;
                                        let pw = b.path_word.clone();
                                        let pw_shelf = b.path_word.clone();
                                        let pw_open = b.path_word.clone();
                                        let pw_check = b.path_word.clone();
                                        let b_menu = b.clone();
                                        let title = b.title.clone();
                                        let brief = b.brief.clone();
                                        let authors = b.authors.join(" / ");
                                        let status_str = b.status_display.clone();
                                        let last_ch = b.last_chapter_name.clone().unwrap_or_default();
                                        let cover = b.cover.clone();
                                        let subtitle_text = if !brief.is_empty() {
                                            brief
                                        } else {
                                            authors
                                        };

                                        let banner_card = base_button()
                                            .on_press(move || store::open_detail(ct, pw.clone()))
                                            .w(px(slot_w))
                                            .h(px(card_h))
                                            .flex_shrink_0()
                                            .flex_row()
                                            .rounded_xl()
                                            .overflow_hidden()
                                            .bg(move || theme().card)
                                            .border_1()
                                            .border_color(move || theme().border)
                                            .hover(|s| s.border_color(move || theme().primary))
                                            .focus_visible(focus_ring)
                                            .child(
                                                // Left portrait 3:4 cover (preserves full book cover artwork)
                                                view()
                                                    .w(px(cover_w))
                                                    .h_full()
                                                    .flex_shrink_0()
                                                    .relative()
                                                    .overflow_hidden()
                                                    .bg(move || theme().muted)
                                                    .child(remote_cover_image(
                                                        cover,
                                                        ResizeMode::Cover,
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
                                                                .rounded_full()
                                                                .items_center()
                                                                .justify_center()
                                                                .bg(move || theme().primary)
                                                                .tooltip(hint_tooltip(move || {
                                                                    SharedString::from(t(
                                                                        "BookshelfAdded",
                                                                    ))
                                                                }))
                                                                .child(icons::svg_icon(
                                                                    icons::BOOKMARK,
                                                                    12.0,
                                                                    move || {
                                                                        theme().primary_foreground
                                                                    },
                                                                ))
                                                        },
                                                    )),
                                            )
                                            .child(
                                                // Right editorial metadata column
                                                view()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .h_full()
                                                    .p(px(if is_mobile { 12.0 } else { 14.0 }))
                                                    .justify_between()
                                                    .gap_2()
                                                    .child(
                                                        view()
                                                            .w_full()
                                                            .gap_1p5()
                                                            .child(
                                                                view()
                                                                    .flex_row()
                                                                    .items_center()
                                                                    .gap_1p5()
                                                                    .child(
                                                                        content_type_badge_with_text(
                                                                            ct,
                                                                        ),
                                                                    )
                                                                    .child(when(
                                                                        {
                                                                            let s =
                                                                                status_str.clone();
                                                                            move || !s.is_empty()
                                                                        },
                                                                        {
                                                                            let s = status_str;
                                                                            move || {
                                                                                status_badge(
                                                                                    s.clone(),
                                                                                    ValueTone::Ok,
                                                                                )
                                                                            }
                                                                        },
                                                                    )),
                                                            )
                                                            .child(
                                                                text(title)
                                                                    .number_of_lines(2)
                                                                    .text_sm()
                                                                    .font_weight(
                                                                        FontWeight::SEMIBOLD,
                                                                    )
                                                                    .text_color(move || {
                                                                        theme().foreground
                                                                    }),
                                                            )
                                                            .child(when(
                                                                {
                                                                    let sub = subtitle_text.clone();
                                                                    move || !sub.is_empty()
                                                                },
                                                                {
                                                                    let sub = subtitle_text;
                                                                    move || {
                                                                        text(sub.clone())
                                                                            .number_of_lines(2)
                                                                            .text_xs()
                                                                            .text_color(move || {
                                                                                theme()
                                                                                    .muted_foreground
                                                                            })
                                                                    }
                                                                },
                                                            )),
                                                    )
                                                    .child(when(
                                                        {
                                                            let lc = last_ch.clone();
                                                            move || !lc.is_empty()
                                                        },
                                                        {
                                                            let lc = last_ch;
                                                            move || {
                                                                text(lc.clone())
                                                                    .number_of_lines(1)
                                                                    .text_xs()
                                                                    .text_color(move || {
                                                                        theme().muted_foreground
                                                                    })
                                                            }
                                                        },
                                                    )),
                                            );

                                        slides_row = slides_row.child(if is_mobile {
                                            let b_sheet = b_menu.clone();
                                            view()
                                                .relative()
                                                .child(banner_card)
                                                .child(
                                                    base_button()
                                                        .on_press(move || {
                                                            open_work_summary_sheet(b_sheet.clone())
                                                        })
                                                        .accessibility_label(t("MoreActions"))
                                                        .absolute()
                                                        .top(px(6.0))
                                                        .right(px(6.0))
                                                        .w(px(30.0))
                                                        .h(px(30.0))
                                                        .rounded_full()
                                                        .items_center()
                                                        .justify_center()
                                                        .bg(move || theme().card.opacity(0.85))
                                                        .child(icons::svg_icon(
                                                            icons::MORE_HORIZONTAL,
                                                            15.0,
                                                            move || theme().foreground,
                                                        )),
                                                )
                                                .into_element()
                                        } else {
                                            styled_context_menu()
                                                .trigger(banner_card)
                                                .child(styled_menu_item(
                                                    move || {
                                                        SharedString::from(t("ContextOpenDetail"))
                                                    },
                                                    move || store::open_detail(ct, pw_open.clone()),
                                                ))
                                                .child(styled_menu_separator())
                                                .child(styled_menu_item(
                                                    move || {
                                                        SharedString::from(
                                                            if store::is_in_bookshelf(ct, &pw_check)
                                                            {
                                                                t("BookshelfRemove")
                                                            } else {
                                                                t("BookshelfAdd")
                                                            },
                                                        )
                                                    },
                                                    move || {
                                                        store::toggle_bookshelf_for_summary(
                                                            b_menu.clone(),
                                                        )
                                                    },
                                                ))
                                                .into_element()
                                        });
                                    }

                                    let mut dots_row = view()
                                        .w_full()
                                        .flex_row()
                                        .items_center()
                                        .justify_center()
                                        .gap_2();

                                    if count > 1 {
                                        dots_row = dots_row.child(
                                            base_button()
                                                .on_press(move || {
                                                    let cur = store::discover_banner_idx() % count;
                                                    store::set_discover_banner_idx(
                                                        (cur + count - 1) % count,
                                                    );
                                                })
                                                .accessibility_label(Some(SharedString::from(
                                                    "Previous slide",
                                                )))
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded_full()
                                                .items_center()
                                                .justify_center()
                                                .hover(|s| s.bg(move || theme().muted))
                                                .focus_visible(focus_ring)
                                                .child(icons::svg_icon(
                                                    icons::CHEVRON_LEFT,
                                                    14.0,
                                                    move || theme().muted_foreground,
                                                )),
                                        );
                                    }

                                    let mut dots = view().flex_row().items_center().gap_1p5();
                                    for i in 0..count {
                                        let is_cur = i == active;
                                        dots = dots.child(
                                            base_button()
                                                .on_press(move || store::set_discover_banner_idx(i))
                                                .accessibility_label(Some(SharedString::from(
                                                    format!("Slide {}", i + 1),
                                                )))
                                                .w(px(if is_cur { 20.0 } else { 7.0 }))
                                                .h(px(7.0))
                                                .rounded_full()
                                                .bg(move || {
                                                    if is_cur {
                                                        theme().primary
                                                    } else {
                                                        theme().border
                                                    }
                                                })
                                                .hover(move |s| {
                                                    s.bg(move || {
                                                        if is_cur {
                                                            theme().primary
                                                        } else {
                                                            theme().muted_foreground
                                                        }
                                                    })
                                                })
                                                .transition_all()
                                                .duration(move || {
                                                    if reduce_motion() {
                                                        0.0
                                                    } else {
                                                        MOTION_FAST_MS
                                                    }
                                                })
                                                .focus_visible(focus_ring),
                                        );
                                    }
                                    dots_row = dots_row.child(dots);

                                    if count > 1 {
                                        dots_row = dots_row.child(
                                            base_button()
                                                .on_press(move || {
                                                    let cur = store::discover_banner_idx() % count;
                                                    store::set_discover_banner_idx(
                                                        (cur + 1) % count,
                                                    );
                                                })
                                                .accessibility_label(Some(SharedString::from(
                                                    "Next slide",
                                                )))
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded_full()
                                                .items_center()
                                                .justify_center()
                                                .hover(|s| s.bg(move || theme().muted))
                                                .focus_visible(focus_ring)
                                                .child(icons::svg_icon(
                                                    icons::CHEVRON_RIGHT,
                                                    14.0,
                                                    move || theme().muted_foreground,
                                                )),
                                        );
                                    }

                                    view()
                                        .w_full()
                                        .gap_2()
                                        .child(slides_row)
                                        .child(dots_row)
                                        .into_element()
                                }));
                            }

                            let is_list = store::work_view_mode() == WorkViewMode::List;
                            for sec in feed.sections {
                                let mut grid = if is_list {
                                    view().w_full().gap_2p5()
                                } else {
                                    view().w_full().flex_row().flex_wrap().gap(px(grid_gap()))
                                };
                                for item in sec.items {
                                    grid = grid.child(work_item_view(
                                        item,
                                        None,
                                        move || card_w.get(),
                                    ));
                                }
                                root = root.child(
                                    view()
                                        .w_full()
                                        .gap_2p5()
                                        .child(
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .gap_2()
                                                .child(icons::svg_icon(
                                                    icons::COMPASS,
                                                    15.0,
                                                    move || theme().primary,
                                                ))
                                                .child(
                                                    text(sec.title)
                                                        .text_base()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(move || theme().foreground),
                                                ),
                                        )
                                        .child(grid),
                                );
                            }

                            root.into_element()
                    }),
                )
            },
        ))
}
