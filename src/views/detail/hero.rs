//! Work Detail hero card (cover with §06 Shared Element `X` target, reactive metadata,
//! reading mode, bookshelf & download actions).

use std::collections::HashSet;

use bento::motion::{MotionToken, trigger_layout_animation};
use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, ReadingMode};
use crate::store;
use crate::ui::{
    BorderRole, ButtonKind, ControlRole, PRESS_ICON_SCALE, RadiusTier, SurfaceRole, TextRole,
    ValueTone, action, border_color, card, content_type_badge_with_text_reactive, control_color,
    effective_duration_for, effective_scale, focus_ring, icons, radius_tier,
    remote_cover_image_reactive, segmented_text_group, segmented_text_item, shared_element_slot,
    shared_element_transition, skeleton_bar, skeleton_block, status_badge, styled_menu,
    styled_menu_item, surface_color, t, text_color_role, work_status_badge,
};

fn cover_card(w: f32, h: f32) -> impl IntoElement {
    shared_element_slot(
        view()
            .test_id("detail-hero-cover")
            .shared_element(store::detail_shared_element_key)
            .shared_resize(nsh_core::SharedResize::Scale)
            .shared_transition(shared_element_transition)
            .w_full()
            .h_full()
            .rounded(move || radius_tier(RadiusTier::Lg))
            .overflow_hidden()
            .border_1()
            .border_color(move || border_color(BorderRole::Subtle))
            .bg(move || surface_color(SurfaceRole::Inset))
            .child(remote_cover_image_reactive(
                || store::detail().map(|d| d.cover).unwrap_or_default(),
                ResizeMode::Cover,
            )),
    )
    .w(px(w))
    .h(px(h))
    .flex_shrink_0()
}

