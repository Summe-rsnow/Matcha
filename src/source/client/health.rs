//! Host health circuit breaker, pooled ureq::Agent factory, and API response helpers.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use serde_json::Value;
use ureq::unversioned::transport::DefaultConnector;

use crate::SyncMutex as Mutex;
use crate::db::models::{AppSettings, ProxyMode};

use super::security::{SafeResolver, is_valid_host, msg, msgf};

#[derive(Default)]
struct HostStat {
    latency_ms: u64,
    cooldown_until: Option<Instant>,
}

static HOST_HEALTH: LazyLock<Mutex<HashMap<String, HostStat>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn reset_host_health() {
    HOST_HEALTH.lock().clear();
}

pub(super) fn mark_host_healthy(host: &str, latency_ms: u64) {
    let mut map = HOST_HEALTH.lock();
    let entry = map.entry(host.to_owned()).or_default();
    entry.latency_ms = latency_ms;
    entry.cooldown_until = None;
}

pub(super) fn mark_host_failed(host: &str) {
    let mut map = HOST_HEALTH.lock();
    let entry = map.entry(host.to_owned()).or_default();
    entry.cooldown_until = Some(Instant::now() + Duration::from_secs(45));
}

pub(super) fn ordered_candidates(primary: &str, presets: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let trimmed = primary.trim();
    if is_valid_host(trimmed) {
        all.push(trimmed.to_owned());
    }
    for &h in presets {
        if !all.iter().any(|x| x == h) {
            all.push(h.to_owned());
        }
    }
    let now = Instant::now();
    let map = HOST_HEALTH.lock();
    let mut healthy = Vec::new();
    let mut cooling = Vec::new();
    for h in all {
        if let Some(st) = map.get(&h)
            && st.cooldown_until.is_some_and(|until| until > now)
        {
            cooling.push(h);
            continue;
        }
        healthy.push(h);
    }
    healthy.sort_by_key(|h| {
        map.get(h)
            .map(|s| {
                if s.latency_ms == 0 {
                    u64::MAX / 2
                } else {
                    s.latency_ms
                }
            })
            .unwrap_or(u64::MAX / 2)
    });
    healthy.extend(cooling);
    healthy
}

pub(super) const MAX_CACHED_AGENTS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct AgentCacheKey {
    proxy_mode: ProxyMode,
    proxy_host: String,
    proxy_port: u16,
    timeout_secs: u64,
    follow_redirects: bool,
}

impl AgentCacheKey {
    fn from_settings(settings: &AppSettings, timeout_secs: u64, follow_redirects: bool) -> Self {
        let host = settings.proxy_host.trim();
        if settings.proxy_mode == ProxyMode::None {
            Self {
                proxy_mode: ProxyMode::None,
                proxy_host: String::new(),
                proxy_port: 0,
                timeout_secs,
                follow_redirects,
            }
        } else {
            Self {
                proxy_mode: settings.proxy_mode,
                proxy_host: host.to_owned(),
                proxy_port: settings.proxy_port,
                timeout_secs,
                follow_redirects,
            }
        }
    }
}

pub(super) static AGENT_POOL: LazyLock<Mutex<HashMap<AgentCacheKey, Arc<ureq::Agent>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(super) fn build_proxy_uri(mode: ProxyMode, host: &str, port: u16) -> Result<String, String> {
    let trimmed = host.trim();
    if trimmed.is_empty() || port == 0 {
        return Err(msg("ErrInvalidProxyConfig").to_owned());
    }
    if trimmed.contains("://")
        || trimmed
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '/' | '?' | '#' | '@'))
    {
        return Err(msg("ErrInvalidProxyConfig").to_owned());
    }
    let scheme = match mode {
        ProxyMode::Http => "http",
        ProxyMode::Socks5 => "socks5",
        ProxyMode::None => return Err(msg("ErrInvalidProxyConfig").to_owned()),
    };
    let host_part = if trimmed.contains(':') && !trimmed.starts_with('[') {
        if trimmed.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(msg("ErrInvalidProxyConfig").to_owned());
        }
        format!("[{trimmed}]")
    } else {
        trimmed.to_owned()
    };
    Ok(format!("{scheme}://{host_part}:{port}"))
}

