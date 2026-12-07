//! Mango-compatible local downloader for Manga chapters and Light Novel volumes.
//!
//! Layout on disk:
//! - Manga: `<download_dir>/<work_title>/<chapter_name>/001.jpg`, `002.webp`, ... (+ `<work_title>/cover.<ext>`)
//! - Novel: `<download_dir>/<work_title>/<volume_name>.txt` + `<volume_name>_assets/001.<ext>`
//!   plus a hidden `.matcha_blocks_<volume_name>.json` for rich offline rendering in Matcha.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use mochi::image_cache::mime_from_bytes;

use crate::db::models::{AppSettings, ContentType, DownloadTask};
use crate::novel::NovelBlock;
use crate::source;

pub fn default_download_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Matcha")
}

pub fn resolve_download_dir(settings: &AppSettings) -> PathBuf {
    let custom = settings.download_dir.trim();
    if custom.is_empty() {
        default_download_dir()
    } else {
        PathBuf::from(custom)
    }
}

pub fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "untitled".to_owned()
    } else {
        trimmed.chars().take(96).collect()
    }
}

fn ext_from_bytes(bytes: &[u8]) -> &'static str {
    match mime_from_bytes(bytes) {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "jpg",
    }
}

pub fn ensure_work_cover(settings: &AppSettings, work_dir: &Path, cover_url: &str) {
    if cover_url.trim().is_empty() {
        return;
    }
    let has_cover = ["jpg", "png", "webp", "gif"]
        .iter()
        .any(|ext| work_dir.join(format!("cover.{ext}")).exists());
    if has_cover {
        return;
    }
    if let Ok(bytes) = source::fetch_bytes(settings, cover_url) {
        let ext = ext_from_bytes(&bytes);
        let _ = std::fs::write(work_dir.join(format!("cover.{ext}")), &bytes);
    }
}

pub fn prepare_manga_chapter_dir(
    settings: &AppSettings,
    work_title: &str,
    work_cover: &str,
    chapter_name: &str,
) -> Result<PathBuf, String> {
    let root = resolve_download_dir(settings);
    let work_dir = root.join(sanitize_name(work_title));
    let chapter_dir = work_dir.join(sanitize_name(chapter_name));
    std::fs::create_dir_all(&chapter_dir)
        .map_err(|e| format!("Failed to create chapter dir: {e}"))?;
    ensure_work_cover(settings, &work_dir, work_cover);
    Ok(chapter_dir)
}

pub fn download_single_manga_page(
    settings: &AppSettings,
    chapter_dir: &Path,
    page_num: usize,
    url: &str,
) -> Result<String, String> {
    let bytes = source::fetch_bytes(settings, url)?;
    let ext = ext_from_bytes(&bytes);
    let file_path = chapter_dir.join(format!("{page_num:03}.{ext}"));
    std::fs::write(&file_path, &bytes)
        .map_err(|e| format!("Failed to write page {page_num}: {e}"))?;
    Ok(file_path.to_string_lossy().into_owned())
}

pub fn prepare_novel_work_dir(
    settings: &AppSettings,
    work_title: &str,
    work_cover: &str,
) -> Result<PathBuf, String> {
    let root = resolve_download_dir(settings);
    let work_dir = root.join(sanitize_name(work_title));
    std::fs::create_dir_all(&work_dir).map_err(|e| format!("Failed to create work dir: {e}"))?;
    ensure_work_cover(settings, &work_dir, work_cover);
    Ok(work_dir)
}

pub fn download_novel_illustration(
    settings: &AppSettings,
    work_dir: &Path,
    volume_name: &str,
    illus_num: usize,
    url: &str,
) -> Result<String, String> {
    let vol_safe = sanitize_name(volume_name);
    let assets_dir = work_dir.join(format!("{vol_safe}_assets"));
    std::fs::create_dir_all(&assets_dir)
        .map_err(|e| format!("Failed to create assets dir: {e}"))?;
    let bytes = source::fetch_bytes(settings, url)?;
    let ext = ext_from_bytes(&bytes);
    let img_path = assets_dir.join(format!("{illus_num:03}.{ext}"));
    std::fs::write(&img_path, &bytes)
        .map_err(|e| format!("Failed to write illustration {illus_num}: {e}"))?;
    Ok(img_path.to_string_lossy().into_owned())
}