pub(super) fn detail_hero_card(
    is_mobile: bool,
    select_mode: Signal<bool>,
    selected_ids: Signal<HashSet<String>>,
    range_mode: Signal<bool>,
    range_anchor: Signal<Option<usize>>,
) -> impl IntoElement {
    let ct_fn = || {
        store::detail()
            .map(|d| d.content_type)
            .unwrap_or(ContentType::Manga)
    };
    let is_preview = store::detail_preview_only;
    let brief_expanded = signal(false);

    let theme_pills = dynamic(move || {
        let Some(d) = store::detail() else {
            return view().into_element();
        };
        let mut row = view().flex_row().flex_wrap().gap_1p5();
        if d.themes.is_empty() && is_preview() {
            row = row
                .child(skeleton_block(52.0, 20.0, 10.0))
                .child(skeleton_block(60.0, 20.0, 10.0))
                .child(skeleton_block(48.0, 20.0, 10.0));
        } else {
            for th in d.themes.into_iter().take(8) {
                row = row.child(status_badge(th.name, ValueTone::Neutral));
            }
        }
        row.into_element()
    });

    let reading_mode_row = when(
        move || ct_fn() == ContentType::Manga,
        move || {
            let pw_now = || store::detail().map(|d| d.path_word).unwrap_or_default();
            view()
                .test_id("detail-reading-mode-row")
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    text(move || t("DetailReadingMode"))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || text_color_role(TextRole::Secondary)),
                )
                .child(
                    segmented_text_group()
                        .child(segmented_text_item(
                            move || store::manga_reading_mode_pref(&pw_now()).is_none(),
                            move || SharedString::from(t("DetailReadingModeDefault")),
                            move || store::set_manga_reading_mode_pref(pw_now(), None),
                        ))
                        .child(segmented_text_item(
                            move || {
                                store::manga_reading_mode_pref(&pw_now())
                                    == Some(ReadingMode::Scroll)
                            },
                            move || SharedString::from(t("ReaderScroll")),
                            move || {
                                store::set_manga_reading_mode_pref(
                                    pw_now(),
                                    Some(ReadingMode::Scroll),
                                )
                            },
                        ))
                        .child(segmented_text_item(
                            move || {
                                store::manga_reading_mode_pref(&pw_now())
                                    == Some(ReadingMode::PageFlip)
                            },
                            move || SharedString::from(t("ReaderPageFlip")),
                            move || {
                                store::set_manga_reading_mode_pref(
                                    pw_now(),
                                    Some(ReadingMode::PageFlip),
                                )
                            },
                        )),
                )
        },
    );

    let start_read_btn = crate::ui::responsive_action_disabled(
        ButtonKind::Primary,
        move || {
            let has_hist = store::detail()
                .is_some_and(|d| store::history_for(d.content_type, &d.path_word).is_some());
            SharedString::from(if has_hist {
                t("ContinueReading")
            } else {
                t("StartReading")
            })
        },
        || false,
        move || {
            let Some(d) = untracked(store::detail) else {
                return;
            };
            let hist = untracked(|| store::history_for(d.content_type, &d.path_word));
            let chs = untracked(store::detail_chapters);
            let target_id = hist
                .as_ref()
                .map(|h| h.chapter_id.clone())
                .or_else(|| chs.first().map(|c| c.id.clone()));
            let pos = hist.as_ref().map(|h| h.position).unwrap_or(0);
            if let Some(cid) = target_id {
                match d.content_type {
                    ContentType::Manga => {
                        store::open_manga_reader(d.path_word, d.title, d.cover, chs, cid, pos)
                    }
                    ContentType::Novel => {
                        store::open_novel_reader(d.path_word, d.title, d.cover, chs, cid, pos)
                    }
                }
            }
        },
    );

    let shelf_btn = crate::ui::responsive_action_disabled(
        ButtonKind::Secondary,
        move || {
            let in_shelf = store::detail()
                .is_some_and(|d| store::is_in_bookshelf(d.content_type, &d.path_word));
            SharedString::from(if in_shelf {
                t("BookshelfAdded")
            } else {
                t("BookshelfAdd")
            })
        },
        || false,
        store::toggle_bookshelf_for_detail,
    );

    let enqueue_all_chapters = move || {
        let Some(d) = untracked(store::detail) else {
            return;
        };
        let chs = untracked(store::detail_chapters);
        store::enqueue_download_chapters(d.content_type, d.path_word, d.title, d.cover, chs);
    };

    let toggle_select_chapters = move || {
        let next = !select_mode.get_untracked();
        select_mode.set(next);
        if !next {
            selected_ids.set(HashSet::new());
            range_mode.set(false);
            range_anchor.set(None);
        }
    };

    let action_buttons = if is_mobile {
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap_2()
            .pt_1()
            .child(view().flex_1().min_w(px(0.0)).child(start_read_btn))
            .child(shelf_btn)
            .child(
                base_button()
                    .on_press(|| store::set_detail_more_sheet_open(true))
                    .selected(store::detail_more_sheet_open)
                    .accessibility_label(move || Some(SharedString::from(t("DetailMoreActions"))))
                    .w(px(48.0))
                    .h(px(48.0))
                    .flex_shrink_0()
                    .rounded(move || radius_tier(RadiusTier::Full))
                    .items_center()
                    .justify_center()
                    .style_when(store::detail_more_sheet_open, |s| {
                        s.bg(move || control_color(ControlRole::Selected))
                    })
                    .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
                    .active(|s| {
                        s.bg(move || control_color(ControlRole::Pressed))
                            .scale(move || effective_scale(PRESS_ICON_SCALE))
                    })
                    .transition()
                    .ease_out()
                    .duration(move || effective_duration_for(MotionToken::Hover))
                    .focus_visible(focus_ring)
                    .child(icons::svg_icon(icons::MORE_HORIZONTAL, 20.0, move || {
                        if store::detail_more_sheet_open() {
                            theme().primary
                        } else {
                            text_color_role(TextRole::Primary)
                        }
                    })),
            )
            .into_element()
    } else {
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .pt_1()
            .child(start_read_btn)
            .child(shelf_btn)
            .child(
                styled_menu()
                    .trigger(
                        view()
                            .test_id("detail-download-menu")
                            .role(AccessibilityRole::Button)
                            .focusable(true)
                            .h(px(36.0))
                            .px_3()
                            .rounded(move || radius_tier(RadiusTier::Md))
                            .border_1()
                            .border_color(move || border_color(BorderRole::Subtle))
                            .bg(move || surface_color(SurfaceRole::Raised))
                            .flex_row()
                            .items_center()
                            .gap_1p5()
                            .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
                            .focus_visible(focus_ring)
                            .child(icons::svg_icon(icons::DOWNLOAD, 14.0, move || {
                                text_color_role(TextRole::Primary)
                            }))
                            .child(
                                text(move || t("NavDownloads"))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || text_color_role(TextRole::Primary)),
                            )
                            .child(icons::svg_icon(icons::CHEVRON_DOWN, 12.0, move || {
                                text_color_role(TextRole::Secondary)
                            })),
                    )
                    .child(styled_menu_item(
                        move || SharedString::from(t("DownloadAll")),
                        enqueue_all_chapters,
                    ))
                    .child(styled_menu_item(
                        move || {
                            SharedString::from(if select_mode.get() {
                                t("DownloadExitSelect")
                            } else {
                                t("DownloadSelectChapters")
                            })
                        },
                        toggle_select_chapters,
                    )),
            )
            .into_element()
    };

    let meta_row_el = view()
        .w_full()
        .min_w(px(0.0))
        .gap_1p5()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(content_type_badge_with_text_reactive(ct_fn))
                .child(when(
                    || store::detail().is_some_and(|d| !d.status_display.is_empty()),
                    || {
                        work_status_badge(|| {
                            SharedString::from(
                                store::detail()
                                    .map(|d| d.status_display)
                                    .unwrap_or_default(),
                            )
                        })
                    },
                )),
        )
        .child(
            text(|| {
                store::detail()
                    .map(|d| {
                        d.authors
                            .iter()
                            .map(|a| a.name.as_str())
                            .collect::<Vec<_>>()
                            .join(" / ")
                    })
                    .unwrap_or_default()
            })
            .w_full()
            .min_w(px(0.0))
            .number_of_lines(1)
            .truncate()
            .text_xs()
            .text_color(move || text_color_role(TextRole::Secondary)),
        );

    let brief_el = when(
        || store::detail().is_some_and(|d| !d.brief.trim().is_empty()),
        move || {
            let has_long_brief = move || {
                store::detail().is_some_and(|d| {
                    let t = d.brief.trim();
                    t.chars().count() > 72 || t.contains('\n')
                })
            };
            view()
                .w_full()
                .gap_1()
                .child(dynamic(move || {
                    let expanded = brief_expanded.get();
                    let body = text(|| store::detail().map(|d| d.brief).unwrap_or_default())
                        .text_xs()
                        .text_color(move || text_color_role(TextRole::Secondary));
                    if expanded {
                        body.into_element()
                    } else {
                        body.number_of_lines(3).into_element()
                    }
                }))
                .child(when(has_long_brief, move || {
                    view()
                        .test_id("detail-brief-toggle")
                        .flex_row()
                        .justify_end()
                        .child(action(
                            ButtonKind::Ghost,
                            move || {
                                SharedString::from(if brief_expanded.get() {
                                    t("DetailBriefCollapse")
                                } else {
                                    t("DetailBriefExpand")
                                })
                            },
                            move || {
                                trigger_layout_animation(MotionToken::Layout);
                                brief_expanded.update(|v| *v = !*v);
                            },
                        ))
                }))
        },
    );

    if is_mobile {
        card()
            .p_3()
            .gap_3()
            .child(
                view()
                    .flex_row()
                    .gap_3()
                    .child(cover_card(104.0, 142.0))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_2()
                            .child(
                                text(|| store::detail().map(|d| d.title).unwrap_or_default())
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || text_color_role(TextRole::Primary)),
                            )
                            .child(meta_row_el)
                            .child(theme_pills),
                    ),
            )
            .child(brief_el)
            .child(when(
                move || is_preview() && store::detail().is_none_or(|d| d.brief.trim().is_empty()),
                || {
                    view()
                        .gap_1p5()
                        .child(skeleton_bar(12.0, 4.0))
                        .child(skeleton_block(180.0, 12.0, 4.0))
                },
            ))
            .child(action_buttons)
    } else {
        card()
            .p_4()
            .flex_row()
            .gap_5()
            .child(cover_card(164.0, 228.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_2()
                    .child(
                        text(|| store::detail().map(|d| d.title).unwrap_or_default())
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || text_color_role(TextRole::Primary)),
                    )
                    .child(meta_row_el)
                    .child(theme_pills)
                    .child(brief_el)
                    .child(when(is_preview, || {
                        view()
                            .gap_1p5()
                            .child(skeleton_bar(12.0, 4.0))
                            .child(skeleton_block(240.0, 12.0, 4.0))
                    }))
                    .child(reading_mode_row)
                    .child(action_buttons),
            )
    }
}
