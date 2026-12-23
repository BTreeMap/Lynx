use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoLocation {
    pub country_code: Option<String>,

    pub country_name: Option<String>,

    pub region: Option<String>,

    pub city: Option<String>,

    pub asn: Option<u32>,

    pub asn_org: Option<String>,

    pub ip_version: u8,
}

impl Default for GeoLocation {
    fn default() -> Self {
        Self {
            country_code: None,
            country_name: None,
            region: None,
            city: None,
            asn: None,
            asn_org: None,
            ip_version: 4,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsRecord {
    pub short_code: String,

    pub timestamp: i64,

    pub geo_location: GeoLocation,

    pub client_ip: Option<IpAddr>,
}

#[derive(Debug, Clone)]
pub struct AnalyticsEvent {
    pub short_code: Arc<str>,

    pub timestamp: i64,

    pub client_ip: IpAddr,
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct AnalyticsKey {
    pub short_code: Arc<str>,

    /// Unix time cut to hour.
    pub time_bucket: i64,

    pub country_code: Option<String>,

    pub region: Option<String>,

    pub city: Option<String>,

    pub asn: Option<u32>,

    pub ip_version: u8,
}

impl AnalyticsKey {
    pub fn from_record(record: &AnalyticsRecord) -> Self {
        let time_bucket = (record.timestamp / 3600) * 3600;

        Self {
            short_code: Arc::from(record.short_code.as_str()),
            time_bucket,
            country_code: record.geo_location.country_code.clone(),
            region: record.geo_location.region.clone(),
            city: record.geo_location.city.clone(),
            asn: record.geo_location.asn,
            ip_version: record.geo_location.ip_version,
        }
    }

    pub fn from_event(event: &AnalyticsEvent, geo_location: &GeoLocation) -> Self {
        let time_bucket = (event.timestamp / 3600) * 3600;

        Self {
            short_code: event.short_code.clone(),
            time_bucket,
            country_code: geo_location.country_code.clone(),
            region: geo_location.region.clone(),
            city: geo_location.city.clone(),
            asn: geo_location.asn,
            ip_version: geo_location.ip_version,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AnalyticsValue {
    /// `i64` as in database: no lossy cast.
    pub count: i64,
}
