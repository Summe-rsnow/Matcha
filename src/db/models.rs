//! Domain models and `redb` table definitions for Matcha.

pub use bento::shell::{CloseBehavior, ThemeMode};
use redb::TableDefinition;
use serde::{Deserialize, Serialize};

use crate::novel::{NovelColumns, NovelPageMode, NovelThemePreset};

pub const BOOKSHELF_TABLE: TableDefinition<&str, &str> = TableDefinition::new("bookshelf");
pub const SHELF_META_TABLE: TableDefinition<&str, &str> = TableDefinition::new("shelf_meta");
pub const DOWNLOADS_TABLE: TableDefinition<&str, &str> = TableDefinition::new("downloads");
pub const HISTORY_TABLE: TableDefinition<&str, &str> = TableDefinition::new("history");
pub const SEARCH_HISTORY_TABLE: TableDefinition<&str, &str> =
    TableDefinition::new("search_history");
pub const SETTINGS_TABLE: TableDefinition<&str, &str> = TableDefinition::new("settings");
pub const MANGA_READING_MODES_TABLE: TableDefinition<&str, &str> =
    TableDefinition::new("manga_reading_modes");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ContentType {
    #[default]
    Manga,
    Novel,
}

impl ContentType {
    pub fn key_prefix(self) -> &'static str {
        match self {
            Self::Manga => "manga",
            Self::Novel => "novel",
        }
    }

    pub fn work_key(self, path_word: &str) -> String {
        format!("{}:{path_word}", self.key_prefix())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WorkViewMode {
    #[default]
    Grid,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ProxyMode {
    #[default]
    None,
    Http,
    Socks5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RankDateType {
    #[default]
    Day,
    Week,
    Month,
    Total,
}

impl RankDateType {
    pub fn api_value(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Total => "total",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AudienceType {
    #[default]
    Male,
    Female,
}

impl AudienceType {
    pub fn api_value(self) -> &'static str {
        match self {
            Self::Male => "male",
            Self::Female => "female",
        }
    }
}

pub use mochi::models::{FitMode, PageLayout, ReadingMode};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TagItem {
    pub name: String,
    pub path_word: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChapterGroupMeta {
    pub path_word: String,
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WorkSummary {
    pub content_type: ContentType,
    pub path_word: String,
    pub title: String,
    pub cover: String,
    pub brief: String,
    pub authors: Vec<String>,
    pub popular: i64,
    pub updated_at: String,
    pub last_chapter_id: Option<String>,
    pub last_chapter_name: Option<String>,
    pub status_display: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WorkDetail {
    pub content_type: ContentType,
    pub path_word: String,
    pub title: String,
    pub alias: String,
    pub cover: String,
    pub brief: String,
    pub authors: Vec<TagItem>,
    pub themes: Vec<TagItem>,
    pub status_display: String,
    pub region_display: String,
    pub popular: i64,
    pub updated_at: String,
    pub last_chapter_id: Option<String>,
    pub last_chapter_name: Option<String>,
    pub groups: Vec<ChapterGroupMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChapterItem {
    pub id: String,
    pub name: String,
    pub index: i64,
    pub size: i64,
    pub group_path_word: String,
    pub prev_id: Option<String>,
    pub next_id: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HomeSection {
    pub key: String,
    pub title: String,
    pub items: Vec<WorkSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HomeFeed {
    pub banners: Vec<WorkSummary>,
    pub sections: Vec<HomeSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FilterOptions {
    pub themes: Vec<TagItem>,
    pub regions: Vec<TagItem>,
    pub orderings: Vec<TagItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PagedWorks {
    pub items: Vec<WorkSummary>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookshelfItem {
    pub content_type: ContentType,
    pub path_word: String,
    pub title: String,
    pub cover: String,
    pub authors: Vec<String>,
    pub status_display: String,
    pub last_known_chapter_id: Option<String>,
    pub last_known_chapter_name: Option<String>,
    pub has_update: bool,
    pub added_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedWorkMeta {
    pub detail: WorkDetail,
    pub default_group: String,
    pub chapters: Vec<ChapterItem>,
    pub cached_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadTask {
    pub id: String,
    pub content_type: ContentType,
    pub path_word: String,
    pub work_title: String,
    pub work_cover: String,
    pub chapter_id: String,
    pub chapter_name: String,
    pub status: DownloadStatus,
    pub progress: usize,
    pub total: usize,
    pub local_dir: String,
    pub local_files: Vec<String>,
    pub novel_blocks_path: Option<String>,
    #[serde(default)]
    pub total_bytes: u64,
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl DownloadTask {
    pub fn task_key(content_type: ContentType, path_word: &str, chapter_id: &str) -> String {
        format!("{}:{path_word}:{chapter_id}", content_type.key_prefix())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub content_type: ContentType,
    pub path_word: String,
    pub title: String,
    pub cover: String,
    pub chapter_id: String,
    pub chapter_name: String,
    pub position: usize,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHistoryEntry {
    pub query: String,
    pub searched_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSpeedResult {
    pub host: String,
    pub channel: &'static str,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub language: String,
    pub theme: ThemeMode,
    pub motion_preference: bento::motion::MotionPreference,
    pub accent_color: String,
    pub close_behavior: CloseBehavior,
    pub convert_t2s: bool,
    pub work_view_mode: WorkViewMode,
    pub card_size: bento::responsive::CardSize,
    pub haptics_enabled: bool,
    pub download_dir: String,
    pub download_notifications: bool,
    pub download_chapter_concurrency: u8,
    pub download_image_concurrency: u8,
    // Network toolbox
    pub api_host: String,
    pub web_host: String,
    pub cdn_region: u8, // 0 = Mainland, 1 = Overseas
    pub proxy_mode: ProxyMode,
    pub proxy_host: String,
    pub proxy_port: u16,
    // Manga reader
    pub reading_mode: ReadingMode,
    pub layout: PageLayout,
    pub fit_mode: FitMode,
    pub rtl: bool,
    pub reader_show_status_bar: bool,
    pub reader_orientation_lock: mochi::ReaderOrientationLock,
    pub manga_scroll_gap: bool,
    // Novel reader
    pub novel_page_mode: NovelPageMode,
    pub novel_theme: NovelThemePreset,
    pub novel_font_size: u32,
    pub novel_line_height_pct: u32,
    pub novel_padding: u32,
    pub novel_vertical_padding: u32,
    pub novel_paragraph_spacing: u32,
    pub novel_columns: NovelColumns,
    pub novel_convert_sc: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: "zh-CN".to_owned(),
            theme: ThemeMode::System,
            motion_preference: bento::motion::MotionPreference::System,
            accent_color: "matcha".to_owned(),
            close_behavior: CloseBehavior::Ask,
            convert_t2s: true,
            work_view_mode: WorkViewMode::Grid,
            card_size: bento::responsive::CardSize::Small,
            haptics_enabled: false,
            download_dir: String::new(),
            download_notifications: true,
            download_chapter_concurrency: 2,
            download_image_concurrency: 3,
            api_host: "api.copy202601.com".to_owned(),
            web_host: "copy4000.com".to_owned(),
            cdn_region: 1,
            proxy_mode: ProxyMode::None,
            proxy_host: "127.0.0.1".to_owned(),
            proxy_port: 7890,
            reading_mode: ReadingMode::Scroll,
            layout: PageLayout::Single,
            fit_mode: FitMode::Width,
            rtl: false,
            reader_show_status_bar: true,
            reader_orientation_lock: mochi::ReaderOrientationLock::System,
            manga_scroll_gap: true,
            novel_page_mode: NovelPageMode::Slide,
            novel_theme: NovelThemePreset::Sepia,
            novel_font_size: 19,
            novel_line_height_pct: 180,
            novel_padding: 20,
            novel_vertical_padding: 10,
            novel_paragraph_spacing: 12,
            novel_columns: NovelColumns::Single,
            novel_convert_sc: true,
        }
    }
}
