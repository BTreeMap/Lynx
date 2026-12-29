use std::net::IpAddr;
use std::sync::Arc;

use super::{Common, Place};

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
    pub place: Place,
}

impl AnalyticsKey {
    pub fn new(short_code: Arc<str>, time: i64, place: Place) -> Self {
        Self {
            short_code,
            time_bucket: time / 3600 * 3600,
            place,
        }
    }

    pub fn common(&self) -> Common<'static> {
        let Place {
            country,
            region,
            city,
            asn,
            ..
        } = self.place;
        Common {
            time_bucket: self.time_bucket,
            country_code: country,
            region,
            city,
            asn: asn.map(i64::from),
        }
    }
}
