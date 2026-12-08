//! Cache TTL policies, limit bounds, and deterministic key builders for Matcha.

/// API cache limit bounds (entry count).
pub const API_LIMIT_MIN: u64 = 0;
pub const API_LIMIT_MAX: u64 = 4000;
pub const API_LIMIT_STEP: u64 = 100;
pub const API_LIMIT_DEFAULT: u64 = 2000;

/// Cover LRU cache limit bounds (megabytes).
pub const COVER_MB_MIN: u64 = 0;
pub const COVER_MB_MAX: u64 = 1024;
pub const COVER_MB_STEP: u64 = 64;
pub const COVER_MB_DEFAULT: u64 = 256;

/// Online reading content cache limit bounds (megabytes).
pub const CONTENT_MB_MIN: u64 = 0;
pub const CONTENT_MB_MAX: u64 = 5120;
pub const CONTENT_MB_STEP: u64 = 128;
pub const CONTENT_MB_DEFAULT: u64 = 1024;

/// CopyManga API endpoint TTL tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheCategory {
    /// Rarely changing metadata (filter tags/themes): 6 hours.
    Stable,
    /// Work details & chapter image URL lists: 30 minutes.
    Dynamic,
    /// Frequently updated feeds, rankings, search, chapter lists: 15 minutes.
    ShortDynamic,
    /// Never cached (node speed probes, etc.).
    NoCache,
}

impl CacheCategory {
    pub fn from_method(method: &str) -> Self {
        match method {
            "filter_options" => Self::Stable,
            "work_detail" | "manga_chapter_pages" => Self::Dynamic,
            "home" | "ranks" | "filter_works" | "search_works" | "chapters" => Self::ShortDynamic,
            _ => Self::NoCache,
        }
    }

    pub fn ttl_ms(self) -> u64 {
        match self {
            Self::Stable => 360 * 60 * 1000,
            Self::Dynamic => 30 * 60 * 1000,
            Self::ShortDynamic => 15 * 60 * 1000,
            Self::NoCache => 0,
        }
    }
}

/// 32-bit FNV-1a fingerprint of an API method name for header-only invalidation scans.
pub fn method_fp(method: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for b in method.as_bytes() {
        hash ^= u32::from(*b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// 128-bit FNV-1a hash formatted as 32 lowercase hex characters.
pub fn hash_128_hex(input: &str) -> String {
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for b in input.as_bytes() {
        hash ^= u128::from(*b);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    format!("{hash:032x}")
}

/// 64-bit FNV-1a hash formatted as 16 lowercase hex characters (matches legacy cover filenames).
pub fn url_hash_64_hex(url: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Deterministic API cache key from `method` and key-value parameters.
pub fn api_cache_key(method: &str, params: &[(&str, &str)]) -> String {
    let mut sorted: Vec<(&str, &str)> = params.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.cmp(b.1)));
    let mut raw = String::with_capacity(method.len() + 64);
    raw.push_str(method);
    for (k, v) in sorted {
        raw.push('|');
        raw.push_str(k);
        raw.push('=');
        raw.push_str(v);
    }
    hash_128_hex(&raw)[..24].to_owned()
}

/// Deterministic content cache key for a novel volume's parsed blocks (isolated by T2S).
pub fn novel_volume_cache_key(path_word: &str, volume_id: &str, convert_t2s: bool) -> String {
    let t2s = if convert_t2s { "1" } else { "0" };
    format!("novel:{path_word}:{volume_id}:t2s={t2s}")
}

/// Deterministic content cache key for a remote manga page or novel illustration URL.
pub fn content_image_cache_key(url: &str) -> String {
    format!("img:{}", hash_128_hex(url))
}
