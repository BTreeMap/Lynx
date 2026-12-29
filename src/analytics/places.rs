use std::collections::HashMap;
use std::net::IpAddr;

use anyhow::{Context, Result};
use maxminddb::{path, Mmap, PathElement, Reader};

/// `None`: not known. Names stand in file, which stays mapped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Place {
    pub country: Option<&'static str>,
    pub region: Option<&'static str>,
    pub city: Option<&'static str>,
    pub asn: Option<u32>,
    pub ip_version: u8,
}

/// MaxMind databases: City or Country, and ASN.
#[derive(Default)]
pub struct Places {
    city: Option<&'static Reader<Mmap>>,
    asn: Option<&'static Reader<Mmap>>,
    /// By offset of record in file: thousands of networks share one, and reading it is most of work.
    read: HashMap<usize, Place>,
}

impl Places {
    pub fn open(city: Option<&str>, asn: Option<&str>) -> Result<Self> {
        let open = |path: Option<&str>| -> Result<Option<&'static Reader<Mmap>>> {
            let Some(path) = path else { return Ok(None) };
            // SAFETY: operator replaces file, never writes into it
            let reader = unsafe { Reader::open_mmap(path) }
                .with_context(|| format!("cannot open GeoIP database {path}"))?;
            // Once per process, for as long as it runs.
            Ok(Some(Box::leak(Box::new(reader))))
        };
        Ok(Self {
            city: open(city)?,
            asn: open(asn)?,
            read: HashMap::new(),
        })
    }

    pub fn of(&mut self, ip: IpAddr) -> Place {
        let found = self.city.and_then(|reader| reader.lookup(ip).ok());
        let place = found.and_then(|found| {
            let place = || {
                let name = |path: &[PathElement<'_>]| found.decode_path(path).ok().flatten();
                Place {
                    country: name(&path!["country", "iso_code"]),
                    region: name(&path!["subdivisions", 0, "names", "en"]),
                    city: name(&path!["city", "names", "en"]),
                    ..Place::default()
                }
            };
            Some(*self.read.entry(found.offset()?).or_insert_with(place))
        });
        let asn = self.asn.and_then(|reader| {
            let network = reader.lookup(ip).ok()?;
            network
                .decode_path(&path!["autonomous_system_number"])
                .ok()?
        });
        Place {
            asn,
            ip_version: if ip.is_ipv4() { 4 } else { 6 },
            ..place.unwrap_or_default()
        }
    }
}
