//! Headers are believed only as far as config trusts proxies. Else socket address.

use ipnet::IpNet;
use std::net::IpAddr;
use std::str::FromStr;
use tracing::warn;

use crate::config::{AnalyticsConfig, TrustedProxyMode};

pub fn extract_client_ip<'a>(
    headers: &dyn Fn(&str) -> Option<&'a str>,
    socket_addr: IpAddr,
    config: &AnalyticsConfig,
) -> IpAddr {
    match config.trusted_proxy_mode {
        TrustedProxyMode::Cloudflare => extract_cloudflare_ip(headers).unwrap_or_else(|| {
            warn!("CF-Connecting-IP header missing in Cloudflare mode, using socket address");
            socket_addr
        }),
        TrustedProxyMode::Standard => extract_standard_ip(headers, config).unwrap_or(socket_addr),
        TrustedProxyMode::None => socket_addr,
    }
}

fn extract_cloudflare_ip<'a>(headers: &dyn Fn(&str) -> Option<&'a str>) -> Option<IpAddr> {
    headers("cf-connecting-ip").and_then(|s| s.trim().parse::<IpAddr>().ok())
}

fn extract_standard_ip<'a>(
    headers: &dyn Fn(&str) -> Option<&'a str>,
    config: &AnalyticsConfig,
) -> Option<IpAddr> {
    // RFC 7239 before X-Forwarded-For.
    if let Some(ip) = extract_from_forwarded(headers, config) {
        return Some(ip);
    }

    extract_from_x_forwarded_for(headers, config)
}

fn extract_from_forwarded<'a>(
    headers: &dyn Fn(&str) -> Option<&'a str>,
    config: &AnalyticsConfig,
) -> Option<IpAddr> {
    let forwarded = headers("forwarded")?;

    let mut ips = Vec::new();
    for element in forwarded.split(',') {
        for param in element.split(';') {
            let param = param.trim();
            if let Some(value) = param.strip_prefix("for=") {
                let ip_str = value
                    .trim_matches('"')
                    .trim_start_matches('[')
                    .split(']')
                    .next()
                    .unwrap_or(value)
                    .split(':')
                    .next()
                    .unwrap_or(value);

                if let Ok(ip) = ip_str.parse::<IpAddr>() {
                    ips.push(ip);
                }
            }
        }
    }

    if ips.is_empty() {
        return None;
    }

    apply_trust_chain_validation(&ips, config)
}

fn extract_from_x_forwarded_for<'a>(
    headers: &dyn Fn(&str) -> Option<&'a str>,
    config: &AnalyticsConfig,
) -> Option<IpAddr> {
    let xff = headers("x-forwarded-for")?;

    let ips: Vec<IpAddr> = xff
        .split(',')
        .filter_map(|s| s.trim().parse::<IpAddr>().ok())
        .collect();

    if ips.is_empty() {
        return None;
    }

    apply_trust_chain_validation(&ips, config)
}

/// From right, nearest first: skip trusted proxies, first other address = client.
fn apply_trust_chain_validation(ips: &[IpAddr], config: &AnalyticsConfig) -> Option<IpAddr> {
    if ips.is_empty() {
        return None;
    }

    if let Some(num_trusted) = config.num_trusted_proxies {
        if ips.len() > num_trusted {
            return Some(ips[ips.len() - num_trusted - 1]);
        } else {
            // Fewer hops than proxies: leftmost.
            return ips.first().copied();
        }
    }

    if !config.trusted_proxies.is_empty() {
        let trusted_ranges: Vec<IpNet> = config
            .trusted_proxies
            .iter()
            .filter_map(|cidr_str| match IpNet::from_str(cidr_str) {
                Ok(net) => Some(net),
                Err(e) => {
                    warn!(
                        "Invalid CIDR range '{}' in trusted_proxies: {}",
                        cidr_str, e
                    );
                    None
                }
            })
            .collect();

        if trusted_ranges.is_empty() {
            // No range parses: rightmost, written by proxy next to us.
            return ips.last().copied();
        }

        for ip in ips.iter().rev() {
            if !is_ip_in_trusted_ranges(*ip, &trusted_ranges) {
                return Some(*ip);
            }
        }

        // All trusted: leftmost = who started.
        return ips.first().copied();
    }

    // Nothing trusted: rightmost, written by proxy next to us.
    ips.last().copied()
}

fn is_ip_in_trusted_ranges(ip: IpAddr, trusted_ranges: &[IpNet]) -> bool {
    trusted_ranges.iter().any(|range| range.contains(&ip))
}

