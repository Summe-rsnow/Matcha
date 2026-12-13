//! Virtualized top-level grouped work list for the Downloads screen (zero per-row local signals).

use std::collections::HashSet;

use bento::format::format_bytes;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus};
use crate::store;
use crate::ui::{
    action_sm_disabled, border_color, bottom_scroll_clearance, card_region_button,
    content_type_badge_with_text_reactive, control_color, effective_duration_for, empty_state,
    icons, page_horizontal_padding, progress_bar, radius_tier, remote_cover_image_reactive,
    status_badge, surface_color, t, text_color_role, BorderRole, ButtonKind, ControlRole,
    MotionToken, RadiusTier, SurfaceRole, TextRole, ValueTone,
};

use super::grouping::{group_downloads, matches_filter, WorkDownloadGroup};
use super::select_check_badge;

fn group_status_label(g: &WorkDownloadGroup, paused: bool) -> String {
    let loc = store::locale();
    let completed_s = g.completed.to_string();
    let total_s = g.tasks.len().to_string();
    let failed_s = g.failed.to_string();
    if g.active > 0 {
        if paused {
            crate::i18n::tf(
                loc,
                "DownloadGroupPaused",
                &[("completed", &completed_s), ("total", &total_s)],
            )
        } else {
            crate::i18n::tf(
                loc,
                "DownloadGroupDownloading",
                &[("completed", &completed_s), ("total", &total_s)],
            )
        }
    } else if g.failed > 0 && g.completed == 0 {
        t("DownloadStatusFailed").to_owned()
    } else if g.failed > 0 {
        crate::i18n::tf(
            loc,
            "DownloadGroupPartialFailed",
            &[
                ("completed", &completed_s),
                ("total", &total_s),
                ("failed", &failed_s),
            ],
        )
    } else {
        crate::i18n::tf(loc, "DownloadGroupCompleted", &[("total", &total_s)])
    }
}

fn group_status_tone(g: &WorkDownloadGroup, paused: bool) -> ValueTone {
    if g.active > 0 {
        if paused {
            ValueTone::Warn
        } else {
            ValueTone::Info
        }
    } else if g.failed > 0 && g.completed == 0 {
        ValueTone::Bad
    } else if g.failed > 0 {
        ValueTone::Warn
    } else {
        ValueTone::Ok
    }
}

fn group_meta_line(g: &WorkDownloadGroup) -> String {
    let loc = store::locale();
    let total_s = g.tasks.len().to_string();
    if g.total_bytes > 0 {
        let size_s = format_bytes(g.total_bytes);
        crate::i18n::tf(
            loc,
            "DownloadGroupMetaWithBytes",
            &[("total", &total_s), ("size", &size_s)],
        )
    } else {
        crate::i18n::tf(loc, "DownloadGroupMetaTap", &[("total", &total_s)])
    }
}

