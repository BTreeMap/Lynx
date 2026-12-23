//! Stress tests for analytics module
//!
//! These tests ensure the analytics system maintains data consistency and doesn't lose data
//! under various challenging conditions including concurrent operations, rapid flush cycles,
//! and edge cases.

use lynx::analytics::{AnalyticsAggregator, AnalyticsEvent, AnalyticsRecord, GeoLocation};
use lynx::db::{self, visits::Period};
use sqlx::PgPool;
use std::sync::Arc;
use support::link;
use tokio::time::{sleep, Duration};

mod support;

#[sqlx::test]
async fn test_graceful_shutdown_persists_saturated_analytics_exactly(db: PgPool) {
    let code = "analytics_shutdown";
    link(&db, code).await;

    let aggregator = AnalyticsAggregator::new_with_config(1, 3_600_000);
    let saver = db.clone();
    let flush_handle = aggregator.start_flush_task_with_storage(3_600, move |visits| {
        let db = saver.clone();
        Box::pin(async move { Ok(db::visits::add(&db, &visits).await?) })
    });

    for _ in 0..1_000 {
        aggregator.record_event(AnalyticsEvent {
            short_code: code.into(),
            timestamp: 1_000_000,
            client_ip: "127.0.0.1".parse().unwrap(),
        });
    }
    aggregator.shutdown().await;
    flush_handle.await.unwrap();

    let persisted = db::visits::recent(&db, code, Period::default(), 100)
        .await
        .unwrap();
    assert_eq!(
        persisted.iter().map(|entry| entry.visit_count).sum::<i64>(),
        1_000
    );
}

#[tokio::test]
async fn test_concurrent_event_recording() {
    // Test that concurrent event recording doesn't lose data
    let agg = Arc::new(AnalyticsAggregator::new());

    let mut handles = vec![];

    // Spawn 10 concurrent tasks that each record 100 events
    for task_id in 0..10 {
        let agg_clone = Arc::clone(&agg);
        let handle = tokio::spawn(async move {
            for i in 0..100 {
                let event = AnalyticsEvent {
                    short_code: format!("code{}", task_id % 3).into(),
                    client_ip: "192.168.1.1".parse().unwrap(),
                    timestamp: 1000000 + i,
                };
                agg_clone.record_event(event);
            }
        });
        handles.push(handle);
    }

    // Wait for all tasks to complete
    for handle in handles {
        handle.await.unwrap();
    }

    // Wait a bit for events to be processed
    sleep(Duration::from_millis(500)).await;

    // Drain events and verify count
    let events = agg.drain_events();
    assert_eq!(events.len(), 1000, "Should have all 1000 events");
}

#[sqlx::test]
async fn test_rapid_flush_cycles(db: PgPool) {
    // Test that rapid flush cycles don't corrupt data
    let agg = Arc::new(AnalyticsAggregator::new());

    // Record initial data
    for i in 0..100 {
        let rec = AnalyticsRecord {
            short_code: "rapid".to_string(),
            timestamp: 1000000 + (i * 3600), // Different time buckets
            geo_location: GeoLocation {
                country_code: Some("US".to_string()),
                country_name: Some("United States".to_string()),
                region: Some(format!("Region{}", i % 5)),
                city: Some(format!("City{}", i % 10)),
                asn: Some(15169),
                asn_org: Some("Google".to_string()),
                ip_version: 4,
            },
            client_ip: None,
        };
        agg.record(rec);
    }

    // Perform rapid flushes
    for _ in 0..10 {
        db::visits::add(&db, &agg.drain()).await.unwrap();

        // Record more data between flushes
        for i in 0..10 {
            let rec = AnalyticsRecord {
                short_code: "rapid".to_string(),
                timestamp: 2000000 + (i * 3600),
                geo_location: GeoLocation {
                    country_code: Some("CA".to_string()),
                    country_name: Some("Canada".to_string()),
                    region: Some("ON".to_string()),
                    city: Some("Toronto".to_string()),
                    asn: Some(16509),
                    asn_org: Some("Amazon".to_string()),
                    ip_version: 4,
                },
                client_ip: None,
            };
            agg.record(rec);
        }
    }

    // Final flush
    db::visits::add(&db, &agg.drain()).await.unwrap();

    // Verify all data was saved
    let analytics = db::visits::recent(&db, "rapid", Period::default(), 1000)
        .await
        .unwrap();

    let total: i64 = analytics.iter().map(|a| a.visit_count).sum();
    assert_eq!(
        total, 200,
        "Should have all 200 visits (100 initial + 100 incremental)"
    );
}
