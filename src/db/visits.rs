use clap::ValueEnum;
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder, Result};

use crate::analytics::{
    AnalyticsAggregate, AnalyticsEntry, AnalyticsGroupBy, AnalyticsKey, Common,
};
use crate::tally::Sums;

pub async fn add(db: &PgPool, visits: &Sums<AnalyticsKey>) -> Result<()> {
    let size = visits.len();
    let mut short_codes: Vec<&str> = Vec::with_capacity(size);
    let mut time_buckets = Vec::with_capacity(size);
    let mut countries = Vec::with_capacity(size);
    let mut regions = Vec::with_capacity(size);
    let mut cities = Vec::with_capacity(size);
    let mut asns = Vec::with_capacity(size);
    let mut ip_versions = Vec::with_capacity(size);
    let mut counts = Vec::with_capacity(size);
    for (key, count) in visits {
        let place = &key.place;
        short_codes.push(&key.short_code);
        time_buckets.push(key.time_bucket);
        countries.push(place.country);
        regions.push(place.region);
        cities.push(place.city);
        asns.push(place.asn.map(i64::from));
        ip_versions.push(i32::from(place.ip_version));
        counts.push(*count);
    }

    let add = sqlx::query(
        "INSERT INTO visits (short_code, time_bucket, country_code, region, city, asn,
                             ip_version, visit_count)
         SELECT * FROM UNNEST($1::text[], $2::bigint[], $3::text[], $4::text[],
                              $5::text[], $6::bigint[], $7::integer[], $8::bigint[])
         ON CONFLICT (short_code, time_bucket, country_code, region, city, asn, ip_version)
         DO UPDATE SET visit_count = visits.visit_count + EXCLUDED.visit_count",
    )
    .bind(short_codes)
    .bind(time_buckets)
    .bind(countries)
    .bind(regions)
    .bind(cities)
    .bind(asns)
    .bind(ip_versions)
    .bind(counts);
    super::once(db, async |saving| add.execute(saving).await.map(drop)).await
}

/// Unix seconds, both ends included.
#[derive(Debug, Clone, Copy, Default)]
pub struct Period {
    pub start: Option<i64>,
    pub end: Option<i64>,
}

impl Period {
    pub fn holds(self, time: i64) -> bool {
        self.start.is_none_or(|start| start <= time) && self.end.is_none_or(|end| time <= end)
    }
}

fn push_link(query: &mut QueryBuilder<Postgres>, short_code: &str, period: Period) {
    query
        .push(" FROM visits WHERE short_code = ")
        .push_bind(short_code);
    if let Some(start) = period.start {
        query.push(" AND time_bucket >= ").push_bind(start);
    }
    if let Some(end) = period.end {
        query.push(" AND time_bucket <= ").push_bind(end);
    }
}

/// Latest hour first.
pub async fn recent(
    db: &PgPool,
    short_code: &str,
    period: Period,
    limit: i64,
) -> Result<Vec<AnalyticsEntry>> {
    let mut query = QueryBuilder::new(
        "SELECT short_code, time_bucket, country_code, region, city, asn, ip_version, visit_count",
    );
    push_link(&mut query, short_code, period);
    query
        .push(" ORDER BY time_bucket DESC LIMIT ")
        .push_bind(limit);
    query.build_query_as().fetch_all(db).await
}

/// Columns not grouped by are absent.
#[derive(Default, FromRow)]
#[sqlx(default)]
struct Sum {
    time_bucket: i64,
    country_code: Option<String>,
    region: Option<String>,
    city: Option<String>,
    asn: Option<i64>,
    visit_count: i64,
}

