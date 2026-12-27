//! Online Discover Home screen: progressive per-block editorial banners & sections
//! with Bento 2.0 semantic roles, skeletons, isolated error recovery, and §06 Shared Element `X`.

use std::sync::Arc;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkSummary, WorkViewMode};
use crate::store::{self, DiscoverSlot, DiscoverSlotKind};
use crate::ui::{
    BorderRole, ButtonKind, ControlRole, MotionToken, RadiusTier, SurfaceRole, TextRole,
    action_busy, action_sm, banner_skeleton, border_color, card, card_long_press_region,
    carousel_arrow_button, carousel_dot_button, control_color, effective_duration_for, grid_gap,
    hint_tooltip, icons, metrics, open_work_summary_sheet, page_horizontal_padding, radius_tier,
    remote_cover_image, screen_toolbar, shared_element_slot, shared_element_transition,
    styled_context_menu, styled_menu_item, styled_menu_separator, surface_color, t,
    text_color_role, tf, work_grid_skeleton, work_item_view_scoped, work_scroll_container,
    work_status_badge,
};

const DISCOVER_SCOPE: &str = "discover";

fn render_spotlight_carousel(
    banners: Vec<WorkSummary>,
    is_mobile: bool,
    container_w: Signal<f32>,
) -> AnyElement {
    let banners: Vec<_> = banners.into_iter().take(6).collect();
    if banners.is_empty() {
        return view().into_element();
    }
    let card_h = if is_mobile { 148.0_f32 } else { 172.0_f32 };
    let cover_w = if is_mobile { 108.0_f32 } else { 126.0_f32 };

    dynamic(move || {
        let count = banners.len();
        let cw = container_w.get();
        let visible_slots = if cw >= 720.0 && count >= 2 {
            2usize
        } else {
            1usize
        };
        let slot_gap = 12.0_f32;
        let slot_w = ((cw - slot_gap * (visible_slots.saturating_sub(1) as f32) - 2.0)
            / (visible_slots as f32))
            .max(240.0)
            .floor();
        let active = store::discover_banner_idx() % count;

        let mut slides_row = view().w_full().flex_row().gap_3();
        for offset in 0..visible_slots {
            let banner_idx = (active + offset) % count;
            let b = &banners[banner_idx];
            let ct = b.content_type;
            let pw_shelf = b.path_word.clone();
            let pw_check = b.path_word.clone();
            let pw_lift = b.path_word.clone();
            let pw_shared = b.path_word.clone();
            let b_open = b.clone();
            let b_menu_open = b.clone();
            let b_menu = b.clone();
            let b_title_confirm = b.title.clone();
            let b_sheet = b.clone();
            let title = b.title.clone();
            let a11y_title = b.title.clone();
            let brief = b.brief.clone();
            let authors = b.authors.join(" / ");
            let status_str = b.status_display.clone();
            let last_ch = b.last_chapter_name.clone().unwrap_or_default();
            let cover = b.cover.clone();
            let cover_shared = cover.clone();
            let subtitle_text = if !brief.is_empty() { brief } else { authors };
            let dup_count = store::discover_work_occurrence_count(ct, &b.path_word);

            let is_lifted = move || store::is_shared_cover_lifted(DISCOVER_SCOPE, ct, &pw_lift);
            let shared_key = Arc::new(move || -> Option<Arc<str>> {
                store::card_shared_element_key(
                    DISCOVER_SCOPE,
                    ct,
                    &pw_shared,
                    &cover_shared,
                    dup_count,
                )
            });

            let banner_card = view()
                .w(px(slot_w))
                .h(px(card_h))
                .flex_shrink_0()
                .flex_row()
                .rounded(move || radius_tier(RadiusTier::Lg))
                .overflow_hidden()
                .bg(move || surface_color(SurfaceRole::Raised))
                .border_1()
                .border_color(move || border_color(BorderRole::Subtle))
                .hover(|s| {
                    s.bg(move || control_color(ControlRole::Hover).opacity(0.24))
                        .border_color(move || border_color(BorderRole::Focus))
                })
                .transition_colors()
                .duration(move || effective_duration_for(MotionToken::Hover))
                .child(
                    card_long_press_region(
                        move || a11y_title.clone(),
                        move || {
                            store::open_detail_from_card(
                                b_open.clone(),
                                DISCOVER_SCOPE,
                                banner_idx,
                                dup_count,
                            )
                        },
                        move || open_work_summary_sheet(b_sheet.clone()),
                        is_mobile,
                    )
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex_row()
                    .child(
                        view()
                            .w(px(cover_w))
                            .h_full()
                            .flex_shrink_0()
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
                                        .shared_element(move || sk())
                                        .shared_resize(nsh_core::SharedResize::Scale)
                                        .shared_transition(shared_element_transition)
                                        .child(remote_cover_image(c, ResizeMode::Cover))
                                },
                            )))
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
                            )),
                    )
                    .child(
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
                                    .child(when(
                                        {
                                            let s = status_str.clone();
                                            move || !s.is_empty()
                                        },
                                        {
                                            let s = status_str;
                                            move || {
                                                view()
                                                    .flex_row()
                                                    .items_center()
                                                    .child(work_status_badge(s.clone()))
                                            }
                                        },
                                    ))
                                    .child(
                                        text(title)
                                            .number_of_lines(2)
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || text_color_role(TextRole::Primary)),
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
                                                        text_color_role(TextRole::Secondary)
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
                                        text(lc.clone()).number_of_lines(1).text_xs().text_color(
                                            move || text_color_role(TextRole::Secondary),
                                        )
                                    }
                                },
                            )),
                    ),
                );

            slides_row = slides_row.child(if is_mobile {
                banner_card.into_element()
            } else {
                styled_context_menu()
                    .trigger(banner_card)
                    .child(styled_menu_item(
                        move || SharedString::from(t("ContextOpenDetail")),
                        move || {
                            store::open_detail_from_card(
                                b_menu_open.clone(),
                                DISCOVER_SCOPE,
                                banner_idx,
                                dup_count,
                            )
                        },
                    ))
                    .child(styled_menu_separator())
                    .child(styled_menu_item(
                        move || {
                            SharedString::from(if store::is_in_bookshelf(ct, &pw_check) {
                                t("BookshelfRemove")
                            } else {
                                t("BookshelfAdd")
                            })
                        },
                        move || {
                            if store::is_in_bookshelf(ct, &b_menu.path_word) {
                                let title_s = b_title_confirm.clone();
                                let pw_rm = b_menu.path_word.clone();
                                store::open_confirm_dialog(
                                    t("BookshelfRemoveConfirmTitle"),
                                    tf("BookshelfRemoveConfirmDesc", &[("title", &title_s)]),
                                    t("BookshelfRemove"),
                                    ButtonKind::Destructive,
                                    true,
                                    move || store::remove_from_bookshelf(ct, pw_rm.clone()),
                                );
                            } else {
                                store::toggle_bookshelf_for_summary(b_menu.clone());
                            }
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
            dots_row = dots_row.child(carousel_arrow_button(
                icons::CHEVRON_LEFT,
                t("CarouselPrevSlide"),
                move || {
                    let cur = store::discover_banner_idx() % count;
                    store::set_discover_banner_idx((cur + count - 1) % count);
                },
            ));
        }

        let mut dots = view().flex_row().items_center().gap_1p5();
        for i in 0..count {
            let is_cur = i == active;
            dots = dots.child(carousel_dot_button(is_cur, i, move || {
                store::set_discover_banner_idx(i)
            }));
        }
        dots_row = dots_row.child(dots);

        if count > 1 {
            dots_row = dots_row.child(carousel_arrow_button(
                icons::CHEVRON_RIGHT,
                t("CarouselNextSlide"),
                move || {
                    let cur = store::discover_banner_idx() % count;
                    store::set_discover_banner_idx((cur + 1) % count);
                },
            ));
        }

        view()
            .w_full()
            .gap_2()
            .child(slides_row)
            .child(dots_row)
            .into_element()
    })
    .into_element()
}

fn render_discover_section(
    title_key: &'static str,
    slot: DiscoverSlot,
    kind: DiscoverSlotKind,
    is_list: bool,
    is_mobile: bool,
    card_w: Signal<f32>,
    base_idx: usize,
) -> AnyElement {
    let header = view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(icons::svg_icon(icons::COMPASS, 15.0, move || {
            theme().primary
        }))
        .child(
            text(move || t(title_key))
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || text_color_role(TextRole::Primary)),
        );

    let body: AnyElement = match slot {
        DiscoverSlot::Idle | DiscoverSlot::Loading => {
            let count = if is_mobile { 6 } else { 8 };
            work_grid_skeleton(is_list, card_w.get_untracked(), count).into_element()
        }
        DiscoverSlot::Ready(items) if items.is_empty() => view()
            .py_4()
            .child(
                text(move || t("NoResults"))
                    .text_xs()
                    .text_color(move || text_color_role(TextRole::Secondary)),
            )
            .into_element(),
        DiscoverSlot::Ready(items) => {
            let mut grid = if is_list {
                view().w_full().gap_2p5()
            } else {
                view().w_full().flex_row().flex_wrap().gap(px(grid_gap()))
            };
            for (i, item) in items.into_iter().enumerate() {
                let dup = store::discover_work_occurrence_count(item.content_type, &item.path_word);
                grid = grid.child(work_item_view_scoped(
                    item,
                    None,
                    move || card_w.get(),
                    Some((DISCOVER_SCOPE, base_idx + i, dup)),
                ));
            }
            grid.into_element()
        }
        DiscoverSlot::Error(err) => card()
            .test_id("discover-section-error")
            .p_3()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                text(err)
                    .flex_1()
                    .min_w(px(120.0))
                    .number_of_lines(2)
                    .text_xs()
                    .text_color(move || theme().destructive),
            )
            .child(action_sm(
                ButtonKind::Secondary,
                move || SharedString::from(t("RetrySection")),
                move || store::retry_discover_slot(kind),
            ))
            .into_element(),
    };

    view()
        .w_full()
        .gap_2p5()
        .child(header)
        .child(body)
        .into_element()
}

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
                .text_color(move || text_color_role(TextRole::Primary)),
            action_busy(
                ButtonKind::Secondary,
                move || {
                    SharedString::from(if store::discover_loading() {
                        t("Refreshing")
                    } else {
                        t("Refresh")
                    })
                },
                store::discover_loading,
                store::refresh_discover,
            ),
            true,
        ));
    }

    page.child(work_scroll_container(
        "discover",
        card_w,
        Some(container_w),
        dynamic(move || {
            let ct = store::content_type();
            let slots = store::discover_slots();
            let is_list = store::work_view_mode() == WorkViewMode::List;
            let mut root = view()
                .w_full()
                .pl(move || px(page_horizontal_padding().0))
                .pr(move || px(page_horizontal_padding().1))
                .gap_5();

            match ct {
                ContentType::Manga => {
                    let banner_el: AnyElement = match &slots.banners {
                        DiscoverSlot::Ready(b) if !b.is_empty() => {
                            render_spotlight_carousel(b.clone(), is_mobile, container_w)
                        }
                        DiscoverSlot::Idle | DiscoverSlot::Loading => {
                            banner_skeleton(is_mobile, container_w.get()).into_element()
                        }
                        _ => {
                            let mut fallback = Vec::new();
                            if let DiscoverSlot::Ready(r) = &slots.recs {
                                fallback.extend(r.iter().take(6).cloned());
                            }
                            if fallback.len() < 6
                                && let DiscoverSlot::Ready(p) = &slots.popular
                            {
                                fallback.extend(p.iter().take(6 - fallback.len()).cloned());
                            }
                            if !fallback.is_empty() {
                                render_spotlight_carousel(fallback, is_mobile, container_w)
                            } else if matches!(slots.recs, DiscoverSlot::Loading)
                                || matches!(slots.popular, DiscoverSlot::Loading)
                            {
                                banner_skeleton(is_mobile, container_w.get()).into_element()
                            } else {
                                view().into_element()
                            }
                        }
                    };
                    root = root.child(banner_el);

                    root = root
                        .child(render_discover_section(
                            "DiscoverSectionRecs",
                            slots.recs,
                            DiscoverSlotKind::MangaRecs,
                            is_list,
                            is_mobile,
                            card_w,
                            6,
                        ))
                        .child(render_discover_section(
                            "DiscoverSectionNewest",
                            slots.newest,
                            DiscoverSlotKind::MangaNewest,
                            is_list,
                            is_mobile,
                            card_w,
                            18,
                        ))
                        .child(render_discover_section(
                            "DiscoverSectionPopular",
                            slots.popular,
                            DiscoverSlotKind::MangaPopular,
                            is_list,
                            is_mobile,
                            card_w,
                            30,
                        ));
                }
                ContentType::Novel => {
                    let banner_el: AnyElement = match &slots.novel_popular {
                        DiscoverSlot::Ready(pop) if !pop.is_empty() => render_spotlight_carousel(
                            pop.iter().take(6).cloned().collect(),
                            is_mobile,
                            container_w,
                        ),
                        DiscoverSlot::Idle | DiscoverSlot::Loading => {
                            banner_skeleton(is_mobile, container_w.get()).into_element()
                        }
                        _ => view().into_element(),
                    };
                    root = root
                        .child(banner_el)
                        .child(render_discover_section(
                            "DiscoverSectionNovelPopular",
                            slots.novel_popular,
                            DiscoverSlotKind::NovelPopular,
                            is_list,
                            is_mobile,
                            card_w,
                            6,
                        ))
                        .child(render_discover_section(
                            "DiscoverSectionNovelLatest",
                            slots.novel_latest,
                            DiscoverSlotKind::NovelLatest,
                            is_list,
                            is_mobile,
                            card_w,
                            18,
                        ));
                }
            }

            root.into_element()
        }),
    ))
}
