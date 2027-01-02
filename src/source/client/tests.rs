use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::NextTimeout;

use crate::db::models::{AppSettings, ProxyMode};

use super::health::{AGENT_POOL, MAX_CACHED_AGENTS, build_proxy_uri, get_or_build_agent_arc};
use super::security::{
    SafeResolver, is_sensitive_redirect_header, is_valid_host, resolve_redirect_url,
    validate_outbound_url, validate_resolved_addrs,
};

#[test]
fn agent_pool_reuses_by_normalized_proxy_and_timeout_with_bound() {
    let s1 = AppSettings {
        proxy_mode: ProxyMode::None,
        proxy_host: "ignored.example".to_owned(),
        proxy_port: 1080,
        ..Default::default()
    };

    let s2 = AppSettings {
        proxy_mode: ProxyMode::None,
        proxy_host: String::new(),
        proxy_port: 7890,
        ..Default::default()
    };

    let a1 = get_or_build_agent_arc(&s1, 15).unwrap();
    let a2 = get_or_build_agent_arc(&s2, 15).unwrap();
    assert!(
        Arc::ptr_eq(&a1, &a2),
        "direct mode should normalize proxy fields"
    );

    let a_other_timeout = get_or_build_agent_arc(&s1, 25).unwrap();
    assert!(!Arc::ptr_eq(&a1, &a_other_timeout));

    let s_http = AppSettings {
        proxy_mode: ProxyMode::Http,
        proxy_host: " 127.0.0.1 ".to_owned(),
        proxy_port: 7890,
        ..Default::default()
    };

    let mut s_http_trimmed = s_http.clone();
    s_http_trimmed.proxy_host = "127.0.0.1".to_owned();

    let p1 = get_or_build_agent_arc(&s_http, 15).unwrap();
    let p2 = get_or_build_agent_arc(&s_http_trimmed, 15).unwrap();
    assert!(
        Arc::ptr_eq(&p1, &p2),
        "trimmed proxy host should share pooled agent"
    );
    assert!(!Arc::ptr_eq(&a1, &p1));

    for idx in 0..=MAX_CACHED_AGENTS + 4 {
        let s = AppSettings {
            proxy_mode: ProxyMode::Socks5,
            proxy_host: format!("127.0.0.{}", (idx % 200) + 1),
            proxy_port: 10000 + idx as u16,
            ..Default::default()
        };
        let _ = get_or_build_agent_arc(&s, 15).unwrap();
    }
    assert!(AGENT_POOL.lock().len() <= MAX_CACHED_AGENTS);
}

