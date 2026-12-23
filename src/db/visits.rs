use sqlx::{PgPool, Postgres, QueryBuilder, Result};

use crate::analytics::{
    AnalyticsAggregate, AnalyticsEntry, AnalyticsGroupBy, AnalyticsKey, AnalyticsValue,
    DEFAULT_IP_VERSION, DROPPED_DIMENSION_MARKER,
};
use crate::clock::unix_now;

/// Adds counted visits to what is stored. Keys must not repeat.
pub async fn add(db: &PgPool, visits: &[(AnalyticsKey, AnalyticsValue)]) -> Result<()> {
    let size = visits.len();
    let mut short_codes: Vec<&str> = Vec::with_capacity(size);
    let mut time_buckets = Vec::with_capacity(size);
    let mut countries = Vec::with_capacity(size);
    let mut regions = Vec::with_capacity(size);
    let mut cities = Vec::with_capacity(size);
    let mut asns = Vec::with_capacity(size);
    let mut ip_versions = Vec::with_capacity(size);
    let mut counts = Vec::with_capacity(size);
    for (key, value) in visits {
        short_codes.push(&key.short_code);
        time_buckets.push(key.time_bucket);
        countries.push(key.country_code.as_deref());
        regions.push(key.region.as_deref());
        cities.push(key.city.as_deref());
        asns.push(key.asn.map(i64::from));
        ip_versions.push(i32::from(key.ip_version));
        counts.push(value.count);
    }

    sqlx::query(
        "INSERT INTO analytics (short_code, time_bucket, country_code, region, city, asn,
                                ip_version, visit_count, created_at, updated_at)
         SELECT batch.*, $9, $9
         FROM UNNEST($1::text[], $2::bigint[], $3::text[], $4::text[],
                     $5::text[], $6::bigint[], $7::integer[], $8::bigint[]) AS batch
         ON CONFLICT (short_code, time_bucket, country_code, region, city, asn, ip_version)
         DO UPDATE SET visit_count = analytics.visit_count + EXCLUDED.visit_count,
                       updated_at = EXCLUDED.updated_at",
    )
    .bind(short_codes)
    .bind(time_buckets)
    .bind(countries)
    .bind(regions)
    .bind(cities)
    .bind(asns)
    .bind(ip_versions)
    .bind(counts)
    .bind(unix_now())
    .execute(db)
    .await?;
    Ok(())
}

/// Unix seconds, both ends included.
#[derive(Debug, Clone, Copy, Default)]
pub struct Period {
    pub start: Option<i64>,
    pub end: Option<i64>,
}

fn push_link(query: &mut QueryBuilder<Postgres>, short_code: &str, period: Period) {
    query
        .push(" FROM analytics WHERE short_code = ")
        .push_bind(short_code);
    if let Some(start) = period.start {
        query.push(" AND time_bucket >= ").push_bind(start);
    }
    if let Some(end) = period.end {
        query.push(" AND time_bucket <= ").push_bind(end);
    }
}

/// A link's stored counts, latest hour first.
pub async fn recent(
    db: &PgPool,
    short_code: &str,
    period: Period,
    limit: i64,
) -> Result<Vec<AnalyticsEntry>> {
    let mut query = QueryBuilder::new(
        "SELECT id, short_code, time_bucket, country_code, region, city, asn, ip_version,
                visit_count, created_at, updated_at",
    );
    push_link(&mut query, short_code, period);
    query
        .push(" ORDER BY time_bucket DESC LIMIT ")
        .push_bind(limit);
    query.build_query_as().fetch_all(db).await
}

