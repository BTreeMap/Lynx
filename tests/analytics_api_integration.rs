use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use lynx::analytics::{AnalyticsAggregator, AnalyticsGroupBy};
use lynx::db;
use serde_json::Value;
use sqlx::PgPool;
use std::sync::Arc;
use support::{api, config, encoded, link, visit};
use tower::ServiceExt;

mod support;

#[sqlx::test]
async fn test_analytics_api_endpoint_basic(db: PgPool) {
    link(&db, "test123").await;

    let time_bucket = 1698768000;
    let records = vec![
        visit(
            "test123",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("San Francisco"),
            Some(15169),
            5,
        ),
        visit(
            "test123",
            time_bucket,
            Some("GB"),
            Some("England"),
            Some("London"),
            Some(16509),
            3,
        ),
    ];
    db::visits::add(&db, &records).await.unwrap();

    let app = api(&db, config(), None).await;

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
async fn test_analytics_aggregate_api_endpoint(db: PgPool) {
    link(&db, "multi").await;

    let time_bucket = 1698768000;
    let records = vec![
        visit(
            "multi",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("SF"),
            Some(15169),
            10,
        ),
        visit(
            "multi",
            time_bucket,
            Some("GB"),
            Some("England"),
            Some("London"),
            Some(16509),
            5,
        ),
        visit(
            "multi",
            time_bucket,
            Some("US"),
            Some("NY"),
            Some("NYC"),
            Some(15169),
            3,
        ),
    ];
    db::visits::add(&db, &records).await.unwrap();

    let app = api(&db, config(), None).await;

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

    assert_eq!(json["total"], 2);

    let aggregates = json["aggregates"].as_array().unwrap();
    assert_eq!(aggregates.len(), 2);

    let us_agg = aggregates.iter().find(|a| a["dimension"] == "US").unwrap();
    assert_eq!(us_agg["visit_count"], 13);

    let gb_agg = aggregates.iter().find(|a| a["dimension"] == "GB").unwrap();
    assert_eq!(gb_agg["visit_count"], 5);
}

#[sqlx::test]
async fn test_analytics_aggregate_with_aggregator_realtime(db: PgPool) {
    link(&db, "realtime").await;

    let time_bucket = 1698768000;
    let records = vec![visit(
        "realtime",
        time_bucket,
        Some("US"),
        Some("CA"),
        Some("SF"),
        Some(15169),
        10,
    )];
    db::visits::add(&db, &records).await.unwrap();

    let aggregator = Arc::new(AnalyticsAggregator::new());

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

    for _ in 0..5 {
        aggregator.record(record.clone());
    }

    let app = api(&db, config(), Some(Arc::clone(&aggregator))).await;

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

    assert_eq!(json["total"], 2);

    let aggregates = json["aggregates"].as_array().unwrap();
    assert_eq!(aggregates.len(), 2);

    let us_agg = aggregates.iter().find(|a| a["dimension"] == "US").unwrap();
    assert_eq!(us_agg["visit_count"], 10);

    let gb_agg = aggregates.iter().find(|a| a["dimension"] == "GB").unwrap();
    assert_eq!(gb_agg["visit_count"], 5);
}

#[sqlx::test]
async fn test_analytics_aggregate_with_unknown_pending_events(db: PgPool) {
    link(&db, "pending").await;

    let aggregator = Arc::new(AnalyticsAggregator::new());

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

    // Actor hands events over in its own time.
    let mut attempts = 0;
    let max_attempts = 50;
    loop {
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

        let in_memory = aggregator.get_in_memory_aggregate("pending", AnalyticsGroupBy::Country);
        if !in_memory.is_empty() {
            break;
        }

        attempts += 1;
        if attempts >= max_attempts {
            panic!("Events not flushed to shared buffer after 5 seconds");
        }
    }

    let app = api(&db, config(), Some(Arc::clone(&aggregator))).await;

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

    assert_eq!(json["total"], 1);

    let aggregates = json["aggregates"].as_array().unwrap();
    assert_eq!(aggregates.len(), 1);

    assert_eq!(aggregates[0]["dimension"], "Unknown");
    assert_eq!(aggregates[0]["visit_count"], 7);
}

#[sqlx::test]
async fn test_analytics_aggregate_with_time_range(db: PgPool) {
    link(&db, "timed").await;

    let records = vec![
        visit("timed", 1000, Some("US"), Some("CA"), None, None, 5),
        visit("timed", 2000, Some("GB"), Some("England"), None, None, 3),
        visit("timed", 3000, Some("US"), Some("NY"), None, None, 7),
    ];
    db::visits::add(&db, &records).await.unwrap();

    let app = api(&db, config(), None).await;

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
async fn test_analytics_aggregate_group_by_region(db: PgPool) {
    link(&db, "regions").await;

    let time_bucket = 1698768000;
    let records = vec![
        visit(
            "regions",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("LA"),
            None,
            7,
        ),
        visit(
            "regions",
            time_bucket,
            Some("US"),
            Some("NY"),
            Some("NYC"),
            None,
            4,
        ),
        visit(
            "regions",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("SF"),
            None,
            2,
        ),
    ];
    db::visits::add(&db, &records).await.unwrap();

    let app = api(&db, config(), None).await;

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

    assert_eq!(json["total"], 2);

    let aggregates = json["aggregates"].as_array().unwrap();

    let ca_agg = aggregates
        .iter()
        .find(|a| a["dimension"] == "CA, US")
        .unwrap();
    assert_eq!(ca_agg["visit_count"], 9);

    let ny_agg = aggregates
        .iter()
        .find(|a| a["dimension"] == "NY, US")
        .unwrap();
    assert_eq!(ny_agg["visit_count"], 4);
}
