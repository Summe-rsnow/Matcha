//! Desktop Keymap configuration card (`matcha.keymap.v1`) powered by Bento's
//! keycap live-recorder (`ISSUE-004`: press-to-record, `F11` reserved guard, unbind & conflict swap).

use bento::keymap::KeymapScope;
use bento::ui::shortcut_recorder_button;
use nsh_core::prelude::*;

use crate::i18n::Locale;
use crate::store;
use crate::ui::{
    BorderRole, ButtonKind, RadiusTier, SurfaceRole, TextRole, ValueTone, action_sm, border_color,
    card, icons, radius_tier, section_title_with_icon, status_badge, surface_color, t,
    text_color_role,
};

pub(super) fn desktop_keymap_card() -> impl IntoElement {
    cleanup(|| store::set_keymap_recording(false));

    let actions_meta: Vec<(String, String, String, &'static str)> =
        store::desktop_keymap().read(|reg| {
            reg.actions()
                .iter()
                .map(|a| {
                    let scope_key = match &a.scope {
                        KeymapScope::Global => "KeymapScopeGlobal",
                        KeymapScope::Page(p) if p == "reader" => "KeymapScopeReader",
                        KeymapScope::Page(_) | KeymapScope::Modal => "KeymapScopeMain",
                    };
                    (
                        a.id.clone(),
                        a.title_zh.clone(),
                        a.title_en.clone(),
                        scope_key,
                    )
                })
                .collect()
        });

    card()
        .p_4()
        .gap_3()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(180.0))
                        .gap_0p5()
                        .child(section_title_with_icon(icons::KEYBOARD, move || {
                            SharedString::from(t("SettingsKeymap"))
                        }))
                        .child(
                            text(move || t("SettingsKeymapDesc"))
                                .text_xs()
                                .text_color(move || text_color_role(TextRole::Secondary)),
                        ),
                )
                .child(action_sm(
                    ButtonKind::Ghost,
                    move || SharedString::from(t("KeymapResetAll")),
                    || {
                        store::open_confirm_dialog(
                            t("KeymapResetAllConfirmTitle"),
                            t("KeymapResetAllConfirmDesc"),
                            t("KeymapResetAll"),
                            ButtonKind::Destructive,
                            true,
                            store::reset_all_desktop_shortcuts,
                        );
                    },
                )),
        )
        .child(view().gap_1p5().children(actions_meta.into_iter().map(
            move |(action_id, title_zh, title_en, scope_key)| {
                let recorder_id = action_id.clone();
                view()
                    .test_id(&format!("keymap-row-{action_id}"))
                    .px_3()
                    .py_2()
                    .rounded(move || radius_tier(RadiusTier::Md))
                    .border_1()
                    .border_color(move || border_color(BorderRole::Subtle))
                    .bg(move || surface_color(SurfaceRole::Base))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(160.0))
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                text(move || {
                                    if store::locale() == Locale::ZhCn {
                                        title_zh.clone()
                                    } else {
                                        title_en.clone()
                                    }
                                })
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || text_color_role(TextRole::Primary)),
                            )
                            .child(status_badge(
                                move || SharedString::from(t(scope_key)),
                                ValueTone::Neutral,
                            )),
                    )
                    .child(shortcut_recorder_button(
                        store::desktop_keymap(),
                        recorder_id,
                        store::persist_desktop_keymap,
                    ))
            },
        )))
}
