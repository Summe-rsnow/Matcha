//! Immersive light-novel reader for Matcha with compositor-driven page-flip animations
//! (`Slide`, `Cover` with spine shadow, `Fade`, and `Scroll`), desktop single/double
//! column spreads, 5 eye-care themes, typography controls, inline illustration lightbox,
//! Traditional-to-Simplified conversion, and scoped keyboard shortcuts.

use std::time::Duration;

use bento::shell::{is_window_fullscreen, set_window_fullscreen, toggle_window_fullscreen};
use bento::ui::{color, focus_ring, icons, radius, styled_popover, MOTION_BASE_MS, MOTION_FAST_MS};
use nsh_base::{button, switch, theme, PopoverEvent};
use nsh_core::desktop::WindowControl;
use nsh_core::element::desktop::WindowRef;
use nsh_core::element::{ImageSrc, StyleRefinement};
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use crate::i18n;
use crate::novel::{
    align_page_for_columns, convert_blocks, find_page_for_offset, paginate_blocks, NovelBlock,
    NovelColumns, NovelPageMode, NovelPageSlice, NovelThemePreset,
};
use crate::store::{self, Route};

fn tr(key: &'static str) -> SharedString {
    SharedString::from(i18n::t(store::locale(), key))
}

fn novel_bg() -> AdaptiveColor {
    color(store::settings().novel_theme.bg_token())
}
fn novel_fg() -> AdaptiveColor {
    color(store::settings().novel_theme.fg_token())
}
fn novel_muted() -> AdaptiveColor {
    color(store::settings().novel_theme.muted_token())
}
fn novel_border() -> AdaptiveColor {
    color(store::settings().novel_theme.border_token())
}
fn rdark(c: AdaptiveColor) -> AdaptiveColor {
    AdaptiveColor::from(c.dark)
}
fn rcolor(name: &'static str) -> AdaptiveColor {
    rdark(color(name))
}

fn hud_btn(
    markup: &'static str,
    label_key: &'static str,
    disabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .disabled(disabled)
        .accessibility_label(move || tr(label_key))
        .w(px(32.0))
        .h(px(32.0))
        .items_center()
        .justify_center()
        .rounded(radius)
        .transition_transform()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_FAST_MS })
        .active(|s| s.scale(move || if reduce_motion() { 1.0_f32 } else { 0.95_f32 }))
        .hover(move |s| {
            s.bg(move || {
                if disabled() {
                    rcolor("reader-overlay")
                } else {
                    rdark(theme().secondary)
                }
            })
        })
        .focus_visible(focus_ring)
        .child(
            svg(ImageSrc::svg_markup(markup))
                .size(px(16.0))
                .text_color(move || {
                    if disabled() {
                        rcolor("reader-overlay-muted")
                    } else {
                        rcolor("reader-overlay-foreground")
                    }
                }),
        )
}

fn win_ctrl(control: WindowControl, markup: &'static str, label_key: &'static str, is_close: bool) -> impl IntoElement {
    button()
        .accessibility_label(move || tr(label_key))
        .w(px(32.0))
        .h(px(32.0))
        .rounded(radius)
        .hover(move |s| {
            s.bg(move || {
                if is_close {
                    rdark(theme().destructive)
                } else {
                    rdark(theme().secondary)
                }
            })
        })
        .focus_visible(focus_ring)
        .child(
            view()
                .w_full()
                .h_full()
                .items_center()
                .justify_center()
                .window_control(control)
                .child(
                    svg(ImageSrc::svg_markup(markup))
                        .size(px(15.0))
                        .text_color(move || rcolor("reader-overlay-foreground")),
                ),
        )
}

fn seg_group() -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(radius)
        .border_1()
        .border_color(move || rcolor("reader-overlay-border"))
        .bg(move || rdark(theme().muted))
}

fn seg_item(
    active: impl Fn() -> bool + Copy + 'static,
    label_key: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .selected(active)
        .h(px(24.0))
        .px(px(9.0))
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .style_when(active, |s| s.bg(move || rdark(theme().accent)))
        .focus_visible(focus_ring)
        .child(
            text(move || tr(label_key))
                .text_xs()
                .text_color(move || {
                    if active() {
                        rdark(theme().accent_foreground)
                    } else {
                        rcolor("reader-overlay-muted")
                    }
                }),
        )
}

