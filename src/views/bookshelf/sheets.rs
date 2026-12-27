//! Mobile bottom Action Sheet builders for Bookshelf works and Last-Read banner.

use nsh_core::prelude::*;

use crate::db::models::{BookshelfItem, HistoryItem, WorkSummary};
use crate::store;
use crate::ui::{ActionSheetItem, ActionSheetTone, icons, t};

pub(super) fn shelf_preview(item: &BookshelfItem) -> WorkSummary {
    WorkSummary {
        content_type: item.content_type,
        path_word: item.path_word.clone(),
        title: item.title.clone(),
        cover: item.cover.clone(),
        authors: item.authors.clone(),
        status_display: item.status_display.clone(),
        last_chapter_id: item.last_known_chapter_id.clone(),
        last_chapter_name: item.last_known_chapter_name.clone(),
        ..Default::default()
    }
}

pub(super) fn open_bookshelf_sheet(item: BookshelfItem) {
    let ct = item.content_type;
    let preview = shelf_preview(&item);
    let pw = item.path_word.clone();
    let title = item.title.clone();
    let cover = item.cover.clone();
    let sub = item
        .last_known_chapter_name
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if item.authors.is_empty() {
                None
            } else {
                Some(item.authors.join(" / "))
            }
        })
        .map(SharedString::from);

    store::open_action_sheet(title.clone(), sub, move || {
        let has_hist = store::history_for(ct, &pw).is_some();
        let pw_read = pw.clone();
        let title_read = title.clone();
        let cover_read = cover.clone();
        let preview_detail = preview.clone();
        let pw_remove = pw.clone();
        let title_remove = title.clone();
        vec![
            ActionSheetItem::new(
                if has_hist {
                    t("ContinueReading")
                } else {
                    t("StartReading")
                },
                move || {
                    store::quick_continue_reading(
                        ct,
                        pw_read.clone(),
                        title_read.clone(),
                        cover_read.clone(),
                    );
                },
            )
            .with_icon(icons::PLAY)
            .with_tone(ActionSheetTone::Primary),
            ActionSheetItem::new(t("ContextOpenDetail"), move || {
                store::open_detail_with_preview(preview_detail.clone());
            })
            .with_icon(icons::BOOK_OPEN),
            ActionSheetItem::new(t("BookshelfRemove"), move || {
                let title_s = title_remove.clone();
                let pw_s = pw_remove.clone();
                store::open_confirm_dialog(
                    t("BookshelfRemoveConfirmTitle"),
                    crate::ui::tf("BookshelfRemoveConfirmDesc", &[("title", &title_s)]),
                    t("BookshelfRemove"),
                    crate::ui::ButtonKind::Destructive,
                    true,
                    move || store::remove_from_bookshelf(ct, pw_s.clone()),
                );
            })
            .with_icon(icons::TRASH)
            .with_tone(ActionSheetTone::Destructive),
        ]
    });
}

pub(super) fn open_last_read_sheet(item: HistoryItem) {
    let ct = item.content_type;
    let pw = item.path_word.clone();
    let title = item.title.clone();
    let cover = item.cover.clone();
    let sub = if item.chapter_name.is_empty() {
        None
    } else {
        Some(SharedString::from(item.chapter_name.clone()))
    };
    store::open_action_sheet(title.clone(), sub, move || {
        let pw_r = pw.clone();
        let t_r = title.clone();
        let c_r = cover.clone();
        let pw_d = pw.clone();
        vec![
            ActionSheetItem::new(t("ContinueReading"), move || {
                store::quick_continue_reading(ct, pw_r.clone(), t_r.clone(), c_r.clone());
            })
            .with_icon(icons::PLAY)
            .with_tone(ActionSheetTone::Primary),
            ActionSheetItem::new(t("ContextOpenDetail"), move || {
                store::open_detail(ct, pw_d.clone());
            })
            .with_icon(icons::BOOK_OPEN),
        ]
    });
}
