//! Reusable interactive controls, responsive touch buttons, cards, and carousel chrome.

use nsh_base::{button as base_button, theme};
use nsh_core::element::IntoProp;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkViewMode};
use crate::store;

use super::{
    BorderRole, ButtonKind, ControlRole, MotionToken, PRESS_ICON_SCALE, PRESS_SCALE, RadiusTier,
    SurfaceRole, TextRole, action_sm, action_sm_disabled, border_color, color, content_type_icon,
    control_color, effective_duration_for, effective_scale, focus_ring, icons, is_reduced_motion,
    radius_tier, surface_color, t, text_color_role, tf,
};

/// Manga / Light-Novel concentric segmented pill switcher used in Desktop title bar
/// and Mobile explore top bar (`S` selection + `H`/`P` + `focus_ring`).
pub fn content_type_switcher() -> impl IntoElement {
    view()
        .test_id("content-type-switcher")
        .flex_row()
        .self_start()
        .flex_shrink_0()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(move || radius_tier(RadiusTier::Full))
        .overflow_hidden()
        .border_1()
        .border_color(move || border_color(BorderRole::Subtle))
        .bg(move || surface_color(SurfaceRole::Inset))
        .child(content_type_tab_button(ContentType::Manga, "TypeManga"))
        .child(content_type_tab_button(ContentType::Novel, "TypeNovel"))
}

fn content_type_tab_button(ct: ContentType, label_key: &'static str) -> impl IntoElement {
    let active = move || store::content_type() == ct;
    let is_mobile = bento::shell::is_mobile_platform();
    base_button()
        .on_press(move || store::set_content_type(ct))
        .selected(active)
        .accessibility_label(move || Some(SharedString::from(t(label_key))))
        .h(px(if is_mobile { 32.0 } else { 26.0 }))
        .px(px(if is_mobile { 9.0 } else { 10.0 }))
        .rounded(move || radius_tier(RadiusTier::Full))
        .flex_row()
        .items_center()
        .gap(px(if is_mobile { 3.0 } else { 4.0 }))
        .style_when(active, |s| {
            s.bg(move || surface_color(SurfaceRole::Raised)).shadow_xs()
        })
        .hover(move |s| {
            s.bg(move || {
                if active() {
                    surface_color(SurfaceRole::Raised)
                } else {
                    control_color(ControlRole::Hover).opacity(0.55)
                }
            })
        })
        .active(|s| s.scale(move || effective_scale(PRESS_SCALE)))
        .transition()
        .ease_in_out()
        .duration(move || effective_duration_for(MotionToken::Selection))
        .focus_visible(focus_ring)
        .child(icons::svg_icon(content_type_icon(ct), 13.0, move || {
            if active() {
                theme().primary
            } else {
                text_color_role(TextRole::Secondary)
            }
        }))
        .child(text(move || t(label_key)).text_xs().style_with(move |s| {
            if active() {
                s.font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || text_color_role(TextRole::Primary))
            } else {
                s.text_color(move || text_color_role(TextRole::Secondary))
            }
        }))
}

/// Mobile-safe small action button (`>=48dp` touch target on mobile, compact on desktop)
/// with an explicit accessibility label independent of its visible glyph.
pub fn responsive_action_sm_a11y(
    kind: ButtonKind,
    label: impl Fn() -> SharedString + 'static,
    a11y_label: impl Fn() -> SharedString + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let is_destructive = matches!(kind, ButtonKind::Destructive);
    let mut btn = base_button()
        .on_press(on_press)
        .accessibility_label(move || Some(a11y_label()))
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
        .border_color(move || {
            if is_destructive {
                theme().destructive.opacity(0.45)
            } else {
                border_color(BorderRole::Subtle)
            }
        })
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Press))
        .focus_visible(focus_ring)
        .child(
            text(label)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if is_destructive {
                        theme().destructive
                    } else {
                        text_color_role(TextRole::Primary)
                    }
                }),
        );
    btn = if is_mobile {
        btn.min_w(px(48.0)).min_h(px(48.0)).px_3()
    } else {
        btn.min_w(px(28.0)).h(px(28.0)).px_2p5()
    };
    btn
}