#[derive(Clone, PartialEq)]
struct PrevSpreadSnapshot {
    left: NovelPageSlice,
    right: Option<NovelPageSlice>,
    dir: i32,
}

pub fn novel_reader_screen(win: WindowRef) -> impl IntoElement {
    let viewport_size = signal((960.0_f32, 680.0_f32));
    let page_idx = signal(0usize);
    let lightbox_src = signal(Option::<String>::None);

    let curr_x = animated_value(0.0);
    let curr_opacity = animated_value(1.0);
    let prev_x = animated_value(0.0);
    let prev_opacity = animated_value(0.0);
    let prev_snapshot = signal(Option::<PrevSpreadSnapshot>::None);
    let anim_seq = signal(0u64);

    let effective_blocks = computed(|| {
        let raw = store::novel_blocks();
        let sc = store::settings().novel_convert_sc;
        convert_blocks(&raw, sc)
    });

    let effective_columns = computed(move || {
        let s = store::settings();
        let (vw, _) = viewport_size.get();
        if s.novel_columns == NovelColumns::Double && vw >= 760.0 {
            NovelColumns::Double
        } else {
            NovelColumns::Single
        }
    });

    let pages = computed(move || {
        let blocks = effective_blocks.get();
        let s = store::settings();
        let (vw, vh) = viewport_size.get();
        let cols = effective_columns.get();
        paginate_blocks(
            &blocks,
            vw,
            vh,
            s.novel_font_size as f32,
            s.novel_line_height_pct as f32 / 100.0,
            14.0,
            s.novel_padding as f32,
            cols,
        )
    });

    effect(move || {
        let list = pages.get();
        let cols = effective_columns.get();
        let offset = untracked(store::novel_char_offset);
        if list.is_empty() {
            page_idx.set(0);
            return;
        }
        page_idx.set(align_page_for_columns(
            find_page_for_offset(&list, offset),
            cols,
            list.len(),
        ));
    });

    let trigger_flip = {
        let curr_x = curr_x.clone();
        let curr_opacity = curr_opacity.clone();
        let prev_x = prev_x.clone();
        let prev_opacity = prev_opacity.clone();
        move |dir: i32| {
            let list = pages.get_untracked();
            if list.is_empty() {
                if dir > 0 {
                    store::novel_next_volume();
                } else {
                    store::novel_prev_volume();
                }
                return;
            }
            let cols = effective_columns.get_untracked();
            let step = if cols == NovelColumns::Double { 2 } else { 1 };
            let cur = page_idx.get_untracked();

            let next = if dir > 0 {
                if cur + step >= list.len() {
                    store::novel_next_volume();
                    return;
                }
                align_page_for_columns(cur + step, cols, list.len())
            } else {
                if cur == 0 {
                    store::novel_prev_volume();
                    return;
                }
                align_page_for_columns(cur.saturating_sub(step), cols, list.len())
            };

            let old_left = list.get(cur).cloned();
            let old_right = if cols == NovelColumns::Double {
                list.get(cur + 1).cloned()
            } else {
                None
            };

            page_idx.set(next);
            if let Some(slice) = list.get(next) {
                store::set_novel_char_offset(slice.start_char_offset);
            }

            let mode = store::settings().novel_page_mode;
            let instant = untracked(reduce_motion) || mode == NovelPageMode::Scroll;
            let (vw, _) = viewport_size.get_untracked();
            let dist = vw.max(360.0);

            if instant {
                prev_snapshot.set(None);
                curr_x.set(0.0);
                curr_opacity.set(1.0);
                prev_x.set(0.0);
                prev_opacity.set(0.0);
                return;
            }

            if let Some(left) = old_left {
                prev_snapshot.set(Some(PrevSpreadSnapshot {
                    left,
                    right: old_right,
                    dir,
                }));
            }

            let d = dir as f32;
            match mode {
                NovelPageMode::Slide => {
                    prev_x.set(0.0);
                    prev_opacity.set(1.0);
                    prev_x.timing(-d * dist, MOTION_BASE_MS, Easing::EaseOut);
                    curr_x.set(d * dist);
                    curr_opacity.set(1.0);
                    curr_x.timing(0.0, MOTION_BASE_MS, Easing::EaseOut);
                }
                NovelPageMode::Cover => {
                    if dir > 0 {
                        curr_x.set(0.0);
                        curr_opacity.set(1.0);
                        prev_x.set(0.0);
                        prev_opacity.set(1.0);
                        prev_x.timing(-dist, 260.0, Easing::EaseOut);
                    } else {
                        prev_x.set(0.0);
                        prev_opacity.set(1.0);
                        curr_x.set(-dist);
                        curr_opacity.set(1.0);
                        curr_x.timing(0.0, 260.0, Easing::EaseOut);
                    }
                }
                NovelPageMode::Fade => {
                    prev_x.set(0.0);
                    prev_opacity.set(1.0);
                    prev_opacity.timing(0.0, 200.0, Easing::EaseOut);
                    curr_x.set(0.0);
                    curr_opacity.set(0.0);
                    curr_opacity.timing(1.0, 200.0, Easing::EaseOut);
                }
                NovelPageMode::Scroll => {}
            }

            let seq = anim_seq.get_untracked().wrapping_add(1);
            anim_seq.set(seq);
            let po_clean = prev_opacity.clone();
            spawn(async move {
                let _ = blocking(|| std::thread::sleep(Duration::from_millis(280))).await;
                if anim_seq.get_untracked() == seq {
                    po_clean.set(0.0);
                    prev_snapshot.set(None);
                }
            });
        }
    };

    let in_novel = computed(|| matches!(store::route(), Route::NovelReader { .. }));
    let win_keys = win.clone();
    let flip_p = trigger_flip.clone();
    let flip_n = trigger_flip.clone();
    effect(move || {
        if !in_novel.get() {
            return;
        }
        let win_esc = win_keys.clone();
        on_key_with(
            "escape",
            KeyOptions { when: When::Always, ..Default::default() },
            move |_| {
                if lightbox_src.get_untracked().is_some() {
                    lightbox_src.set(None);
                    return;
                }
                if store::close_reader_popovers() {
                    return;
                }
                if is_window_fullscreen(&win_esc) {
                    set_window_fullscreen(&win_esc, false);
                    return;
                }
                store::go_back_from_reader();
            },
        );
        let win_fs = win_keys.clone();
        on_key_with("f", KeyOptions { when: When::Auto, ..Default::default() }, move |_| {
            toggle_window_fullscreen(&win_fs);
        });
        let fp = flip_p.clone();
        on_key_with("arrowleft", KeyOptions { when: When::Auto, ..Default::default() }, move |_| fp(-1));
        let fn1 = flip_n.clone();
        on_key_with("arrowright", KeyOptions { when: When::Auto, ..Default::default() }, move |_| fn1(1));
        let fn2 = flip_n.clone();
        on_key_with("space", KeyOptions { when: When::Auto, ..Default::default() }, move |_| fn2(1));
    });

    let flip_prev_z = trigger_flip.clone();
    let flip_next_z = trigger_flip.clone();
    let is_scroll = move || store::settings().novel_page_mode == NovelPageMode::Scroll;

    view()
        .flex_1()
        .h_full()
        .relative()
        .overflow_hidden()
        .bg(novel_bg)
        .text_color(novel_fg)
        .on_layout(move |b: &Bounds<Points>| {
            if b.size.width.0 > 100.0 && b.size.height.0 > 100.0 {
                let (ow, oh) = viewport_size.get_untracked();
                if (b.size.width.0 - ow).abs() > 4.0 || (b.size.height.0 - oh).abs() > 4.0 {
                    viewport_size.set((b.size.width.0, b.size.height.0));
                }
            }
        })
        .child(
            when(store::reader_loading, || {
                view().flex_1().items_center().justify_center().child(
                    text(move || tr("Loading")).text_sm().text_color(novel_muted),
                )
            })
            .otherwise(move || {
                let cx = curr_x.clone();
                let co = curr_opacity.clone();
                let px_v = prev_x.clone();
                let po_v = prev_opacity.clone();
                let fp = flip_prev_z.clone();
                let fn_ = flip_next_z.clone();
                when(
                    move || store::reader_error().is_some(),
                    || {
                        view().flex_1().items_center().justify_center().p_6().child(
                            text(move || store::reader_error().unwrap_or_default())
                                .text_sm()
                                .text_color(move || theme().destructive),
                        )
                    },
                )
                .otherwise(move || {
                    let cx = cx.clone();
                    let co = co.clone();
                    let px_v = px_v.clone();
                    let po_v = po_v.clone();
                    let fp = fp.clone();
                    let fn_ = fn_.clone();
                    when(is_scroll, move || scroll_surface(effective_blocks, lightbox_src))
                        .otherwise(move || {
                            paginated_surface(
                                pages,
                                page_idx,
                                effective_columns,
                                prev_snapshot,
                                cx.clone(),
                                co.clone(),
                                px_v.clone(),
                                po_v.clone(),
                                lightbox_src,
                                fp.clone(),
                                fn_.clone(),
                            )
                        })
                })
            }),
        )
        .child(novel_top_hud(win))
        .child(novel_bottom_hud(pages, page_idx, effective_columns, trigger_flip))
        .child(lightbox_overlay(lightbox_src))
}