#[test]
fn validates_hosts_proxy_uris_and_ssrf_urls() {
    assert!(is_valid_host("api.copy202601.com"));
    assert!(is_valid_host("example.com:8443"));
    assert!(is_valid_host("[::1]:8080"));
    assert!(is_valid_host("[2001:db8::1]"));
    assert!(is_valid_host("[2001:db8::1]:8443"));
    assert!(!is_valid_host("2001:db8::1"));
    assert!(!is_valid_host("::1"));
    assert!(!is_valid_host(""));
    assert!(!is_valid_host("   "));
    assert!(!is_valid_host("https://api.example.com"));
    assert!(!is_valid_host("api.example.com/path"));
    assert!(!is_valid_host("api.example.com?x=1"));
    assert!(!is_valid_host("api.example.com#frag"));
    assert!(!is_valid_host("user@api.example.com"));
    assert!(!is_valid_host("api example.com"));

    assert_eq!(
        build_proxy_uri(ProxyMode::Http, "::1", 7890).unwrap(),
        "http://[::1]:7890"
    );
    assert_eq!(
        build_proxy_uri(ProxyMode::Socks5, "127.0.0.1", 1080).unwrap(),
        "socks5://127.0.0.1:1080"
    );
    assert!(build_proxy_uri(ProxyMode::Http, "", 7890).is_err());
    assert!(build_proxy_uri(ProxyMode::Http, "127.0.0.1", 0).is_err());

    let bad_proxy = AppSettings {
        proxy_mode: ProxyMode::Http,
        proxy_host: "bad host/path".to_owned(),
        proxy_port: 7890,
        ..Default::default()
    };
    assert!(get_or_build_agent_arc(&bad_proxy, 10).is_err());

    assert!(validate_outbound_url("file:///etc/passwd", false).is_err());
    assert!(validate_outbound_url("http://127.0.0.1/a.png", false).is_err());
    assert!(validate_outbound_url("http://10.0.0.1/a.png", false).is_err());
    assert!(validate_outbound_url("http://169.254.169.254/latest/meta-data", false).is_err());
    assert!(validate_outbound_url("http://[::1]/a.png", false).is_err());
    assert!(validate_outbound_url("http://localhost/a.png", false).is_err());
    assert!(validate_outbound_url("http://localhost./a.png", false).is_err());
    assert!(validate_outbound_url("http://sub.localhost./a.png", false).is_err());
    assert!(validate_outbound_url("https://user@example.com/a.png", false).is_err());
    assert!(validate_outbound_url("https://93.184.216.34/a.png", false).is_ok());

    // Non-standard / numeric / hex / octal / shorthand IPv4 aliases & reserved ranges
    assert!(validate_outbound_url("http://2130706433/a.png", false).is_err());
    assert!(validate_outbound_url("http://0x7f000001/a.png", false).is_err());
    assert!(validate_outbound_url("http://127.1/a.png", false).is_err());
    assert!(validate_outbound_url("http://0177.0.0.1/a.png", false).is_err());
    assert!(validate_outbound_url("http://0x7f.0.0.1/a.png", false).is_err());
    assert!(validate_outbound_url("http://192.0.2.1/a.png", false).is_err());
    assert!(validate_outbound_url("http://198.18.0.1/a.png", false).is_err());
    assert!(validate_outbound_url("http://240.0.0.1/a.png", false).is_err());

    // IPv6 deprecated IPv4-compatible ::/96, NAT64, Teredo, 6to4, docs
    assert!(validate_outbound_url("http://[::127.0.0.1]/a.png", false).is_err());
    assert!(validate_outbound_url("http://[::7f00:1]/a.png", false).is_err());
    assert!(validate_outbound_url("http://[64:ff9b::127.0.0.1]/a.png", false).is_err());
    assert!(validate_outbound_url("http://[64:ff9b::169.254.169.254]/a.png", false).is_err());
    assert!(validate_outbound_url("http://[64:ff9b:1::1]/a.png", false).is_err());
    assert!(validate_outbound_url("http://[2001:0::1]/a.png", false).is_err());
    assert!(validate_outbound_url("http://[2002:7f00:1::]/a.png", false).is_err());
    assert!(validate_outbound_url("http://[2001:db8::1]/a.png", false).is_err());
    assert!(validate_outbound_url("http://[64:ff9b::93.184.216.34]/a.png", false).is_ok());

    // Case-insensitive HTTP/HTTPS schemes and redirect validation (forbids HTTPS->HTTP downgrade)
    assert!(validate_outbound_url("HTTPS://93.184.216.34/a.png", false).is_ok());
    assert!(validate_outbound_url("HTTP://127.0.0.1/a.png", false).is_err());
    assert!(validate_outbound_url("HTTPS://LOCALHOST./a.png", false).is_err());

    assert!(resolve_redirect_url("HTTPS://93.184.216.34/start", "HTTP://93.184.216.34/x").is_err());
    assert!(
        resolve_redirect_url("http://93.184.216.34/start", "http://127.0.0.1/x")
            .is_ok_and(|u| validate_outbound_url(&u, false).is_err())
    );

    let redir_rel = resolve_redirect_url("HTTPS://93.184.216.34/a/b/c", "../d?q=1#frag")
        .expect("should normalize relative redirect and strip fragment");
    assert_eq!(redir_rel, "https://93.184.216.34/a/d?q=1");
    assert!(validate_outbound_url(&redir_rel, false).is_ok());

    let redir_query = resolve_redirect_url("https://93.184.216.34/a/b?old=1", "?new=2#top")
        .expect("should resolve relative query redirect");
    assert_eq!(redir_query, "https://93.184.216.34/a/b?new=2");

    let redir_proto_rel = resolve_redirect_url("HTTPS://93.184.216.34/a", "//localhost./x")
        .expect("should resolve protocol-relative redirect");
    assert_eq!(redir_proto_rel, "https://localhost./x");
    assert!(validate_outbound_url(&redir_proto_rel, false).is_err());
    assert!(is_sensitive_redirect_header("Authorization"));
    assert!(is_sensitive_redirect_header("Cookie"));
    assert!(!is_sensitive_redirect_header("Accept"));
}