pub fn save_novel_volume_files(
    work_dir: &Path,
    volume_name: &str,
    local_blocks: &[NovelBlock],
) -> Result<(String, String), String> {
    let vol_safe = sanitize_name(volume_name);
    let mut txt_out = String::new();
    for block in local_blocks {
        match block {
            NovelBlock::Heading { text, .. } | NovelBlock::Paragraph { text, .. } => {
                if !txt_out.is_empty() {
                    txt_out.push_str("\n\n");
                }
                txt_out.push_str(text);
            }
            NovelBlock::Illustration { .. } => {}
        }
    }
    let txt_path = work_dir.join(format!("{vol_safe}.txt"));
    std::fs::write(&txt_path, &txt_out).map_err(|e| format!("Failed to write novel txt: {e}"))?;
    let blocks_json_path = work_dir.join(format!(".matcha_blocks_{vol_safe}.json"));
    let blocks_json = serde_json::to_string(local_blocks)
        .map_err(|e| format!("Failed to serialize novel blocks: {e}"))?;
    std::fs::write(&blocks_json_path, blocks_json)
        .map_err(|e| format!("Failed to write novel blocks cache: {e}"))?;
    Ok((
        txt_path.to_string_lossy().into_owned(),
        blocks_json_path.to_string_lossy().into_owned(),
    ))
}

/// Downloads a manga chapter into `<download_dir>/<work_title>/<chapter_name>/001.<ext>`.
pub fn download_manga_chapter(
    settings: &AppSettings,
    work_title: &str,
    work_cover: &str,
    path_word: &str,
    chapter_id: &str,
    chapter_name: &str,
    cancel: &Arc<AtomicBool>,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<(PathBuf, Vec<String>), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".to_owned());
    }
    let root = resolve_download_dir(settings);
    let work_dir = root.join(sanitize_name(work_title));
    let chapter_dir = work_dir.join(sanitize_name(chapter_name));
    std::fs::create_dir_all(&chapter_dir)
        .map_err(|e| format!("Failed to create chapter dir: {e}"))?;

    ensure_work_cover(settings, &work_dir, work_cover);

    let page_urls = source::get_manga_chapter_pages(settings, path_word, chapter_id)?;
    let total = page_urls.len();
    if total == 0 {
        return Err("Chapter contains no images".to_owned());
    }
    on_progress(0, total);

    let mut local_files = Vec::with_capacity(total);
    for (idx, url) in page_urls.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        let bytes = source::fetch_bytes(settings, url)?;
        let ext = ext_from_bytes(&bytes);
        let file_path = chapter_dir.join(format!("{:03}.{ext}", idx + 1));
        std::fs::write(&file_path, &bytes)
            .map_err(|e| format!("Failed to write page {}: {e}", idx + 1))?;
        local_files.push(file_path.to_string_lossy().into_owned());
        on_progress(idx + 1, total);
    }

    Ok((chapter_dir, local_files))
}