fn scroll_surface(
    blocks: Memo<Vec<NovelBlock>>,
    lightbox_src: Signal<Option<String>>,
) -> impl IntoElement {
    scroll().flex_1().h_full().child(
        view()
            .w_full()
            .items_center()
            .pt(px(64.0))
            .pb(px(72.0))
            .on_press(store::toggle_reader_hud)
            .child(
                view()
                    .w_full()
                    .max_w(px(780.0))
                    .px(move || px(store::settings().novel_padding as f32))
                    .gap_3()
                    .child(dynamic(move || {
                        let list = blocks.get();
                        if list.is_empty() {
                            return view()
                                .py_12()
                                .items_center()
                                .child(text(move || tr("NovelEmptyChapter")).text_sm().text_color(novel_muted))
                                .into_element();
                        }
                        let mut col = view().w_full().gap_3();
                        for b in list {
                            col = col.child(render_block(b, true, lightbox_src));
                        }
                        col.into_element()
                    })),
            ),
    )
}

#[allow(clippy::too_many_arguments)]
fn paginated_surface(
    pages: Memo<Vec<NovelPageSlice>>,
    page_idx: Signal<usize>,
    columns: Memo<NovelColumns>,
    prev_snapshot: Signal<Option<PrevSpreadSnapshot>>,
    curr_x: AnimatedValue,
    curr_opacity: AnimatedValue,
    prev_x: AnimatedValue,
    prev_opacity: AnimatedValue,
    lightbox_src: Signal<Option<String>>,
    flip_prev: impl Fn(i32) + Clone + 'static,
    flip_next: impl Fn(i32) + Clone + 'static,
) -> impl IntoElement {
    let curr_layer = move |with_shadow: bool| {
        let cx = curr_x.clone();
        let co = curr_opacity.clone();
        view()
            .absolute()
            .inset_0()
            .bg(novel_bg)
            .bind_translate_x(&cx)
            .bind_opacity(&co)
            .when(with_shadow, |v| v.shadow_lg())
            .child(dynamic(move || {
                let list = pages.get();
                let idx = page_idx.get();
                let cols = columns.get();
                let left = list.get(idx).cloned();
                let right = if cols == NovelColumns::Double {
                    list.get(idx + 1).cloned()
                } else {
                    None
                };
                render_spread(left, right, cols, lightbox_src)
            }))
    };

    let prev_layer = move |snap: PrevSpreadSnapshot, with_shadow: bool| {
        let px_v = prev_x.clone();
        let po_v = prev_opacity.clone();
        let cols = if snap.right.is_some() {
            NovelColumns::Double
        } else {
            NovelColumns::Single
        };
        view()
            .absolute()
            .inset_0()
            .bg(novel_bg)
            .bind_translate_x(&px_v)
            .bind_opacity(&po_v)
            .when(with_shadow, |v| v.shadow_lg())
            .child(render_spread(Some(snap.left), snap.right, cols, lightbox_src))
    };

    view()
        .flex_1()
        .h_full()
        .relative()
        .overflow_hidden()
        .child(dynamic(move || {
            let snap = prev_snapshot.get();
            let mode = store::settings().novel_page_mode;
            let mut stage = view().absolute().inset_0();
            match snap {
                Some(s) if mode == NovelPageMode::Cover && s.dir > 0 => {
                    stage = stage.child(curr_layer(false)).child(prev_layer(s, true));
                }
                Some(s) if mode == NovelPageMode::Cover && s.dir < 0 => {
                    stage = stage.child(prev_layer(s, false)).child(curr_layer(true));
                }
                Some(s) => {
                    stage = stage.child(prev_layer(s, false)).child(curr_layer(false));
                }
                None => {
                    stage = stage.child(curr_layer(false));
                }
            }
            stage
        }))
        .child(
            view()
                .absolute()
                .top(px(52.0))
                .bottom(px(48.0))
                .left_0()
                .right_0()
                .flex_row()
                .child(view().w(relative(0.22)).h_full().on_press(move || flip_prev(-1)))
                .child(view().flex_1().h_full().on_press(store::toggle_reader_hud))
                .child(view().w(relative(0.22)).h_full().on_press(move || flip_next(1))),
        )
}

