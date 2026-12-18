//! Download task grouping, filter matching, and offline byte accounting.

use std::collections::BTreeMap;

use crate::db::models::{ContentType, DownloadStatus, DownloadTask};
use crate::store::{self, DownloadFilter};

#[derive(Clone, PartialEq)]
pub(super) struct WorkDownloadGroup {
    pub(super) key: String,
    pub(super) content_type: ContentType,
    pub(super) path_word: String,
    pub(super) work_title: String,
    pub(super) work_cover: String,
    pub(super) tasks: Vec<DownloadTask>,
    pub(super) completed: usize,
    pub(super) active: usize,
    pub(super) failed: usize,
    pub(super) total_bytes: u64,
    pub(super) overall_pct: f32,
}

pub(super) fn work_group_key(ct: ContentType, pw: &str) -> String {
    format!("{}:{pw}", ct.key_prefix())
}

pub(super) fn task_bytes(t: &DownloadTask) -> u64 {
    if t.status != DownloadStatus::Completed {
        return 0;
    }
    t.total_bytes
}

pub(super) fn compute_offline_download_bytes() -> u64 {
    store::downloads().iter().map(task_bytes).sum()
}

pub(super) fn group_downloads(tasks: Vec<DownloadTask>) -> Vec<WorkDownloadGroup> {
    let mut by_work: BTreeMap<(u8, String), Vec<DownloadTask>> = BTreeMap::new();
    for task in tasks {
        let ct_key = match task.content_type {
            ContentType::Manga => 0u8,
            ContentType::Novel => 1u8,
        };
        by_work
            .entry((ct_key, task.path_word.clone()))
            .or_default()
            .push(task);
    }

    let mut groups: Vec<WorkDownloadGroup> = by_work
        .into_values()
        .map(|mut list| {
            list.sort_by(|a, b| {
                a.created_at
                    .cmp(&b.created_at)
                    .then_with(|| a.chapter_name.cmp(&b.chapter_name))
            });
            let first = &list[0];
            let total_n = list.len();
            let mut completed = 0usize;
            let mut active = 0usize;
            let mut failed = 0usize;
            let mut total_bytes = 0u64;
            let mut progress_units = 0.0_f32;

            for t in &list {
                match t.status {
                    DownloadStatus::Completed => {
                        completed += 1;
                        progress_units += 1.0;
                        total_bytes = total_bytes.saturating_add(task_bytes(t));
                    }
                    DownloadStatus::Downloading => {
                        active += 1;
                        if t.total > 0 {
                            progress_units += (t.progress as f32 / t.total as f32).clamp(0.0, 1.0);
                        }
                    }
                    DownloadStatus::Queued => {
                        active += 1;
                    }
                    DownloadStatus::Failed | DownloadStatus::Cancelled => {
                        failed += 1;
                    }
                }
            }

            let overall_pct = if total_n > 0 {
                ((progress_units / total_n as f32) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };

            WorkDownloadGroup {
                key: work_group_key(first.content_type, &first.path_word),
                content_type: first.content_type,
                path_word: first.path_word.clone(),
                work_title: first.work_title.clone(),
                work_cover: first.work_cover.clone(),
                tasks: list,
                completed,
                active,
                failed,
                total_bytes,
                overall_pct,
            }
        })
        .collect();

    groups.sort_by(|a, b| {
        (b.active > 0)
            .cmp(&(a.active > 0))
            .then_with(|| a.work_title.cmp(&b.work_title))
    });
    groups
}

pub(super) fn matches_filter(status: DownloadStatus, f: DownloadFilter) -> bool {
    match f {
        DownloadFilter::All => true,
        DownloadFilter::Active => {
            matches!(status, DownloadStatus::Queued | DownloadStatus::Downloading)
        }
        DownloadFilter::Completed => status == DownloadStatus::Completed,
        DownloadFilter::Failed => {
            matches!(status, DownloadStatus::Failed | DownloadStatus::Cancelled)
        }
    }
}
