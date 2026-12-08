//! Settings & Network Toolbox screen (API/Web host presets, CDN region, HTTP/SOCKS5 proxy,
//! One-Click Node Speed Test, Global T2S, Language, Theme, and About).

use bento::format::format_bytes;
use bento::shell::ThemeMode;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::cache::policy::{
    API_LIMIT_MAX, API_LIMIT_MIN, API_LIMIT_STEP, CONTENT_MB_MAX, CONTENT_MB_MIN, CONTENT_MB_STEP,
    COVER_MB_MAX, COVER_MB_MIN, COVER_MB_STEP,
};
use crate::db::models::ProxyMode;
use crate::i18n::Locale;
use crate::source::{PRESET_API_HOSTS, PRESET_WEB_HOSTS};
use crate::store;
use crate::ui::{
    action, action_busy, action_sm, card, divider, filter_chip, section_header,
    segmented_text_group, segmented_text_item, slider, status_badge, t, text_field, toggle_switch,
    ButtonKind, ValueTone,
};

fn format_mb_limit(mb: u64) -> String {
    if mb == 0 {
        t("SettingsCacheOff").to_owned()
    } else if mb >= 1024 && mb % 1024 == 0 {
        format!("{} GB", mb / 1024)
    } else {
        format!("{mb} MB")
    }
}

fn cache_tier_row(
    label_key: &'static str,
    subtitle: impl Fn() -> SharedString + 'static,
    value_signal: Signal<f64>,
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
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(subtitle)
                                    .text_xs()
                                    .text_color(move || theme().muted_foreground),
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
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || theme().foreground),
                            )
                            .child(action_sm(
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
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        text(subtitle)
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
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
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        ),
                    )
                    .child(action_sm(
                        ButtonKind::Destructive,
                        move || SharedString::from(t("SettingsCacheClear")),
                        on_clear,
                    )),
            )
            .into_element()
    }
}