/// Mobile-safe action button with genuine `>=48dp` clickable hitbox on mobile and
/// standard button sizing on desktop, supporting reactive `disabled` state.
pub fn responsive_action_disabled(
    kind: ButtonKind,
    label: impl Fn() -> SharedString + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let label = std::sync::Arc::new(label);
    let label_a11y = label.clone();
    base_button()
        .on_press(on_press)
        .disabled(disabled)
        .accessibility_label(move || Some(label_a11y()))
        .min_h(px(if is_mobile { 48.0 } else { 36.0 }))
        .min_w(px(if is_mobile { 48.0 } else { 36.0 }))
        .px(px(14.0))
        .rounded(move || radius_tier(RadiusTier::Md))
        .items_center()
        .justify_center()
        .bg(move || {
            if disabled() {
                surface_color(SurfaceRole::Inset)
            } else {
                match kind {
                    ButtonKind::Primary => theme().primary,
                    ButtonKind::Destructive => theme().destructive,
                    ButtonKind::Secondary => surface_color(SurfaceRole::Raised),
                    ButtonKind::Ghost => Hsla::transparent_black().into(),
                }
            }
        })
        .border_1()
        .border_color(move || {
            if disabled() {
                border_color(BorderRole::Subtle)
            } else {
                match kind {
                    ButtonKind::Primary => theme().primary,
                    ButtonKind::Destructive => theme().destructive,
                    ButtonKind::Secondary => border_color(BorderRole::Subtle),
                    ButtonKind::Ghost => Hsla::transparent_black().into(),
                }
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if disabled() {
                    surface_color(SurfaceRole::Inset)
                } else {
                    match kind {
                        ButtonKind::Primary => theme().primary.opacity(0.9),
                        ButtonKind::Destructive => theme().destructive.opacity(0.9),
                        ButtonKind::Secondary | ButtonKind::Ghost => {
                            control_color(ControlRole::Hover)
                        }
                    }
                }
            })
        })
        .active(move |s| {
            s.style_when(
                move || !disabled(),
                |st| st.scale(move || effective_scale(PRESS_SCALE)),
            )
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Press))
        .focus_visible(focus_ring)
        .child(
            text(move || label())
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if disabled() {
                        text_color_role(TextRole::Disabled)
                    } else {
                        match kind {
                            ButtonKind::Primary => theme().primary_foreground,
                            ButtonKind::Destructive => color("destructive-foreground"),
                            ButtonKind::Secondary | ButtonKind::Ghost => {
                                text_color_role(TextRole::Primary)
                            }
                        }
                    }
                }),
        )
}

/// Mobile-safe small action button (`>=48dp` touch target on mobile, `action_sm` on desktop).
pub fn responsive_action_sm_disabled(
    kind: ButtonKind,
    label: impl Fn() -> SharedString + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    if bento::shell::is_mobile_platform() {
        responsive_action_disabled(kind, label, disabled, on_press).into_element()
    } else {
        action_sm_disabled(kind, label, disabled, on_press).into_element()
    }
}

