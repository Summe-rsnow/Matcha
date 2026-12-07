//! Online Discover Home screen: editorial banners & recommendation sections.

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    action, action_sm, color, compute_card_width, content_type_badge_icon_only,
    content_type_badge_with_text, focus_ring, hint_tooltip, icons, remote_cover_image,
    styled_context_menu, styled_menu_item, styled_menu_separator, t, work_card_sized, ButtonKind,
    MOTION_FAST_MS,
};

pub fn discover_screen() -> impl IntoElement {
    let container_w = signal(820.0_f32);
    let card_w = signal(168.0_f32);
    let scroll_ref = element_ref();
    let restored = stored(false);

    view()
        .flex_1()
        .h_full()
        .p_5()
        .gap_4()
        .child(
            view()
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
                        )
                        .child(dynamic(|| {
                            content_type_badge_with_text(store::content_type()).into_element()
                        })),
                )
                .child(action_sm(
                    ButtonKind::Secondary,
                    move || SharedString::from(t("Refresh")),
                    store::load_discover,
                )),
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
                                store::load_discover,
                            ))
                    },
                )
                .otherwise(move || {
                    scroll()
                        .element_ref(&scroll_ref)
                        .flex_1()
                        .on_scroll(|e: &ScrollEvent| {
                            store::set_scroll_offset("discover", e.offset.y.0)
                        })
                        .on_layout(move |b: &Bounds<Points>| {
                            let w = b.size.width.0;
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
                            let mut root = view().w_full().gap_5().pb_6();

                            // Carousel banners with bottom dots (no horizontal scrollbar)
                            if !feed.banners.is_empty() {
                                let banners: Vec<_> = feed.banners.into_iter().take(6).collect();
                                let count = banners.len();
                                let visible_slots = if container_w.get() >= 680.0 && count >= 2 {
                                    2usize
                                } else {
                                    1usize
                                };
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
                                    let cover = b.cover.clone();

                                    let banner_card = base_button()
                                        .on_press(move || store::open_detail(ct, pw.clone()))
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .h(px(172.0))
                                        .rounded_xl()
                                        .overflow_hidden()
                                        .border_1()
                                        .border_color(move || theme().border)
                                        .hover(|s| s.border_color(move || theme().primary))
                                        .focus_visible(focus_ring)
                                        .child(
                                            view()
                                                .w_full()
                                                .h_full()
                                                .relative()
                                                .child(remote_cover_image(cover, ResizeMode::Cover))
                                                .child(
                                                    view()
                                                        .absolute()
                                                        .top(px(8.0))
                                                        .left(px(8.0))
                                                        .child(content_type_badge_icon_only(ct)),
                                                )
                                                .child(when(
                                                    move || store::is_in_bookshelf(ct, &pw_shelf),
                                                    || {
                                                        view()
                                                            .absolute()
                                                            .top(px(8.0))
                                                            .right(px(8.0))
                                                            .w(px(22.0))
                                                            .h(px(22.0))
                                                            .rounded_full()
                                                            .items_center()
                                                            .justify_center()
                                                            .bg(move || theme().primary)
                                                            .tooltip(hint_tooltip(move || {
                                                                SharedString::from(t("BookshelfAdded"))
                                                            }))
                                                            .child(icons::svg_icon(
                                                                icons::BOOKMARK,
                                                                12.0,
                                                                move || theme().primary_foreground,
                                                            ))
                                                    },
                                                ))
                                                .child(
                                                    view()
                                                        .absolute()
                                                        .left_0()
                                                        .right_0()
                                                        .bottom_0()
                                                        .p_3()
                                                        .bg(move || color("reader-overlay"))
                                                        .gap_0p5()
                                                        .child(
                                                            text(title)
                                                                .number_of_lines(1)
                                                                .text_sm()
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(move || {
                                                                    color("reader-overlay-foreground")
                                                                }),
                                                        )
                                                        .child(
                                                            text(brief)
                                                                .number_of_lines(1)
                                                                .text_xs()
                                                                .text_color(move || {
                                                                    color("reader-overlay-muted")
                                                                }),
                                                        ),
                                                ),
                                        );

                                    slides_row = slides_row.child(
                                        styled_context_menu()
                                            .trigger(banner_card)
                                            .child(styled_menu_item(
                                                move || SharedString::from(t("ContextOpenDetail")),
                                                move || store::open_detail(ct, pw_open.clone()),
                                            ))
                                            .child(styled_menu_separator())
                                            .child(styled_menu_item(
                                                move || {
                                                    SharedString::from(
                                                        if store::is_in_bookshelf(ct, &pw_check) {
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
                                            .accessibility_label(Some(SharedString::from("Previous slide")))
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
                                            .accessibility_label(Some(SharedString::from(format!(
                                                "Slide {}",
                                                i + 1
                                            ))))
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
                                                store::set_discover_banner_idx((cur + 1) % count);
                                            })
                                            .accessibility_label(Some(SharedString::from("Next slide")))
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

                                root = root.child(
                                    view().w_full().gap_2().child(slides_row).child(dots_row),
                                );
                            }

                            for sec in feed.sections {
                                let mut grid = view().w_full().flex_row().flex_wrap().gap_3();
                                for item in sec.items {
                                    grid = grid.child(work_card_sized(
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