fn render_spread(
    left: Option<NovelPageSlice>,
    right: Option<NovelPageSlice>,
    columns: NovelColumns,
    lightbox_src: Signal<Option<String>>,
) -> impl IntoElement {
    view()
        .flex_1()
        .h_full()
        .pt(px(56.0))
        .pb(px(54.0))
        .px(move || px(store::settings().novel_padding as f32))
        .items_center()
        .justify_center()
        .child(match columns {
            NovelColumns::Single => view()
                .flex_1()
                .w_full()
                .max_w(px(820.0))
                .h_full()
                .child(render_slice(left, lightbox_src))
                .into_element(),
            NovelColumns::Double => view()
                .flex_1()
                .w_full()
                .max_w(px(1160.0))
                .h_full()
                .flex_row()
                .gap(px(28.0))
                .child(view().flex_1().min_w(px(0.0)).h_full().child(render_slice(left, lightbox_src)))
                .child(view().w(px(1.0)).h_full().bg(novel_border))
                .child(view().flex_1().min_w(px(0.0)).h_full().child(render_slice(right, lightbox_src)))
                .into_element(),
        })
}

fn render_slice(
    slice: Option<NovelPageSlice>,
    lightbox_src: Signal<Option<String>>,
) -> impl IntoElement {
    let Some(s) = slice else {
        return view().flex_1().into_element();
    };
    if s.blocks.len() == 1 && matches!(s.blocks[0], NovelBlock::Illustration { .. }) {
        return view()
            .flex_1()
            .h_full()
            .items_center()
            .justify_center()
            .child(render_block(s.blocks[0].clone(), false, lightbox_src))
            .into_element();
    }
    let mut col = view().flex_1().w_full().gap(px(14.0));
    for b in s.blocks {
        col = col.child(render_block(b, false, lightbox_src));
    }
    col.into_element()
}