/// IPv4 keeps /24, IPv6 /48.
pub fn anonymize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(addr) => {
            let octets = addr.octets();
            IpAddr::V4(std::net::Ipv4Addr::new(octets[0], octets[1], octets[2], 0))
        }
        IpAddr::V6(addr) => {
            let segments = addr.segments();
            IpAddr::V6(std::net::Ipv6Addr::new(
                segments[0],
                segments[1],
                segments[2],
                0,
                0,
                0,
                0,
                0,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue};

    fn extract_client_ip(headers: &HeaderMap, socket: IpAddr, config: &AnalyticsConfig) -> IpAddr {
        super::extract_client_ip(
            &|name| headers.get(name).and_then(|value| value.to_str().ok()),
            socket,
            config,
        )
    }

    fn create_config(mode: TrustedProxyMode) -> AnalyticsConfig {
        AnalyticsConfig {
            enabled: true,
            geoip_city_db_path: None,
            geoip_asn_db_path: None,
            ip_anonymization: false,
            trusted_proxy_mode: mode,
            trusted_proxies: vec![],
            num_trusted_proxies: None,
            flush_interval_secs: 60,
        }
    }

    #[test]
    fn test_extract_client_ip_none_mode() {
        let headers = HeaderMap::new();
        let socket_addr: IpAddr = "192.168.1.1".parse().unwrap();
        let config = create_config(TrustedProxyMode::None);

        let result = extract_client_ip(&headers, socket_addr, &config);
        assert_eq!(result, socket_addr);
    }

    #[test]
    fn test_extract_cloudflare_ip() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-connecting-ip", HeaderValue::from_static("203.0.113.1"));
        let socket_addr: IpAddr = "192.168.1.1".parse().unwrap();
        let config = create_config(TrustedProxyMode::Cloudflare);

        let result = extract_client_ip(&headers, socket_addr, &config);
        assert_eq!(result, "203.0.113.1".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn test_extract_x_forwarded_for_basic() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.1, 198.51.100.1"),
        );
        let socket_addr: IpAddr = "192.168.1.1".parse().unwrap();
        let config = create_config(TrustedProxyMode::Standard);

        let result = extract_client_ip(&headers, socket_addr, &config);
        assert_eq!(result, "198.51.100.1".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn test_anonymize_ipv4() {
        let ip: IpAddr = "192.168.1.100".parse().unwrap();
        let anonymized = anonymize_ip(ip);
        assert_eq!(anonymized, "192.168.1.0".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn test_anonymize_ipv6() {
        let ip: IpAddr = "2001:db8::1234:5678".parse().unwrap();
        let anonymized = anonymize_ip(ip);
        assert_eq!(anonymized, "2001:db8::".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn test_x_forwarded_for_with_num_trusted_proxies() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.1, 198.51.100.1, 192.0.2.1"),
        );
        let socket_addr: IpAddr = "192.168.1.1".parse().unwrap();

        let mut config = create_config(TrustedProxyMode::Standard);
        config.num_trusted_proxies = Some(1);

        let result = extract_client_ip(&headers, socket_addr, &config);
        assert_eq!(result, "198.51.100.1".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn test_x_forwarded_for_with_cidr_trust() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.1, 198.51.100.1, 192.168.1.5"),
        );
        let socket_addr: IpAddr = "192.168.1.1".parse().unwrap();

        let mut config = create_config(TrustedProxyMode::Standard);
        config.trusted_proxies = vec!["192.168.0.0/16".to_string()];

        let result = extract_client_ip(&headers, socket_addr, &config);
        assert_eq!(result, "198.51.100.1".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn test_x_forwarded_for_all_trusted() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("192.168.1.100, 192.168.1.101"),
        );
        let socket_addr: IpAddr = "192.168.1.1".parse().unwrap();

        let mut config = create_config(TrustedProxyMode::Standard);
        config.trusted_proxies = vec!["192.168.0.0/16".to_string()];

        let result = extract_client_ip(&headers, socket_addr, &config);
        assert_eq!(result, "192.168.1.100".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn test_forwarded_header_with_cidr_trust() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "forwarded",
            HeaderValue::from_static("for=203.0.113.1, for=192.168.1.5"),
        );
        let socket_addr: IpAddr = "192.168.1.1".parse().unwrap();

        let mut config = create_config(TrustedProxyMode::Standard);
        config.trusted_proxies = vec!["192.168.0.0/16".to_string()];

        let result = extract_client_ip(&headers, socket_addr, &config);
        assert_eq!(result, "203.0.113.1".parse::<IpAddr>().unwrap());
    }
}
