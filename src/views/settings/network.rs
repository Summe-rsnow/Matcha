//! Settings — Network Toolbox subsection (one-click speed test, hosts, CDN, proxy).

use nsh_base::theme;
use nsh_core::element::LinkedSignal;
use nsh_core::prelude::*;

use crate::db::models::ProxyMode;
use crate::source::{PRESET_API_HOSTS, PRESET_WEB_HOSTS};
use crate::store;
use crate::ui::{
    ButtonKind, RadiusTier, SurfaceRole, TextRole, ValueTone, action_busy, action_sm, card,
    filter_chip, icons, radius_tier, section_title_with_icon, segmented_text_group,
    segmented_text_item, status_badge, surface_color, t, text_color_role, text_field,
};

pub(super) fn network_section(
    api_host: LinkedSignal<String>,
    web_host: LinkedSignal<String>,
    cdn_region: Signal<u8>,
    proxy_mode: Signal<ProxyMode>,
    proxy_host: Signal<String>,
    proxy_port: Signal<String>,
    net_advanced_open: Signal<bool>,
) -> impl IntoElement {
    let proxy_port_error = signal(Option::<String>::None);
    let parse_valid_port = move || -> Option<u16> {
        proxy_port
            .get_untracked()
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
    };
    let save_with_port_check = move |next_region: u8, next_mode: ProxyMode| -> bool {
        let port = if next_mode == ProxyMode::None {
            match parse_valid_port() {
                Some(p) => {
                    proxy_port_error.set(None);
                    p
                }
                None => {
                    proxy_port_error.set(None);
                    store::settings().proxy_port
                }
            }
        } else {
            match parse_valid_port() {
                Some(p) => {
                    proxy_port_error.set(None);
                    p
                }
                None => {
                    let msg = t("SettingsProxyPortInvalid").to_owned();
                    proxy_port_error.set(Some(msg.clone()));
                    store::notices().notify_bad(msg);
                    return false;
                }
            }
        };
        store::save_network_settings(
            api_host.get_untracked(),
            web_host.get_untracked(),
            next_region,
            next_mode,
            proxy_host.get_untracked(),
            port,
        );
        true
    };
    card()
        .p_4()
        .gap_3p5()
        .child(section_title_with_icon(icons::GLOBE, move || {
            SharedString::from(t("SettingsToolbox"))
        }))
        .child(
            text(move || t("SettingsNetAutoDesc"))
                .text_xs()
                .text_color(move || text_color_role(TextRole::Secondary)),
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
                            .text_color(move || text_color_role(TextRole::Secondary)),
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
                        .text_color(move || text_color_role(TextRole::Primary)),
                )
                .child(
                    segmented_text_group()
                        .child(segmented_text_item(
                            move || cdn_region.get() == 0,
                            move || SharedString::from(t("SettingsCdnMainland")),
                            move || {
                                if save_with_port_check(0, proxy_mode.get_untracked()) {
                                    cdn_region.set(0);
                                }
                            },
                        ))
                        .child(segmented_text_item(
                            move || cdn_region.get() == 1,
                            move || SharedString::from(t("SettingsCdnOverseas")),
                            move || {
                                if save_with_port_check(1, proxy_mode.get_untracked()) {
                                    cdn_region.set(1);
                                }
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
                                .text_color(move || text_color_role(TextRole::Primary)),
                        )
                        .child(
                            segmented_text_group()
                                .child(segmented_text_item(
                                    move || proxy_mode.get() == ProxyMode::None,
                                    move || SharedString::from(t("SettingsProxyNone")),
                                    move || {
                                        proxy_mode.set(ProxyMode::None);
                                        let _ = save_with_port_check(
                                            cdn_region.get_untracked(),
                                            ProxyMode::None,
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
                            .gap_1p5()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        view().flex_1().min_w(px(0.0)).child(
                                            text_field(
                                                move || proxy_host.get(),
                                                "127.0.0.1",
                                                move |v: &str| proxy_host.set(v.to_owned()),
                                            )
                                            .auto_correct(false),
                                        ),
                                    )
                                    .child(
                                        view().w(px(96.0)).child(
                                            text_field(
                                                move || proxy_port.get(),
                                                "7890",
                                                move |v: &str| {
                                                    proxy_port.set(v.to_owned());
                                                    proxy_port_error.set(None);
                                                },
                                            )
                                            .auto_correct(false),
                                        ),
                                    )
                                    .child(action_sm(
                                        ButtonKind::Primary,
                                        move || SharedString::from(t("SettingsProxyApply")),
                                        move || {
                                            let _ = save_with_port_check(
                                                cdn_region.get_untracked(),
                                                proxy_mode.get_untracked(),
                                            );
                                        },
                                    )),
                            )
                            .child(when(
                                move || proxy_port_error.get().is_some(),
                                move || {
                                    text(move || proxy_port_error.get().unwrap_or_default())
                                        .text_xs()
                                        .text_color(move || theme().destructive)
                                },
                            ))
                    },
                )),
        )
        // Collapsible Advanced Node Settings (hidden by default) via `nsh_base::collapsible()`.
        .child(
            nsh_base::collapsible()
                .open(move || net_advanced_open.get())
                .reveal(true)
                .w_full()
                .gap_3()
                .child(
                    view().flex_row().items_center().child(
                        nsh_base::button()
                            .on_press(move || {
                                net_advanced_open.update(|v| *v = !*v);
                            })
                            .selected(move || net_advanced_open.get())
                            .accessibility_label(move || {
                                Some(SharedString::from(t("SettingsNetAdvanced")))
                            })
                            .min_h(px(30.0))
                            .px_3()
                            .rounded(move || radius_tier(RadiusTier::Full))
                            .border_1()
                            .border_color(move || {
                                if net_advanced_open.get() {
                                    theme().primary
                                } else {
                                    crate::ui::border_color(crate::ui::BorderRole::Subtle)
                                }
                            })
                            .bg(move || {
                                if net_advanced_open.get() {
                                    crate::ui::control_color(crate::ui::ControlRole::Selected)
                                } else {
                                    surface_color(SurfaceRole::Raised)
                                }
                            })
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .hover(|s| {
                                s.bg(move || {
                                    crate::ui::control_color(crate::ui::ControlRole::Hover)
                                })
                            })
                            .focus_visible(crate::ui::focus_ring)
                            .child(
                                text(move || t("SettingsNetAdvanced"))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || {
                                        if net_advanced_open.get() {
                                            theme().primary
                                        } else {
                                            text_color_role(TextRole::Primary)
                                        }
                                    }),
                            )
                            .child(dynamic(move || {
                                let icon = if net_advanced_open.get() {
                                    icons::CHEVRON_UP
                                } else {
                                    icons::CHEVRON_DOWN
                                };
                                icons::svg_icon(icon, 13.0, move || {
                                    if net_advanced_open.get() {
                                        theme().primary
                                    } else {
                                        text_color_role(TextRole::Secondary)
                                    }
                                })
                                .into_element()
                            })),
                    ),
                )
                .content(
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
                                        .text_color(move || text_color_role(TextRole::Primary)),
                                )
                                .child(
                                    text_field(
                                        move || api_host.get(),
                                        "api.copy202601.com",
                                        move |v: &str| api_host.set(v.to_owned()),
                                    )
                                    .auto_correct(false),
                                )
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
                                        .text_color(move || text_color_role(TextRole::Primary)),
                                )
                                .child(
                                    text_field(
                                        move || web_host.get(),
                                        "copy4000.com",
                                        move |v: &str| web_host.set(v.to_owned()),
                                    )
                                    .auto_correct(false),
                                )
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
                        .child(view().flex_row().child(action_sm(
                            ButtonKind::Secondary,
                            move || SharedString::from(t("SettingsApplyNet")),
                            move || {
                                let _ = save_with_port_check(
                                    cdn_region.get_untracked(),
                                    proxy_mode.get_untracked(),
                                );
                            },
                        )))
                        // Detailed Node Speed Results
                        .child(dynamic(|| {
                            let list = store::speed_test_results();
                            if list.is_empty() {
                                return view().into_element();
                            }
                            let mut col = view().gap_1p5().pt_1();
                            for r in list {
                                let (badge_txt, tone, err_detail) = match r.latency_ms {
                                    Some(ms) if ms < 600 => {
                                        (format!("{ms} ms"), ValueTone::Ok, None)
                                    }
                                    Some(ms) => (format!("{ms} ms"), ValueTone::Warn, None),
                                    None => {
                                        let detail =
                                            r.error.clone().unwrap_or_else(|| "Timeout".into());
                                        let short =
                                            if detail.to_ascii_lowercase().contains("timeout") {
                                                t("SpeedTestTimeout")
                                            } else {
                                                t("SpeedTestFailed")
                                            };
                                        (short.to_owned(), ValueTone::Bad, Some(detail))
                                    }
                                };
                                let mut row = view()
                                    .w_full()
                                    .px_2p5()
                                    .py_1p5()
                                    .gap_1()
                                    .rounded(move || radius_tier(RadiusTier::Sm))
                                    .bg(move || surface_color(SurfaceRole::Inset))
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
                                                    .child(view().flex_shrink_0().child(
                                                        status_badge(r.channel, ValueTone::Neutral),
                                                    ))
                                                    .child(
                                                        text(r.host)
                                                            .flex_1()
                                                            .min_w(px(0.0))
                                                            .number_of_lines(1)
                                                            .text_xs()
                                                            .text_color(move || {
                                                                text_color_role(TextRole::Primary)
                                                            }),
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
                        })),
                ),
        )
}