fn render_block(
    block: NovelBlock,
    indent: bool,
    lightbox_src: Signal<Option<String>>,
) -> impl IntoElement {
    match block {
        NovelBlock::Heading { text: h, .. } => text(h)
            .text_size(move || px(store::settings().novel_font_size as f32 * 1.28))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(novel_fg)
            .pb_2()
            .into_element(),
        NovelBlock::Paragraph { text: p, .. } => {
            let display = if indent && !p.starts_with('\u{3000}') {
                format!("\u{3000}\u{3000}{p}")
            } else {
                p
            };
            text(display)
                .text_size(move || px(store::settings().novel_font_size as f32))
                .line_height(move || {
                    let s = store::settings();
                    px(s.novel_font_size as f32 * (s.novel_line_height_pct as f32 / 100.0))
                })
                .text_color(novel_fg)
                .into_element()
        }
        NovelBlock::Illustration { src, .. } => {
            store::request_image(&src);
            let s1 = src.clone();
            let s2 = src;
            view()
                .w_full()
                .py_2()
                .items_center()
                .child(
                    button()
                        .on_press(move || lightbox_src.set(Some(s2.clone())))
                        .accessibility_label(move || tr("ReaderZoomIn"))
                        .rounded(radius)
                        .overflow_hidden()
                        .focus_visible(focus_ring)
                        .child(dynamic(move || {
                            if let Some(img) = store::image_src_for(&s1) {
                                image(img)
                                    .max_w(px(620.0))
                                    .max_h(px(460.0))
                                    .object_fit(ResizeMode::Contain)
                                    .into_element()
                            } else {
                                view()
                                    .w(px(220.0))
                                    .h(px(140.0))
                                    .rounded(radius)
                                    .border_1()
                                    .border_color(novel_border)
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg(ImageSrc::svg_markup(icons::IMAGE))
                                            .size(px(24.0))
                                            .text_color(novel_muted),
                                    )
                                    .into_element()
                            }
                        })),
                )
                .into_element()
        }
    }
}

