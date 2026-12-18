//! Asynchronous work metadata & chapter list fetching and shelf metadata sync.

use std::sync::atomic::Ordering;

use nsh_core::prelude::*;

use crate::db::models::{CachedWorkMeta, ContentType};
use crate::db::operations;
use crate::i18n;
use crate::image_loader;
use crate::source;

use crate::store::settings::locale;
use crate::store::state::*;
use crate::store::*;

fn is_still_viewing_detail(seq: u64, ct: ContentType, path_word: &str) -> bool {
    DETAIL_REQ_SEQ.load(Ordering::SeqCst) == seq
        && matches!(
            global::<RouteState>().get_untracked().0,
            Route::Detail {
                content_type: rct,
                path_word: ref rpw,
            } if rct == ct && rpw == path_word
        )
}

pub(super) fn fetch_detail_async(
    ct: ContentType,
    path_word: String,
    has_cached: bool,
    force_refresh: bool,
) {
    let seq = DETAIL_REQ_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let cfg = global::<SettingsState>().get_untracked().0;
    let db_opt = current_db();
    spawn_root(async move {
        // Phase 1: Fetch work detail metadata and commit hero + group bar immediately
        let pw1 = path_word.clone();
        let cfg1 = cfg.clone();
        let detail_res =
            blocking(move || source::get_work_detail_cached(&cfg1, ct, &pw1, force_refresh)).await;

        let still_viewing = is_still_viewing_detail(seq, ct, &path_word);
        let (detail, default_group, detail_stale) = match detail_res {
            Ok(Ok(detail_out)) => {
                let d = detail_out.data;
                let grp = d
                    .groups
                    .first()
                    .map(|g| g.path_word.clone())
                    .unwrap_or_else(|| "default".to_owned());
                (d, grp, detail_out.from_stale_cache)
            }
            Ok(Err(e)) => {
                if still_viewing {
                    let has_any = has_cached || global::<DetailState>().get_untracked().0.is_some();
                    if !has_any {
                        batch(|| {
                            global::<DetailErrorState>().set(DetailErrorState(Some(e)));
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                            global::<DetailChaptersLoadingState>()
                                .set(DetailChaptersLoadingState(false));
                        });
                    } else {
                        batch(|| {
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                            global::<DetailChaptersLoadingState>()
                                .set(DetailChaptersLoadingState(false));
                            if global::<DetailChaptersState>().get_untracked().0.is_empty() {
                                global::<DetailChaptersErrorState>()
                                    .set(DetailChaptersErrorState(Some(e.clone())));
                            }
                        });
                        notices().notify_bad(e);
                    }
                }
                return;
            }
            Err(e) => {
                let msg = e.to_string();
                if still_viewing {
                    let has_any = has_cached || global::<DetailState>().get_untracked().0.is_some();
                    if !has_any {
                        batch(|| {
                            global::<DetailErrorState>().set(DetailErrorState(Some(msg)));
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                            global::<DetailChaptersLoadingState>()
                                .set(DetailChaptersLoadingState(false));
                        });
                    } else {
                        batch(|| {
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                            global::<DetailChaptersLoadingState>()
                                .set(DetailChaptersLoadingState(false));
                            if global::<DetailChaptersState>().get_untracked().0.is_empty() {
                                global::<DetailChaptersErrorState>()
                                    .set(DetailChaptersErrorState(Some(msg.clone())));
                            }
                        });
                        notices().notify_bad(msg);
                    }
                }
                return;
            }
        };

        if still_viewing {
            if detail_stale {
                notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
            }
            request_image(&detail.cover);
            batch(|| {
                global::<DetailState>().set(DetailState(Some(detail.clone())));
                global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(false));
                global::<DetailGroupState>().set(DetailGroupState(default_group.clone()));
                global::<DetailErrorState>().set(DetailErrorState(None));
                global::<DetailLoadingState>().set(DetailLoadingState(false));
                if !has_cached || force_refresh {
                    global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(true));
                    global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
                }
            });
        }

        // Phase 2: Fetch chapters independently so hero is already interactive
        let pw2 = path_word.clone();
        let grp2 = default_group.clone();
        let cfg2 = cfg;
        let ch_res =
            blocking(move || source::get_chapters_cached(&cfg2, ct, &pw2, &grp2, force_refresh))
                .await;

        let still_viewing_ch = is_still_viewing_detail(seq, ct, &path_word);
        match ch_res {
            Ok(Ok(ch_out)) => {
                if ch_out.from_stale_cache && !detail_stale && still_viewing_ch {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                let chs = ch_out.data;
                // Keep bookshelf metadata & cover cache fresh if this work is shelved
                if is_in_bookshelf(ct, &path_word)
                    && let Some(db_arc) = db_opt
                {
                    let meta = CachedWorkMeta {
                        detail: detail.clone(),
                        default_group: default_group.clone(),
                        chapters: chs.clone(),
                        cached_at: chrono::Utc::now().to_rfc3339(),
                    };
                    let g = db_arc.lock();
                    let _ = operations::upsert_shelf_meta(&g, &meta);
                    if let Ok(mut shelf) = operations::get_bookshelf(&g)
                        && let Some(s) = shelf
                            .iter_mut()
                            .find(|x| x.content_type == ct && x.path_word == path_word)
                    {
                        let cover_changed = !detail.cover.is_empty() && detail.cover != s.cover;
                        if cover_changed && !s.cover.is_empty() {
                            image_loader::remove_cached_cover(&s.cover);
                        }
                        s.title = detail.title.clone();
                        s.cover = detail.cover.clone();
                        s.authors = detail.authors.iter().map(|a| a.name.clone()).collect();
                        s.status_display = detail.status_display.clone();
                        if detail.last_chapter_id.is_some() {
                            s.last_known_chapter_id = detail.last_chapter_id.clone();
                            s.last_known_chapter_name = detail.last_chapter_name.clone();
                        }
                        let _ = operations::upsert_bookshelf(&g, s);
                        pin_cover_image(detail.cover.clone(), cover_changed);
                    }
                    drop(g);
                    reload_shelf_and_history();
                }
                if still_viewing_ch {
                    batch(|| {
                        global::<DetailChaptersState>().set(DetailChaptersState(chs));
                        global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
                        global::<DetailChaptersLoadingState>()
                            .set(DetailChaptersLoadingState(false));
                    });
                }
            }
            Ok(Err(e)) => {
                if still_viewing_ch {
                    batch(|| {
                        global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(Some(e)));
                        global::<DetailChaptersLoadingState>()
                            .set(DetailChaptersLoadingState(false));
                    });
                }
            }
            Err(e) => {
                if still_viewing_ch {
                    batch(|| {
                        global::<DetailChaptersErrorState>()
                            .set(DetailChaptersErrorState(Some(e.to_string())));
                        global::<DetailChaptersLoadingState>()
                            .set(DetailChaptersLoadingState(false));
                    });
                }
            }
        }
    });
}

