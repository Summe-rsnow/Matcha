//! Desktop Keymap configuration card (`matcha.keymap.v1`) with inline rebind,
//! `F11` reserved guard, conflict detection & replacement, and per-row/global reset.

use bento::keymap::{KeymapRebindError, KeymapScope};
use nsh_core::prelude::*;

use crate::i18n::{self, Locale};
use crate::store;
use crate::ui::{
    action_sm, border_color, card, hotkey_badge, icons, mono_font, radius_tier,
    section_title_with_icon, surface_color, t, text_color_role, text_field_reactive, BorderRole,
    ButtonKind, RadiusTier, SurfaceRole, TextRole, ValueTone,
};

#[derive(Clone, PartialEq, Eq)]
enum KeymapErrorState {
    Conflict {
        shortcut: String,
        existing_zh: String,
        existing_en: String,
    },
    Invalid(String),
}

pub(super) fn desktop_keymap_card() -> impl IntoElement {
    cleanup(|| store::set_keymap_recording(false));

    let editing_action: Signal<Option<String>> = signal(None);
    let draft: Signal<String> = signal(String::new());
    let error_state: Signal<Option<KeymapErrorState>> = signal(None);
    let conflict_shortcut: Signal<Option<String>> = signal(None);
    let rebind_input_ref = element_ref();

    effect(move || {
        if !store::is_keymap_recording() && editing_action.get_untracked().is_some() {
            editing_action.set(None);
            error_state.set(None);
            conflict_shortcut.set(None);
        }
    });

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

    let apply_rebind = move || {
        let Some(action_id) = editing_action.get_untracked() else {
            return;
        };
        let raw = draft.get_untracked();
        match store::rebind_desktop_shortcut(&action_id, &raw) {
            Ok(()) => {
                editing_action.set(None);
                error_state.set(None);
                conflict_shortcut.set(None);
                store::set_keymap_recording(false);
            }
            Err(KeymapRebindError::Conflict {
                existing_title_zh,
                existing_title_en,
                normalized_shortcut,
                ..
            }) => {
                conflict_shortcut.set(Some(normalized_shortcut.clone()));
                error_state.set(Some(KeymapErrorState::Conflict {
                    shortcut: normalized_shortcut,
                    existing_zh: existing_title_zh,
                    existing_en: existing_title_en,
                }));
            }
            Err(KeymapRebindError::Validation(err)) => {
                conflict_shortcut.set(None);
                error_state.set(Some(KeymapErrorState::Invalid(err.to_string())));
            }
            Err(err) => {
                conflict_shortcut.set(None);
                error_state.set(Some(KeymapErrorState::Invalid(err.to_string())));
            }
        }
    };

    let replace_conflict = move || {
        let Some(action_id) = editing_action.get_untracked() else {
            return;
        };
        let Some(norm) = conflict_shortcut.get_untracked() else {
            return;
        };
        if store::replace_desktop_shortcut_conflicts(&action_id, &norm).is_ok() {
            editing_action.set(None);
            error_state.set(None);
            conflict_shortcut.set(None);
            store::set_keymap_recording(false);
            store::notices().notify_info(t("NoticeKeymapConflictReplaced"));
        }
    };

    let cancel_edit = move || {
        editing_action.set(None);
        error_state.set(None);
        conflict_shortcut.set(None);
        store::set_keymap_recording(false);
    };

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
                    move || {
                        cancel_edit();
                        store::reset_all_desktop_shortcuts();
                    },
                )),
        )
        .child(
            view()
                .gap_1p5()
                .children(actions_meta.into_iter().map(
                    move |(action_id, title_zh, title_en, scope_key)| {
                        let id_badge = action_id.clone();
                        let id_start = action_id.clone();
                        let id_rebind_tid = action_id.clone();
                        let id_input_tid = action_id.clone();
                        let id_reset = action_id.clone();
                        let id_is_editing = action_id.clone();
                        let id_is_editing_err = action_id.clone();
                        let title_zh_row = title_zh.clone();
                        let title_en_row = title_en.clone();
                        let title_zh_a11y = title_zh;
                        let title_en_a11y = title_en;
                        let input_ref_focus = rebind_input_ref.clone();

                        view()
                            .test_id(&format!("keymap-row-{action_id}"))
                            .px_3()
                            .py_2()
                            .gap_2()
                            .rounded(move || radius_tier(RadiusTier::Md))
                            .border_1()
                            .border_color(move || border_color(BorderRole::Subtle))
                            .bg(move || surface_color(SurfaceRole::Base))
                            .child(
                                view()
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
                                                text(move || {
                                                    if store::locale() == Locale::ZhCn {
                                                        title_zh_row.clone()
                                                    } else {
                                                        title_en_row.clone()
                                                    }
                                                })
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(move || {
                                                    text_color_role(TextRole::Primary)
                                                }),
                                            )
                                            .child(
                                                text(move || t(scope_key))
                                                    .text_xs()
                                                    .text_color(move || {
                                                        text_color_role(TextRole::Secondary)
                                                    }),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_shrink_0()
                                            .flex_row()
                                            .items_center()
                                            .gap_1p5()
                                            .child(hotkey_badge(move || {
                                                store::desktop_keymap_label(&id_badge)
                                                    .unwrap_or_else(|| t("KeymapUnbound").to_owned())
                                            }))
                                            .child(
                                                view()
                                                    .test_id(&format!("keymap-rebind-{id_rebind_tid}"))
                                                    .child(action_sm(
                                                        ButtonKind::Secondary,
                                                        move || SharedString::from(t("KeymapRebind")),
                                                        move || {
                                                            let current_raw =
                                                                store::desktop_keymap().read(|reg| {
                                                                    reg.effective_shortcut(&id_start)
                                                                        .unwrap_or_default()
                                                                        .to_owned()
                                                                });
                                                            editing_action.set(Some(id_start.clone()));
                                                            draft.set(current_raw);
                                                            error_state.set(None);
                                                            conflict_shortcut.set(None);
                                                            store::set_keymap_recording(true);
                                                            input_ref_focus.focus();
                                                        },
                                                    )),
                                            )
                                            .child(action_sm(
                                                ButtonKind::Ghost,
                                                move || SharedString::from(t("KeymapReset")),
                                                move || {
                                                    if editing_action
                                                        .get_untracked()
                                                        .as_deref()
                                                        == Some(id_reset.as_str())
                                                    {
                                                        cancel_edit();
                                                    }
                                                    let _ = store::reset_desktop_shortcut(&id_reset);
                                                },
                                            )),
                                    ),
                            )
                            .child(when(
                                move || {
                                    editing_action.get().as_deref()
                                        == Some(id_is_editing.as_str())
                                },
                                move || {
                                    let tz = title_zh_a11y.clone();
                                    let te = title_en_a11y.clone();
                                    let apply_submit = apply_rebind;
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            text_field_reactive(
                                                move || draft.get(),
                                                move || t("KeymapPlaceholder").to_owned(),
                                                move || {
                                                    let label = if store::locale() == Locale::ZhCn {
                                                        &tz
                                                    } else {
                                                        &te
                                                    };
                                                    SharedString::from(format!(
                                                        "{} {label}",
                                                        t("KeymapRebind")
                                                    ))
                                                },
                                                move |val| {
                                                    draft.set(val.to_owned());
                                                    error_state.set(None);
                                                    conflict_shortcut.set(None);
                                                },
                                            )
                                            .element_ref(&rebind_input_ref)
                                            .test_id(&format!("keymap-input-{id_input_tid}"))
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .font_family(mono_font)
                                            .on_key_down(move |ev: &KeyEvent| {
                                                if ev.key == "Escape" {
                                                    cancel_edit();
                                                }
                                            })
                                            .on_submit(move |_: &str| apply_submit()),
                                        )
                                        .child(action_sm(
                                            ButtonKind::Primary,
                                            move || SharedString::from(t("KeymapApply")),
                                            apply_rebind,
                                        ))
                                        .child(action_sm(
                                            ButtonKind::Ghost,
                                            move || SharedString::from(t("KeymapCancel")),
                                            cancel_edit,
                                        ))
                                },
                            ))
                            .child(when(
                                move || {
                                    editing_action.get().as_deref()
                                        == Some(id_is_editing_err.as_str())
                                        && error_state.get().is_some()
                                },
                                move || {
                                    view()
                                        .px_2p5()
                                        .py_1p5()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .rounded(move || radius_tier(RadiusTier::Sm))
                                        .border_1()
                                        .border_color(move || ValueTone::Warn.color().opacity(0.45))
                                        .bg(move || ValueTone::Warn.surface_color())
                                        .child(
                                            view()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex_row()
                                                .items_center()
                                                .gap_1p5()
                                                .child(icons::svg_icon(
                                                    icons::ALERT_TRIANGLE,
                                                    13.0,
                                                    move || ValueTone::Warn.foreground_color(),
                                                ))
                                                .child(
                                                    text(move || {
                                                        let loc = store::locale();
                                                        match error_state.get() {
                                                            Some(KeymapErrorState::Conflict {
                                                                shortcut,
                                                                existing_zh,
                                                                existing_en,
                                                            }) => {
                                                                let existing = if loc == Locale::ZhCn
                                                                {
                                                                    existing_zh
                                                                } else {
                                                                    existing_en
                                                                };
                                                                i18n::tf(
                                                                    loc,
                                                                    "KeymapConflictMsg",
                                                                    &[
                                                                        ("shortcut", &shortcut),
                                                                        ("existing", &existing),
                                                                    ],
                                                                )
                                                            }
                                                            Some(KeymapErrorState::Invalid(
                                                                err,
                                                            )) => i18n::tf(
                                                                loc,
                                                                "KeymapInvalidMsg",
                                                                &[("err", &err)],
                                                            ),
                                                            None => String::new(),
                                                        }
                                                    })
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .text_xs()
                                                    .text_color(move || {
                                                        ValueTone::Warn.foreground_color()
                                                    }),
                                                ),
                                        )
                                        .child(when(
                                            move || conflict_shortcut.get().is_some(),
                                            move || {
                                                action_sm(
                                                    ButtonKind::Secondary,
                                                    move || {
                                                        SharedString::from(t(
                                                            "KeymapReplaceConflict",
                                                        ))
                                                    },
                                                    replace_conflict,
                                                )
                                            },
                                        ))
                                },
                            ))
                    },
                )),
        )
}
