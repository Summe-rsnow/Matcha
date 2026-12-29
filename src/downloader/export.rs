//! Local Mango-compatible export and safe download-root-bounded deletion.

use std::path::{Path, PathBuf};

use bento::sanitize_filename_segment;

use crate::db::models::{AppSettings, ContentType, DownloadStatus, DownloadTask};

use super::resolve_download_dir;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportSummary {
    pub exported_chapters: usize,
    pub exported_files: usize,
    pub dest_dir: PathBuf,
}

fn copy_work_cover_if_present(src_work_dir: &Path, dest_work_dir: &Path) -> usize {
    for ext in ["jpg", "png", "webp", "gif"] {
        let src = src_work_dir.join(format!("cover.{ext}"));
        if src.is_file() {
            let dest = dest_work_dir.join(format!("cover.{ext}"));
            if !dest.exists() && std::fs::copy(&src, &dest).is_ok() {
                return 1;
            }
            return 0;
        }
    }
    0
}

fn copy_dir_files(src_dir: &Path, dest_dir: &Path) -> Result<usize, String> {
    if !src_dir.is_dir() {
        return Ok(0);
    }
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create export dir {}: {e}", dest_dir.display()))?;
    let mut copied = 0usize;
    let entries = std::fs::read_dir(src_dir)
        .map_err(|e| format!("Failed to read dir {}: {e}", src_dir.display()))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname = entry.file_name();
        let name_str = fname.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let dest = dest_dir.join(&fname);
        std::fs::copy(&p, &dest).map_err(|e| format!("Failed to copy {}: {e}", p.display()))?;
        copied += 1;
    }
    Ok(copied)
}

/// Exports completed offline download tasks into `dest_root` using Mango-compatible layout:
/// - Manga: `<dest_root>/<work_title>/<chapter_name>/001.<ext>, ...` (+ `<work_title>/cover.<ext>`)
/// - Novel: `<dest_root>/<work_title>/<volume_name>.txt` + `<volume_name>_assets/` (+ cover,
///   skipping internal hidden `.matcha_blocks_*.json` files).
pub fn export_tasks_to_dir(
    tasks: &[DownloadTask],
    dest_root: &Path,
) -> Result<ExportSummary, String> {
    let loc = bento::bento_locale_untracked();
    std::fs::create_dir_all(dest_root).map_err(|e| {
        crate::i18n::tf(
            loc,
            "ErrExportCreateDir",
            &[
                ("path", &dest_root.display().to_string()),
                ("err", &e.to_string()),
            ],
        )
    })?;

    let mut exported_chapters = 0usize;
    let mut exported_files = 0usize;

    for task in tasks {
        if task.status != DownloadStatus::Completed {
            continue;
        }
        let work_dest = dest_root.join(sanitize_filename_segment(&task.work_title));
        std::fs::create_dir_all(&work_dest).map_err(|e| {
            crate::i18n::tf(
                loc,
                "ErrExportCreateWorkDir",
                &[
                    ("path", &work_dest.display().to_string()),
                    ("err", &e.to_string()),
                ],
            )
        })?;

        match task.content_type {
            ContentType::Manga => {
                if !task.local_dir.is_empty()
                    && let Some(src_work_dir) = Path::new(&task.local_dir).parent()
                {
                    exported_files += copy_work_cover_if_present(src_work_dir, &work_dest);
                }
                let chapter_dest = work_dest.join(sanitize_filename_segment(&task.chapter_name));
                std::fs::create_dir_all(&chapter_dest).map_err(|e| {
                    crate::i18n::tf(
                        loc,
                        "ErrExportCreateChapterDir",
                        &[
                            ("path", &chapter_dest.display().to_string()),
                            ("err", &e.to_string()),
                        ],
                    )
                })?;

                let mut ch_files = 0usize;
                for src_str in &task.local_files {
                    let src = Path::new(src_str);
                    if src.is_file()
                        && let Some(fname) = src.file_name()
                    {
                        let dest = chapter_dest.join(fname);
                        std::fs::copy(src, &dest).map_err(|e| {
                            crate::i18n::tf(
                                loc,
                                "ErrExportCopyFile",
                                &[
                                    ("path", &src.display().to_string()),
                                    ("err", &e.to_string()),
                                ],
                            )
                        })?;
                        ch_files += 1;
                    }
                }
                if ch_files == 0 && !task.local_dir.is_empty() {
                    ch_files += copy_dir_files(Path::new(&task.local_dir), &chapter_dest)?;
                }
                if ch_files > 0 {
                    exported_chapters += 1;
                    exported_files += ch_files;
                }
            }
            ContentType::Novel => {
                if !task.local_dir.is_empty() {
                    exported_files +=
                        copy_work_cover_if_present(Path::new(&task.local_dir), &work_dest);
                }
                let mut vol_files = 0usize;
                for src_str in &task.local_files {
                    let src = Path::new(src_str);
                    if !src.is_file() {
                        continue;
                    }
                    let Some(fname) = src.file_name() else {
                        continue;
                    };
                    let name_str = fname.to_string_lossy();
                    if name_str.starts_with(".matcha_blocks_") {
                        continue;
                    }
                    let dest = work_dest.join(fname);
                    std::fs::copy(src, &dest).map_err(|e| {
                        crate::i18n::tf(
                            loc,
                            "ErrExportCopyNovelFile",
                            &[
                                ("path", &src.display().to_string()),
                                ("err", &e.to_string()),
                            ],
                        )
                    })?;
                    vol_files += 1;

                    if let Some(stem) = src.file_stem().and_then(|s| s.to_str())
                        && let Some(parent) = src.parent()
                    {
                        let assets_src = parent.join(format!("{stem}_assets"));
                        if assets_src.is_dir() {
                            let assets_dest = work_dest.join(format!("{stem}_assets"));
                            vol_files += copy_dir_files(&assets_src, &assets_dest)?;
                        }
                    }
                }
                if vol_files > 0 {
                    exported_chapters += 1;
                    exported_files += vol_files;
                }
            }
        }
    }

    if exported_chapters == 0 {
        return Err(crate::i18n::t(loc, "ErrExportNoSourceFiles").to_owned());
    }

    Ok(ExportSummary {
        exported_chapters,
        exported_files,
        dest_dir: dest_root.to_path_buf(),
    })
}