/// Mobile-safe small action button (`>=48dp` touch target on mobile, `action_sm` on desktop).
pub fn responsive_action_sm(
    kind: ButtonKind,
    label: impl Fn() -> SharedString + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    if bento::shell::is_mobile_platform() {
        let is_destructive = matches!(kind, ButtonKind::Destructive);
        let label = std::sync::Arc::new(label);
        let label_a11y = label.clone();
        base_button()
            .on_press(on_press)
            .accessibility_label(move || Some(label_a11y()))
            .min_w(px(48.0))
            .min_h(px(48.0))
            .px_3()
            .rounded(move || radius_tier(RadiusTier::Md))
            .items_center()
            .justify_center()
            .bg(move || surface_color(SurfaceRole::Raised))
            .border_1()
            .border_color(move || {
                if is_destructive {
                    theme().destructive.opacity(0.45)
                } else {
                    border_color(BorderRole::Subtle)
                }
            })
            .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
            .active(|s| {
                s.bg(move || control_color(ControlRole::Pressed))
                    .scale(move || effective_scale(PRESS_SCALE))
            })
            .transition()
            .ease_out()
            .duration(move || effective_duration_for(MotionToken::Press))
            .focus_visible(focus_ring)
            .child(
                text(move || label())
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || {
                        if is_destructive {
                            theme().destructive
                        } else {
                            text_color_role(TextRole::Primary)
                        }
                    }),
            )
            .into_element()
    } else {
        action_sm(kind, label, on_press).into_element()
    }
}

/// Shared top-bar icon button that toggles globally between Grid view and List view.
/// Ensures `>=48dp` touch target on mobile.
pub fn view_mode_toggle_button() -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let sz = if is_mobile { 48.0 } else { 28.0 };
    let icon_sz = if is_mobile { 20.0 } else { 15.0 };
    base_button()
        .test_id("global-view-mode-toggle")
        .on_press(store::toggle_work_view_mode)
        .accessibility_label(move || Some(SharedString::from(t("ToggleViewMode"))))
        .w(px(sz))
        .h(px(sz))
        .items_center()
        .justify_center()
        .rounded(move || radius_tier(RadiusTier::Full))
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_ICON_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(dynamic(move || {
            let icon = match store::work_view_mode() {
                WorkViewMode::Grid => icons::LIST,
                WorkViewMode::List => icons::LAYOUT_GRID,
            };
            icons::svg_icon(icon, icon_sz, move || text_color_role(TextRole::Primary))
                .into_element()
        }))
}

/// Mobile top-bar Discover refresh button (`48dp` touch target, reactive `B` spin).
pub fn mobile_refresh_button(
    busy: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    base_button()
        .test_id("mobile-discover-refresh")
        .on_press(on_press)
        .disabled(busy)
        .accessibility_label(move || {
            Some(SharedString::from(if busy() {
                t("Refreshing")
            } else {
                t("Refresh")
            }))
        })
        .w(px(48.0))
        .h(px(48.0))
        .rounded(move || radius_tier(RadiusTier::Full))
        .items_center()
        .justify_center()
        .style_when(busy, |s| s.bg(move || control_color(ControlRole::Selected)))
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_ICON_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(
            view()
                .size(px(20.0))
                .items_center()
                .justify_center()
                .style_when(move || busy() && !is_reduced_motion(), |s| s.animate_spin())
                .child(icons::svg_icon(icons::REFRESH, 19.0, move || {
                    if busy() {
                        theme().primary
                    } else {
                        text_color_role(TextRole::Primary)
                    }
                })),
        )
}

/// Mobile Explore subtab button (`Discover / Category / Rank`) with `48dp` touch target.
pub fn explore_subtab_button(
    width: f32,
    active: impl Fn() -> bool + Copy + 'static,
    label_key: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    base_button()
        .on_press(on_press)
        .selected(active)
        .accessibility_label(move || Some(SharedString::from(t(label_key))))
        .w(px(width))
        .min_h(px(48.0))
        .pt_1p5()
        .pb_2()
        .rounded(move || radius_tier(RadiusTier::Md))
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || control_color(ControlRole::Hover).opacity(0.6)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(text(move || t(label_key)).text_sm().style_with(move |s| {
            if active() {
                s.font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().primary)
            } else {
                s.font_weight(FontWeight::NORMAL)
                    .text_color(move || text_color_role(TextRole::Secondary))
            }
        }))
}

