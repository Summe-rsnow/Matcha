//! Settings — Storage, Downloads & 3-tier Disk Cache subsection.

use bento::format::format_bytes;
use nsh_core::element::LinkedSignal;
use nsh_core::prelude::*;

use crate::cache::policy::{
    API_LIMIT_MAX, API_LIMIT_MIN, API_LIMIT_STEP, CONTENT_MB_MAX, CONTENT_MB_MIN, CONTENT_MB_STEP,
    COVER_MB_MAX, COVER_MB_MIN, COVER_MB_STEP,
};
use crate::store;
use crate::ui::{
    BorderRole, ButtonKind, ControlRole, MotionToken, PRESS_SCALE, RadiusTier, SurfaceRole,
    TextRole, action, action_busy, border_color, card, control_color, divider,
    effective_duration_for, effective_scale, focus_ring, icons, radius_tier, responsive_action_sm,
    section_title_with_icon, setting_row, slider, surface_color, t, text_color_role, text_field,
};

fn stepper_icon_button(
    icon_svg: &'static str,
    a11y_label: impl Fn() -> SharedString + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let sz = if is_mobile { 48.0 } else { 28.0 };
    nsh_base::button()
        .on_press(on_press)
        .accessibility_label(move || Some(a11y_label()))
        .w(px(sz))
        .h(px(sz))
        .flex_shrink_0()
        .rounded(move || {
            radius_tier(if is_mobile {
                RadiusTier::Md
            } else {
                RadiusTier::Sm
            })
        })
        .items_center()
        .justify_center()
        .bg(move || surface_color(SurfaceRole::Raised))
        .border_1()
        .border_color(move || border_color(BorderRole::Subtle))
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Press))
        .focus_visible(focus_ring)
        .child(icons::svg_icon(
            icon_svg,
            if is_mobile { 16.0 } else { 13.0 },
            move || text_color_role(TextRole::Primary),
        ))
}

fn format_mb_limit(mb: u64) -> String {
    if mb == 0 {
        t("SettingsCacheOff").to_owned()
    } else if mb >= 1024 && mb.is_multiple_of(1024) {
        format!("{} GB", mb / 1024)
    } else {
        format!("{mb} MB")
    }
}

fn cache_tier_row(
    label_key: &'static str,
    subtitle: impl Fn() -> SharedString + 'static,
    value_signal: LinkedSignal<f64>,
    min: u64,
    max: u64,
    step: u64,
    value_display: impl Fn(u64) -> String + 'static,
    on_commit: impl Fn() + 'static,
    on_clear: impl Fn() + 'static,
) -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    if is_mobile {
        view()
            .w_full()
            .gap_1p5()
            .py_1()
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_0p5()
                            .child(
                                text(move || t(label_key))
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || text_color_role(TextRole::Primary)),
                            )
                            .child(
                                text(subtitle)
                                    .text_xs()
                                    .text_color(move || text_color_role(TextRole::Secondary)),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .flex_shrink_0()
                            .child(
                                text(move || value_display(value_signal.get().round() as u64))
                                    .text_xs()
                                    .tabular_nums()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || text_color_role(TextRole::Primary)),
                            )
                            .child(responsive_action_sm(
                                ButtonKind::Destructive,
                                move || SharedString::from(t("SettingsCacheClear")),
                                on_clear,
                            )),
                    ),
            )
            .child(view().w_full().child(slider(
                move || value_signal.get(),
                min as f64,
                max as f64,
                step as f64,
                move || SharedString::from(t(label_key)),
                move |v| value_signal.set(v),
                move |v| {
                    value_signal.set(v);
                    on_commit();
                },
            )))
            .into_element()
    } else {
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_4()
            .py_1()
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_0p5()
                    .child(
                        text(move || t(label_key))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || text_color_role(TextRole::Primary)),
                    )
                    .child(
                        text(subtitle)
                            .text_xs()
                            .text_color(move || text_color_role(TextRole::Secondary)),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2p5()
                    .flex_shrink_0()
                    .child(view().w(px(150.0)).child(slider(
                        move || value_signal.get(),
                        min as f64,
                        max as f64,
                        step as f64,
                        move || SharedString::from(t(label_key)),
                        move |v| value_signal.set(v),
                        move |v| {
                            value_signal.set(v);
                            on_commit();
                        },
                    )))
                    .child(
                        view().w(px(64.0)).items_end().child(
                            text(move || value_display(value_signal.get().round() as u64))
                                .text_xs()
                                .tabular_nums()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || text_color_role(TextRole::Primary)),
                        ),
                    )
                    .child(responsive_action_sm(
                        ButtonKind::Destructive,
                        move || SharedString::from(t("SettingsCacheClear")),
                        on_clear,
                    )),
            )
            .into_element()
    }
}

