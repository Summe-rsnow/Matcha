//! Novel domain types, deterministic paginator, and Traditional-to-Simplified converter.

pub mod converter;

use serde::{Deserialize, Serialize};

/// Novel reading & page-flip transition mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NovelPageMode {
    #[default]
    Slide,
    Cover,
    Fade,
    Scroll,
}

/// Eye-care color preset for the novel reader (backed by semantic tokens in `theme.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NovelThemePreset {
    Paper,
    #[default]
    Sepia,
    Green,
    Slate,
    Oled,
}

impl NovelThemePreset {
    pub const ALL: [Self; 5] = [
        Self::Paper,
        Self::Sepia,
        Self::Green,
        Self::Slate,
        Self::Oled,
    ];

    pub fn bg_token(self) -> &'static str {
        match self {
            Self::Paper => "novel-paper-bg",
            Self::Sepia => "novel-sepia-bg",
            Self::Green => "novel-green-bg",
            Self::Slate => "novel-slate-bg",
            Self::Oled => "novel-oled-bg",
        }
    }

    pub fn fg_token(self) -> &'static str {
        match self {
            Self::Paper => "novel-paper-fg",
            Self::Sepia => "novel-sepia-fg",
            Self::Green => "novel-green-fg",
            Self::Slate => "novel-slate-fg",
            Self::Oled => "novel-oled-fg",
        }
    }

    pub fn muted_token(self) -> &'static str {
        match self {
            Self::Paper => "novel-paper-muted",
            Self::Sepia => "novel-sepia-muted",
            Self::Green => "novel-green-muted",
            Self::Slate => "novel-slate-muted",
            Self::Oled => "novel-oled-muted",
        }
    }

    pub fn border_token(self) -> &'static str {
        match self {
            Self::Paper => "novel-paper-border",
            Self::Sepia => "novel-sepia-border",
            Self::Green => "novel-green-border",
            Self::Slate => "novel-slate-border",
            Self::Oled => "novel-oled-border",
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Slate | Self::Oled)
    }
}

/// Desktop column layout for paginated novel reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NovelColumns {
    #[default]
    Single,
    Double,
}

/// A structured content block inside a novel chapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NovelBlock {
    Heading { text: String, char_offset: usize },
    Paragraph { text: String, char_offset: usize },
    Illustration { src: String, char_offset: usize },
}

/// One deterministic rendered page slice produced by [`paginate_blocks`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NovelPageSlice {
    pub page_index: usize,
    pub start_char_offset: usize,
    pub blocks: Vec<NovelBlock>,
}

/// Applies Traditional-to-Simplified conversion to a slice of [`NovelBlock`]s when enabled.
pub fn convert_blocks(blocks: &[NovelBlock], to_simplified: bool) -> Vec<NovelBlock> {
    if !to_simplified {
        return blocks.to_vec();
    }
    blocks
        .iter()
        .map(|b| match b {
            NovelBlock::Heading { text, char_offset } => NovelBlock::Heading {
                text: converter::to_simplified(text, true),
                char_offset: *char_offset,
            },
            NovelBlock::Paragraph { text, char_offset } => NovelBlock::Paragraph {
                text: converter::to_simplified(text, true),
                char_offset: *char_offset,
            },
            NovelBlock::Illustration { src, char_offset } => NovelBlock::Illustration {
                src: src.clone(),
                char_offset: *char_offset,
            },
        })
        .collect()
}

/// Estimates display width in em units (CJK/fullwidth = 1.0, ASCII = 0.56).
fn char_em_width(ch: char) -> f32 {
    if ch.is_ascii() {
        0.56
    } else {
        1.0
    }
}

fn measure_lines(text: &str, em_per_line: f32) -> usize {
    if text.is_empty() {
        return 1;
    }
    let mut lines = 1usize;
    let mut cur = 0.0_f32;
    for ch in text.chars() {
        let w = char_em_width(ch);
        if cur + w > em_per_line && cur > 0.0 {
            lines += 1;
            cur = w;
        } else {
            cur += w;
        }
    }
    lines
}