fn novel_top_hud(win: WindowRef) -> impl IntoElement {
    let win_fs = win.clone();
    let win_not_fs = win.clone();
    when(store::reader_hud_visible, move || {
        let win_fs = win_fs.clone();
        let win_not_fs = win_not_fs.clone();
        view()
            .window_drag(true)
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(48.0))
            .px_3()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .bg(move || rcolor("reader-overlay"))
            .border_b_1()
            .border_color(move || rcolor("reader-overlay-border"))
            .child(
                view()
                    .window_drag(false)
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(hud_btn(icons::ARROW_LEFT, "ReaderBack", || false, store::go_back_from_reader))
                    .child(novel_volume_picker()),
            )
            .child(
                view()
                    .window_drag(false)
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(hud_btn(
                        icons::CHEVRONS_LEFT,
                        "ReaderPrevChapter",
                        || store::reader_chapter_index() == 0,
                        store::novel_prev_volume,
                    ))
                    .child(hud_btn(
                        icons::CHEVRONS_RIGHT,
                        "ReaderNextChapter",
                        || {
                            let total = store::reader_chapters().len();
                            total == 0 || store::reader_chapter_index() + 1 >= total
                        },
                        store::novel_next_volume,
                    ))
                    .child(novel_settings_popover())
                    .child(hud_btn(icons::MAXIMIZE, "ReaderFullscreen", || false, move || {
                        toggle_window_fullscreen(&win_fs);
                    }))
                    .child(when(
                        move || !is_window_fullscreen(&win_not_fs),
                        || {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_0p5()
                                .pl_1()
                                .child(win_ctrl(WindowControl::Minimize, icons::MINUS, "ReaderWindowMinimize", false))
                                .child(win_ctrl(WindowControl::Maximize, icons::MAXIMIZE, "ReaderWindowMaximize", false))
                                .child(win_ctrl(WindowControl::Close, icons::CLOSE, "ReaderWindowClose", true))
                        },
                    )),
            )
    })
}

fn novel_volume_picker() -> impl IntoElement {
    let trigger = button()
        .on_press(|| store::set_reader_cp_open(!store::reader_cp_open()))
        .h(px(30.0))
        .px_2p5()
        .rounded(radius)
        .flex_row()
        .items_center()
        .gap_1p5()
        .hover(|s| s.bg(move || rdark(theme().secondary)))
        .focus_visible(focus_ring)
        .child(
            svg(ImageSrc::svg_markup(icons::LIST))
                .size(px(14.0))
                .text_color(move || rcolor("reader-overlay-foreground")),
        )
        .child(
            text(|| {
                let chs = store::reader_chapters();
                let idx = store::reader_chapter_index();
                chs.get(idx).map(|c| c.name.clone()).unwrap_or_else(|| tr("ReaderChapters").to_string())
            })
            .number_of_lines(1)
            .max_w(px(320.0))
            .text_xs()
            .text_color(move || rcolor("reader-overlay-foreground")),
        );

    styled_popover()
        .open(move || Some(store::reader_cp_open()))
        .on_open_change(|ev: &PopoverEvent| {
            if let PopoverEvent::OpenChange(open, _) = ev {
                store::set_reader_cp_open(*open);
            }
        })
        .placement(Placement::Bottom)
        .align(Align::Start)
        .popup_style(|s| {
            s.w(px(280.0))
                .max_h(px(380.0))
                .p_2()
                .bg(move || rdark(theme().popover))
                .border_1()
                .border_color(move || rcolor("reader-overlay-border"))
                .rounded(radius)
        })
        .trigger(trigger)
        .child(scroll().max_h(px(360.0)).child(dynamic(|| {
            let chs = store::reader_chapters();
            let cur = store::reader_chapter_index();
            let mut col = view().gap_0p5();
            for (i, ch) in chs.into_iter().enumerate() {
                let active = i == cur;
                let vid = ch.id.clone();
                col = col.child(
                    button()
                        .on_press(move || store::switch_novel_volume(vid.clone()))
                        .w_full()
                        .px_2p5()
                        .py_1p5()
                        .rounded(px(6.0))
                        .items_start()
                        .style_when(move || active, |s| s.bg(move || rdark(theme().accent)))
                        .focus_visible(focus_ring)
                        .child(
                            text(ch.name)
                                .number_of_lines(1)
                                .text_xs()
                                .text_color(move || rcolor("reader-overlay-foreground")),
                        ),
                );
            }
            col
        })))
}