fn is_strictly_inside(root: &Path, candidate: &Path) -> Option<PathBuf> {
    let canon_root = std::fs::canonicalize(root).ok()?;
    let canon_target = std::fs::canonicalize(candidate).ok()?;
    if canon_target != canon_root && canon_target.starts_with(&canon_root) {
        Some(canon_target)
    } else {
        None
    }
}

/// Removes downloaded files on disk for a given task (best-effort), strictly refusing
/// to delete anything outside `resolve_download_dir(settings)`.
pub fn delete_task_files(settings: &AppSettings, task: &DownloadTask) {
    let root = resolve_download_dir(settings);
    if !root.exists() {
        return;
    }
    match task.content_type {
        ContentType::Manga => {
            if !task.local_dir.is_empty()
                && let Some(safe_dir) = is_strictly_inside(&root, Path::new(&task.local_dir))
                && safe_dir.is_dir()
            {
                let _ = std::fs::remove_dir_all(safe_dir);
            }
        }
        ContentType::Novel => {
            for f in &task.local_files {
                let p = Path::new(f);
                if let Some(safe_file) = is_strictly_inside(&root, p)
                    && safe_file.is_file()
                {
                    let _ = std::fs::remove_file(safe_file);
                }
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                    && let Some(parent) = p.parent()
                {
                    let assets = parent.join(format!("{stem}_assets"));
                    if let Some(safe_assets) = is_strictly_inside(&root, &assets)
                        && safe_assets.is_dir()
                    {
                        let _ = std::fs::remove_dir_all(safe_assets);
                    }
                }
            }
            if let Some(ref blocks_path) = task.novel_blocks_path
                && let Some(safe_blocks) = is_strictly_inside(&root, Path::new(blocks_path))
                && safe_blocks.is_file()
            {
                let _ = std::fs::remove_file(safe_blocks);
            }
        }
    }
}
