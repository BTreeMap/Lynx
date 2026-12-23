//! Analytics storage models

use serde::{Deserialize, Serialize};

/// Analytics record stored in database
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

/// What a group of visits has in common; `None` where that is not known.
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
    /// The same for stored visits and for those that wait to be stored, so that
    /// a group keeps its name when they are.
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

/// Aggregated analytics result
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