pub(super) fn render_grouped_work_list(
    pad: f32,
    selected_work: Signal<Option<(ContentType, String)>>,
    manage_mode: Signal<bool>,
    selected_keys: Signal<HashSet<String>>,
) -> impl IntoElement {
    let groups = computed(move || {
        let f = store::download_filter();
        group_downloads(store::downloads())
            .into_iter()
            .filter(|g| g.tasks.iter().any(|t| matches_filter(t.status, f)))
            .collect::<Vec<_>>()
    });

    let (pad_l, pad_r) = page_horizontal_padding();

    when(move || groups.with(Vec::is_empty), move || {
        view()
            .px(px(pad))
            .py_12()
            .child(empty_state(
                move || SharedString::from(t("DownloadsEmpty")),
                move || SharedString::from(t("DownloadsEmptyDesc")),
            ))
    })
    .otherwise(move || {
        view()
            .w_full()
            .pl(px(pad_l))
            .pr(px(pad_r))
            .pb(move || px(bottom_scroll_clearance()))
            .child(
                list(
                    move || groups.with(Vec::len),
                    move |at| {
                        // Zero per-row local signals: derive everything from `groups` at `at.index()`.
                        let group =
                            computed(move || groups.with(|list| list.get(at.index()).cloned()));
                        let is_checked = move || {
                            manage_mode.get()
                                && group.with(|opt| {
                                    opt.as_ref().is_some_and(|g| {
                                        selected_keys.with(|set| set.contains(&g.key))
                                    })
                                })
                        };
                        let show_progress = move || {
                            group.with(|opt| {
                                opt.as_ref()
                                    .is_some_and(|g| g.active > 0 || g.completed < g.tasks.len())
                            })
                        };
                        let has_completed = move || {
                            !manage_mode.get()
                                && group.with(|opt| {
                                    opt.as_ref().is_some_and(|g| {
                                        g.tasks
                                            .iter()
                                            .any(|t| t.status == DownloadStatus::Completed)
                                    })
                                })
                        };

                        let info = view()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_1p5()
                            .child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        text(move || {
                                            group.with(|opt| {
                                                opt.as_ref()
                                                    .map(|g| g.work_title.clone())
                                                    .unwrap_or_default()
                                            })
                                        })
                                        .number_of_lines(1)
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || text_color_role(TextRole::Primary)),
                                    )
                                    .child(content_type_badge_with_text_reactive(move || {
                                        group.with(|opt| {
                                            opt.as_ref()
                                                .map_or(ContentType::Manga, |g| g.content_type)
                                        })
                                    }))
                                    .child(status_badge(
                                        move || {
                                            let paused = store::downloads_paused();
                                            SharedString::from(group.with(|opt| {
                                                opt.as_ref()
                                                    .map(|g| group_status_label(g, paused))
                                                    .unwrap_or_default()
                                            }))
                                        },
                                        move || {
                                            let paused = store::downloads_paused();
                                            group.with(|opt| {
                                                opt.as_ref().map_or(ValueTone::Neutral, |g| {
                                                    group_status_tone(g, paused)
                                                })
                                            })
                                        },
                                    )),
                            )
                            .child(
                                text(move || {
                                    group.with(|opt| {
                                        opt.as_ref().map(group_meta_line).unwrap_or_default()
                                    })
                                })
                                .number_of_lines(1)
                                .text_xs()
                                .tabular_nums()
                                .text_color(move || text_color_role(TextRole::Secondary)),
                            )
                            .child(when(show_progress, move || {
                                progress_bar(
                                    move || {
                                        group.with(|opt| {
                                            opt.as_ref().map_or(0.0, |g| g.overall_pct)
                                        })
                                    },
                                    None,
                                )
                            }));

                        let cover_btn = card_region_button(
                            move || Some(SharedString::from(t("ContextOpenDetail"))),
                            move || {
                                if let Some(g) = group.get_untracked() {
                                    if manage_mode.get_untracked() {
                                        selected_keys.update(|set| {
                                            if !set.remove(&g.key) {
                                                set.insert(g.key);
                                            }
                                        });
                                    } else {
                                        store::open_detail(g.content_type, g.path_word);
                                    }
                                }
                            },
                        )
                        .w(px(56.0))
                        .h(px(76.0))
                        .flex_shrink_0()
                        .rounded(move || radius_tier(RadiusTier::Md))
                        .overflow_hidden()
                        .border_1()
                        .border_color(move || border_color(BorderRole::Subtle))
                        .hover(|s| s.border_color(move || border_color(BorderRole::Focus)))
                        .child(remote_cover_image_reactive(
                            move || {
                                group.with(|opt| {
                                    opt.as_ref()
                                        .map(|g| g.work_cover.clone())
                                        .unwrap_or_default()
                                })
                            },
                            ResizeMode::Cover,
                        ));

                        let right_btn = card_region_button(
                            move || {
                                Some(SharedString::from(group.with(|opt| {
                                    opt.as_ref()
                                        .map(|g| g.work_title.clone())
                                        .unwrap_or_default()
                                })))
                            },
                            move || {
                                if let Some(g) = group.get_untracked() {
                                    if manage_mode.get_untracked() {
                                        selected_keys.update(|set| {
                                            if !set.remove(&g.key) {
                                                set.insert(g.key);
                                            }
                                        });
                                    } else {
                                        selected_keys.set(HashSet::new());
                                        selected_work.set(Some((g.content_type, g.path_word)));
                                    }
                                }
                            },
                        )
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .rounded(move || radius_tier(RadiusTier::Md))
                        .child(info)
                        .child(when(
                            move || !manage_mode.get(),
                            || {
                                view().flex_shrink_0().child(icons::svg_icon(
                                    icons::CHEVRON_RIGHT,
                                    16.0,
                                    move || text_color_role(TextRole::Secondary),
                                ))
                            },
                        ));

                        view()
                            .w_full()
                            .p_3()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .rounded(move || radius_tier(RadiusTier::Lg))
                            .border_1()
                            .border_color(move || {
                                if is_checked() {
                                    theme().primary
                                } else {
                                    border_color(BorderRole::Subtle)
                                }
                            })
                            .bg(move || {
                                if is_checked() {
                                    control_color(ControlRole::Selected)
                                } else {
                                    surface_color(SurfaceRole::Raised)
                                }
                            })
                            .hover(|s| {
                                s.bg(move || control_color(ControlRole::Hover).opacity(0.24))
                                    .border_color(move || border_color(BorderRole::Focus))
                            })
                            .transition_colors()
                            .duration(move || effective_duration_for(MotionToken::Hover))
                            .child(when(
                                move || manage_mode.get(),
                                move || select_check_badge(is_checked),
                            ))
                            .child(cover_btn)
                            .child(right_btn)
                            .child(when(has_completed, move || {
                                view().flex_shrink_0().child(action_sm_disabled(
                                    ButtonKind::Secondary,
                                    move || {
                                        SharedString::from(if store::exporting_downloads() {
                                            t("DownloadExporting")
                                        } else {
                                            t("DownloadSaveAllLocal")
                                        })
                                    },
                                    store::exporting_downloads,
                                    move || {
                                        if let Some(g) = group.get_untracked() {
                                            let ids: Vec<String> = g
                                                .tasks
                                                .iter()
                                                .filter(|t| t.status == DownloadStatus::Completed)
                                                .map(|t| t.id.clone())
                                                .collect();
                                            store::export_downloads_to_local(ids);
                                        }
                                    },
                                ))
                            }))
                    },
                )
                .key("downloads-group-list")
                .keys(move || {
                    groups.with(|list| {
                        list.iter()
                            .map(|g| g.key.clone())
                            .collect::<Vec<String>>()
                    })
                })
                .row_gap(px(10.0))
                .estimated_item_size(px(104.0))
                .viewport(ListViewport::Parent),
            )
    })
}
