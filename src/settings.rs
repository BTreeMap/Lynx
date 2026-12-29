//! Same file in Lynx, Serval and Eider. How they read settings from the environment. Which there are stands in
//! `docs/operations.md`, and [`tests::are_as_documented`] holds an app against that table.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::str::FromStr;

use anyhow::{Context, Result};
use tokio::net::TcpSocket;

/// Looks variables up. Empty one counts as unset, whatever it is for.
pub struct Settings<F>(pub F);

pub fn from_env() -> Settings<impl Fn(&str) -> Option<String>> {
    Settings(|name: &str| std::env::var(name).ok())
}

impl<F: Fn(&str) -> Option<String>> Settings<F> {
    pub fn text(&self, name: &str) -> Option<String> {
        let text = (self.0)(name)?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// Byte for byte, spaces too: another key, and what this one has signed is worth nothing.
    pub fn secret(&self, name: &str) -> Option<String> {
        (self.0)(name).filter(|secret| !secret.trim().is_empty())
    }

    pub fn required(&self, name: &str) -> Result<String> {
        let text = self.text(name);
        text.with_context(|| format!("{name} must be set"))
    }

    /// Value that does not parse stops start.
    pub fn parsed<T>(&self, name: &str) -> Result<Option<T>>
    where
        T: FromStr<Err: std::error::Error + Send + Sync + 'static>,
    {
        let Some(text) = self.text(name) else {
            return Ok(None);
        };
        let value = text.parse().map(Some);
        value.with_context(|| format!("{name} is '{text}'"))
    }

    /// To listen at. Unset: `port` on every interface.
    pub fn address(&self, name: &str, port: u16) -> Result<SocketAddr> {
        let address = match self.text(name) {
            Some(text) => {
                let hint = || format!("{name} is '{text}'; write it like [::]:{port}");
                text.parse().with_context(hint)?
            }
            None => (Ipv6Addr::UNSPECIFIED, port).into(),
        };
        Ok(or_ipv4(address))
    }
}

/// `[::]` takes IPv4 too, but fails on kernel without IPv6.
fn or_ipv4(address: SocketAddr) -> SocketAddr {
    if address.ip() == Ipv6Addr::UNSPECIFIED && TcpSocket::new_v6().is_err() {
        return (Ipv4Addr::UNSPECIFIED, address.port()).into();
    }
    address
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};
    use std::net::{TcpListener, TcpStream};

    use super::*;

    type Values = BTreeMap<&'static str, &'static str>;
    pub type Lookup<'a> = &'a dyn Fn(&str) -> Option<String>;

    /// Names and defaults in the guide's table.
    fn documented() -> impl Iterator<Item = (&'static str, &'static str)> {
        let is_setting = |name: &str| {
            name != "RUST_LOG" && name.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
        };
        let rows = include_str!("../docs/operations.md").lines();
        rows.filter_map(|row| row.strip_prefix("| `")?.split_once("` | "))
            .filter(move |(name, _)| is_setting(name))
            .map(|(name, rest)| (name, rest.split(" | ").next().unwrap()))
    }

    /// Each setting at its default, or empty, is as good as unset. One that must be set is named when it is not. App asks for
    /// all that the guide has, and for no other. `deployments`: what each sets, enough for app to ask for everything. `read`:
    /// all that app takes from its settings, as text.
    pub fn are_as_documented(
        deployments: &[&[(&'static str, &'static str)]],
        read: impl Fn(Settings<Lookup>) -> Result<String>,
    ) {
        let asked = RefCell::<BTreeSet<String>>::default();
        let read = |values: &Values| {
            read(Settings(&|name| {
                asked.borrow_mut().insert(name.to_owned());
                values.get(name).map(|value| (*value).to_owned())
            }))
        };
        for given in deployments {
            let given: Values = given.iter().copied().collect();
            let unset = read(&given).unwrap();
            for (name, default) in documented() {
                let with = |value| {
                    let mut values = given.clone();
                    values.insert(name, value);
                    read(&values)
                };
                if !given.contains_key(name) {
                    assert_eq!(with(" ").unwrap(), unset, "{name} is empty");
                    let literal = default.strip_prefix('`').and_then(|d| d.strip_suffix('`'));
                    if let Some(default) = literal.filter(|default| !default.contains('`')) {
                        assert_eq!(with(default).unwrap(), unset, "{name} is {default}");
                    }
                } else if default.starts_with("required") {
                    let refusal = with(" ").unwrap_err().to_string();
                    assert_eq!(refusal, format!("{name} must be set"));
                }
            }
        }
        let known = documented().map(|(name, _)| name.to_owned()).collect();
        assert_eq!(asked.into_inner(), known);
    }

    #[test]
    fn a_secret_is_taken_as_it_is() {
        for (secret, taken) in [
            ("a b", true),
            (" a b \n", true),
            (" \n", false),
            ("", false),
        ] {
            let settings = Settings(|_: &str| Some(secret.to_owned()));
            assert_eq!(settings.secret("X"), taken.then(|| secret.to_owned()));
        }
    }

    #[test]
    fn every_interface_takes_ipv4_and_ipv6_if_there_is_one() {
        let listener = TcpListener::bind(or_ipv4("[::]:0".parse().unwrap())).unwrap();
        let port = listener.local_addr().unwrap().port();
        TcpStream::connect(("127.0.0.1", port)).unwrap();
        if TcpListener::bind("[::1]:0").is_ok() {
            TcpStream::connect(("::1", port)).unwrap();
        }
    }

    #[test]
    fn a_chosen_address_is_kept() {
        for text in ["127.0.0.1:8080", "0.0.0.0:8080", "[::1]:8080"] {
            let settings = Settings(|_: &str| Some(text.to_owned()));
            assert_eq!(settings.address("X", 1).unwrap(), text.parse().unwrap());
        }
        let refusal = Settings(|_: &str| Some("8080".to_owned())).address("X", 3000);
        assert_eq!(
            refusal.unwrap_err().to_string(),
            "X is '8080'; write it like [::]:3000"
        );
    }
}
