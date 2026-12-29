//! Headers are believed only as far as config trusts proxies. Else socket address.

use std::net::{IpAddr, SocketAddr};
use std::sync::Once;

use httparse::Header;
use tracing::warn;

use crate::config::{AnalyticsConfig, TrustedProxyMode};

pub fn extract_client_ip(
    headers: &[Header<'_>],
    socket_addr: IpAddr,
    config: &AnalyticsConfig,
) -> IpAddr {
    match config.trusted_proxy_mode {
        TrustedProxyMode::Cloudflare => cloudflare(headers).unwrap_or_else(|| {
            // Once: whoever reaches this port directly must not fill log.
            static TOLD: Once = Once::new();
            TOLD.call_once(|| {
                warn!("CF-Connecting-IP header missing in Cloudflare mode, using socket address");
            });
            socket_addr
        }),
        TrustedProxyMode::Standard => standard(headers, config).unwrap_or(socket_addr),
        TrustedProxyMode::None => socket_addr,
    }
}

fn cloudflare(headers: &[Header<'_>]) -> Option<IpAddr> {
    let header = headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("cf-connecting-ip"))?;
    std::str::from_utf8(header.value).ok()?.trim().parse().ok()
}

/// Proxies write `X-Forwarded-For` and pass client's own `Forwarded` on, so that one comes second.
fn standard(headers: &[Header<'_>], config: &AnalyticsConfig) -> Option<IpAddr> {
    let mut hops = from_right(headers, "x-forwarded-for").peekable();
    if hops.peek().is_some() {
        client(hops.map(address), config)
    } else {
        let hops = from_right(headers, "forwarded");
        client(hops.map(|hop| address(sender(hop)?)), config)
    }
}

/// List elements, last line first: some proxies add line of their own below client's.
fn from_right<'a>(headers: &'a [Header<'a>], name: &'static str) -> impl Iterator<Item = &'a [u8]> {
    headers
        .iter()
        .rev()
        .filter(move |header| header.name.eq_ignore_ascii_case(name))
        .flat_map(|header| header.value.rsplit(|&byte| byte == b','))
        .map(<[u8]>::trim_ascii)
        .filter(|element| !element.is_empty())
}

/// From right, nearest first: skip trusted proxies, first other address = client.
/// All trusted: leftmost = who started. Unreadable hop: nobody vouches for what is left of it.
fn client(hops: impl Iterator<Item = Option<IpAddr>>, config: &AnalyticsConfig) -> Option<IpAddr> {
    let mut client = None;
    for (index, hop) in hops.enumerate() {
        let ip = hop?;
        client = Some(ip);
        let trusted = match config.num_trusted_proxies {
            Some(count) => index < count,
            None => config
                .trusted_proxies
                .iter()
                .any(|range| range.contains(&ip)),
        };
        if !trusted {
            break;
        }
    }
    client
}

/// `for` of RFC 7239 element, such as `for="[2001:db8::1]:80";proto=https`.
fn sender(element: &[u8]) -> Option<&[u8]> {
    element.split(|&byte| byte == b';').find_map(|pair| {
        let (name, value) = pair.trim_ascii().split_at_checked(4)?;
        let quoted = value
            .strip_prefix(b"\"")
            .and_then(|v| v.strip_suffix(b"\""));
        name.eq_ignore_ascii_case(b"for=")
            .then_some(quoted.unwrap_or(value))
    })
}

/// With or without port, IPv6 with or without brackets.
fn address(node: &[u8]) -> Option<IpAddr> {
    let node = std::str::from_utf8(node).ok()?;
    let bare = || node.strip_prefix('[')?.strip_suffix(']')?.parse().ok();
    let ip: IpAddr = node
        .parse()
        .ok()
        .or_else(|| Some(node.parse::<SocketAddr>().ok()?.ip()))
        .or_else(bare)?;
    Some(ip.to_canonical())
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

    const PEER: &str = "192.168.1.1";

    fn config(mode: TrustedProxyMode) -> AnalyticsConfig {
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

    fn client_of(lines: &[(&str, &str)], config: &AnalyticsConfig) -> String {
        let headers: Vec<_> = lines
            .iter()
            .map(|(name, value)| Header {
                name,
                value: value.as_bytes(),
            })
            .collect();
        extract_client_ip(&headers, PEER.parse().unwrap(), config).to_string()
    }

    #[test]
    fn header_counts_only_in_its_mode() {
        let lines = [
            ("CF-Connecting-IP", "203.0.113.1"),
            ("X-Forwarded-For", "203.0.113.2"),
        ];
        let of = |mode| client_of(&lines, &config(mode));
        assert_eq!(of(TrustedProxyMode::None), PEER);
        assert_eq!(of(TrustedProxyMode::Cloudflare), "203.0.113.1");
        assert_eq!(of(TrustedProxyMode::Standard), "203.0.113.2");
        let none = client_of(&[], &config(TrustedProxyMode::Cloudflare));
        assert_eq!(none, PEER);
    }

    #[test]
    fn reads_every_form_of_address() {
        let config = config(TrustedProxyMode::Standard);
        for (text, ip) in [
            ("203.0.113.1", "203.0.113.1"),
            ("203.0.113.1:4711", "203.0.113.1"),
            ("2001:db8::9", "2001:db8::9"),
            ("[2001:db8::9]", "2001:db8::9"),
            ("[2001:db8::9]:4711", "2001:db8::9"),
            ("::ffff:203.0.113.1", "203.0.113.1"),
            ("unknown", PEER),
            ("_hidden", PEER),
        ] {
            assert_eq!(client_of(&[("x-forwarded-for", text)], &config), ip);
            for line in [
                format!("for={text}"),
                format!("for=\"{text}\""),
                format!("proto=https; For=\"{text}\";by=10.0.0.1"),
            ] {
                assert_eq!(client_of(&[("forwarded", &line)], &config), ip, "{line}");
            }
        }
    }

    #[test]
    fn client_cannot_choose_its_address() {
        let config = config(TrustedProxyMode::Standard);
        for lines in [
            // proxy appends
            &[("X-Forwarded-For", "6.6.6.6, 203.0.113.1")][..],
            // proxy adds line
            &[
                ("X-Forwarded-For", "6.6.6.6"),
                ("X-Forwarded-For", "203.0.113.1"),
            ],
            // proxy does not know `Forwarded`
            &[
                ("Forwarded", "for=6.6.6.6"),
                ("X-Forwarded-For", "203.0.113.1"),
            ],
            &[("Forwarded", "for=6.6.6.6, for=203.0.113.1")],
            &[("Forwarded", "for=\"6.6.6.6, for=203.0.113.1")],
        ] {
            assert_eq!(client_of(lines, &config), "203.0.113.1", "{lines:?}");
        }
        let hidden = [("X-Forwarded-For", "6.6.6.6, unknown")];
        assert_eq!(client_of(&hidden, &config), PEER);
    }

    #[test]
    fn skips_trusted_proxies_from_the_right() {
        let standard = || config(TrustedProxyMode::Standard);
        let by_range = AnalyticsConfig {
            trusted_proxies: vec!["192.168.0.0/16".parse().unwrap()],
            ..standard()
        };
        let by_count = AnalyticsConfig {
            num_trusted_proxies: Some(1),
            ..standard()
        };
        for (chain, range, count) in [
            (
                "6.6.6.6, 198.51.100.1, 192.168.1.5",
                "198.51.100.1",
                "198.51.100.1",
            ),
            (
                "192.168.1.100, 192.168.1.101",
                "192.168.1.100",
                "192.168.1.100",
            ),
            ("192.168.1.5", "192.168.1.5", "192.168.1.5"),
            ("6.6.6.6, unknown, 192.168.1.5", PEER, PEER),
        ] {
            let lines = [("X-Forwarded-For", chain)];
            assert_eq!(client_of(&lines, &by_range), range, "{chain}");
            assert_eq!(client_of(&lines, &by_count), count, "{chain}");
        }
    }

    #[test]
    fn anonymizes_to_network() {
        let of = |ip: &str| anonymize_ip(ip.parse().unwrap()).to_string();
        assert_eq!(of("192.168.1.100"), "192.168.1.0");
        assert_eq!(of("2001:db8::1234:5678"), "2001:db8::");
    }
}
