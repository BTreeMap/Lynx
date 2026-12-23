//! Integration tests for analytics API endpoints
//!
//! These tests verify that the analytics API endpoints work correctly end-to-end,
//! including the near real-time analytics feature that combines database and
//! in-memory data.

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use lynx::analytics::{AnalyticsAggregator, AnalyticsGroupBy, AnalyticsRollup, IpVersion};
use lynx::storage::{PostgresStorage, Storage};
use serde_json::Value;
use sqlx::PgPool;
use std::sync::Arc;
use support::{api, config, encoded};
use tower::ServiceExt;

mod support;

/// Build an analytics rollup row for tests. `ip_version` is fixed to IPv4,
/// which is what every fixture below exercises.
fn rollup(
    short_code: &str,
    time_bucket: i64,
    country_code: Option<&str>,
    region: Option<&str>,
    city: Option<&str>,
    asn: Option<i64>,
    visit_count: i64,
) -> AnalyticsRollup {
    AnalyticsRollup {
        short_code: short_code.to_string(),
        time_bucket,
        country_code: country_code.map(str::to_string),
        region: region.map(str::to_string),
        city: city.map(str::to_string),
        asn,
        ip_version: IpVersion::V4,
        visit_count,
    }
}

#[sqlx::test]
async fn test_analytics_api_endpoint_basic(pool: PgPool) {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));

    // Create a short URL
    storage
        .create_with_code("test123", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Insert some analytics data
    let time_bucket = 1698768000;
    let records = vec![
        rollup(
            "test123",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("San Francisco"),
            Some(15169),
            5,
        ),
        rollup(
            "test123",
            time_bucket,
            Some("GB"),
            Some("England"),
            Some("London"),
            Some(16509),
            3,
        ),
    ];
    storage.upsert_analytics_batch(records).await.unwrap();

    // Create API router without analytics aggregator
    let app = api(&storage, config(), None).await;

    // Test GET /api/analytics/test123
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/analytics/{}", encoded("test123")))
                .header(header::AUTHORIZATION, "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(json["total"], 2);
    assert!(json["entries"].is_array());
}

#[sqlx::test]
async fn test_analytics_aggregate_api_endpoint(pool: PgPool) {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));

    // Create a short URL
    storage
        .create_with_code("multi", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Insert analytics from multiple countries
    let time_bucket = 1698768000;
    let records = vec![
        rollup(
            "multi",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("SF"),
            Some(15169),
            10,
        ),
        rollup(
            "multi",
            time_bucket,
            Some("GB"),
            Some("England"),
            Some("London"),
            Some(16509),
            5,
        ),
        rollup(
            "multi",
            time_bucket,
            Some("US"),
            Some("NY"),
            Some("NYC"),
            Some(15169),
            3,
        ),
    ];
    storage.upsert_analytics_batch(records).await.unwrap();

    // Create API router without analytics aggregator
    let app = api(&storage, config(), None).await;

    // Test GET /api/analytics/multi/aggregate?group_by=country
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/analytics/{}/aggregate?group_by=country",
                    encoded("multi")
                ))
                .header(header::AUTHORIZATION, "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(json["total"], 2); // US and GB

    let aggregates = json["aggregates"].as_array().unwrap();
    assert_eq!(aggregates.len(), 2);

    // Verify US has 13 visits (10 + 3)
    let us_agg = aggregates.iter().find(|a| a["dimension"] == "US").unwrap();
    assert_eq!(us_agg["visit_count"], 13);

    // Verify GB has 5 visits
    let gb_agg = aggregates.iter().find(|a| a["dimension"] == "GB").unwrap();
    assert_eq!(gb_agg["visit_count"], 5);
}

#[sqlx::test]
async fn test_analytics_aggregate_with_aggregator_realtime(pool: PgPool) {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));

    // Create a short URL
    storage
        .create_with_code("realtime", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Insert some data in database
    let time_bucket = 1698768000;
    let records = vec![rollup(
        "realtime",
        time_bucket,
        Some("US"),
        Some("CA"),
        Some("SF"),
        Some(15169),
        10,
    )];
    storage.upsert_analytics_batch(records).await.unwrap();

    // Create aggregator and add some in-memory data
    let aggregator = Arc::new(AnalyticsAggregator::new());

    // Simulate some pending analytics in memory
    use lynx::analytics::{AnalyticsRecord, GeoLocation};
    let record = AnalyticsRecord {
        short_code: "realtime".to_string(),
        timestamp: time_bucket,
        geo_location: GeoLocation {
            country_code: Some("GB".to_string()),
            country_name: Some("United Kingdom".to_string()),
            region: Some("England".to_string()),
            city: Some("London".to_string()),
            asn: Some(16509),
            asn_org: None,
            ip_version: 4,
        },
        client_ip: None,
    };

    // Record 5 visits for GB (in memory)
    for _ in 0..5 {
        aggregator.record(record.clone());
    }

    // Create API router WITH analytics aggregator
    let app = api(&storage, config(), Some(Arc::clone(&aggregator))).await;

    // Test GET /api/analytics/realtime/aggregate?group_by=country
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/analytics/{}/aggregate?group_by=country",
                    encoded("realtime")
                ))
                .header(header::AUTHORIZATION, "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(json["total"], 2); // US (from DB) and GB (from memory)

    let aggregates = json["aggregates"].as_array().unwrap();
    assert_eq!(aggregates.len(), 2);

    // Verify US has 10 visits (from database)
    let us_agg = aggregates.iter().find(|a| a["dimension"] == "US").unwrap();
    assert_eq!(us_agg["visit_count"], 10);

    // Verify GB has 5 visits (from in-memory aggregator)
    let gb_agg = aggregates.iter().find(|a| a["dimension"] == "GB").unwrap();
    assert_eq!(gb_agg["visit_count"], 5);
}