pub(super) fn storage_section(
    download_dir: Signal<String>,
    api_limit_sig: LinkedSignal<f64>,
    cover_mb_sig: LinkedSignal<f64>,
    content_mb_sig: LinkedSignal<f64>,
) -> impl IntoElement {
    let commit_limits = move || {
        store::set_cache_limits(
            api_limit_sig.get_untracked().round() as u64,
            cover_mb_sig.get_untracked().round() as u64,
            content_mb_sig.get_untracked().round() as u64,
        );
    };
    view()
        .w_full()
        .gap_4()
        .child(
            card()
                .p_4()
                .gap_3p5()
                .child(section_title_with_icon(icons::DOWNLOAD, move || {
                    SharedString::from(t("DownloadsTitle"))
                }))
                .child(setting_row(
                    move || SharedString::from(t("SettingsDownloadNotify")),
                    move || SharedString::from(t("SettingsDownloadNotifyDesc")),
                    bento::ui::toggle_switch_labeled(
                        || store::settings().download_notifications,
                        move || SharedString::from(t("SettingsDownloadNotify")),
                        None,
                        store::set_download_notifications,
                    ),
                ))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            text(move || t("SettingsChapterConcurrency"))
                                .text_sm()
                                .text_color(move || text_color_role(TextRole::Primary)),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .child(stepper_icon_button(
                                    icons::MINUS,
                                    move || SharedString::from(t("SettingsChapterConcurrencyDec")),
                                    || {
                                        let cur = store::settings().download_chapter_concurrency;
                                        store::set_download_chapter_concurrency(
                                            cur.saturating_sub(1).max(1),
                                        );
                                    },
                                ))
                                .child(
                                    text(move || {
                                        format!(
                                            "{}",
                                            store::settings().download_chapter_concurrency
                                        )
                                    })
                                    .w(px(28.0))
                                    .text_center()
                                    .text_sm()
                                    .tabular_nums()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || text_color_role(TextRole::Primary)),
                                )
                                .child(stepper_icon_button(
                                    icons::PLUS,
                                    move || SharedString::from(t("SettingsChapterConcurrencyInc")),
                                    || {
                                        let cur = store::settings().download_chapter_concurrency;
                                        store::set_download_chapter_concurrency((cur + 1).min(6));
                                    },
                                )),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            text(move || t("SettingsImageConcurrency"))
                                .text_sm()
                                .text_color(move || text_color_role(TextRole::Primary)),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .child(stepper_icon_button(
                                    icons::MINUS,
                                    move || SharedString::from(t("SettingsImageConcurrencyDec")),
                                    || {
                                        let cur = store::settings().download_image_concurrency;
                                        store::set_download_image_concurrency(
                                            cur.saturating_sub(1).max(1),
                                        );
                                    },
                                ))
                                .child(
                                    text(move || {
                                        format!("{}", store::settings().download_image_concurrency)
                                    })
                                    .w(px(28.0))
                                    .text_center()
                                    .text_sm()
                                    .tabular_nums()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || text_color_role(TextRole::Primary)),
                                )
                                .child(stepper_icon_button(
                                    icons::PLUS,
                                    move || SharedString::from(t("SettingsImageConcurrencyInc")),
                                    || {
                                        let cur = store::settings().download_image_concurrency;
                                        store::set_download_image_concurrency((cur + 1).min(6));
                                    },
                                )),
                        ),
                ),
        )
        // Download Storage card (desktop only; Android uses app-private storage)
        .child(when(
            || !bento::shell::is_mobile_platform(),
            move || {
                card()
                    .p_4()
                    .gap_3()
                    .child(section_title_with_icon(icons::FOLDER, move || {
                        SharedString::from(t("SettingsDownload"))
                    }))
                    .child(
                        text(move || {
                            format!(
                                "{}: {}",
                                t("SettingsDownloadEffective"),
                                store::download_dir_display()
                            )
                        })
                        .text_xs()
                        .text_color(move || text_color_role(TextRole::Secondary)),
                    )
                    .child(
                        text_field(
                            move || download_dir.get(),
                            store::download_dir_display,
                            move |v: &str| download_dir.set(v.to_owned()),
                        )
                        .auto_correct(false),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(action(
                                ButtonKind::Primary,
                                move || SharedString::from(t("SettingsDownloadSave")),
                                move || store::set_download_dir(download_dir.get_untracked()),
                            ))
                            .child(action(
                                ButtonKind::Secondary,
                                move || SharedString::from(t("DownloadOpenFolder")),
                                store::open_download_root,
                            ))
                            .child(action(
                                ButtonKind::Ghost,
                                move || SharedString::from(t("SettingsDownloadReset")),
                                move || {
                                    store::open_confirm_dialog(
                                        t("SettingsDownloadResetConfirmTitle"),
                                        t("SettingsDownloadResetConfirmDesc"),
                                        t("SettingsDownloadReset"),
                                        ButtonKind::Destructive,
                                        true,
                                        move || {
                                            download_dir.set(String::new());
                                            store::set_download_dir(String::new());
                                        },
                                    );
                                },
                            )),
                    )
            },
        ))
        // Cache Management card
        .child(
            card()
                .p_4()
                .gap_3()
                .child(section_title_with_icon(icons::DATABASE, move || {
                    SharedString::from(t("SettingsCache"))
                }))
                .child(
                    text(move || t("SettingsCacheDesc"))
                        .text_xs()
                        .text_color(move || text_color_role(TextRole::Secondary)),
                )
                .child(cache_tier_row(
                    "SettingsCacheApi",
                    move || {
                        let st = store::cache_stats();
                        let sz = format_bytes(st.api_bytes);
                        let count_s = st.api_count.to_string();
                        let limit_s = (api_limit_sig.get().round() as u64).to_string();
                        SharedString::from(crate::ui::tf(
                            "CacheApiSummary",
                            &[("count", &count_s), ("limit", &limit_s), ("size", &sz)],
                        ))
                    },
                    api_limit_sig,
                    API_LIMIT_MIN,
                    API_LIMIT_MAX,
                    API_LIMIT_STEP,
                    |v| {
                        if v == 0 {
                            t("SettingsCacheOff").to_owned()
                        } else {
                            let v_s = v.to_string();
                            crate::ui::tf("CacheApiLimitValue", &[("value", &v_s)])
                        }
                    },
                    commit_limits,
                    || {
                        store::open_confirm_dialog(
                            t("SettingsCacheClearConfirmTitle"),
                            t("SettingsCacheClearApiDesc"),
                            t("SettingsCacheClear"),
                            ButtonKind::Destructive,
                            true,
                            store::clear_api_cache,
                        );
                    },
                ))
                .child(cache_tier_row(
                    "SettingsCacheCover",
                    move || {
                        let st = store::cache_stats();
                        let sz = format_bytes(st.cover_bytes);
                        let lim = format_mb_limit(cover_mb_sig.get().round() as u64);
                        let count_s = st.cover_count.to_string();
                        SharedString::from(crate::ui::tf(
                            "CacheCoverSummary",
                            &[("size", &sz), ("limit", &lim), ("count", &count_s)],
                        ))
                    },
                    cover_mb_sig,
                    COVER_MB_MIN,
                    COVER_MB_MAX,
                    COVER_MB_STEP,
                    format_mb_limit,
                    commit_limits,
                    || {
                        store::open_confirm_dialog(
                            t("SettingsCacheClearConfirmTitle"),
                            t("SettingsCacheClearCoverDesc"),
                            t("SettingsCacheClear"),
                            ButtonKind::Destructive,
                            true,
                            store::clear_cover_cache,
                        );
                    },
                ))
                .child(cache_tier_row(
                    "SettingsCacheContent",
                    move || {
                        let st = store::cache_stats();
                        let sz = format_bytes(st.content_bytes);
                        let lim = format_mb_limit(content_mb_sig.get().round() as u64);
                        let count_s = st.content_count.to_string();
                        SharedString::from(crate::ui::tf(
                            "CacheContentSummary",
                            &[("size", &sz), ("limit", &lim), ("count", &count_s)],
                        ))
                    },
                    content_mb_sig,
                    CONTENT_MB_MIN,
                    CONTENT_MB_MAX,
                    CONTENT_MB_STEP,
                    format_mb_limit,
                    commit_limits,
                    || {
                        store::open_confirm_dialog(
                            t("SettingsCacheClearConfirmTitle"),
                            t("SettingsCacheClearContentDesc"),
                            t("SettingsCacheClear"),
                            ButtonKind::Destructive,
                            true,
                            store::clear_content_cache,
                        );
                    },
                ))
                .child(divider())
                .child(
                    text(move || {
                        let st = store::cache_stats();
                        let sz = format_bytes(st.pinned_cover_bytes);
                        let count_s = st.pinned_cover_count.to_string();
                        crate::ui::tf(
                            "SettingsPinnedCovers",
                            &[("count", &count_s), ("size", &sz)],
                        )
                    })
                    .text_xs()
                    .tabular_nums()
                    .text_color(move || text_color_role(TextRole::Secondary)),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(action(
                            ButtonKind::Destructive,
                            move || SharedString::from(t("SettingsCacheClearAll")),
                            || {
                                store::open_confirm_dialog(
                                    t("SettingsCacheClearConfirmTitle"),
                                    t("SettingsCacheClearAllDesc"),
                                    t("SettingsCacheClearAll"),
                                    ButtonKind::Destructive,
                                    true,
                                    store::clear_all_caches,
                                );
                            },
                        ))
                        .child(action_busy(
                            ButtonKind::Secondary,
                            move || {
                                SharedString::from(if store::cache_refresh_busy() {
                                    t("SettingsCacheRefreshing")
                                } else {
                                    t("SettingsCacheRefresh")
                                })
                            },
                            store::cache_refresh_busy,
                            store::refresh_cache_stats_manual,
                        ))
                        .child(when(
                            || !bento::shell::is_mobile_platform(),
                            || {
                                action(
                                    ButtonKind::Ghost,
                                    move || SharedString::from(t("SettingsCacheOpenDir")),
                                    store::open_cache_root,
                                )
                            },
                        )),
                ),
        )
}