/// Mobile card press region: tap opens the detail, long press opens the action sheet.
/// Replaces the old `⋯` button so titles get the full card width on phones.
/// NSH cancels the trailing `Press` of a `LongPress`, so no guard flag is needed
/// (a lingering flag would swallow the user's next tap).
pub fn card_long_press_region(
    a11y_label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
    on_long_press: impl Fn() + 'static,
    long_press_enabled: bool,
) -> nsh_core::element::View {
    view()
        .test_id("card-press-region")
        .role(AccessibilityRole::Button)
        .focusable(true)
        .label(move || SharedString::from(a11y_label()))
        .on_long_press(move || {
            if long_press_enabled {
                on_long_press();
            }
        })
        .on_press(on_press)
        .hover(|s| s.bg(move || control_color(ControlRole::Hover).opacity(0.22)))
        .active(|s| s.bg(move || control_color(ControlRole::Pressed).opacity(0.5)))
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
}

/// Interactive card button with Bento 2.0 `SurfaceRole::Raised`, `BorderRole`, `H` hover wash,
/// `focus_ring`, and zero grid-card scale.
pub fn work_card_button<M>(
    a11y_label: impl IntoProp<Option<SharedString>, M>,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    base_button()
        .on_press(on_press)
        .accessibility_label(a11y_label)
        .rounded(move || radius_tier(RadiusTier::Lg))
        .border_1()
        .border_color(move || border_color(BorderRole::Subtle))
        .bg(move || surface_color(SurfaceRole::Raised))
        .overflow_hidden()
        .hover(|s| {
            s.bg(move || control_color(ControlRole::Hover).opacity(0.28))
                .border_color(move || border_color(BorderRole::Focus))
        })
        .active(|s| s.bg(move || control_color(ControlRole::Pressed)))
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
}

/// Interactive press surface inside a card or virtualized row (borderless inner region).
pub fn card_region_button<M>(
    a11y_label: impl IntoProp<Option<SharedString>, M>,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    base_button()
        .on_press(on_press)
        .accessibility_label(a11y_label)
        .hover(|s| s.bg(move || control_color(ControlRole::Hover).opacity(0.22)))
        .active(|s| s.bg(move || control_color(ControlRole::Pressed).opacity(0.5)))
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
}

/// Spotlight carousel prev/next arrow button.
pub fn carousel_arrow_button(
    icon_markup: &'static str,
    a11y_label: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let sz = if bento::shell::is_mobile_platform() {
        48.0
    } else {
        28.0
    };
    base_button()
        .on_press(on_press)
        .accessibility_label(Some(SharedString::from(a11y_label)))
        .w(px(sz))
        .h(px(sz))
        .rounded(move || radius_tier(RadiusTier::Full))
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_ICON_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(icons::svg_icon(icon_markup, 14.0, move || {
            text_color_role(TextRole::Secondary)
        }))
}

/// Spotlight carousel pagination indicator dot button.
pub fn carousel_dot_button(
    is_cur: bool,
    slide_index: usize,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let idx_s = (slide_index + 1).to_string();
    let h = if bento::shell::is_mobile_platform() {
        16.0
    } else {
        8.0
    };
    base_button()
        .on_press(on_press)
        .selected(is_cur)
        .accessibility_label(Some(SharedString::from(tf(
            "CarouselSlideLabel",
            &[("index", &idx_s)],
        ))))
        .w(px(if is_cur { 20.0 } else { 8.0 }))
        .h(px(h))
        .rounded(move || radius_tier(RadiusTier::Full))
        .bg(move || {
            if is_cur {
                theme().primary
            } else {
                border_color(BorderRole::Strong)
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if is_cur {
                    theme().primary
                } else {
                    text_color_role(TextRole::Secondary)
                }
            })
        })
        .transition()
        .ease_in_out()
        .duration(move || effective_duration_for(MotionToken::Selection))
        .focus_visible(focus_ring)
}