pub(super) fn fetch_detail_chapters_only(
    ct: ContentType,
    pw: String,
    group: String,
    force_refresh: bool,
) {
    let seq = DETAIL_GROUP_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    batch(|| {
        global::<DetailGroupState>().set(DetailGroupState(group.clone()));
        global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(true));
        global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
    });
    let cfg = global::<SettingsState>().get_untracked().0;
    let pw_chk = pw.clone();
    spawn_root(async move {
        let res =
            blocking(move || source::get_chapters_cached(&cfg, ct, &pw, &group, force_refresh))
                .await;
        if DETAIL_GROUP_SEQ.load(Ordering::SeqCst) != seq {
            return;
        }
        let still_same_work = global::<DetailState>()
            .get_untracked()
            .0
            .is_some_and(|d| d.content_type == ct && d.path_word == pw_chk);
        if !still_same_work {
            return;
        }
        match res {
            Ok(Ok(outcome)) => {
                if outcome.from_stale_cache {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                batch(|| {
                    global::<DetailChaptersState>().set(DetailChaptersState(outcome.data));
                    global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
                    global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
                });
            }
            Ok(Err(e)) => batch(|| {
                global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(Some(e)));
                global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
            }),
            Err(e) => batch(|| {
                global::<DetailChaptersErrorState>()
                    .set(DetailChaptersErrorState(Some(e.to_string())));
                global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
            }),
        }
    });
}
