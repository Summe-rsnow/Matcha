//! Immersive dark online manga reader (Scroll strip & PageFlip Single/Double/RTL,
//! Fit modes, zoom, N+3 preloading, Chapter Picker, Quick Settings, and keyboard shortcuts).

use bento::shell::{is_window_fullscreen, set_window_fullscreen, toggle_window_fullscreen};
use bento::ui::{color, focus_ring, icons, radius, styled_popover, MOTION_FAST_MS};
use nsh_base::{button, switch, theme, PopoverEvent};
use nsh_core::desktop::WindowControl;
use nsh_core::element::desktop::WindowRef;
use nsh_core::element::{ImageSrc, StyleRefinement};
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use crate::db::models::{FitMode, PageLayout, ReadingMode};
use crate::i18n;
use crate::store::{self, Route};

fn tr(key: &'static str) -> SharedString {
    SharedString::from(i18n::t(store::locale(), key))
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

fn preload_around(pages: &[String], idx: usize) {
    for url in pages.iter().skip(idx).take(4) {
        store::request_image(url);
    }
}

pub fn manga_reader_screen(win: WindowRef) -> impl IntoElement {
    let viewport = signal((960.0_f32, 680.0_f32));

    let step_page = move |delta: i32| {
        let pages = store::manga_pages();
        if pages.is_empty() {
            return;
        }
        let s = store::settings();
        let dir = if s.rtl && s.reading_mode == ReadingMode::PageFlip {
            -delta
        } else {
            delta
        };
        let step = if s.layout == PageLayout::Double { 2 } else { 1 };
        let cur = store::manga_page_index();
        if dir > 0 {
            if cur + step >= pages.len() {
                store::manga_next_chapter();
            } else {
                let next = cur + step;
                store::set_manga_page_index(next);
                preload_around(&pages, next);
            }
        } else if cur == 0 {
            store::manga_prev_chapter();
        } else {
            let prev = cur.saturating_sub(step);
            store::set_manga_page_index(prev);
            preload_around(&pages, prev);
        }
    };

    let in_manga = computed(|| matches!(store::route(), Route::MangaReader { .. }));
    let win_keys = win.clone();
    effect(move || {
        if !in_manga.get() {
            return;
        }
        let win_esc = win_keys.clone();
        on_key_with(
            "escape",
            KeyOptions { when: When::Always, ..Default::default() },
            move |_| {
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
        on_key_with("arrowleft", KeyOptions { when: When::Auto, ..Default::default() }, move |_| {
            step_page(-1);
        });
        on_key_with("arrowright", KeyOptions { when: When::Auto, ..Default::default() }, move |_| {
            step_page(1);
        });
        on_key_with("space", KeyOptions { when: When::Auto, ..Default::default() }, move |_| {
            step_page(1);
        });
        on_key_with("=", KeyOptions { when: When::Auto, ..Default::default() }, |_| {
            store::set_manga_zoom(store::manga_zoom() + 0.2);
        });
        on_key_with("-", KeyOptions { when: When::Auto, ..Default::default() }, |_| {
            store::set_manga_zoom(store::manga_zoom() - 0.2);
        });
        on_key_with("0", KeyOptions { when: When::Auto, ..Default::default() }, |_| {
            store::set_manga_zoom(1.0);
        });
    });

    view()
        .flex_1()
        .h_full()
        .relative()
        .bg(move || rcolor("reader-canvas"))
        .on_layout(move |b: &Bounds<Points>| {
            if b.size.width.0 > 100.0 && b.size.height.0 > 100.0 {
                viewport.set((b.size.width.0, b.size.height.0));
            }
        })
        .child(
            when(store::reader_loading, || {
                view().flex_1().items_center().justify_center().child(
                    text(move || tr("Loading"))
                        .text_sm()
                        .text_color(move || rcolor("reader-overlay-muted")),
                )
            })
            .otherwise(move || {
                when(
                    move || store::reader_error().is_some(),
                    || {
                        view().flex_1().items_center().justify_center().p_6().child(
                            text(move || store::reader_error().unwrap_or_default())
                                .text_sm()
                                .text_color(move || rdark(theme().destructive)),
                        )
                    },
                )
                .otherwise(move || {
                    when(
                        || store::settings().reading_mode == ReadingMode::Scroll,
                        move || manga_scroll_canvas(viewport),
                    )
                    .otherwise(move || manga_pageflip_canvas(viewport, step_page))
                })
            }),
        )
        .child(manga_top_hud(win))
        .child(manga_bottom_hud(step_page))
}

fn render_remote_page(url: String, width: f32, height: Option<f32>) -> impl IntoElement {
    store::request_image(&url);
    let u = url;
    view()
        .w(px(width))
        .when(height.is_some(), |v| v.h(px(height.unwrap_or(600.0))))
        .items_center()
        .justify_center()
        .child(dynamic(move || {
            if let Some(src) = store::image_src_for(&u) {
                let mut img = image(src).w(px(width)).object_fit(ResizeMode::Contain);
                if let Some(h) = height {
                    img = img.h(px(h));
                }
                img.into_element()
            } else {
                view()
                    .w(px(width.min(540.0)))
                    .h(px(360.0))
                    .items_center()
                    .justify_center()
                    .child(
                        svg(ImageSrc::svg_markup(icons::IMAGE))
                            .size(px(28.0))
                            .text_color(move || rcolor("reader-overlay-muted")),
                    )
                    .into_element()
            }
        }))
}

fn manga_scroll_canvas(viewport: Signal<(f32, f32)>) -> impl IntoElement {
    scroll().flex_1().h_full().child(
        view()
            .w_full()
            .items_center()
            .pt(px(54.0))
            .pb(px(64.0))
            .gap_1()
            .on_press(store::toggle_reader_hud)
            .child(dynamic(move || {
                let pages = store::manga_pages();
                let (vw, _) = viewport.get();
                let zoom = store::manga_zoom();
                let target_w = ((vw - 32.0).clamp(320.0, 960.0) * zoom).min(vw * 2.5);
                let mut col = view().w_full().items_center().gap_1();
                for url in pages {
                    col = col.child(render_remote_page(url, target_w, None));
                }
                col
            })),
    )
}

fn manga_pageflip_canvas(
    viewport: Signal<(f32, f32)>,
    step_page: impl Fn(i32) + Copy + 'static,
) -> impl IntoElement {
    view()
        .flex_1()
        .h_full()
        .relative()
        .items_center()
        .justify_center()
        .child(dynamic(move || {
            let pages = store::manga_pages();
            let idx = store::manga_page_index();
            let s = store::settings();
            let (vw, vh) = viewport.get();
            let zoom = store::manga_zoom();
            let avail_h = (vh - 108.0).max(240.0) * zoom;
            let avail_w = (vw - 48.0).max(320.0) * zoom;

            let Some(first) = pages.get(idx).cloned() else {
                return view().into_element();
            };
            preload_around(&pages, idx);

            if s.layout == PageLayout::Double {
                let second = pages.get(idx + 1).cloned();
                let half_w = (avail_w * 0.5 - 6.0).max(200.0);
                let (left_url, right_url) = if s.rtl {
                    (second, Some(first))
                } else {
                    (Some(first), second)
                };
                let mut row = view().flex_row().items_center().justify_center().gap_2();
                if let Some(l) = left_url {
                    row = row.child(render_remote_page(l, half_w, Some(avail_h)));
                }
                if let Some(r) = right_url {
                    row = row.child(render_remote_page(r, half_w, Some(avail_h)));
                }
                row.into_element()
            } else {
                let h_opt = match s.fit_mode {
                    FitMode::Width => None,
                    _ => Some(avail_h),
                };
                render_remote_page(first, avail_w, h_opt).into_element()
            }
        }))
        .child(
            view()
                .absolute()
                .top(px(52.0))
                .bottom(px(52.0))
                .left_0()
                .right_0()
                .flex_row()
                .child(view().w(relative(0.24)).h_full().on_press(move || step_page(-1)))
                .child(view().flex_1().h_full().on_press(store::toggle_reader_hud))
                .child(view().w(relative(0.24)).h_full().on_press(move || step_page(1))),
        )
}

fn manga_top_hud(win: WindowRef) -> impl IntoElement {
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
                    .child(manga_chapter_picker()),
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
                        store::manga_prev_chapter,
                    ))
                    .child(hud_btn(
                        icons::CHEVRONS_RIGHT,
                        "ReaderNextChapter",
                        || {
                            let total = store::reader_chapters().len();
                            total == 0 || store::reader_chapter_index() + 1 >= total
                        },
                        store::manga_next_chapter,
                    ))
                    .child(manga_settings_popover())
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

fn manga_chapter_picker() -> impl IntoElement {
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
                let cid = ch.id.clone();
                col = col.child(
                    button()
                        .on_press(move || store::switch_manga_chapter(cid.clone()))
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

fn manga_settings_popover() -> impl IntoElement {
    let trigger = hud_btn(icons::SETTINGS, "ReaderSettings", || false, || {
        store::set_reader_qs_open(!store::reader_qs_open());
    });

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
            s.w(px(300.0))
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
                            || store::settings().reading_mode == ReadingMode::Scroll,
                            "ReaderScroll",
                            || store::set_reading_mode(ReadingMode::Scroll),
                        ))
                        .child(seg_item(
                            || store::settings().reading_mode == ReadingMode::PageFlip,
                            "ReaderPageFlip",
                            || store::set_reading_mode(ReadingMode::PageFlip),
                        )),
                )
                .child(
                    seg_group()
                        .child(seg_item(
                            || store::settings().layout == PageLayout::Single,
                            "ReaderSingle",
                            || store::set_page_layout(PageLayout::Single),
                        ))
                        .child(seg_item(
                            || store::settings().layout == PageLayout::Double,
                            "ReaderDouble",
                            || store::set_page_layout(PageLayout::Double),
                        )),
                )
                .child(
                    seg_group()
                        .child(seg_item(
                            || store::settings().fit_mode == FitMode::Width,
                            "ReaderFitWidth",
                            || store::set_fit_mode(FitMode::Width),
                        ))
                        .child(seg_item(
                            || store::settings().fit_mode == FitMode::Height,
                            "ReaderFitHeight",
                            || store::set_fit_mode(FitMode::Height),
                        ))
                        .child(seg_item(
                            || store::settings().fit_mode == FitMode::Best,
                            "ReaderFitBest",
                            || store::set_fit_mode(FitMode::Best),
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(move || tr("ReaderRtl"))
                                .text_xs()
                                .text_color(move || rcolor("reader-overlay-foreground")),
                        )
                        .child(
                            switch()
                                .checked(|| store::settings().rtl)
                                .accessibility_label(move || tr("ReaderRtl"))
                                .on_change(|v: &bool| store::set_rtl(*v))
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

fn manga_bottom_hud(step_page: impl Fn(i32) + Copy + 'static) -> impl IntoElement {
    when(store::reader_hud_visible, move || {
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
                    .child(hud_btn(icons::CHEVRON_LEFT, "ReaderPrev", || false, move || step_page(-1)))
                    .child(
                        text(|| {
                            let total = store::manga_pages().len();
                            if total == 0 {
                                "0 / 0".to_owned()
                            } else {
                                format!("{} / {total}", store::manga_page_index() + 1)
                            }
                        })
                        .px_2()
                        .text_xs()
                        .tabular_nums()
                        .text_color(move || rcolor("reader-overlay-foreground")),
                    )
                    .child(hud_btn(icons::CHEVRON_RIGHT, "ReaderNext", || false, move || step_page(1))),
            )
    })
}
