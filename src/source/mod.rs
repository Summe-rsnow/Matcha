//! CopyManga dual-channel online source protocol.
//!
//! Modularized into:
//! - [`client`]: HTTP/SOCKS5 agent, host health circuit breaker & node speed testing
//! - [`crypto`]: AES-128-CBC web fallback decryption & compiled regex extractors
//! - [`parser`]: Shared JSON payload parsing helpers
//! - [`endpoints`]: Cache-aware high-level source APIs

mod client;
mod crypto;
mod endpoints;
mod parser;

pub use client::{
    DEFAULT_APP_VERSION, DEFAULT_VERSION_CODE, HOT_MANGA_HOSTS, PRESET_API_HOSTS, PRESET_WEB_HOSTS,
    fetch_bytes, reset_host_health, test_all_nodes,
};
pub use crypto::decrypt_copy_web_aes;
pub use endpoints::{
    FetchOutcome, filter_works, filter_works_cached, get_chapters, get_chapters_cached,
    get_discover_banners_cached, get_discover_newest_cached, get_discover_novel_latest_cached,
    get_discover_novel_popular_cached, get_discover_popular_cached, get_discover_recs_cached,
    get_filter_options, get_filter_options_cached, get_home, get_home_cached,
    get_manga_chapter_pages, get_manga_chapter_pages_cached, get_novel_volume_content, get_ranks,
    get_ranks_cached, get_work_detail, get_work_detail_cached, peek_chapters_cached,
    peek_manga_chapter_pages_cached, peek_novel_volume_content_cached, peek_work_detail_cached,
    search_works, search_works_cached,
};

#[cfg(test)]
mod tests {
    use super::client::unwrap_results;
    use super::crypto::{decode_numeric_refs, extract_web_chapter_aes_vars};
    use super::parser::i_val;

    #[test]
    fn numeric_refs_decode_cleanly() {
        assert_eq!(
            decode_numeric_refs("Hello &#x4E16;&#30028;!"),
            "Hello 世界!"
        );
    }

    #[test]
    fn unwrap_results_validates_code() {
        let ok = unwrap_results(r#"{"code":200,"results":{"total":1}}"#).unwrap();
        assert_eq!(i_val(&ok, "total"), 1);
        assert!(unwrap_results(r#"{"code":210,"message":"rate limit"}"#).is_err());
    }

    #[test]
    fn extract_web_chapter_aes_vars_reads_both_fields() {
        let html = r#"<script>var cct = '0123456789abcdef'; var contentKey = "deadbeef";</script>"#;
        let (cct, key) = extract_web_chapter_aes_vars(html).unwrap();
        assert_eq!(cct, "0123456789abcdef");
        assert_eq!(key, "deadbeef");
    }
}