fn novel_settings_popover() -> impl IntoElement {
    let trigger = hud_btn(icons::TYPE, "ReaderSettings", || false, || {
        store::set_reader_qs_open(!store::reader_qs_open());
    });

    let swatch = |preset: NovelThemePreset, key: &'static str| {
        button()
            .on_press(move || store::set_novel_theme(preset))
            .flex_1()
            .h(px(28.0))
            .rounded(px(6.0))
            .items_center()
            .justify_center()
            .bg(move || color(preset.bg_token()))
            .border_1()
            .border_color(move || {
                if store::settings().novel_theme == preset {
                    rdark(theme().primary)
                } else {
                    color(preset.border_token())
                }
            })
            .focus_visible(focus_ring)
            .child(
                text(move || tr(key))
                    .text_xs()
                    .text_color(move || color(preset.fg_token())),
            )
    };

    let stepper = |key: &'static str, val_fn: fn() -> String, dec: fn(), inc: fn()| {
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                text(move || tr(key))
                    .text_xs()
                    .text_color(move || rcolor("reader-overlay-muted")),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_1p5()
                    .child(hud_btn(icons::MINUS, key, || false, dec))
                    .child(
                        text(val_fn)
                            .w(px(46.0))
                            .text_center()
                            .text_xs()
                            .tabular_nums()
                            .text_color(move || rcolor("reader-overlay-foreground")),
                    )
                    .child(hud_btn(icons::PLUS, key, || false, inc)),
            )
    };

    styled_popover()
        .open(move || Some(store::reader_qs_open()))
        .on_open_change(|ev: &PopoverEvent| {
            if let PopoverEvent::OpenChange(open, _) = ev {
                store::set_reader_qs_open(*open);
            }
        })
        .placement(Placement::Bottom)
        .align(Align::End)
        .popup_style(|s| {
            s.w(px(320.0))
                .p_3p5()
                .bg(move || rdark(theme().popover))
                .border_1()
                .border_color(move || rcolor("reader-overlay-border"))
                .rounded(radius)
        })
        .trigger(trigger)
        .child(
            view()
                .gap_3()
                .child(
                    seg_group()
                        .child(seg_item(
                            || store::settings().novel_page_mode == NovelPageMode::Slide,
                            "NovelModeSlide",
                            || store::set_novel_page_mode(NovelPageMode::Slide),
                        ))
                        .child(seg_item(
                            || store::settings().novel_page_mode == NovelPageMode::Cover,
                            "NovelModeCover",
                            || store::set_novel_page_mode(NovelPageMode::Cover),
                        ))
                        .child(seg_item(
                            || store::settings().novel_page_mode == NovelPageMode::Fade,
                            "NovelModeFade",
                            || store::set_novel_page_mode(NovelPageMode::Fade),
                        ))
                        .child(seg_item(
                            || store::settings().novel_page_mode == NovelPageMode::Scroll,
                            "NovelModeScroll",
                            || store::set_novel_page_mode(NovelPageMode::Scroll),
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(text(move || tr("NovelColumns")).text_xs().text_color(move || rcolor("reader-overlay-muted")))
                        .child(
                            seg_group()
                                .child(seg_item(
                                    || store::settings().novel_columns == NovelColumns::Single,
                                    "NovelColumnsSingle",
                                    || store::set_novel_columns(NovelColumns::Single),
                                ))
                                .child(seg_item(
                                    || store::settings().novel_columns == NovelColumns::Double,
                                    "NovelColumnsDouble",
                                    || store::set_novel_columns(NovelColumns::Double),
                                )),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .gap_1p5()
                        .child(swatch(NovelThemePreset::Paper, "NovelThemePaper"))
                        .child(swatch(NovelThemePreset::Sepia, "NovelThemeSepia"))
                        .child(swatch(NovelThemePreset::Green, "NovelThemeGreen"))
                        .child(swatch(NovelThemePreset::Slate, "NovelThemeSlate"))
                        .child(swatch(NovelThemePreset::Oled, "NovelThemeOled")),
                )
                .child(stepper(
                    "NovelFontSize",
                    || format!("{}pt", store::settings().novel_font_size),
                    || store::set_novel_font_size(store::settings().novel_font_size.saturating_sub(1)),
                    || store::set_novel_font_size(store::settings().novel_font_size + 1),
                ))
                .child(stepper(
                    "NovelLineHeight",
                    || format!("{:.1}x", store::settings().novel_line_height_pct as f32 / 100.0),
                    || store::set_novel_line_height_pct(store::settings().novel_line_height_pct.saturating_sub(10)),
                    || store::set_novel_line_height_pct(store::settings().novel_line_height_pct + 10),
                ))
                .child(stepper(
                    "NovelPadding",
                    || format!("{}px", store::settings().novel_padding),
                    || store::set_novel_padding(store::settings().novel_padding.saturating_sub(8)),
                    || store::set_novel_padding(store::settings().novel_padding + 8),
                ))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(move || tr("NovelConvertSc"))
                                .text_xs()
                                .text_color(move || rcolor("reader-overlay-foreground")),
                        )
                        .child(
                            switch()
                                .checked(|| store::settings().novel_convert_sc)
                                .accessibility_label(move || tr("NovelConvertSc"))
                                .on_change(|v: &bool| store::set_novel_convert_sc(*v))
                                .focus_visible(focus_ring)
                                .track_style(|s: StyleRefinement| {
                                    s.w(px(36.0))
                                        .h(px(20.0))
                                        .rounded_full()
                                        .bg(move || rdark(theme().muted))
                                        .px(px(2.0))
                                        .justify_center()
                                        .checked(|c| c.bg(move || rdark(theme().primary)))
                                })
                                .thumb_style(|s: StyleRefinement| {
                                    s.size(px(14.0))
                                        .rounded_full()
                                        .bg(move || rcolor("reader-overlay-foreground"))
                                        .checked(|c| c.translate_x(px(16.0)))
                                }),
                        ),
                ),
        )
}