/// Takes a prefix of `text` that fits within `max_lines` lines of width `em_per_line`.
/// Returns `(taken_byte_len, taken_char_count)`.
fn take_fitting_prefix(text: &str, em_per_line: f32, max_lines: usize, first_line_indent_em: f32) -> (usize, usize) {
    let mut line = 1usize;
    let mut cur = first_line_indent_em;
    let mut last_byte = 0usize;
    let mut chars_taken = 0usize;

    for (byte_idx, ch) in text.char_indices() {
        let w = char_em_width(ch);
        if cur + w > em_per_line && cur > 0.0 {
            line += 1;
            if line > max_lines {
                break;
            }
            cur = w;
        } else {
            cur += w;
        }
        last_byte = byte_idx + ch.len_utf8();
        chars_taken += 1;
    }

    if chars_taken == 0 {
        if let Some(ch) = text.chars().next() {
            return (ch.len_utf8(), 1);
        }
    }
    (last_byte, chars_taken)
}

/// Deterministically paginates `blocks` into [`NovelPageSlice`]s for the given
/// viewport geometry and typography settings.
#[allow(clippy::too_many_arguments)]
pub fn paginate_blocks(
    blocks: &[NovelBlock],
    viewport_width: f32,
    viewport_height: f32,
    font_size: f32,
    line_height_mult: f32,
    paragraph_spacing: f32,
    horizontal_padding: f32,
    columns: NovelColumns,
) -> Vec<NovelPageSlice> {
    if blocks.is_empty() {
        return Vec::new();
    }

    let content_max = match columns {
        NovelColumns::Single => (viewport_width - horizontal_padding * 2.0).clamp(240.0, 820.0),
        NovelColumns::Double => {
            let spread = (viewport_width - horizontal_padding * 2.0 - 56.0).max(480.0);
            (spread * 0.5).clamp(220.0, 540.0)
        }
    };
    let usable_height = (viewport_height - 116.0).max(220.0);
    let em_per_line = (content_max / (font_size * 1.02)).max(10.0);
    let line_height = font_size * line_height_mult;

    let mut pages: Vec<NovelPageSlice> = Vec::new();
    let mut current_blocks: Vec<NovelBlock> = Vec::new();
    let mut current_height = 0.0_f32;
    let mut current_start_offset = 0usize;

    let flush = |pages: &mut Vec<NovelPageSlice>,
                 current_blocks: &mut Vec<NovelBlock>,
                 current_height: &mut f32,
                 current_start_offset: usize| {
        if !current_blocks.is_empty() {
            let idx = pages.len();
            pages.push(NovelPageSlice {
                page_index: idx,
                start_char_offset: current_start_offset,
                blocks: std::mem::take(current_blocks),
            });
            *current_height = 0.0;
        }
    };

    for block in blocks {
        match block {
            NovelBlock::Illustration { src, char_offset } => {
                flush(&mut pages, &mut current_blocks, &mut current_height, current_start_offset);
                let idx = pages.len();
                pages.push(NovelPageSlice {
                    page_index: idx,
                    start_char_offset: *char_offset,
                    blocks: vec![NovelBlock::Illustration {
                        src: src.clone(),
                        char_offset: *char_offset,
                    }],
                });
            }
            NovelBlock::Heading { text, char_offset } => {
                let heading_lines = measure_lines(text, (em_per_line * 0.85).max(8.0));
                let heading_h = heading_lines as f32 * (line_height * 1.25) + paragraph_spacing * 1.5;
                if !current_blocks.is_empty() && current_height + heading_h > usable_height {
                    flush(&mut pages, &mut current_blocks, &mut current_height, current_start_offset);
                }
                if current_blocks.is_empty() {
                    current_start_offset = *char_offset;
                }
                current_blocks.push(NovelBlock::Heading {
                    text: text.clone(),
                    char_offset: *char_offset,
                });
                current_height += heading_h;
            }
            NovelBlock::Paragraph { text, char_offset } => {
                let mut remaining = text.as_str();
                let mut offset_cursor = *char_offset;
                let mut is_first_chunk = true;

                while !remaining.is_empty() {
                    let indent = if is_first_chunk { 2.0 } else { 0.0 };
                    let effective = if is_first_chunk {
                        format!("\u{3000}\u{3000}{remaining}")
                    } else {
                        remaining.to_owned()
                    };
                    let lines_needed = measure_lines(&effective, em_per_line);
                    let chunk_h = lines_needed as f32 * line_height + paragraph_spacing;

                    if current_height + chunk_h <= usable_height {
                        if current_blocks.is_empty() {
                            current_start_offset = offset_cursor;
                        }
                        current_blocks.push(NovelBlock::Paragraph {
                            text: effective,
                            char_offset: offset_cursor,
                        });
                        current_height += chunk_h;
                        remaining = "";
                    } else {
                        let rem_h = usable_height - current_height;
                        let fit_lines = (rem_h / line_height).floor() as usize;
                        if fit_lines == 0 {
                            flush(
                                &mut pages,
                                &mut current_blocks,
                                &mut current_height,
                                current_start_offset,
                            );
                            continue;
                        }
                        let (take_bytes, take_chars) =
                            take_fitting_prefix(remaining, em_per_line, fit_lines, indent);
                        let slice = &remaining[..take_bytes];
                        if current_blocks.is_empty() {
                            current_start_offset = offset_cursor;
                        }
                        current_blocks.push(NovelBlock::Paragraph {
                            text: if is_first_chunk {
                                format!("\u{3000}\u{3000}{slice}")
                            } else {
                                slice.to_owned()
                            },
                            char_offset: offset_cursor,
                        });
                        remaining = &remaining[take_bytes..];
                        offset_cursor += take_chars;
                        is_first_chunk = false;
                        flush(
                            &mut pages,
                            &mut current_blocks,
                            &mut current_height,
                            current_start_offset,
                        );
                    }
                }
            }
        }
    }

    flush(&mut pages, &mut current_blocks, &mut current_height, current_start_offset);
    pages
}

