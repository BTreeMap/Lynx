use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use anyhow::{Context, Result};
use tokio::net::TcpSocket;

/// Address in variable `name`, else `port` on every interface.
pub fn from_env(name: &str, port: u16) -> Result<SocketAddr> {
    let addr = match std::env::var(name) {
        Ok(text) if !text.is_empty() => text
            .parse()
            .with_context(|| format!("{name} is '{text}'; write it like [::]:{port}"))?,
        _ => (Ipv6Addr::UNSPECIFIED, port).into(),
    };
    Ok(or_ipv4(addr))
}

/// `[::]` takes IPv4 too, but fails on kernel without IPv6.
fn or_ipv4(addr: SocketAddr) -> SocketAddr {
    if addr.ip() == Ipv6Addr::UNSPECIFIED && TcpSocket::new_v6().is_err() {
        return (Ipv4Addr::UNSPECIFIED, addr.port()).into();
    }
    addr
}

/// How browser on this machine reaches it.
pub fn local_url(scheme: &str, addr: SocketAddr) -> String {
    let host = match addr.ip() {
        ip if ip.is_unspecified() => "localhost".to_owned(),
        IpAddr::V6(ip) => format!("[{ip}]"),
        IpAddr::V4(ip) => ip.to_string(),
    };
    match (scheme, addr.port()) {
        ("http", 80) | ("https", 443) => format!("{scheme}://{host}"),
        (_, port) => format!("{scheme}://{host}:{port}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn every_interface_takes_ipv4_with_or_without_ipv6() {
        let addr = or_ipv4("[::]:0".parse().unwrap());
        let listener = TcpListener::bind(addr).unwrap();
        let port = listener.local_addr().unwrap().port();
        TcpStream::connect(("127.0.0.1", port)).unwrap();
    }

    #[test]
    fn a_chosen_address_is_kept() {
        for text in ["127.0.0.1:8080", "0.0.0.0:8080", "[::1]:8080"] {
            let addr = text.parse().unwrap();
            assert_eq!(or_ipv4(addr), addr);
        }
    }

    #[test]
    fn local_urls() {
        for (scheme, addr, url) in [
            ("http", "[::]:3000", "http://localhost:3000"),
            ("http", "0.0.0.0:80", "http://localhost"),
            ("https", "[::1]:443", "https://[::1]"),
            ("https", "127.0.0.1:3000", "https://127.0.0.1:3000"),
        ] {
            assert_eq!(local_url(scheme, addr.parse().unwrap()), url);
        }
    }
}