/// A link's visits summed over one dimension, most visited first.
pub async fn summed(
    db: &PgPool,
    short_code: &str,
    period: Period,
    group_by: AnalyticsGroupBy,
    limit: i64,
) -> Result<Vec<AnalyticsAggregate>> {
    let dimension = match group_by {
        AnalyticsGroupBy::Country => "country_code",
        AnalyticsGroupBy::Region => {
            "CASE WHEN region = '<dropped>' THEN region
             ELSE CONCAT(COALESCE(region, 'Unknown'), ', ', COALESCE(country_code, 'Unknown')) END"
        }
        AnalyticsGroupBy::City => {
            "CASE WHEN city = '<dropped>' THEN city
             ELSE CONCAT(COALESCE(city, 'Unknown'), ', ', COALESCE(region, 'Unknown'), ', ',
                         COALESCE(country_code, 'Unknown')) END"
        }
        AnalyticsGroupBy::Asn => "CAST(asn AS text)",
        AnalyticsGroupBy::Hour => "CAST(time_bucket AS text)",
        AnalyticsGroupBy::Day => "CAST((time_bucket / 86400) * 86400 AS text)",
    };
    let mut query = QueryBuilder::new("SELECT ");
    query
        .push(dimension)
        .push(" AS dimension, CAST(SUM(visit_count) AS bigint) AS visit_count");
    push_link(&mut query, short_code, period);
    query
        .push(" AND ")
        .push(dimension)
        .push(" IS NOT NULL GROUP BY 1 ORDER BY visit_count DESC LIMIT ")
        .push_bind(limit);
    query.build_query_as().fetch_all(db).await
}

