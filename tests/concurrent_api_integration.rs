//! Concurrent API integration tests
//!
//! These tests verify that the API correctly handles concurrent operations,
//! particularly for short code creation which is a critical operation.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use lynx::storage::{PostgresStorage, Storage};
use rand::RngExt;
use serde_json::Value;
use sqlx::PgPool;
use std::sync::Arc;
use support::{api, config, encoded};
use tower::ServiceExt;

mod support;

#[sqlx::test]
async fn test_concurrent_short_code_creation(pool: PgPool) {
    // Test that concurrent short code creation handles conflicts correctly
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));
    let app = api(&storage, config(), None).await;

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
async fn test_concurrent_different_short_codes(pool: PgPool) {
    // Test that concurrent creation of different short codes all succeed
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));
    let app = api(&storage, config(), None).await;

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
async fn test_short_code_max_length_enforced(pool: PgPool) {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));
    let mut config = config();
    config.short_code_max_length = 5;
    let app = api(&storage, config, None).await;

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
    assert!(error.contains("1-5"));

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
async fn test_concurrent_url_lookups(pool: PgPool) {
    // Test that concurrent lookups of the same URL work correctly
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));

    // Create a test URL first
    storage
        .create_with_code("lookup_test", "https://example.com", None)
        .await
        .unwrap();

    // Spawn many concurrent lookup requests
    let mut handles = vec![];

    for _ in 0..50 {
        let storage_clone = storage.clone();
        let handle = tokio::spawn(async move { storage_clone.get("lookup_test").await });
        handles.push(handle);
    }

    // All should succeed and return the same URL
    let mut success_count = 0;

    for handle in handles {
        if let Ok(Ok(Some(url))) = handle.await {
            success_count += 1;
            assert_eq!(url.short_code, "lookup_test");
        }
    }

    assert_eq!(success_count, 50, "All 50 lookups should succeed");
}

#[sqlx::test]
async fn test_concurrent_click_increments(pool: PgPool) {
    // Test that concurrent click increments are correctly counted
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));

    // Create a test URL
    storage
        .create_with_code("click_test", "https://example.com", None)
        .await
        .unwrap();

    // Spawn many concurrent increment requests
    let mut handles = vec![];

    for _ in 0..100 {
        let storage_clone = storage.clone();
        let handle = tokio::spawn(async move { storage_clone.increment_click("click_test").await });
        handles.push(handle);
    }

    // Wait for all to complete
    for handle in handles {
        handle.await.unwrap().unwrap();
    }

    // Verify the count is correct
    let url = storage
        .get_authoritative("click_test")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(url.clicks, 100, "Should have exactly 100 clicks");
}

#[sqlx::test]
async fn test_concurrent_deactivate_and_lookup(pool: PgPool) {
    // Test race condition between deactivation and lookups.
    // The important guarantees are:
    // 1) concurrent lookups do not fail while state changes are happening
    // 2) deactivation is applied and visible afterwards
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));

    // Create a test URL
    storage
        .create_with_code("race_test", "https://example.com", None)
        .await
        .unwrap();

    let storage_clone = storage.clone();

    // Spawn a deactivation task
    let deactivate_handle = tokio::spawn(async move {
        tokio::time::sleep(tokio::time::Duration::from_millis(1)).await;
        storage_clone.deactivate("race_test").await
    });

    // Spawn multiple lookup tasks
    let mut lookup_handles = vec![];
    let mut rng = rand::rng();
    for _ in 0..1000 {
        let storage_clone = storage.clone();
        let sleep_duration = tokio::time::Duration::from_micros(rng.random_range(0..250));
        let handle = tokio::spawn(async move {
            tokio::time::sleep(sleep_duration).await;
            storage_clone.get_authoritative("race_test").await
        });
        lookup_handles.push(handle);
    }

    // Wait for deactivation
    deactivate_handle.await.unwrap().unwrap();

    // Check lookups - depending on scheduler timing, lookups may all run before
    // or after deactivation. The test should only require correctness, not a
    // specific interleaving.
    let mut successful_lookups = 0;
    for handle in lookup_handles {
        if let Ok(Ok(Some(_))) = handle.await {
            successful_lookups += 1;
        }
    }

    assert_eq!(
        successful_lookups, 1000,
        "All concurrent lookups should complete successfully"
    );

    // Final state should be inactive
    let final_url = storage
        .get_authoritative("race_test")
        .await
        .unwrap()
        .unwrap();
    assert!(!final_url.is_active, "Final state should be inactive");
}

#[sqlx::test]
async fn test_get_nonexistent_url_returns_not_found(pool: PgPool) {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));
    let app = api(&storage, config(), None).await;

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
async fn test_duplicate_short_code_returns_conflict(pool: PgPool) {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));
    let app = api(&storage, config(), None).await;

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
