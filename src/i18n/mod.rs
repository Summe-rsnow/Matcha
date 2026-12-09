//! Bilingual (`zh-CN` / `en-US`) localization strings loaded from `assets/locales/*.json`
//! via [`bento::LocaleCatalog`].

pub use bento::BentoLocale as Locale;
use bento::LocaleCatalog;

static MATCHA_LOCALES: LocaleCatalog = LocaleCatalog::new(
    include_str!("../../assets/locales/zh-CN.json"),
    include_str!("../../assets/locales/en-US.json"),
);

pub fn t(locale: Locale, key: &'static str) -> &'static str {
    MATCHA_LOCALES.t(locale, key)
}

/// Formats a localized template string by replacing `{name}` placeholders.
pub fn tf(locale: Locale, key: &'static str, args: &[(&str, &str)]) -> String {
    MATCHA_LOCALES.tf(locale, key, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_json_files_have_identical_non_empty_keys() {
        MATCHA_LOCALES.assert_valid("Matcha");
        assert_eq!(t(Locale::ZhCn, "NavDiscover"), "发现");
        assert_eq!(t(Locale::EnUs, "NavDiscover"), "Discover");
        assert_eq!(
            tf(Locale::ZhCn, "NoticeQueuedDownloads", &[("count", "3")]),
            "已添加 3 个章节到下载队列"
        );
        assert_eq!(
            tf(Locale::EnUs, "NoticeQueuedDownloads", &[("count", "3")]),
            "Queued 3 chapter(s) for download"
        );
    }
}