/// Merges counts older than the retention into one hour and forgets some of their detail.
pub async fn prune(
    db: &PgPool,
    retention_days: i64,
    drop_dimensions: &[String],
) -> Result<(i64, i64)> {
    // Compute cutoff_time and round to the start of an hour
    // This ensures time_bucket is always a valid hourly boundary
    let raw_cutoff_time = unix_now() - (retention_days * 86400);
    let cutoff_time = (raw_cutoff_time / 3600) * 3600;

    // Count old entries before pruning
    let count_query = "SELECT COUNT(*)::BIGINT FROM analytics WHERE time_bucket < $1";
    let old_count: (i64,) = sqlx::query_as(count_query)
        .bind(cutoff_time)
        .fetch_one(db)
        .await?;
    let deleted_count = old_count.0;

    // If no old entries, return early
    if deleted_count == 0 {
        return Ok((0, 0));
    }

    // Build the SELECT clause with dropped dimensions replaced
    let mut select_fields = vec!["short_code".to_string()];

    // Pre-compute dimension checks for efficiency
    let drop_country = drop_dimensions.contains(&"country_code".to_string())
        || drop_dimensions.contains(&"country".to_string());

    // Always set time_bucket to cutoff_time for aggregated entries
    // This ensures they won't be immediately deleted and simplifies logic
    select_fields.push(format!("CAST({} AS BIGINT) as time_bucket", cutoff_time));

    // Add dimension fields with conditional dropping
    for field in &["country_code", "region", "city", "asn", "ip_version"] {
        if drop_dimensions.contains(&field.to_string())
            || (field == &"country_code" && drop_country)
        {
            if field == &"asn" {
                select_fields.push(format!("NULL::BIGINT as {}", field));
            } else if field == &"ip_version" {
                select_fields.push(format!("{} as {}", DEFAULT_IP_VERSION, field));
            } else {
                select_fields.push(format!("'{}'::TEXT as {}", DROPPED_DIMENSION_MARKER, field));
            }
        } else {
            select_fields.push(field.to_string());
        }
    }

    // Build SELECT clause
    let select_clause = select_fields.join(", ");

    // Build GROUP BY clause - use expressions without "as alias" parts
    let group_by_expressions: Vec<String> = select_fields
        .iter()
        .map(|f| {
            // Extract expression before "as" if present, otherwise use the whole field
            if f.contains(" as ") {
                f.split(" as ").next().unwrap().to_string()
            } else {
                f.clone()
            }
        })
        .collect();
    let group_by_clause = group_by_expressions.join(", ");

    let now = unix_now();
    let mut tx = db.begin().await?;

    // Create aggregated entries with time_bucket set to cutoff_time
    // Note: We don't exclude entries at cutoff_time since all old entries
    // should be aggregated together with their new time_bucket value
    let aggregate_query = format!(
        "INSERT INTO analytics (short_code, time_bucket, country_code, region, city, asn, ip_version, visit_count, created_at, updated_at)
         SELECT {}, SUM(visit_count)::BIGINT as visit_count, {} as created_at, {} as updated_at
         FROM analytics
         WHERE time_bucket < $1
         GROUP BY {}",
        select_clause, now, now, group_by_clause
    );

    let insert_result = sqlx::query(sqlx::AssertSqlSafe(aggregate_query))
        .bind(cutoff_time)
        .execute(&mut *tx)
        .await?;

    let inserted_count = insert_result.rows_affected() as i64;

    // Delete old entries
    let delete_query = "DELETE FROM analytics WHERE time_bucket < $1";
    sqlx::query(delete_query)
        .bind(cutoff_time)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok((deleted_count, inserted_count))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Place<'a> = (Option<&'a str>, Option<&'a str>, Option<&'a str>);

    const TORONTO: Place = (Some("CA"), Some("Ontario"), Some("Toronto"));
    const OTTAWA: Place = (Some("CA"), Some("Ontario"), Some("Ottawa"));
    const PORTLAND: Place = (Some("US"), None, Some("Portland"));
    const HOUR: i64 = 1_698_768_000;

    fn visit(
        time_bucket: i64,
        (country, region, city): Place,
        asn: Option<u32>,
        count: i64,
    ) -> (AnalyticsKey, AnalyticsValue) {
        let key = AnalyticsKey {
            short_code: "link".into(),
            time_bucket,
            country_code: country.map(str::to_owned),
            region: region.map(str::to_owned),
            city: city.map(str::to_owned),
            asn,
            ip_version: 4,
        };
        (key, AnalyticsValue { count })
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
        add(&db, &[]).await.unwrap();
        add(&db, &[visit(HOUR, TORONTO, Some(1), 5)]).await.unwrap();
        let next = [
            visit(HOUR, TORONTO, Some(1), 3),
            visit(HOUR + 3_600, TORONTO, Some(1), 2),
        ];
        add(&db, &next).await.unwrap();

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
        add(&db, &hours).await.unwrap();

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
        let dropped = (Some("CA"), Some("<dropped>"), Some("<dropped>"));
        let visits = [
            visit(HOUR, TORONTO, Some(1), 20),
            visit(HOUR + 3_600, OTTAWA, Some(1), 10),
            visit(HOUR + 86_400, PORTLAND, Some(2), 4),
            visit(HOUR, dropped, None, 1),
        ];
        add(&db, &visits).await.unwrap();

        let named = |sums: &[(&str, i64)]| -> Vec<(String, i64)> {
            sums.iter()
                .map(|(name, n)| (name.to_string(), *n))
                .collect()
        };
        assert_eq!(
            sums(&db, AnalyticsGroupBy::Country).await,
            named(&[("CA", 31), ("US", 4)])
        );
        assert_eq!(
            sums(&db, AnalyticsGroupBy::Region).await,
            named(&[("Ontario, CA", 30), ("Unknown, US", 4), ("<dropped>", 1)])
        );
        assert_eq!(
            sums(&db, AnalyticsGroupBy::City).await,
            named(&[
                ("Toronto, Ontario, CA", 20),
                ("Ottawa, Ontario, CA", 10),
                ("Portland, Unknown, US", 4),
                ("<dropped>", 1)
            ])
        );
        assert_eq!(
            sums(&db, AnalyticsGroupBy::Asn).await,
            named(&[("1", 30), ("2", 4)])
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
    async fn pruning_merges_old_visits_and_keeps_their_number(db: PgPool) {
        let old = unix_now() - 40 * 86_400;
        let visits = [
            visit(old, TORONTO, Some(1), 5),
            visit(old + 3_600, OTTAWA, Some(1), 3),
            visit(unix_now(), TORONTO, Some(1), 4),
        ];
        add(&db, &visits).await.unwrap();

        let drop = ["city".to_owned(), "region".to_owned()];
        assert_eq!(prune(&db, 30, &drop).await.unwrap(), (2, 1));
        let left = sums(&db, AnalyticsGroupBy::Region).await;
        assert_eq!(
            left,
            [("<dropped>".to_owned(), 8), ("Ontario, CA".to_owned(), 4)]
        );
    }
}