/// Downloads a light novel volume into `<download_dir>/<work_title>/<volume_name>.txt`
/// plus local illustrations and a JSON block cache for rich offline reading in Matcha.
pub fn download_novel_volume(
    settings: &AppSettings,
    work_title: &str,
    work_cover: &str,
    path_word: &str,
    volume_id: &str,
    volume_name: &str,
    cancel: &Arc<AtomicBool>,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<(PathBuf, Vec<String>, PathBuf), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".to_owned());
    }
    let root = resolve_download_dir(settings);
    let work_dir = root.join(sanitize_name(work_title));
    std::fs::create_dir_all(&work_dir).map_err(|e| format!("Failed to create work dir: {e}"))?;

    ensure_work_cover(settings, &work_dir, work_cover);

    let blocks = source::get_novel_volume_content(settings, path_word, volume_id)?;
    let illus_count = blocks
        .iter()
        .filter(|b| matches!(b, NovelBlock::Illustration { .. }))
        .count();
    let total = illus_count + 1;
    on_progress(0, total);

    let vol_safe = sanitize_name(volume_name);
    let assets_dir = work_dir.join(format!("{vol_safe}_assets"));
    let mut txt_out = String::new();
    let mut local_blocks = Vec::with_capacity(blocks.len());
    let mut illus_idx = 0usize;

    for block in blocks {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        match block {
            NovelBlock::Heading { text, char_offset } => {
                if !txt_out.is_empty() {
                    txt_out.push_str("\n\n");
                }
                txt_out.push_str(&text);
                local_blocks.push(NovelBlock::Heading { text, char_offset });
            }
            NovelBlock::Paragraph { text, char_offset } => {
                if !txt_out.is_empty() {
                    txt_out.push_str("\n\n");
                }
                txt_out.push_str(&text);
                local_blocks.push(NovelBlock::Paragraph { text, char_offset });
            }
            NovelBlock::Illustration { src, char_offset } => {
                illus_idx += 1;
                let mut saved_src = src.clone();
                if let Ok(bytes) = source::fetch_bytes(settings, &src) {
                    if std::fs::create_dir_all(&assets_dir).is_ok() {
                        let ext = ext_from_bytes(&bytes);
                        let img_path = assets_dir.join(format!("{illus_idx:03}.{ext}"));
                        if std::fs::write(&img_path, &bytes).is_ok() {
                            saved_src = img_path.to_string_lossy().into_owned();
                        }
                    }
                }
                local_blocks.push(NovelBlock::Illustration {
                    src: saved_src,
                    char_offset,
                });
                on_progress(illus_idx, total);
            }
        }
    }

    let txt_path = work_dir.join(format!("{vol_safe}.txt"));
    std::fs::write(&txt_path, &txt_out)
        .map_err(|e| format!("Failed to write novel txt: {e}"))?;

    let blocks_json_path = work_dir.join(format!(".matcha_blocks_{vol_safe}.json"));
    let blocks_json = serde_json::to_string(&local_blocks)
        .map_err(|e| format!("Failed to serialize novel blocks: {e}"))?;
    std::fs::write(&blocks_json_path, blocks_json)
        .map_err(|e| format!("Failed to write novel blocks cache: {e}"))?;

    on_progress(total, total);
    Ok((
        work_dir,
        vec![txt_path.to_string_lossy().into_owned()],
        blocks_json_path,
    ))
}

/// Removes downloaded files on disk for a given task (best-effort).
pub fn delete_task_files(task: &DownloadTask) {
    match task.content_type {
        ContentType::Manga => {
            if !task.local_dir.is_empty() {
                let dir = Path::new(&task.local_dir);
                if dir.exists() {
                    let _ = std::fs::remove_dir_all(dir);
                }
            }
        }
        ContentType::Novel => {
            for f in &task.local_files {
                let p = Path::new(f);
                if p.exists() {
                    let _ = std::fs::remove_file(p);
                }
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if let Some(parent) = p.parent() {
                        let assets = parent.join(format!("{stem}_assets"));
                        if assets.exists() {
                            let _ = std::fs::remove_dir_all(assets);
                        }
                    }
                }
            }
            if let Some(ref blocks_path) = task.novel_blocks_path {
                let p = Path::new(blocks_path);
                if p.exists() {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_illegal_path_chars() {
        assert_eq!(sanitize_name("第1话: 测试/标题?*"), "第1话_ 测试_标题__");
        assert_eq!(sanitize_name("   ...   "), "untitled");
    }
}
