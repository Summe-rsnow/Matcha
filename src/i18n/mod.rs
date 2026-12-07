//! Bilingual (`zh-CN` / `en-US`) localization strings for Matcha.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Locale {
    #[default]
    ZhCn,
    EnUs,
}

impl Locale {
    pub fn from_code(code: &str) -> Self {
        if code.trim().to_ascii_lowercase().starts_with("en") {
            Self::EnUs
        } else {
            Self::ZhCn
        }
    }

    pub const fn as_code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::ZhCn => "中文",
            Self::EnUs => "English",
        }
    }
}

pub fn t(locale: Locale, key: &'static str) -> &'static str {
    match locale {
        Locale::ZhCn => zh_cn(key),
        Locale::EnUs => en_us(key),
    }
}

fn zh_cn(key: &'static str) -> &'static str {
    match key {
        "AppTagline" => "轻量纯净原生在线漫画与轻小说阅读器",
        "NavDiscover" => "发现",
        "NavCategory" => "分类",
        "NavRank" => "排行",
        "NavBookshelf" => "书架",
        "NavHistory" => "历史",
        "NavSettings" => "设置",
        "NavAbout" => "关于",

        "TypeManga" => "漫画",
        "TypeNovel" => "轻小说",
        "SearchPlaceholder" => "搜索漫画或轻小说...",
        "SearchTitle" => "搜索结果",
        "SearchEmpty" => "输入关键词后按 Enter 搜索",
        "NoResults" => "未找到相关作品",
        "Loading" => "正在加载...",
        "Retry" => "重试",
        "LoadMore" => "加载更多",
        "Refresh" => "刷新",

        "RankDay" => "日榜",
        "RankWeek" => "周榜",
        "RankMonth" => "月榜",
        "RankTotal" => "总榜",
        "AudienceMale" => "男频",
        "AudienceFemale" => "女频",

        "FilterTheme" => "题材",
        "FilterRegion" => "地区 / 状态",
        "FilterOrdering" => "排序",

        "BookshelfTitle" => "本地书架",
        "BookshelfAll" => "全部",
        "BookshelfCheckUpdates" => "检查追更",
        "BookshelfChecking" => "检查中...",
        "BookshelfEmpty" => "书架还没有收藏作品",
        "BookshelfEmptyDesc" => "在作品详情页点击「加入书架」，即可本地收藏并一键追更",
        "BookshelfAdd" => "加入书架",
        "BookshelfAdded" => "已在书架",
        "BookshelfRemove" => "移出书架",
        "BadgeNew" => "有更新",

        "HistoryTitle" => "阅读历史",
        "HistoryClear" => "清空历史",
        "HistoryEmpty" => "暂无阅读记录",
        "ContinueReading" => "继续阅读",
        "StartReading" => "开始阅读",

        "DetailBack" => "返回",
        "DetailChapters" => "章节目录",
        "DetailVolumes" => "分卷目录",
        "DetailEmptyChapters" => "暂无章节",

        "ReaderBack" => "返回",
        "ReaderPrev" => "上一页",
        "ReaderNext" => "下一页",
        "ReaderPrevChapter" => "上一话 / 卷",
        "ReaderNextChapter" => "下一话 / 卷",
        "ReaderFullscreen" => "全屏",
        "ReaderExitFullscreen" => "退出全屏",
        "ReaderSettings" => "阅读设置",
        "ReaderChapters" => "目录",
        "ReaderScroll" => "条漫滚动",
        "ReaderPageFlip" => "翻页",
        "ReaderSingle" => "单页",
        "ReaderDouble" => "双页",
        "ReaderRtl" => "右到左 (RTL)",
        "ReaderFitWidth" => "适应宽度",
        "ReaderFitHeight" => "适应高度",
        "ReaderFitBest" => "最佳适应",
        "ReaderFitActual" => "原始尺寸",
        "ReaderZoomIn" => "放大",
        "ReaderZoomOut" => "缩小",
        "ReaderResetZoom" => "重置缩放",
        "ReaderWindowMinimize" => "最小化",
        "ReaderWindowMaximize" => "最大化",
        "ReaderWindowRestore" => "还原",
        "ReaderWindowClose" => "关闭",

        "NovelPageMode" => "翻页动画",
        "NovelModeSlide" => "左右平移",
        "NovelModeCover" => "覆盖翻页",
        "NovelModeFade" => "淡入淡出",
        "NovelModeScroll" => "上下滚动",
        "NovelTheme" => "护眼主题",
        "NovelThemePaper" => "白纸",
        "NovelThemeSepia" => "羊皮纸",
        "NovelThemeGreen" => "护眼绿",
        "NovelThemeSlate" => "深灰",
        "NovelThemeOled" => "纯黑",
        "NovelColumns" => "排版栏数",
        "NovelColumnsSingle" => "单栏",
        "NovelColumnsDouble" => "双栏",
        "NovelFontSize" => "字号",
        "NovelLineHeight" => "行距",
        "NovelPadding" => "页边距",
        "NovelConvertSc" => "正文繁转简",
        "NovelEmptyChapter" => "当前分卷暂无正文",
        "NovelTapToClose" => "点击任意处或按 Esc 关闭插图预览",

        "SettingsTitle" => "设置与网络工具箱",
        "SettingsToolbox" => "网络工具箱",
        "SettingsToolboxDesc" => "配置 CopyManga API / 网页域名、CDN 线路、代理并一键测速",
        "SettingsApiHost" => "主站 API 域名",
        "SettingsWebHost" => "网页兜底域名",
        "SettingsCdnRegion" => "CDN 线路",
        "SettingsCdnMainland" => "大陆线路 (0)",
        "SettingsCdnOverseas" => "海外线路 (1)",
        "SettingsProxy" => "代理设置",
        "SettingsProxyNone" => "直连",
        "SettingsProxyHttp" => "HTTP",
        "SettingsProxySocks5" => "SOCKS5",
        "SettingsProxyHost" => "代理地址",
        "SettingsProxyPort" => "端口",
        "SettingsApplyNet" => "保存网络配置",
        "SettingsSpeedTest" => "一键节点测速",
        "SettingsTesting" => "测速中...",
        "SettingsT2s" => "全局繁转简",
        "SettingsT2sDesc" => "自动将书名、简介、目录与轻小说内容转换为简体中文",
        "SettingsAppearance" => "界面与语言",
        "SettingsLang" => "显示语言",
        "SettingsTheme" => "应用主题",
        "SettingsThemeSystem" => "跟随系统",
        "SettingsThemeLight" => "浅色",
        "SettingsThemeDark" => "深色",
        "SettingsAbout" => "关于 Matcha",

        "NoticeSaved" => "已保存",
        "NoticeAddedShelf" => "已加入本地书架",
        "NoticeRemovedShelf" => "已移出书架",
        "NoticeHistoryCleared" => "已清空阅读历史",
        "NoticeNetSaved" => "网络配置已保存并重置节点状态",
        _ => key,
    }
}

fn en_us(key: &'static str) -> &'static str {
    match key {
        "AppTagline" => "Lightweight native online manga & light novel reader",
        "NavDiscover" => "Discover",
        "NavCategory" => "Category",
        "NavRank" => "Rankings",
        "NavBookshelf" => "Bookshelf",
        "NavHistory" => "History",
        "NavSettings" => "Settings",
        "NavAbout" => "About",

        "TypeManga" => "Manga",
        "TypeNovel" => "Light Novel",
        "SearchPlaceholder" => "Search manga or light novels...",
        "SearchTitle" => "Search Results",
        "SearchEmpty" => "Type a keyword and press Enter to search",
        "NoResults" => "No matching works found",
        "Loading" => "Loading...",
        "Retry" => "Retry",
        "LoadMore" => "Load More",
        "Refresh" => "Refresh",

        "RankDay" => "Daily",
        "RankWeek" => "Weekly",
        "RankMonth" => "Monthly",
        "RankTotal" => "All-Time",
        "AudienceMale" => "Shonen / Seinen",
        "AudienceFemale" => "Shojo / Josei",

        "FilterTheme" => "Genre",
        "FilterRegion" => "Region / Status",
        "FilterOrdering" => "Sort",

        "BookshelfTitle" => "Local Bookshelf",
        "BookshelfAll" => "All",
        "BookshelfCheckUpdates" => "Check Updates",
        "BookshelfChecking" => "Checking...",
        "BookshelfEmpty" => "Your bookshelf is empty",
        "BookshelfEmptyDesc" => "Open any work and click 'Add to Bookshelf' to track updates locally",
        "BookshelfAdd" => "Add to Bookshelf",
        "BookshelfAdded" => "In Bookshelf",
        "BookshelfRemove" => "Remove",
        "BadgeNew" => "NEW",

        "HistoryTitle" => "Reading History",
        "HistoryClear" => "Clear History",
        "HistoryEmpty" => "No reading history yet",
        "ContinueReading" => "Continue",
        "StartReading" => "Start Reading",

        "DetailBack" => "Back",
        "DetailChapters" => "Chapters",
        "DetailVolumes" => "Volumes",
        "DetailEmptyChapters" => "No chapters available",

        "ReaderBack" => "Back",
        "ReaderPrev" => "Prev",
        "ReaderNext" => "Next",
        "ReaderPrevChapter" => "Previous Chapter / Vol",
        "ReaderNextChapter" => "Next Chapter / Vol",
        "ReaderFullscreen" => "Fullscreen",
        "ReaderExitFullscreen" => "Exit Fullscreen",
        "ReaderSettings" => "Reader Settings",
        "ReaderChapters" => "Chapters",
        "ReaderScroll" => "Scroll",
        "ReaderPageFlip" => "Page Flip",
        "ReaderSingle" => "Single",
        "ReaderDouble" => "Double",
        "ReaderRtl" => "RTL",
        "ReaderFitWidth" => "Width",
        "ReaderFitHeight" => "Height",
        "ReaderFitBest" => "Best",
        "ReaderFitActual" => "Actual",
        "ReaderZoomIn" => "Zoom In",
        "ReaderZoomOut" => "Zoom Out",
        "ReaderResetZoom" => "Reset Zoom",
        "ReaderWindowMinimize" => "Minimize",
        "ReaderWindowMaximize" => "Maximize",
        "ReaderWindowRestore" => "Restore",
        "ReaderWindowClose" => "Close",

        "NovelPageMode" => "Page Flip",
        "NovelModeSlide" => "Slide",
        "NovelModeCover" => "Cover",
        "NovelModeFade" => "Fade",
        "NovelModeScroll" => "Scroll",
        "NovelTheme" => "Theme",
        "NovelThemePaper" => "Paper",
        "NovelThemeSepia" => "Sepia",
        "NovelThemeGreen" => "Green",
        "NovelThemeSlate" => "Slate",
        "NovelThemeOled" => "OLED",
        "NovelColumns" => "Columns",
        "NovelColumnsSingle" => "Single",
        "NovelColumnsDouble" => "Double",
        "NovelFontSize" => "Font Size",
        "NovelLineHeight" => "Line Height",
        "NovelPadding" => "Padding",
        "NovelConvertSc" => "Trad → Simp",
        "NovelEmptyChapter" => "No text in this volume",
        "NovelTapToClose" => "Click anywhere or press Esc to close preview",

        "SettingsTitle" => "Settings & Network Toolbox",
        "SettingsToolbox" => "Network Toolbox",
        "SettingsToolboxDesc" => "Configure CopyManga API/Web hosts, CDN region, proxy, and run speed tests",
        "SettingsApiHost" => "API Host",
        "SettingsWebHost" => "Web Fallback Host",
        "SettingsCdnRegion" => "CDN Region",
        "SettingsCdnMainland" => "Mainland (0)",
        "SettingsCdnOverseas" => "Overseas (1)",
        "SettingsProxy" => "Proxy",
        "SettingsProxyNone" => "Direct",
        "SettingsProxyHttp" => "HTTP",
        "SettingsProxySocks5" => "SOCKS5",
        "SettingsProxyHost" => "Proxy Host",
        "SettingsProxyPort" => "Port",
        "SettingsApplyNet" => "Save Network Settings",
        "SettingsSpeedTest" => "Test All Nodes",
        "SettingsTesting" => "Testing...",
        "SettingsT2s" => "Traditional → Simplified",
        "SettingsT2sDesc" => "Convert titles, summaries, chapters, and novel text to Simplified Chinese",
        "SettingsAppearance" => "Appearance & Language",
        "SettingsLang" => "Language",
        "SettingsTheme" => "Theme",
        "SettingsThemeSystem" => "System",
        "SettingsThemeLight" => "Light",
        "SettingsThemeDark" => "Dark",
        "SettingsAbout" => "About Matcha",

        "NoticeSaved" => "Saved",
        "NoticeAddedShelf" => "Added to bookshelf",
        "NoticeRemovedShelf" => "Removed from bookshelf",
        "NoticeHistoryCleared" => "History cleared",
        "NoticeNetSaved" => "Network settings saved",
        _ => key,
    }
}