fn build_agent_uncached(key: &AgentCacheKey) -> Result<ureq::Agent, String> {
    let base_secs = key.timeout_secs.max(1);
    let connect_secs = base_secs.min(15);
    let recv_resp_secs = base_secs.min(60);
    let recv_body_secs = base_secs.saturating_mul(2).clamp(base_secs, 60);
    let mut cfg = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(connect_secs)))
        .timeout_recv_response(Some(Duration::from_secs(recv_resp_secs)))
        .timeout_recv_body(Some(Duration::from_secs(recv_body_secs)))
        .http_status_as_error(false);
    if !key.follow_redirects {
        cfg = cfg.max_redirects(0);
    }
    if key.proxy_mode != ProxyMode::None {
        let uri = build_proxy_uri(key.proxy_mode, &key.proxy_host, key.proxy_port)?;
        let proxy = ureq::Proxy::new(&uri)
            .map_err(|e| msgf("ErrInvalidProxyConfigDetail", &[("err", &e.to_string())]))?;
        cfg = cfg.proxy(Some(proxy));
        // Upstream proxies perform DNS resolution remotely; literal SSRF checks stay active.
        Ok(cfg.build().into())
    } else {
        cfg = cfg.proxy(None);
        // Pin DNS resolution through SafeResolver so validated IPs pass straight to DefaultConnector.
        Ok(ureq::Agent::with_parts(
            cfg.build(),
            DefaultConnector::default(),
            SafeResolver,
        ))
    }
}

#[cfg(test)]
pub(super) fn get_or_build_agent_arc(
    settings: &AppSettings,
    timeout_secs: u64,
) -> Result<Arc<ureq::Agent>, String> {
    get_or_build_agent_arc_ex(settings, timeout_secs, true)
}

fn get_or_build_agent_arc_ex(
    settings: &AppSettings,
    timeout_secs: u64,
    follow_redirects: bool,
) -> Result<Arc<ureq::Agent>, String> {
    let key = AgentCacheKey::from_settings(settings, timeout_secs, follow_redirects);
    if let Some(existing) = AGENT_POOL.lock().get(&key).cloned() {
        return Ok(existing);
    }
    let built = Arc::new(build_agent_uncached(&key)?);
    let mut pool = AGENT_POOL.lock();
    if let Some(existing) = pool.get(&key).cloned() {
        return Ok(existing);
    }
    if pool.len() >= MAX_CACHED_AGENTS {
        pool.clear();
    }
    pool.insert(key, Arc::clone(&built));
    Ok(built)
}

pub(super) fn get_agent_no_redirect(
    settings: &AppSettings,
    timeout_secs: u64,
) -> Result<ureq::Agent, String> {
    Ok((*get_or_build_agent_arc_ex(settings, timeout_secs, false)?).clone())
}

pub(super) fn utc8_date_string() -> String {
    let utc = chrono::Utc::now() + chrono::Duration::hours(8);
    utc.format("%Y.%m.%d").to_string()
}

pub(in crate::source) fn encode_query_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(super) fn build_url(host: &str, path: &str, params: &[(&str, &str)]) -> String {
    let mut url = format!("https://{host}{path}");
    if !params.is_empty() {
        url.push('?');
        for (i, (k, v)) in params.iter().enumerate() {
            if i > 0 {
                url.push('&');
            }
            url.push_str(&encode_query_component(k));
            url.push('=');
            url.push_str(&encode_query_component(v));
        }
    }
    url
}

pub(in crate::source) fn unwrap_results(body: &str) -> Result<Value, String> {
    let root: Value =
        serde_json::from_str(body).map_err(|e| msgf("ErrJsonParse", &[("err", &e.to_string())]))?;
    let code = root.get("code").and_then(Value::as_i64).unwrap_or(-1);
    if code != 200 {
        let msg_text = root
            .get("message")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                root.get("results")
                    .and_then(|r| r.get("detail"))
                    .and_then(Value::as_str)
            })
            .unwrap_or_else(|| msg("ErrApiError"));
        return Err(format!("{msg_text} (code={code})"));
    }
    root.get("results")
        .cloned()
        .ok_or_else(|| msg("ErrApiEmptyResults").to_owned())
}