/// Most visited first.
pub async fn summed(
    db: &PgPool,
    short_code: &str,
    period: Period,
    group_by: AnalyticsGroupBy,
    limit: i64,
) -> Result<Vec<AnalyticsAggregate>> {
    // Smallest part first: sort mostly ends at first column.
    let (columns, group) = match group_by {
        AnalyticsGroupBy::Country => ("country_code", "1"),
        AnalyticsGroupBy::Region => ("country_code, region", "2, 1"),
        AnalyticsGroupBy::City => ("country_code, region, city", "3, 2, 1"),
        AnalyticsGroupBy::Asn => ("asn", "1"),
        AnalyticsGroupBy::Hour => ("time_bucket", "1"),
        AnalyticsGroupBy::Day => ("time_bucket / 86400 * 86400 AS time_bucket", "1"),
    };
    let mut query = QueryBuilder::new("SELECT ");
    query
        .push(columns)
        .push(", CAST(SUM(visit_count) AS bigint) AS visit_count");
    push_link(&mut query, short_code, period);
    query
        .push(" GROUP BY ")
        .push(group)
        // Then by name: else equals change places, or fall out, from read to read.
        .push(" ORDER BY visit_count DESC, ")
        .push(group)
        .push(" LIMIT ")
        .push_bind(limit);
    let sums: Vec<Sum> = query.build_query_as().fetch_all(db).await?;
    Ok(sums
        .into_iter()
        .map(|sum| AnalyticsAggregate {
            dimension: group_by.name(&Common {
                time_bucket: sum.time_bucket,
                country_code: sum.country_code.as_deref(),
                region: sum.region.as_deref(),
                city: sum.city.as_deref(),
                asn: sum.asn,
            }),
            visit_count: sum.visit_count,
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Detail {
    City,
    Region,
    #[value(name = "country_code", alias = "country")]
    Country,
    Asn,
}

/// Drops details of visits before `cutoff`, adds up rows that then say same. (rows taken, rows left)
pub async fn forget(db: &PgPool, cutoff: i64, details: &[Detail]) -> Result<(i64, i64)> {
    // Deleted row has a detail, inserted has none: halves never meet on one key.
    sqlx::query_as(
        "WITH taken AS (
             DELETE FROM visits
             WHERE time_bucket < $1
               AND (($2 AND country_code IS NOT NULL) OR ($3 AND region IS NOT NULL)
                    OR ($4 AND city IS NOT NULL) OR ($5 AND asn IS NOT NULL))
             RETURNING *
         ), left_over AS (
             INSERT INTO visits (short_code, time_bucket, country_code, region, city, asn,
                                 ip_version, visit_count)
             SELECT short_code, time_bucket, CASE WHEN NOT $2 THEN country_code END,
                    CASE WHEN NOT $3 THEN region END, CASE WHEN NOT $4 THEN city END,
                    CASE WHEN NOT $5 THEN asn END, ip_version, SUM(visit_count)
             FROM taken GROUP BY 1, 2, 3, 4, 5, 6, 7
             ON CONFLICT (short_code, time_bucket, country_code, region, city, asn, ip_version)
             DO UPDATE SET visit_count = visits.visit_count + EXCLUDED.visit_count
             RETURNING 1
         )
         SELECT (SELECT COUNT(*) FROM taken), (SELECT COUNT(*) FROM left_over)",
    )
    .bind(cutoff)
    .bind(details.contains(&Detail::Country))
    .bind(details.contains(&Detail::Region))
    .bind(details.contains(&Detail::City))
    .bind(details.contains(&Detail::Asn))
    .fetch_one(db)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::analytics::Place;

    type Names = (
        Option<&'static str>,
        Option<&'static str>,
        Option<&'static str>,
    );

    const TORONTO: Names = (Some("CA"), Some("Ontario"), Some("Toronto"));
    const OTTAWA: Names = (Some("CA"), Some("Ontario"), Some("Ottawa"));
    const PORTLAND: Names = (Some("US"), None, Some("Portland"));
    const HOUR: i64 = 1_698_768_000;

    fn visit(
        time_bucket: i64,
        (country, region, city): Names,
        asn: Option<u32>,
        count: i64,
    ) -> (AnalyticsKey, i64) {
        let place = Place {
            country,
            region,
            city,
            asn,
            ip_version: 4,
        };
        let key = AnalyticsKey {
            short_code: "link".into(),
            time_bucket,
            place,
        };
        (key, count)
    }

    async fn add<const N: usize>(db: &PgPool, visits: [(AnalyticsKey, i64); N]) {
        super::add(db, &visits.into()).await.unwrap();
    }

    async fn counts(db: &PgPool, period: Period) -> Vec<(i64, i64)> {
        let found = recent(db, "link", period, 100).await.unwrap();
        found
            .into_iter()
            .map(|entry| (entry.time_bucket, entry.visit_count))
            .collect()
    }

    async fn sums(db: &PgPool, group_by: AnalyticsGroupBy) -> Vec<(String, i64)> {
        let found = summed(db, "link", Period::default(), group_by, 100)
            .await
            .unwrap();
        found
            .into_iter()
            .map(|sum| (sum.dimension, sum.visit_count))
            .collect()
    }

    #[sqlx::test]
    async fn visits_of_one_hour_and_place_add_up(db: PgPool) {
        add(&db, []).await;
        add(&db, [visit(HOUR, TORONTO, Some(1), 5)]).await;
        let next = [
            visit(HOUR, TORONTO, Some(1), 3),
            visit(HOUR + 3_600, TORONTO, Some(1), 2),
        ];
        add(&db, next).await;

        assert_eq!(
            counts(&db, Period::default()).await,
            [(HOUR + 3_600, 2), (HOUR, 8)]
        );
        assert!(recent(&db, "other", Period::default(), 100)
            .await
            .unwrap()
            .is_empty());
    }

    #[sqlx::test]
    async fn a_period_includes_both_ends(db: PgPool) {
        let hours = [1_000, 2_000, 3_000].map(|hour| visit(hour, TORONTO, Some(1), hour));
        add(&db, hours).await;

        let cases = [
            (Some(2_000), None, vec![(3_000, 3_000), (2_000, 2_000)]),
            (None, Some(2_000), vec![(2_000, 2_000), (1_000, 1_000)]),
            (Some(1_500), Some(2_500), vec![(2_000, 2_000)]),
        ];
        for (start, end, expected) in cases {
            let period = Period { start, end };
            assert_eq!(counts(&db, period).await, expected, "{period:?}");
            let sum = summed(&db, "link", period, AnalyticsGroupBy::Country, 10)
                .await
                .unwrap();
            let total: i64 = expected.iter().map(|(_, count)| count).sum();
            assert_eq!(sum[0].visit_count, total, "{period:?}");
        }
    }

    #[sqlx::test]
    async fn sums_name_what_they_count(db: PgPool) {
        let nowhere = (None, None, None);
        let visits = [
            visit(HOUR, TORONTO, Some(1), 20),
            visit(HOUR + 3_600, OTTAWA, Some(1), 10),
            visit(HOUR + 86_400, PORTLAND, Some(2), 4),
            visit(HOUR, nowhere, None, 1),
        ];
        add(&db, visits).await;

        let named = |sums: &[(&str, i64)]| -> Vec<(String, i64)> {
            sums.iter()
                .map(|(name, n)| (name.to_string(), *n))
                .collect()
        };
        assert_eq!(
            sums(&db, AnalyticsGroupBy::Country).await,
            named(&[("CA", 30), ("US", 4), ("Unknown", 1)])
        );
        assert_eq!(
            sums(&db, AnalyticsGroupBy::Region).await,
            named(&[("Ontario, CA", 30), ("Unknown, US", 4), ("Unknown", 1)])
        );
        assert_eq!(
            sums(&db, AnalyticsGroupBy::City).await,
            named(&[
                ("Toronto, Ontario, CA", 20),
                ("Ottawa, Ontario, CA", 10),
                ("Portland, Unknown, US", 4),
                ("Unknown", 1)
            ])
        );
        assert_eq!(
            sums(&db, AnalyticsGroupBy::Asn).await,
            named(&[("1", 30), ("2", 4), ("Unknown", 1)])
        );
        assert_eq!(
            sums(&db, AnalyticsGroupBy::Hour).await,
            named(&[("1698768000", 21), ("1698771600", 10), ("1698854400", 4)])
        );
        assert_eq!(
            sums(&db, AnalyticsGroupBy::Day).await,
            named(&[("1698710400", 31), ("1698796800", 4)])
        );
    }

    #[sqlx::test]
    async fn a_place_that_is_not_known_is_one_place(db: PgPool) {
        for _ in 0..3 {
            let batch = [
                visit(HOUR, (None, None, None), None, 1),
                visit(HOUR, PORTLAND, None, 2),
            ];
            add(&db, batch).await;
        }

        let mut stored = counts(&db, Period::default()).await;
        stored.sort();
        assert_eq!(stored, [(HOUR, 3), (HOUR, 6)]);
    }

    #[sqlx::test]
    async fn forgetting_keeps_the_hour_and_the_number_of_visits(db: PgPool) {
        let (old, new) = (HOUR, HOUR + 7_200);
        let visits = [
            visit(old, TORONTO, Some(1), 5),
            visit(old, OTTAWA, Some(1), 3),
            visit(old, (Some("CA"), None, None), Some(1), 2),
            visit(old + 3_600, OTTAWA, Some(1), 1),
            visit(new, TORONTO, Some(1), 4),
        ];
        add(&db, visits).await;

        let details = [Detail::City, Detail::Region];
        assert_eq!(forget(&db, new, &details).await.unwrap(), (3, 2));

        let hours = counts(&db, Period::default()).await;
        assert_eq!(hours, [(new, 4), (old + 3_600, 1), (old, 10)]);
        let regions = sums(&db, AnalyticsGroupBy::Region).await;
        assert_eq!(
            regions,
            [
                ("Unknown, CA".to_owned(), 11),
                ("Ontario, CA".to_owned(), 4)
            ]
        );
        assert_eq!(forget(&db, new, &details).await.unwrap(), (0, 0));
        assert_eq!(forget(&db, new + 1, &[]).await.unwrap(), (0, 0));
    }
}