/// Finds the page index whose `start_char_offset` is closest to (and <=) `char_offset`.
pub fn find_page_for_offset(pages: &[NovelPageSlice], char_offset: usize) -> usize {
    if pages.is_empty() {
        return 0;
    }
    let mut best = 0usize;
    for (i, p) in pages.iter().enumerate() {
        if p.start_char_offset <= char_offset {
            best = i;
        } else {
            break;
        }
    }
    best
}

/// Aligns a page index to the start of its spread in Double-column mode.
pub fn align_page_for_columns(page_idx: usize, columns: NovelColumns, total_pages: usize) -> usize {
    if total_pages == 0 {
        return 0;
    }
    let clamped = page_idx.min(total_pages - 1);
    match columns {
        NovelColumns::Single => clamped,
        NovelColumns::Double => clamped - (clamped % 2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traditional_to_simplified_works() {
        assert_eq!(converter::to_simplified("異世界轉生輕小說", true), "异世界转生轻小说");
        assert_eq!(converter::to_simplified("異世界轉生輕小說", false), "異世界轉生輕小說");
    }

    #[test]
    fn paginator_splits_long_paragraphs_and_isolates_illustrations() {
        let long_para = "这是一段用于测试自动分页的长文本。".repeat(45);
        let blocks = vec![
            NovelBlock::Heading {
                text: "第一章 启程".into(),
                char_offset: 0,
            },
            NovelBlock::Paragraph {
                text: long_para,
                char_offset: 10,
            },
            NovelBlock::Illustration {
                src: "book.epub::OEBPS/img/01.jpg".into(),
                char_offset: 800,
            },
        ];
        let pages = paginate_blocks(&blocks, 1000.0, 680.0, 18.0, 1.8, 14.0, 48.0, NovelColumns::Single);
        assert!(pages.len() >= 2, "expected multiple pages, got {}", pages.len());
        let last = pages.last().unwrap();
        assert_eq!(last.blocks.len(), 1);
        assert!(matches!(last.blocks[0], NovelBlock::Illustration { .. }));
        let idx = find_page_for_offset(&pages, 800);
        assert_eq!(idx, pages.len() - 1);
    }
}
