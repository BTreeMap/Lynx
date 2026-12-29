use serde::{Deserialize, Serialize};

use super::AnalyticsKey;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct AnalyticsEntry {
    pub short_code: String,
    pub time_bucket: i64,
    pub country_code: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
    pub asn: Option<i64>,
    pub ip_version: i32,
    pub visit_count: i64,
}

impl AnalyticsEntry {
    pub fn new(key: &AnalyticsKey, visit_count: i64) -> Self {
        let own = |name: Option<&str>| name.map(str::to_owned);
        Self {
            short_code: key.short_code.to_string(),
            time_bucket: key.time_bucket,
            country_code: own(key.place.country),
            region: own(key.place.region),
            city: own(key.place.city),
            asn: key.place.asn.map(i64::from),
            ip_version: key.place.ip_version.into(),
            visit_count,
        }
    }

    /// Same link, hour and place.
    pub fn is_of(&self, key: &AnalyticsKey) -> bool {
        self.time_bucket == key.time_bucket
            && *self.short_code == *key.short_code
            && self.ip_version == i32::from(key.place.ip_version)
            && self.asn == key.place.asn.map(i64::from)
            && self.country_code.as_deref() == key.place.country
            && self.region.as_deref() == key.place.region
            && self.city.as_deref() == key.place.city
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnalyticsGroupBy {
    Country,
    Region,
    City,
    Asn,
    Hour,
    Day,
}

/// `None`: not known.
#[derive(Debug, Clone, Copy, Default)]
pub struct Common<'a> {
    pub time_bucket: i64,
    pub country_code: Option<&'a str>,
    pub region: Option<&'a str>,
    pub city: Option<&'a str>,
    pub asn: Option<i64>,
}

const UNKNOWN: &str = "Unknown";

impl AnalyticsGroupBy {
    /// Same for stored visits and waiting ones, so group keeps its name.
    pub fn name(self, common: &Common<'_>) -> String {
        let place = |parts: &[Option<&str>]| {
            if parts.iter().all(Option::is_none) {
                return UNKNOWN.to_owned();
            }
            let parts: Vec<_> = parts.iter().map(|part| part.unwrap_or(UNKNOWN)).collect();
            parts.join(", ")
        };
        match self {
            Self::Country => place(&[common.country_code]),
            Self::Region => place(&[common.region, common.country_code]),
            Self::City => place(&[common.city, common.region, common.country_code]),
            Self::Asn => common.asn.map_or(UNKNOWN.to_owned(), |asn| asn.to_string()),
            Self::Hour => common.time_bucket.to_string(),
            Self::Day => (common.time_bucket / 86_400 * 86_400).to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AnalyticsAggregate {
    pub dimension: String,
    pub visit_count: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_named_from_the_smallest_part_up() {
        let toronto = Common {
            country_code: Some("CA"),
            region: Some("Ontario"),
            city: Some("Toronto"),
            asn: Some(812),
            ..Common::default()
        };
        let part = Common {
            city: None,
            ..toronto
        };
        let nowhere = Common::default();

        for (group_by, common, name) in [
            (AnalyticsGroupBy::Country, toronto, "CA"),
            (AnalyticsGroupBy::Region, toronto, "Ontario, CA"),
            (AnalyticsGroupBy::City, toronto, "Toronto, Ontario, CA"),
            (AnalyticsGroupBy::Asn, toronto, "812"),
            (AnalyticsGroupBy::City, part, "Unknown, Ontario, CA"),
            (AnalyticsGroupBy::Country, nowhere, "Unknown"),
            (AnalyticsGroupBy::City, nowhere, "Unknown"),
            (AnalyticsGroupBy::Asn, nowhere, "Unknown"),
        ] {
            assert_eq!(group_by.name(&common), name);
        }
    }
}