#[sqlx::test]
async fn test_analytics_aggregate_with_unknown_pending_events(pool: PgPool) {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));

    // Create a short URL
    storage
        .create_with_code("pending", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Create aggregator
    let aggregator = Arc::new(AnalyticsAggregator::new());

    // Record some events that are still in Layer 2 (pending GeoIP lookup)
    use lynx::analytics::AnalyticsEvent;
    use std::net::IpAddr;

    for _ in 0..7 {
        let event = AnalyticsEvent {
            short_code: "pending".into(),
            timestamp: lynx::clock::unix_now(),
            client_ip: "8.8.8.8".parse::<IpAddr>().unwrap(),
        };
        aggregator.record_event(event);
    }

    // Poll until events are processed into shared buffer (up to 5 seconds).
    // CI can be noisy, so allow more retries to reduce timing-related flakiness.
    let mut attempts = 0;
    let max_attempts = 50; // 50 attempts * 100ms = 5 seconds max
    loop {
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

        // Check if events have been flushed to shared buffer
        let in_memory = aggregator.get_in_memory_aggregate("pending", AnalyticsGroupBy::Country);
        if !in_memory.is_empty() {
            break;
        }

        attempts += 1;
        if attempts >= max_attempts {
            panic!("Events not flushed to shared buffer after 5 seconds");
        }
    }

    // Create API router WITH analytics aggregator
    let app = api(&storage, config(), Some(Arc::clone(&aggregator))).await;

    // Test GET /api/analytics/pending/aggregate?group_by=country
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/analytics/{}/aggregate?group_by=country",
                    encoded("pending")
                ))
                .header(header::AUTHORIZATION, "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();

    // Should have 1 entry for "Unknown" (pending GeoIP data)
    assert_eq!(json["total"], 1);

    let aggregates = json["aggregates"].as_array().unwrap();
    assert_eq!(aggregates.len(), 1);

    // Verify Unknown has 7 visits (pending events)
    assert_eq!(aggregates[0]["dimension"], "Unknown");
    assert_eq!(aggregates[0]["visit_count"], 7);
}

#[sqlx::test]
async fn test_analytics_aggregate_with_time_range(pool: PgPool) {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));

    // Create a short URL
    storage
        .create_with_code("timed", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Insert records with different time buckets
    let records = vec![
        rollup("timed", 1000, Some("US"), Some("CA"), None, None, 5),
        rollup("timed", 2000, Some("GB"), Some("England"), None, None, 3),
        rollup("timed", 3000, Some("US"), Some("NY"), None, None, 7),
    ];
    storage.upsert_analytics_batch(records).await.unwrap();

    // Create API router
    let app = api(&storage, config(), None).await;

    // Test with time range that includes only middle record
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/analytics/{}/aggregate?group_by=country&start_time=1500&end_time=2500",
                    encoded("timed")
                ))
                .header(header::AUTHORIZATION, "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(json["total"], 1);

    let aggregates = json["aggregates"].as_array().unwrap();
    assert_eq!(aggregates.len(), 1);
    assert_eq!(aggregates[0]["dimension"], "GB");
    assert_eq!(aggregates[0]["visit_count"], 3);
}

#[sqlx::test]
async fn test_analytics_aggregate_group_by_region(pool: PgPool) {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));

    // Create a short URL
    storage
        .create_with_code("regions", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Insert analytics with different regions
    let time_bucket = 1698768000;
    let records = vec![
        rollup(
            "regions",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("LA"),
            None,
            7,
        ),
        rollup(
            "regions",
            time_bucket,
            Some("US"),
            Some("NY"),
            Some("NYC"),
            None,
            4,
        ),
        rollup(
            "regions",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("SF"),
            None,
            2,
        ),
    ];
    storage.upsert_analytics_batch(records).await.unwrap();

    // Create API router
    let app = api(&storage, config(), None).await;

    // Test group by region
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/analytics/{}/aggregate?group_by=region",
                    encoded("regions")
                ))
                .header(header::AUTHORIZATION, "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(json["total"], 2); // CA, US and NY, US

    let aggregates = json["aggregates"].as_array().unwrap();

    // CA should have 9 visits (7 + 2) and be formatted as "CA, US"
    let ca_agg = aggregates
        .iter()
        .find(|a| a["dimension"] == "CA, US")
        .unwrap();
    assert_eq!(ca_agg["visit_count"], 9);

    // NY should have 4 visits and be formatted as "NY, US"
    let ny_agg = aggregates
        .iter()
        .find(|a| a["dimension"] == "NY, US")
        .unwrap();
    assert_eq!(ny_agg["visit_count"], 4);
}
