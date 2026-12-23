use anyhow::{Context, Result};
use maxminddb::{geoip2, Mmap, Reader};
use std::net::IpAddr;
use std::sync::Arc;

use crate::analytics::models::GeoLocation;

pub struct GeoIpService {
    city_reader: Option<Arc<Reader<Mmap>>>,
    asn_reader: Option<Arc<Reader<Mmap>>>,
}

impl GeoIpService {
    pub fn new(city_path: Option<&str>, asn_path: Option<&str>) -> Result<Self> {
        let city_reader = if let Some(path) = city_path {
            let reader = unsafe { Reader::open_mmap(path) }
                .with_context(|| format!("Failed to open GeoIP City database at {}", path))?;
            Some(Arc::new(reader))
        } else {
            None
        };

        let asn_reader = if let Some(path) = asn_path {
            let reader = unsafe { Reader::open_mmap(path) }
                .with_context(|| format!("Failed to open GeoIP ASN database at {}", path))?;
            Some(Arc::new(reader))
        } else {
            None
        };

        Ok(Self {
            city_reader,
            asn_reader,
        })
    }

    pub fn lookup(&self, ip: IpAddr) -> GeoLocation {
        let ip_version = match ip {
            IpAddr::V4(_) => 4,
            IpAddr::V6(_) => 6,
        };

        let mut geo_location = GeoLocation {
            ip_version,
            ..Default::default()
        };

        if let Some(ref reader) = self.city_reader {
            let mut extracted = false;

            if let Ok(result) = reader.lookup(ip) {
                if let Ok(Some(city)) = result.decode::<geoip2::City>() {
                    self.extract_from_city(&city, &mut geo_location);
                    extracted = true;
                }

                // Country database has no City record.
                if !extracted {
                    if let Ok(Some(country)) = result.decode::<geoip2::Country>() {
                        self.extract_from_country(&country, &mut geo_location);
                    }
                }
            }
        }

        if let Some(ref reader) = self.asn_reader {
            if let Ok(result) = reader.lookup(ip) {
                if let Ok(Some(asn)) = result.decode::<geoip2::Asn>() {
                    geo_location.asn = asn.autonomous_system_number;
                    geo_location.asn_org =
                        asn.autonomous_system_organization.map(|s| s.to_string());
                }
            }
        }

        geo_location
    }

    fn extract_from_city(&self, city: &geoip2::City, geo_location: &mut GeoLocation) {
        geo_location.country_code = city.country.iso_code.map(|s| s.to_string());
        geo_location.country_name = city.country.names.english.map(|s| s.to_string());

        if let Some(subdivision) = city.subdivisions.first() {
            geo_location.region = subdivision.names.english.map(|s| s.to_string());
        }

        geo_location.city = city.city.names.english.map(|s| s.to_string());
    }

    fn extract_from_country(&self, country: &geoip2::Country, geo_location: &mut GeoLocation) {
        geo_location.country_code = country.country.iso_code.map(|s| s.to_string());
        geo_location.country_name = country.country.names.english.map(|s| s.to_string());
    }
}

impl Clone for GeoIpService {
    fn clone(&self) -> Self {
        Self {
            city_reader: self.city_reader.clone(),
            asn_reader: self.asn_reader.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_geoip_service_creation_invalid_path() {
        let result = GeoIpService::new(Some("/nonexistent/path.mmdb"), None);
        assert!(result.is_err());
    }

    #[test]
    fn test_geoip_service_creation_no_databases() {
        let result = GeoIpService::new(None, None);
        assert!(result.is_ok());
    }
}