fn novel_bottom_hud(
    pages: Memo<Vec<NovelPageSlice>>,
    page_idx: Signal<usize>,
    columns: Memo<NovelColumns>,
    trigger_flip: impl Fn(i32) + Clone + 'static,
) -> impl IntoElement {
    let fp = trigger_flip.clone();
    let fn_ = trigger_flip;
    when(store::reader_hud_visible, move || {
        let fp = fp.clone();
        let fn_ = fn_.clone();
        view()
            .absolute()
            .bottom(px(14.0))
            .left_0()
            .right_0()
            .items_center()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(move || rcolor("reader-overlay"))
                    .border_1()
                    .border_color(move || rcolor("reader-overlay-border"))
                    .child(hud_btn(icons::CHEVRON_LEFT, "ReaderPrev", || false, move || fp(-1)))
                    .child(
                        text(move || {
                            if store::settings().novel_page_mode == NovelPageMode::Scroll {
                                let chs = store::reader_chapters();
                                format!("{} / {}", store::reader_chapter_index() + 1, chs.len().max(1))
                            } else {
                                let total = pages.with(Vec::len);
                                if total == 0 {
                                    return "0 / 0".to_owned();
                                }
                                let cur = page_idx.get();
                                if columns.get() == NovelColumns::Double && cur + 1 < total {
                                    format!("{}-{} / {total}", cur + 1, cur + 2)
                                } else {
                                    format!("{} / {total}", cur + 1)
                                }
                            }
                        })
                        .px_2()
                        .text_xs()
                        .tabular_nums()
                        .text_color(move || rcolor("reader-overlay-foreground")),
                    )
                    .child(hud_btn(icons::CHEVRON_RIGHT, "ReaderNext", || false, move || fn_(1))),
            )
    })
}

fn lightbox_overlay(lightbox_src: Signal<Option<String>>) -> impl IntoElement {
    when(
        move || lightbox_src.get().is_some(),
        move || {
            view()
                .absolute()
                .inset_0()
                .bg(move || rdark(color("scrim")))
                .items_center()
                .justify_center()
                .p_6()
                .gap_3()
                .on_press(move || lightbox_src.set(None))
                .child(dynamic(move || {
                    if let Some(src) = lightbox_src.get() {
                        if let Some(img) = store::image_src_for(&src) {
                            return image(img)
                                .max_w(relative(0.92))
                                .max_h(relative(0.86))
                                .object_fit(ResizeMode::Contain)
                                .into_element();
                        }
                    }
                    view().into_element()
                }))
                .child(
                    text(move || tr("NovelTapToClose"))
                        .text_xs()
                        .text_color(move || rcolor("reader-overlay-muted")),
                )
        },
    )
}
