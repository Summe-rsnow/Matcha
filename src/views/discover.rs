//! Online Discover Home screen: editorial banners & recommendation sections.

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::WorkViewMode;
use crate::store;
use crate::ui::{
    action, action_sm, compute_card_width, content_type_badge_with_text, focus_ring, hint_tooltip,
    icons, remote_cover_image, status_badge, styled_context_menu, styled_menu_item,
    styled_menu_separator, t, view_mode_toggle_button, work_item_view, ButtonKind, ValueTone,
    MOTION_FAST_MS,
};

pub fn discover_screen() -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let pad = if is_mobile { 12.0_f32 } else { 20.0_f32 };
    let container_w = signal(if is_mobile { 336.0_f32 } else { 820.0_f32 });
    let card_w = signal(if is_mobile { 160.0_f32 } else { 168.0_f32 });
    let scroll_ref = element_ref();
    let restored = stored(false);

    view()
        .flex_1()
        .h_full()
        .pt(px(pad))
        .gap_4()
        .child(
            view()
                .px(px(pad))
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(move || t("NavDiscover"))
                                .role(AccessibilityRole::Header)
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(view_mode_toggle_button())
                        .child(action_sm(
                            ButtonKind::Secondary,
                            move || SharedString::from(t("Refresh")),
                            store::refresh_discover,
                        )),
                ),
        )
        .child(
            when(
                move || store::discover_loading() && store::discover_feed().is_none(),
                || {
                    view()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .child(
                            text(move || t("Loading"))
                                .text_sm()
                                .text_color(move || theme().muted_foreground),
                        )
                },
            )
            .otherwise(move || {
                when(
                    move || store::discover_error().is_some() && store::discover_feed().is_none(),
                    || {
                        view()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap_3()
                            .child(
                                text(move || store::discover_error().unwrap_or_default())
                                    .text_sm()
                                    .text_color(move || theme().destructive),
                            )
                            .child(action(
                                ButtonKind::Primary,
                                move || SharedString::from(t("Retry")),
                                store::refresh_discover,
                            ))
                    },
                )
                .otherwise(move || {
                    scroll()
                        .element_ref(&scroll_ref)
                        .flex_1()
                        .w_full()
                        .on_scroll(|e: &ScrollEvent| {
                            store::set_scroll_offset("discover", e.offset.y.0)
                        })
                        .on_layout(move |b: &Bounds<Points>| {
                            let w = (b.size.width.0 - pad * 2.0).max(0.0);
                            if w > 100.0 {
                                if (container_w.get_untracked() - w).abs() > 4.0 {
                                    container_w.set(w);
                                }
                                let next_cw = compute_card_width(w);
                                if (card_w.get_untracked() - next_cw).abs() > 1.5 {
                                    card_w.set(next_cw);
                                }
                            }
                            if !restored.get() {
                                restored.replace(true);
                                let y = store::scroll_offset("discover");
                                if y > 0.5 {
                                    scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                                }
                            }
                        })
                        .child(dynamic(move || {
                            let Some(feed) = store::discover_feed() else {
                                return view().into_element();
                            };
                            let mut root = view().w_full().px(px(pad)).gap_5().pb_6();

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

                                        slides_row = slides_row.child(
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
                                                )),
                                        );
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
                                    view().w_full().flex_row().flex_wrap().gap(px(crate::ui::grid_gap()))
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
                        }))
                })
            }),
        )
}
