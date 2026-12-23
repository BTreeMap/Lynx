//! Concurrent API integration tests
//!
//! These tests verify that the API correctly handles concurrent operations,
//! particularly for short code creation which is a critical operation.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use lynx::cache::LinkCache;
use lynx::config::CacheConfig;
use rand::RngExt;
use serde_json::Value;
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use support::{api, config, encoded, link};
use tower::ServiceExt;

mod support;

#[sqlx::test]
async fn test_concurrent_short_code_creation(db: PgPool) {
    // Test that concurrent short code creation handles conflicts correctly
    let app = api(&db, config(), None).await;

    // Spawn multiple concurrent requests to create the same short code
    let mut handles = vec![];

    for i in 0..10 {
        let app_clone = app.clone();
        let handle = tokio::spawn(async move {
            let request = Request::builder()
                .method("POST")
                .uri("/api/urls")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"url": "https://example.com", "custom_code": "concurrent_test"}"#
                        .to_string(),
                ))
                .unwrap();

            app_clone.oneshot(request).await.unwrap()
        });
        handles.push((i, handle));
    }

    // Collect results
    let mut success_count = 0;
    let mut conflict_count = 0;

    for (i, handle) in handles {
        match handle.await {
            Ok(response) => {
                let status = response.status();
                if status == StatusCode::CREATED {
                    success_count += 1;
                } else if status == StatusCode::CONFLICT {
                    conflict_count += 1;
                } else {
                    println!("Request {} got unexpected status: {}", i, status);
                }
            }
            Err(e) => {
                panic!("Request {} failed: {:?}", i, e);
            }
        }
    }

    // Exactly one should succeed, others should get conflict
    assert_eq!(success_count, 1, "Exactly one creation should succeed");
    assert_eq!(conflict_count, 9, "All others should get conflict (409)");
}

#[sqlx::test]
async fn test_concurrent_different_short_codes(db: PgPool) {
    // Test that concurrent creation of different short codes all succeed
    let app = api(&db, config(), None).await;

    // Spawn multiple concurrent requests with different short codes
    let mut handles = vec![];

    for i in 0..10 {
        let app_clone = app.clone();
        let handle = tokio::spawn(async move {
            let request = Request::builder()
                .method("POST")
                .uri("/api/urls")
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"url": "https://example.com", "custom_code": "test_{:03}"}}"#,
                    i
                )))
                .unwrap();

            app_clone.oneshot(request).await.unwrap()
        });
        handles.push(handle);
    }

    // All should succeed
    let mut success_count = 0;

    for handle in handles {
        match handle.await {
            Ok(response) => {
                let status = response.status();
                if status == StatusCode::CREATED {
                    success_count += 1;
                }
            }
            Err(e) => {
                panic!("Request failed: {:?}", e);
            }
        }
    }

    assert_eq!(success_count, 10, "All 10 creations should succeed");
}

#[sqlx::test]
async fn test_short_code_max_length_enforced(db: PgPool) {
    let mut config = config();
    config.short_code_max_length = 5;
    let app = api(&db, config, None).await;

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/urls")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"url": "https://example.com", "custom_code": "exceeds"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();
    let error = json["error"].as_str().unwrap_or_default();
    assert!(error.contains("1 to 5"));

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/urls")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"url": "https://example.com", "custom_code": "short"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
}

#[sqlx::test]
async fn test_concurrent_deactivate_and_lookup(db: PgPool) {
    link(&db, "race").await;
    let links = Arc::new(LinkCache::new(db, &CacheConfig::default()));

    let mut lookups = tokio::task::JoinSet::new();
    for _ in 0..1000 {
        let links = Arc::clone(&links);
        let wait = Duration::from_micros(rand::rng().random_range(0..2_000));
        lookups.spawn(async move {
            tokio::time::sleep(wait).await;
            links.redirect("race").await
        });
    }
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert!(links.set_active("race", false).await.unwrap());

    for found in lookups.join_all().await {
        assert!(found.unwrap().is_some());
    }
    let last = links.redirect("race").await.unwrap().unwrap();
    assert!(!last.is_active());
}

#[sqlx::test]
async fn test_get_nonexistent_url_returns_not_found(db: PgPool) {
    let app = api(&db, config(), None).await;

    let encoded_code = encoded("missing-code");
    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/urls/{encoded_code}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn test_duplicate_short_code_returns_conflict(db: PgPool) {
    let app = api(&db, config(), None).await;

    let create_body = r#"{"url":"https://example.com/first","custom_code":"dup-code"}"#;

    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/urls")
                .header("content-type", "application/json")
                .body(Body::from(create_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::CREATED);

    let second = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/urls")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"url":"https://example.com/second","custom_code":"dup-code"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(second.status(), StatusCode::CONFLICT);
}