pub fn settings_screen() -> impl IntoElement {
    let init = untracked(store::settings);
    let init_cache = untracked(store::cache_stats);
    let api_host = signal(init.api_host);
    let web_host = signal(init.web_host);
    let cdn_region = signal(init.cdn_region);
    let proxy_mode = signal(init.proxy_mode);
    let proxy_host = signal(init.proxy_host);
    let proxy_port = signal(init.proxy_port.to_string());
    let custom_hex = signal(if init.accent_color.starts_with('#') {
        init.accent_color
    } else {
        String::new()
    });
    let download_dir = signal(init.download_dir);
    let net_advanced_open = signal(false);

    let api_limit_sig = signal(init_cache.api_limit as f64);
    let cover_mb_sig = signal(init_cache.cover_limit_mb as f64);
    let content_mb_sig = signal(init_cache.content_limit_mb as f64);

    store::refresh_cache_stats();
    effect(move || {
        let s = store::settings();
        if api_host.get_untracked() != s.api_host {
            api_host.set(s.api_host);
        }
        if web_host.get_untracked() != s.web_host {
            web_host.set(s.web_host);
        }
    });
    effect(move || {
        let st = store::cache_stats();
        api_limit_sig.set(st.api_limit as f64);
        cover_mb_sig.set(st.cover_limit_mb as f64);
        content_mb_sig.set(st.content_limit_mb as f64);
    });

    let commit_limits = move || {
        store::set_cache_limits(
            api_limit_sig.get_untracked().round() as u64,
            cover_mb_sig.get_untracked().round() as u64,
            content_mb_sig.get_untracked().round() as u64,
        );
    };

    let is_mobile = bento::shell::is_mobile_platform();
    scroll()
        .flex_1()
        .h_full()
        .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("settings", e.offset.y.0))
        .child(
            view()
                .w_full()
                .items_center()
                .child(
                    view()
                        .w_full()
                        .max_w(px(860.0))
                        .p(px(if is_mobile { 12.0 } else { 20.0 }))
                        .gap_4()
                        .pb_10()
            .child(
                text(move || t("SettingsTitle"))
                    .role(AccessibilityRole::Header)
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
            )
            // Network Toolbox card (simple 1-click auto-optimize by default; advanced domains collapsible)
            .child(
                card()
                    .p_4()
                    .gap_3p5()
                    .child(section_header(move || SharedString::from(t("SettingsToolbox"))))
                    .child(
                        text(move || t("SettingsNetAutoDesc"))
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    )
                    // Primary 1-click Auto-Optimize + Active Node Summary
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(action_busy(
                                ButtonKind::Primary,
                                move || {
                                    SharedString::from(if store::speed_test_running() {
                                        t("SettingsTesting")
                                    } else {
                                        t("SettingsSpeedTest")
                                    })
                                },
                                store::speed_test_running,
                                store::run_speed_test,
                            ))
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        text(move || {
                                            format!(
                                                "{}: {}",
                                                t("SettingsNetCurrent"),
                                                store::settings().api_host
                                            )
                                        })
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground),
                                    )
                                    .child(dynamic(|| {
                                        let cur_host = store::settings().api_host;
                                        let best = store::speed_test_results()
                                            .into_iter()
                                            .find(|r| r.host == cur_host)
                                            .and_then(|r| r.latency_ms);
                                        if let Some(ms) = best {
                                            let tone = if ms < 600 {
                                                ValueTone::Ok
                                            } else {
                                                ValueTone::Warn
                                            };
                                            status_badge(format!("{ms} ms"), tone).into_element()
                                        } else {
                                            view().into_element()
                                        }
                                    })),
                            ),
                    )
                    // CDN Region (auto-saves immediately on tap)
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                text(move || t("SettingsCdnRegion"))
                                    .text_sm()
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                segmented_text_group()
                                    .child(segmented_text_item(
                                        move || cdn_region.get() == 0,
                                        move || SharedString::from(t("SettingsCdnMainland")),
                                        move || {
                                            cdn_region.set(0);
                                            let port = proxy_port
                                                .get_untracked()
                                                .trim()
                                                .parse::<u16>()
                                                .unwrap_or(7890);
                                            store::save_network_settings(
                                                api_host.get_untracked(),
                                                web_host.get_untracked(),
                                                0,
                                                proxy_mode.get_untracked(),
                                                proxy_host.get_untracked(),
                                                port,
                                            );
                                        },
                                    ))
                                    .child(segmented_text_item(
                                        move || cdn_region.get() == 1,
                                        move || SharedString::from(t("SettingsCdnOverseas")),
                                        move || {
                                            cdn_region.set(1);
                                            let port = proxy_port
                                                .get_untracked()
                                                .trim()
                                                .parse::<u16>()
                                                .unwrap_or(7890);
                                            store::save_network_settings(
                                                api_host.get_untracked(),
                                                web_host.get_untracked(),
                                                1,
                                                proxy_mode.get_untracked(),
                                                proxy_host.get_untracked(),
                                                port,
                                            );
                                        },
                                    )),
                            ),
                    )
                    // Proxy (Direct auto-saves immediately; HTTP/SOCKS5 expands inline host+port+Apply)
                    .child(
                        view()
                            .gap_2()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        text(move || t("SettingsProxy"))
                                            .text_sm()
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        segmented_text_group()
                                            .child(segmented_text_item(
                                                move || proxy_mode.get() == ProxyMode::None,
                                                move || SharedString::from(t("SettingsProxyNone")),
                                                move || {
                                                    proxy_mode.set(ProxyMode::None);
                                                    let port = proxy_port
                                                        .get_untracked()
                                                        .trim()
                                                        .parse::<u16>()
                                                        .unwrap_or(7890);
                                                    store::save_network_settings(
                                                        api_host.get_untracked(),
                                                        web_host.get_untracked(),
                                                        cdn_region.get_untracked(),
                                                        ProxyMode::None,
                                                        proxy_host.get_untracked(),
                                                        port,
                                                    );
                                                },
                                            ))
                                            .child(segmented_text_item(
                                                move || proxy_mode.get() == ProxyMode::Http,
                                                move || SharedString::from(t("SettingsProxyHttp")),
                                                move || proxy_mode.set(ProxyMode::Http),
                                            ))
                                            .child(segmented_text_item(
                                                move || proxy_mode.get() == ProxyMode::Socks5,
                                                move || SharedString::from(t("SettingsProxySocks5")),
                                                move || proxy_mode.set(ProxyMode::Socks5),
                                            )),
                                    ),
                            )
                            .child(when(
                                move || proxy_mode.get() != ProxyMode::None,
                                move || {
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(view().flex_1().min_w(px(0.0)).child(text_field(
                                            move || proxy_host.get(),
                                            "127.0.0.1",
                                            move |v: &str| proxy_host.set(v.to_owned()),
                                        )))
                                        .child(view().w(px(96.0)).child(text_field(
                                            move || proxy_port.get(),
                                            "7890",
                                            move |v: &str| proxy_port.set(v.to_owned()),
                                        )))
                                        .child(action_sm(
                                            ButtonKind::Primary,
                                            move || SharedString::from(t("SettingsProxyApply")),
                                            move || {
                                                let port = proxy_port
                                                    .get_untracked()
                                                    .trim()
                                                    .parse::<u16>()
                                                    .unwrap_or(7890);
                                                store::save_network_settings(
                                                    api_host.get_untracked(),
                                                    web_host.get_untracked(),
                                                    cdn_region.get_untracked(),
                                                    proxy_mode.get_untracked(),
                                                    proxy_host.get_untracked(),
                                                    port,
                                                );
                                            },
                                        ))
                                },
                            )),
                    )
                    // Collapsible Advanced Node Settings (hidden by default)
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .child(filter_chip(
                                move || net_advanced_open.get(),
                                move || {
                                    SharedString::from(format!(
                                        "{} {}",
                                        t("SettingsNetAdvanced"),
                                        if net_advanced_open.get() { "▲" } else { "▼" }
                                    ))
                                },
                                move || net_advanced_open.update(|v| *v = !*v),
                            )),
                    )
                    .child(when(
                        move || net_advanced_open.get(),
                        move || {
                            view()
                                .gap_3()
                                .pt_1()
                                // API Host
                                .child(
                                    view()
                                        .gap_1p5()
                                        .child(
                                            text(move || t("SettingsApiHost"))
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(move || theme().foreground),
                                        )
                                        .child(text_field(
                                            move || api_host.get(),
                                            "api.copy202601.com",
                                            move |v: &str| api_host.set(v.to_owned()),
                                        ))
                                        .child({
                                            let mut row = view().flex_row().flex_wrap().gap_1();
                                            for &h in PRESET_API_HOSTS {
                                                row = row.child(filter_chip(
                                                    move || api_host.get() == h,
                                                    h,
                                                    move || api_host.set(h.to_owned()),
                                                ));
                                            }
                                            row
                                        }),
                                )
                                // Web Host
                                .child(
                                    view()
                                        .gap_1p5()
                                        .child(
                                            text(move || t("SettingsWebHost"))
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(move || theme().foreground),
                                        )
                                        .child(text_field(
                                            move || web_host.get(),
                                            "copy4000.com",
                                            move |v: &str| web_host.set(v.to_owned()),
                                        ))
                                        .child({
                                            let mut row = view().flex_row().flex_wrap().gap_1();
                                            for &h in PRESET_WEB_HOSTS {
                                                row = row.child(filter_chip(
                                                    move || web_host.get() == h,
                                                    h,
                                                    move || web_host.set(h.to_owned()),
                                                ));
                                            }
                                            row
                                        }),
                                )
                                .child(
                                    view().flex_row().child(action_sm(
                                        ButtonKind::Secondary,
                                        move || SharedString::from(t("SettingsApplyNet")),
                                        move || {
                                            let port = proxy_port
                                                .get_untracked()
                                                .trim()
                                                .parse::<u16>()
                                                .unwrap_or(7890);
                                            store::save_network_settings(
                                                api_host.get_untracked(),
                                                web_host.get_untracked(),
                                                cdn_region.get_untracked(),
                                                proxy_mode.get_untracked(),
                                                proxy_host.get_untracked(),
                                                port,
                                            );
                                        },
                                    )),
                                )
                                // Detailed Node Speed Results
                                .child(dynamic(|| {
                                    let list = store::speed_test_results();
                                    if list.is_empty() {
                                        return view().into_element();
                                    }
                                    let mut col = view().gap_1p5().pt_1();
                                    for r in list {
                                        let (badge_txt, tone, err_detail) = match r.latency_ms {
                                            Some(ms) if ms < 600 => (format!("{ms} ms"), ValueTone::Ok, None),
                                            Some(ms) => (format!("{ms} ms"), ValueTone::Warn, None),
                                            None => {
                                                let detail = r.error.clone().unwrap_or_else(|| "Timeout".into());
                                                let short = if detail.to_ascii_lowercase().contains("timeout") {
                                                    if store::locale() == Locale::ZhCn { "超时" } else { "Timeout" }
                                                } else if store::locale() == Locale::ZhCn {
                                                    "失败"
                                                } else {
                                                    "Failed"
                                                };
                                                (short.to_owned(), ValueTone::Bad, Some(detail))
                                            }
                                        };
                                        let mut row = view()
                                            .w_full()
                                            .px_2p5()
                                            .py_1p5()
                                            .gap_1()
                                            .rounded(px(6.0))
                                            .bg(move || theme().muted)
                                            .overflow_hidden()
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
                                                            .flex_row()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(
                                                                view().flex_shrink_0().child(status_badge(
                                                                    r.channel,
                                                                    ValueTone::Neutral,
                                                                )),
                                                            )
                                                            .child(
                                                                text(r.host)
                                                                    .flex_1()
                                                                    .min_w(px(0.0))
                                                                    .number_of_lines(1)
                                                                    .text_xs()
                                                                    .text_color(move || theme().foreground),
                                                            ),
                                                    )
                                                    .child(
                                                        view()
                                                            .flex_shrink_0()
                                                            .child(status_badge(badge_txt, tone)),
                                                    ),
                                            );
                                        if let Some(detail) = err_detail {
                                            row = row.child(
                                                text(detail)
                                                    .w_full()
                                                    .number_of_lines(2)
                                                    .text_xs()
                                                    .text_color(move || theme().destructive),
                                            );
                                        }
                                        col = col.child(row);
                                    }
                                    col.into_element()
                                }))
                        },
                    )),
            )
            // Download Concurrency & Notifications card (all platforms)
            .child(
                card()
                    .p_4()
                    .gap_3p5()
                    .child(section_header(move || SharedString::from(t("SettingsDownload"))))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap_0p5()
                                    .child(
                                        text(move || t("SettingsDownloadNotify"))
                                            .text_sm()
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(move || t("SettingsDownloadNotifyDesc"))
                                            .text_xs()
                                            .text_color(move || theme().muted_foreground),
                                    ),
                            )
                            .child(view().flex_shrink_0().child(toggle_switch(
                                || store::settings().download_notifications,
                                "Download notifications",
                                None,
                                store::set_download_notifications,
                            ))),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                text(move || t("SettingsChapterConcurrency"))
                                    .text_sm()
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(action_sm(
                                        ButtonKind::Secondary,
                                        || SharedString::from("-"),
                                        || {
                                            let cur = store::settings().download_chapter_concurrency;
                                            store::set_download_chapter_concurrency(
                                                cur.saturating_sub(1).max(1),
                                            );
                                        },
                                    ))
                                    .child(
                                        text(move || {
                                            format!("{}", store::settings().download_chapter_concurrency)
                                        })
                                        .w(px(28.0))
                                        .text_center()
                                        .text_sm()
                                        .tabular_nums()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || theme().foreground),
                                    )
                                    .child(action_sm(
                                        ButtonKind::Secondary,
                                        || SharedString::from("+"),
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
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(action_sm(
                                        ButtonKind::Secondary,
                                        || SharedString::from("-"),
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
                                        .text_color(move || theme().foreground),
                                    )
                                    .child(action_sm(
                                        ButtonKind::Secondary,
                                        || SharedString::from("+"),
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
                        .child(section_header(move || SharedString::from(t("SettingsDownload"))))
                        .child(
                            text(move || {
                                format!("{}: {}", t("SettingsDownloadEffective"), store::download_dir_display())
                            })
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                        )
                        .child(text_field(
                            move || download_dir.get(),
                            move || store::download_dir_display(),
                            move |v: &str| download_dir.set(v.to_owned()),
                        ))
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
                                        download_dir.set(String::new());
                                        store::set_download_dir(String::new());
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
                    .child(section_header(move || SharedString::from(t("SettingsCache"))))
                    .child(
                        text(move || t("SettingsCacheDesc"))
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(cache_tier_row(
                        "SettingsCacheApi",
                        move || {
                            let st = store::cache_stats();
                            let sz = format_bytes(st.api_bytes);
                            if store::locale() == Locale::ZhCn {
                                SharedString::from(format!(
                                    "{} / {} 条（{}）",
                                    st.api_count,
                                    api_limit_sig.get().round() as u64,
                                    sz
                                ))
                            } else {
                                SharedString::from(format!(
                                    "{} / {} items ({})",
                                    st.api_count,
                                    api_limit_sig.get().round() as u64,
                                    sz
                                ))
                            }
                        },
                        api_limit_sig,
                        API_LIMIT_MIN,
                        API_LIMIT_MAX,
                        API_LIMIT_STEP,
                        |v| {
                            if v == 0 {
                                t("SettingsCacheOff").to_owned()
                            } else if store::locale() == Locale::ZhCn {
                                format!("{v} 条")
                            } else {
                                format!("{v}")
                            }
                        },
                        commit_limits,
                        store::clear_api_cache,
                    ))
                    .child(cache_tier_row(
                        "SettingsCacheCover",
                        move || {
                            let st = store::cache_stats();
                            let sz = format_bytes(st.cover_bytes);
                            let lim = format_mb_limit(cover_mb_sig.get().round() as u64);
                            if store::locale() == Locale::ZhCn {
                                SharedString::from(format!("{sz} / {lim}（{} 张）", st.cover_count))
                            } else {
                                SharedString::from(format!(
                                    "{sz} / {lim} ({} images)",
                                    st.cover_count
                                ))
                            }
                        },
                        cover_mb_sig,
                        COVER_MB_MIN,
                        COVER_MB_MAX,
                        COVER_MB_STEP,
                        format_mb_limit,
                        commit_limits,
                        store::clear_cover_cache,
                    ))
                    .child(cache_tier_row(
                        "SettingsCacheContent",
                        move || {
                            let st = store::cache_stats();
                            let sz = format_bytes(st.content_bytes);
                            let lim = format_mb_limit(content_mb_sig.get().round() as u64);
                            if store::locale() == Locale::ZhCn {
                                SharedString::from(format!(
                                    "{sz} / {lim}（{} 项）",
                                    st.content_count
                                ))
                            } else {
                                SharedString::from(format!(
                                    "{sz} / {lim} ({} items)",
                                    st.content_count
                                ))
                            }
                        },
                        content_mb_sig,
                        CONTENT_MB_MIN,
                        CONTENT_MB_MAX,
                        CONTENT_MB_STEP,
                        format_mb_limit,
                        commit_limits,
                        store::clear_content_cache,
                    ))
                    .child(divider())
                    .child(
                        text(move || {
                            let st = store::cache_stats();
                            let sz = format_bytes(st.pinned_cover_bytes);
                            if store::locale() == Locale::ZhCn {
                                format!(
                                    "书架封面已固定：{} 张（{}），不参与 LRU 淘汰与常规清空",
                                    st.pinned_cover_count, sz
                                )
                            } else {
                                format!(
                                    "Pinned bookshelf covers: {} ({}), exempt from LRU eviction and Clear All",
                                    st.pinned_cover_count, sz
                                )
                            }
                        })
                        .text_xs()
                        .text_color(move || theme().muted_foreground),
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
                                store::clear_all_caches,
                            ))
                            .child(when(
                                || !bento::shell::is_mobile_platform(),
                                || {
                                    action(
                                        ButtonKind::Secondary,
                                        move || SharedString::from(t("SettingsCacheOpenDir")),
                                        store::open_cache_root,
                                    )
                                },
                            ))
                            .child(action_busy(
                                ButtonKind::Ghost,
                                move || {
                                    SharedString::from(if store::cache_rebuild_busy() {
                                        t("SettingsCacheRebuilding")
                                    } else {
                                        t("SettingsCacheRebuildPinned")
                                    })
                                },
                                store::cache_rebuild_busy,
                                store::rebuild_pinned_covers,
                            )),
                    ),
            )
            // Global T2S + Appearance
            .child(
                card()
                    .p_4()
                    .gap_4()
                    .child(section_header(move || SharedString::from(t("SettingsAppearance"))))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap_0p5()
                                    .child(text(move || t("SettingsT2s")).text_sm().text_color(move || theme().foreground))
                                    .child(text(move || t("SettingsT2sDesc")).text_xs().text_color(move || theme().muted_foreground)),
                            )
                            .child(
                                view()
                                    .flex_shrink_0()
                                    .child(toggle_switch(
                                        || store::settings().convert_t2s,
                                        "Traditional to Simplified",
                                        None,
                                        store::set_convert_t2s,
                                    )),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(text(move || t("SettingsLang")).text_sm().text_color(move || theme().foreground))
                            .child(
                                segmented_text_group()
                                    .child(segmented_text_item(
                                        || store::locale() == Locale::ZhCn,
                                        "简体中文",
                                        || store::set_locale(Locale::ZhCn),
                                    ))
                                    .child(segmented_text_item(
                                        || store::locale() == Locale::EnUs,
                                        "English",
                                        || store::set_locale(Locale::EnUs),
                                    )),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(text(move || t("SettingsTheme")).text_sm().text_color(move || theme().foreground))
                            .child(
                                segmented_text_group()
                                    .child(segmented_text_item(
                                        || store::theme_mode() == ThemeMode::System,
                                        move || SharedString::from(t("SettingsThemeSystem")),
                                        || store::set_theme_mode(ThemeMode::System),
                                    ))
                                    .child(segmented_text_item(
                                        || store::theme_mode() == ThemeMode::Light,
                                        move || SharedString::from(t("SettingsThemeLight")),
                                        || store::set_theme_mode(ThemeMode::Light),
                                    ))
                                    .child(segmented_text_item(
                                        || store::theme_mode() == ThemeMode::Dark,
                                        move || SharedString::from(t("SettingsThemeDark")),
                                        || store::set_theme_mode(ThemeMode::Dark),
                                    )),
                            ),
                    )
                    .child(
                        view()
                            .gap_2()
                            .child(
                                text(move || t("SettingsAccentColor"))
                                    .text_sm()
                                    .text_color(move || theme().foreground),
                            )
                            .child({
                                let mut row = view().flex_row().flex_wrap().items_center().gap_1p5();
                                for preset in bento::theme_accent::ACCENT_PRESETS {
                                    let pid = preset.id;
                                    let dot_color = nsh_core::color::Hsla::parse_hex(preset.hex)
                                        .unwrap_or_default();
                                    let active = move || {
                                        store::settings()
                                            .accent_color
                                            .eq_ignore_ascii_case(pid)
                                    };
                                    row = row.child(
                                        nsh_base::button()
                                            .on_press(move || {
                                                custom_hex.set(String::new());
                                                store::set_accent_color(pid.to_owned());
                                            })
                                            .h(px(30.0))
                                            .px_2p5()
                                            .flex_row()
                                            .items_center()
                                            .gap_1p5()
                                            .rounded_full()
                                            .border_1()
                                            .border_color(move || {
                                                if active() {
                                                    theme().primary
                                                } else {
                                                    theme().border
                                                }
                                            })
                                            .bg(move || {
                                                if active() {
                                                    theme().accent
                                                } else {
                                                    theme().muted
                                                }
                                            })
                                            .child(
                                                view()
                                                    .w(px(12.0))
                                                    .h(px(12.0))
                                                    .rounded_full()
                                                    .bg(dot_color),
                                            )
                                            .child(
                                                text(move || {
                                                    if store::locale() == Locale::ZhCn {
                                                        preset.name_zh
                                                    } else {
                                                        preset.name_en
                                                    }
                                                })
                                                .text_xs()
                                                .text_color(move || {
                                                    if active() {
                                                        theme().accent_foreground
                                                    } else {
                                                        theme().foreground
                                                    }
                                                }),
                                            ),
                                    );
                                }
                                row
                            })
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        view().flex_1().min_w(px(0.0)).child(text_field(
                                            move || custom_hex.get(),
                                            move || t("SettingsAccentCustomHint").to_owned(),
                                            move |v: &str| custom_hex.set(v.to_owned()),
                                        )),
                                    )
                                    .child(action_sm(
                                        ButtonKind::Primary,
                                        move || SharedString::from(t("SettingsAccentApply")),
                                        move || {
                                            let raw = custom_hex.get_untracked();
                                            if let Some(norm) =
                                                bento::theme_accent::normalize_hex(&raw)
                                            {
                                                custom_hex.set(norm.clone());
                                                store::set_accent_color(norm);
                                            } else {
                                                let msg = if store::locale() == Locale::ZhCn {
                                                    "请输入有效的 6 位 Hex 颜色（如 #16803c）"
                                                } else {
                                                    "Please enter a valid 6-digit hex color (e.g. #16803c)"
                                                };
                                                store::notices().notify_bad(msg);
                                            }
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
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap_0p5()
                                    .child(
                                        text(move || t("ReaderStatusBarSetting"))
                                            .text_sm()
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(move || t("ReaderStatusBarSettingDesc"))
                                            .text_xs()
                                            .text_color(move || theme().muted_foreground),
                                    ),
                            )
                            .child(view().flex_shrink_0().child(toggle_switch(
                                || store::settings().reader_show_status_bar,
                                "Reader bottom status bar",
                                None,
                                store::set_reader_show_status_bar,
                            ))),
                    ),
            ),
                ),
        )
}
