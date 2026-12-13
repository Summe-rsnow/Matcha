//! High-level CopyManga source endpoints (home, filters, ranks, search, detail, chapters, pages, novel).

mod catalog;
mod detail;
mod discover;
mod reader;

pub use catalog::*;
pub use detail::*;
pub use discover::*;
pub use reader::*;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::cache::policy::api_cache_key;
use crate::cache::{self, ApiCacheLookup};

/// Outcome of a cache-aware source fetch, indicating whether stale cached data
/// was returned as a fallback during a network error.
#[derive(Debug, Clone)]
pub struct FetchOutcome<T> {
    pub data: T,
    pub from_stale_cache: bool,
}

pub(super) fn cached_api_fetch<T, F>(
    method: &str,
    params: &[(&str, &str)],
    force_refresh: bool,
    fetcher: F,
) -> Result<FetchOutcome<T>, String>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Result<T, String>,
{
    let key = api_cache_key(method, params);
    let mut stale_fallback: Option<Vec<u8>> = None;

    if let Some(c) = cache::global() {
        match c.get_api(&key) {
            ApiCacheLookup::Fresh(bytes) if !force_refresh => {
                if let Ok(data) = serde_json::from_slice::<T>(&bytes) {
                    return Ok(FetchOutcome {
                        data,
                        from_stale_cache: false,
                    });
                }
            }
            ApiCacheLookup::Fresh(bytes) | ApiCacheLookup::Stale(bytes) => {
                stale_fallback = Some(bytes);
            }
            ApiCacheLookup::Miss => {}
        }
    }

    match fetcher() {
        Ok(data) => {
            if let Some(c) = cache::global() {
                if let Ok(bytes) = serde_json::to_vec(&data) {
                    c.put_api(method, &key, &bytes);
                }
            }
            Ok(FetchOutcome {
                data,
                from_stale_cache: false,
            })
        }
        Err(err) => {
            if let Some(bytes) = stale_fallback {
                if let Ok(data) = serde_json::from_slice::<T>(&bytes) {
                    return Ok(FetchOutcome {
                        data,
                        from_stale_cache: true,
                    });
                }
            }
            Err(err)
        }
    }
}

pub(super) fn peek_fresh_api_cache<T: DeserializeOwned>(
    method: &str,
    params: &[(&str, &str)],
) -> Option<T> {
    let c = cache::global()?;
    let key = api_cache_key(method, params);
    match c.get_api(&key) {
        ApiCacheLookup::Fresh(bytes) => serde_json::from_slice::<T>(&bytes).ok(),
        _ => None,
    }
}

pub(super) fn bool_flag(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}