#[test]
fn safe_resolver_rejects_blocked_and_mixed_records_and_pins_public_addrs() {
    let make_addrs = |ips: &[IpAddr]| -> ResolvedSocketAddrs {
        let mut v = SafeResolver.empty();
        for &ip in ips {
            v.push(SocketAddr::new(ip, 443));
        }
        v
    };

    // Empty resolution fails with HostNotFound.
    assert!(matches!(
        validate_resolved_addrs(make_addrs(&[])),
        Err(ureq::Error::HostNotFound)
    ));

    // Loopback / private IPv4 and IPv6 rejected.
    let err = validate_resolved_addrs(make_addrs(&[IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))]))
        .expect_err("loopback must be blocked");
    assert!(matches!(
        err,
        ureq::Error::Io(ref io) if io.kind() == std::io::ErrorKind::PermissionDenied
    ));
    assert!(validate_resolved_addrs(make_addrs(&[IpAddr::V6(Ipv6Addr::LOCALHOST)])).is_err());

    // Mixed public + private dual-record response MUST be rejected to prevent bypass.
    let mixed = make_addrs(&[
        IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)),
    ]);
    assert!(validate_resolved_addrs(mixed).is_err());

    // Pure public addresses pass through verbatim (pinned directly for DefaultConnector).
    let public_ip = IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34));
    let ok = validate_resolved_addrs(make_addrs(&[public_ip])).expect("public IP allowed");
    let addrs: Vec<SocketAddr> = ok.iter().copied().collect();
    assert_eq!(addrs, vec![SocketAddr::new(public_ip, 443)]);

    // Pure Fake-IP TUN DNS responses (e.g. Android Clash/Mihomo/sing-box) are allowed.
    let fake_v4 = IpAddr::V4(Ipv4Addr::new(198, 18, 0, 12));
    let fake_v6 = IpAddr::V6("fc00::12".parse().unwrap());
    let fake_mapped = IpAddr::V6("::ffff:198.18.0.12".parse().unwrap());
    assert!(validate_resolved_addrs(make_addrs(&[fake_v4])).is_ok());
    assert!(validate_resolved_addrs(make_addrs(&[fake_v6])).is_ok());
    assert!(validate_resolved_addrs(make_addrs(&[fake_v4, fake_v6])).is_ok());
    assert!(validate_resolved_addrs(make_addrs(&[fake_mapped])).is_ok());

    // Mixing Fake-IP with a real loopback/private address MUST still be rejected.
    let mixed_fake = make_addrs(&[fake_v4, IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))]);
    assert!(validate_resolved_addrs(mixed_fake).is_err());

    // Literal Fake-IP URLs remain blocked before DNS resolution.
    let fake_uri: ureq::http::Uri = "https://198.18.0.1:443/a.png".parse().unwrap();
    let cfg = ureq::config::Config::default();
    let fake_res = SafeResolver.resolve(&fake_uri, &cfg, NextTimeout::default());
    assert!(matches!(
        fake_res,
        Err(ureq::Error::Io(ref io)) if io.kind() == std::io::ErrorKind::PermissionDenied
    ));

    // Direct SafeResolver::resolve blocks localhost/loopback URIs without connecting.
    let uri: ureq::http::Uri = "https://127.0.0.1:443/a.png".parse().unwrap();
    let res = SafeResolver.resolve(&uri, &cfg, NextTimeout::default());
    assert!(matches!(
        res,
        Err(ureq::Error::Io(ref io)) if io.kind() == std::io::ErrorKind::PermissionDenied
    ));
}
