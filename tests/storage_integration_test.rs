//! Integration tests for storage module features
//!
//! These tests ensure comprehensive coverage of storage functionality including
//! user management, link operations, and admin features.
//!
//! Tests can be filtered by database backend using the DATABASE_BACKEND environment variable:
//! - `DATABASE_BACKEND=sqlite cargo test` - Run only SQLite tests
//! - `DATABASE_BACKEND=postgres cargo test` - Run only PostgreSQL tests
//! - By default, both backends are tested

use lynx::storage::{
    CachedStorage, ClickIncrement, PostgresStorage, SearchParams, SqliteStorage, Storage,
};
use std::num::NonZeroU64;
use std::sync::Arc;
use tokio::sync::OnceCell;

/// Mutex to serialize all Postgres tests since they share the same database instance.
/// This prevents concurrent tests from conflicting with each other, especially when
/// one test performs table-level operations like TRUNCATE that acquire exclusive locks.
static POSTGRES_TABLE_LOCK: OnceCell<Arc<tokio::sync::Mutex<()>>> = OnceCell::const_new();

/// Get the database backend to test from environment variable
fn should_test_backend(backend: &str) -> bool {
    match std::env::var("DATABASE_BACKEND") {
        Ok(val) => val.to_lowercase() == backend.to_lowercase(),
        Err(_) => true, // Test all backends if not specified
    }
}

/// Helper to create SQLite test storage
async fn create_sqlite_storage() -> Arc<dyn Storage> {
    let storage = SqliteStorage::new("sqlite::memory:", 5).await.unwrap();
    storage.init().await.unwrap();
    Arc::new(storage)
}

/// Helper to create PostgreSQL test storage
async fn create_postgres_storage() -> Option<Arc<dyn Storage>> {
    let db_url = std::env::var("DATABASE_URL").ok()?;
    let storage = PostgresStorage::new(&db_url, 5).await.ok()?;
    storage.init().await.ok()?;
    Some(Arc::new(storage))
}

#[tokio::test]
async fn test_concurrent_url_creation_sqlite() {
    if !should_test_backend("sqlite") {
        return;
    }

    // Test that concurrent URL creation handles conflicts correctly
    let storage = create_sqlite_storage().await;

    let mut handles = vec![];

    // Try to create the same URL concurrently
    for i in 0..10 {
        let storage_clone = Arc::clone(&storage);
        let handle = tokio::spawn(async move {
            storage_clone
                .create_with_code(
                    "same_code",
                    "https://example.com",
                    Some(&format!("user{}", i)),
                )
                .await
        });
        handles.push(handle);
    }

    // Exactly one should succeed, others should get Conflict error
    let mut success_count = 0;
    let mut conflict_count = 0;

    for handle in handles {
        match handle.await.unwrap() {
            Ok(_) => success_count += 1,
            Err(e) => {
                if matches!(e, lynx::storage::StorageError::Conflict) {
                    conflict_count += 1;
                } else {
                    panic!("Unexpected error: {:?}", e);
                }
            }
        }
    }

    assert_eq!(success_count, 1, "Exactly one creation should succeed");
    assert_eq!(conflict_count, 9, "All others should get conflict");
}

#[tokio::test]
async fn test_user_management_lifecycle_sqlite() {
    if !should_test_backend("sqlite") {
        return;
    }

    // Test complete user lifecycle: create, update, promote, demote
    let storage = create_sqlite_storage().await;

    // Create user
    storage.upsert_user("user123", "oauth").await.unwrap();

    // List users
    let users = storage.list_all_users(10, 0).await.unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].0, "user123");
    assert_eq!(users[0].1, "oauth");

    // Signing in again keeps one row
    storage.upsert_user("user123", "oauth").await.unwrap();
    assert_eq!(storage.list_all_users(10, 0).await.unwrap(), users);

    // Promote to admin
    assert!(!storage.is_manual_admin("user123", "oauth").await.unwrap());
    storage.promote_to_admin("user123", "oauth").await.unwrap();
    assert!(storage.is_manual_admin("user123", "oauth").await.unwrap());

    // List admins
    let admins = storage.list_manual_admins().await.unwrap();
    assert_eq!(admins.len(), 1);
    assert_eq!(admins[0].0, "user123");

    // Demote from admin
    let demoted = storage.demote_from_admin("user123", "oauth").await.unwrap();
    assert!(demoted);
    assert!(!storage.is_manual_admin("user123", "oauth").await.unwrap());

    // Try to demote again (should return false)
    let demoted_again = storage.demote_from_admin("user123", "oauth").await.unwrap();
    assert!(!demoted_again);
}

#[tokio::test]
async fn test_bulk_link_operations() {
    // Test bulk deactivate and reactivate
    let storage = create_sqlite_storage().await;

    // Create multiple links for a user
    for i in 1..=5 {
        storage
            .create_with_code(&format!("link{}", i), "https://example.com", Some("user1"))
            .await
            .unwrap();
    }

    // Create links for another user
    for i in 6..=8 {
        storage
            .create_with_code(&format!("link{}", i), "https://example.com", Some("user2"))
            .await
            .unwrap();
    }

    // Verify all are active
    for i in 1..=8 {
        let url = storage
            .get_authoritative(&format!("link{}", i))
            .await
            .unwrap();
        assert!(url.unwrap().is_active);
    }

    // Bulk deactivate user1's links
    let count = storage.bulk_deactivate_user_links("user1").await.unwrap();
    assert_eq!(count, 5);

    // Verify user1's links are deactivated
    for i in 1..=5 {
        let url = storage
            .get_authoritative(&format!("link{}", i))
            .await
            .unwrap();
        assert!(!url.unwrap().is_active);
    }

    // Verify user2's links are still active
    for i in 6..=8 {
        let url = storage
            .get_authoritative(&format!("link{}", i))
            .await
            .unwrap();
        assert!(url.unwrap().is_active);
    }

    // Bulk reactivate user1's links
    let count = storage.bulk_reactivate_user_links("user1").await.unwrap();
    assert_eq!(count, 5);

    // Verify all are active again
    for i in 1..=8 {
        let url = storage
            .get_authoritative(&format!("link{}", i))
            .await
            .unwrap();
        assert!(url.unwrap().is_active);
    }
}

#[tokio::test]
async fn test_cursor_pagination() {
    // Test cursor-based pagination for listing URLs
    let storage = create_sqlite_storage().await;

    // Create 10 links with known timestamps
    for i in 0..10 {
        storage
            .create_with_code(&format!("page{}", i), "https://example.com", Some("user1"))
            .await
            .unwrap();

        // Sleep briefly to ensure different created_at times
        tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;
    }

    // Get first page (limit 3)
    let page1 = storage.list_with_cursor(3, None, true, None).await.unwrap();
    assert_eq!(page1.len(), 3);

    // Get second page using cursor from last item of page1
    let last = page1.last().unwrap();
    let cursor = (last.created_at, last.id);
    let page2 = storage
        .list_with_cursor(3, Some(cursor), true, None)
        .await
        .unwrap();
    assert_eq!(page2.len(), 3);

    // Verify pages don't overlap
    let page1_codes: Vec<String> = page1.iter().map(|u| u.short_code.clone()).collect();
    let page2_codes: Vec<String> = page2.iter().map(|u| u.short_code.clone()).collect();

    for code in &page2_codes {
        assert!(!page1_codes.contains(code), "Pages should not overlap");
    }

    // Continue paginating until we get all items
    let mut all_codes = page1_codes.clone();
    all_codes.extend(page2_codes.clone());

    let mut cursor = Some((page2.last().unwrap().created_at, page2.last().unwrap().id));

    while all_codes.len() < 10 {
        let page = storage
            .list_with_cursor(3, cursor, true, None)
            .await
            .unwrap();
        if page.is_empty() {
            break;
        }
        let page_codes: Vec<String> = page.iter().map(|u| u.short_code.clone()).collect();
        all_codes.extend(page_codes);
        cursor = page.last().map(|u| (u.created_at, u.id));
    }

    assert_eq!(all_codes.len(), 10, "Should paginate through all items");
}

#[tokio::test]
async fn test_user_link_isolation() {
    // Test that users can only see their own links
    let storage = create_sqlite_storage().await;

    // Create links for different users
    storage
        .create_with_code("user1_link1", "https://example.com", Some("user1"))
        .await
        .unwrap();
    storage
        .create_with_code("user1_link2", "https://example.com", Some("user1"))
        .await
        .unwrap();
    storage
        .create_with_code("user2_link1", "https://example.com", Some("user2"))
        .await
        .unwrap();

    // User 1 should see only their links
    let user1_links = storage
        .list_with_cursor(10, None, false, Some("user1"))
        .await
        .unwrap();
    assert_eq!(user1_links.len(), 2);
    for link in &user1_links {
        assert_eq!(link.created_by, Some("user1".to_string()));
    }

    // User 2 should see only their link
    let user2_links = storage
        .list_with_cursor(10, None, false, Some("user2"))
        .await
        .unwrap();
    assert_eq!(user2_links.len(), 1);
    assert_eq!(user2_links[0].created_by, Some("user2".to_string()));

    // Admin should see all links
    let admin_links = storage
        .list_with_cursor(10, None, true, Some("admin"))
        .await
        .unwrap();
    assert_eq!(admin_links.len(), 3);
}

#[tokio::test]
async fn test_click_increment_consistency() {
    // Test that concurrent click increments are consistent
    let storage = create_sqlite_storage().await;

    storage
        .create_with_code("popular", "https://example.com", Some("user1"))
        .await
        .unwrap();

    let mut handles = vec![];

    // Increment clicks concurrently
    for _ in 0..100 {
        let storage_clone = Arc::clone(&storage);
        let handle = tokio::spawn(async move { storage_clone.increment_click("popular").await });
        handles.push(handle);
    }

    // Wait for all increments
    for handle in handles {
        handle.await.unwrap().unwrap();
    }

    // Verify total click count
    let url = storage.get_authoritative("popular").await.unwrap().unwrap();
    assert_eq!(url.clicks, 100, "All 100 clicks should be counted");
}

#[tokio::test]
async fn test_owned_click_batch_and_zero_amount() {
    let storage = create_sqlite_storage().await;

    storage
        .create_with_code("owned", "https://example.com", Some("user1"))
        .await
        .unwrap();

    storage
        .increment_clicks_owned("owned".to_owned(), 7)
        .await
        .unwrap();
    storage
        .increment_clicks_owned("owned".to_owned(), 0)
        .await
        .unwrap();

    let url = storage.get_authoritative("owned").await.unwrap().unwrap();
    assert_eq!(url.clicks, 7);
}

#[tokio::test]
async fn test_atomic_click_batch_updates_multiple_urls() {
    let storage = create_sqlite_storage().await;
    for code in ["batch-a", "batch-b"] {
        storage
            .create_with_code(code, "https://example.com", None)
            .await
            .unwrap();
    }
    let increments = [
        ClickIncrement::new("batch-a".to_owned(), NonZeroU64::new(3).unwrap()),
        ClickIncrement::new("batch-b".to_owned(), NonZeroU64::new(5).unwrap()),
    ];

    storage.increment_clicks_batch(&increments).await.unwrap();

    let first = storage.get_authoritative("batch-a").await.unwrap().unwrap();
    let second = storage.get_authoritative("batch-b").await.unwrap().unwrap();
    assert_eq!(first.clicks, 3);
    assert_eq!(second.clicks, 5);
}

async fn assert_cached_shutdown_persists_exact_clicks(inner: Arc<dyn Storage>, code: &str) {
    inner
        .create_with_code(code, "https://example.com", None)
        .await
        .unwrap();
    let cached = CachedStorage::new(Arc::clone(&inner), 10, 3_600, 1, 3_600_000);

    // A capacity-one channel plus a synchronous burst exercises both normal
    // actor ingestion and the lossless saturation fallback.
    for _ in 0..1_000 {
        cached.buffer_click_owned(code.to_owned(), 1).unwrap();
    }
    cached.shutdown().await;

    let persisted = inner.get_authoritative(code).await.unwrap().unwrap();
    assert_eq!(persisted.clicks, 1_000);
}

#[tokio::test]
async fn test_cached_shutdown_persists_exact_clicks_sqlite() {
    if !should_test_backend("sqlite") {
        return;
    }

    assert_cached_shutdown_persists_exact_clicks(create_sqlite_storage().await, "shutdown_sqlite")
        .await;
}

#[tokio::test]
async fn test_cached_shutdown_persists_exact_clicks_postgres() {
    if !should_test_backend("postgres") {
        return;
    }

    let lock = POSTGRES_TABLE_LOCK
        .get_or_init(|| async { Arc::new(tokio::sync::Mutex::new(())) })
        .await;
    let _guard = lock.lock().await;
    let Some(storage) = create_postgres_storage().await else {
        assert_ne!(
            std::env::var("DATABASE_BACKEND").as_deref(),
            Ok("postgres"),
            "DATABASE_URL must be set for PostgreSQL integration tests"
        );
        return;
    };
    let code = format!("shutdown_pg_{}", std::process::id());

    assert_cached_shutdown_persists_exact_clicks(storage, &code).await;
}

#[tokio::test]
async fn test_patch_operations_isolation() {
    // Test that patch operations don't affect unrelated URLs
    let storage = create_sqlite_storage().await;

    // Create URLs with various created_by values
    storage
        .create_with_code("normal1", "https://example.com", Some("user1"))
        .await
        .unwrap();
    storage
        .create_with_code("normal2", "https://example.com", Some("user2"))
        .await
        .unwrap();
    storage
        .create_with_code(
            "malformed1",
            "https://example.com",
            Some("00000000-0000-0000-0000-000000000000"),
        )
        .await
        .unwrap();
    storage
        .create_with_code("malformed2", "https://example.com", None)
        .await
        .unwrap();

    // Patch specific URL
    storage
        .patch_created_by("malformed1", "fixed_user")
        .await
        .unwrap();

    // Verify only targeted URL was changed
    assert_eq!(
        storage
            .get_authoritative("normal1")
            .await
            .unwrap()
            .unwrap()
            .created_by,
        Some("user1".to_string())
    );
    assert_eq!(
        storage
            .get_authoritative("normal2")
            .await
            .unwrap()
            .unwrap()
            .created_by,
        Some("user2".to_string())
    );
    assert_eq!(
        storage
            .get_authoritative("malformed1")
            .await
            .unwrap()
            .unwrap()
            .created_by,
        Some("fixed_user".to_string())
    );
    assert_eq!(
        storage
            .get_authoritative("malformed2")
            .await
            .unwrap()
            .unwrap()
            .created_by,
        None
    );

    // Patch all malformed
    let count = storage
        .patch_all_malformed_created_by("system")
        .await
        .unwrap();
    assert_eq!(count, 1, "Only malformed2 should be patched");

    // Verify
    assert_eq!(
        storage
            .get_authoritative("normal1")
            .await
            .unwrap()
            .unwrap()
            .created_by,
        Some("user1".to_string())
    );
    assert_eq!(
        storage
            .get_authoritative("normal2")
            .await
            .unwrap()
            .unwrap()
            .created_by,
        Some("user2".to_string())
    );
    assert_eq!(
        storage
            .get_authoritative("malformed1")
            .await
            .unwrap()
            .unwrap()
            .created_by,
        Some("fixed_user".to_string()),
        "Should not be re-patched"
    );
    assert_eq!(
        storage
            .get_authoritative("malformed2")
            .await
            .unwrap()
            .unwrap()
            .created_by,
        Some("system".to_string())
    );
}

#[tokio::test]
async fn test_list_user_links_pagination() {
    // Test pagination for user-specific link listing
    let storage = create_sqlite_storage().await;

    // Create 15 links for user1
    for i in 0..15 {
        storage
            .create_with_code(
                &format!("user1_link{}", i),
                "https://example.com",
                Some("user1"),
            )
            .await
            .unwrap();
    }

    // Get first page
    let page1 = storage.list_user_links("user1", 5, 0).await.unwrap();
    assert_eq!(page1.len(), 5);

    // Get second page
    let page2 = storage.list_user_links("user1", 5, 5).await.unwrap();
    assert_eq!(page2.len(), 5);

    // Get third page
    let page3 = storage.list_user_links("user1", 5, 10).await.unwrap();
    assert_eq!(page3.len(), 5);

    // Get fourth page (should be empty)
    let page4 = storage.list_user_links("user1", 5, 15).await.unwrap();
    assert_eq!(page4.len(), 0);

    // Verify pages don't overlap
    let codes1: Vec<_> = page1.iter().map(|u| u.short_code.as_str()).collect();
    let codes2: Vec<_> = page2.iter().map(|u| u.short_code.as_str()).collect();
    let codes3: Vec<_> = page3.iter().map(|u| u.short_code.as_str()).collect();

    for code in &codes2 {
        assert!(!codes1.contains(code));
    }
    for code in &codes3 {
        assert!(!codes1.contains(code));
        assert!(!codes2.contains(code));
    }
}

#[tokio::test]
async fn test_sqlite_delete_protection() {
    if !should_test_backend("sqlite") {
        return;
    }

    // Test that DELETE operations on urls table are blocked by trigger
    let storage = create_sqlite_storage().await;

    // Create a test URL
    storage
        .create_with_code("test_delete", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Verify the URL exists
    let url = storage.get_authoritative("test_delete").await.unwrap();
    assert!(url.is_some());

    // Get direct pool access to attempt DELETE
    let sqlite_storage = SqliteStorage::new("sqlite::memory:", 5).await.unwrap();
    sqlite_storage.init().await.unwrap();

    // Create the same URL in the new storage instance
    sqlite_storage
        .create_with_code("test_delete2", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Attempt to DELETE directly - this should fail due to trigger
    let result = sqlx::query("DELETE FROM urls WHERE short_code = ?")
        .bind("test_delete2")
        .execute(sqlite_storage.pool.as_ref())
        .await;

    assert!(result.is_err(), "DELETE should be blocked by trigger");

    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("DELETE operations are not allowed") || err_msg.contains("ABORT"),
        "Error should mention DELETE not allowed, got: {}",
        err_msg
    );

    // Verify the URL still exists
    let url = sqlite_storage
        .get_authoritative("test_delete2")
        .await
        .unwrap();
    assert!(url.is_some(), "URL should still exist after failed DELETE");
}

#[tokio::test]
async fn test_postgres_delete_protection() {
    if !should_test_backend("postgres") {
        return;
    }

    // Acquire lock to serialize all Postgres tests (shared database)
    let lock = POSTGRES_TABLE_LOCK
        .get_or_init(|| async { Arc::new(tokio::sync::Mutex::new(())) })
        .await;
    let _guard = lock.lock().await;

    // Test that DELETE operations on urls table are blocked by trigger
    use lynx::storage::PostgresStorage;

    // Skip test if DATABASE_URL is not set
    let db_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            println!("SKIPPED: DATABASE_URL not set");
            return;
        }
    };

    let storage = PostgresStorage::new(&db_url, 5).await.unwrap();
    storage.init().await.unwrap();

    // Create a test URL
    storage
        .create_with_code("pg_test_delete", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Verify the URL exists
    let fetched = storage.get_authoritative("pg_test_delete").await.unwrap();
    assert!(fetched.is_some());

    // Attempt to DELETE directly - this should fail due to trigger
    let result = sqlx::query("DELETE FROM urls WHERE short_code = $1")
        .bind("pg_test_delete")
        .execute(storage.pool.as_ref())
        .await;

    assert!(result.is_err(), "DELETE should be blocked by trigger");

    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("DELETE operations are not allowed"),
        "Error should mention DELETE not allowed, got: {}",
        err_msg
    );

    // Verify the URL still exists
    let url_after = storage.get_authoritative("pg_test_delete").await.unwrap();
    assert!(
        url_after.is_some(),
        "URL should still exist after failed DELETE"
    );

    // Clean up
    let _ = sqlx::query("UPDATE urls SET is_active = false WHERE short_code = $1")
        .bind("pg_test_delete")
        .execute(storage.pool.as_ref())
        .await;
}

#[tokio::test]
async fn test_postgres_truncate_protection() {
    if !should_test_backend("postgres") {
        return;
    }

    // Acquire lock to serialize table-level operations
    let lock = POSTGRES_TABLE_LOCK
        .get_or_init(|| async { Arc::new(tokio::sync::Mutex::new(())) })
        .await;
    let _guard = lock.lock().await;

    // Test that TRUNCATE operations on urls table are blocked by trigger
    use lynx::storage::PostgresStorage;

    // Skip test if DATABASE_URL is not set
    let db_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            println!("SKIPPED: DATABASE_URL not set");
            return;
        }
    };

    let storage = PostgresStorage::new(&db_url, 5).await.unwrap();
    storage.init().await.unwrap();

    // Create a test URL
    storage
        .create_with_code("pg_test_truncate", "https://example.com", Some("user1"))
        .await
        .unwrap();

    // Count URLs before truncate attempt
    let count_before: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM urls")
        .fetch_one(storage.pool.as_ref())
        .await
        .unwrap();

    assert!(count_before.0 > 0, "Should have at least one URL");

    // Attempt to TRUNCATE - this should fail due to trigger
    let result = sqlx::query("TRUNCATE urls")
        .execute(storage.pool.as_ref())
        .await;

    assert!(result.is_err(), "TRUNCATE should be blocked by trigger");

    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("TRUNCATE operations are not allowed"),
        "Error should mention TRUNCATE not allowed, got: {}",
        err_msg
    );

    // Verify URLs still exist
    let count_after: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM urls")
        .fetch_one(storage.pool.as_ref())
        .await
        .unwrap();

    assert_eq!(
        count_before.0, count_after.0,
        "URL count should be unchanged after failed TRUNCATE"
    );

    // Clean up
    let _ = sqlx::query("UPDATE urls SET is_active = false WHERE short_code = $1")
        .bind("pg_test_truncate")
        .execute(storage.pool.as_ref())
        .await;
}

#[tokio::test]
async fn test_postgres_concurrent_init() {
    if !should_test_backend("postgres") {
        return;
    }

    // Acquire lock to serialize all Postgres tests (shared database)
    let lock = POSTGRES_TABLE_LOCK
        .get_or_init(|| async { Arc::new(tokio::sync::Mutex::new(())) })
        .await;
    let _guard = lock.lock().await;

    // Test that concurrent init() calls don't cause conflicts
    use lynx::storage::PostgresStorage;

    // Skip test if DATABASE_URL is not set
    let db_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            println!("SKIPPED: DATABASE_URL not set");
            return;
        }
    };

    // Create multiple storage instances
    let mut handles = vec![];

    for i in 0..5 {
        let url = db_url.clone();
        let handle = tokio::spawn(async move {
            let storage = PostgresStorage::new(&url, 5).await.unwrap();
            storage.init().await.map(|_| i)
        });
        handles.push(handle);
    }

    // All should succeed or at least not cause corruption
    let mut success_count = 0;
    for handle in handles {
        match handle.await.unwrap() {
            Ok(_) => success_count += 1,
            Err(e) => {
                // Some may fail due to concurrent trigger creation, but
                // the database should not be in an inconsistent state
                println!("Init failed (acceptable in concurrent scenario): {}", e);
            }
        }
    }

    // At least one should succeed
    assert!(success_count > 0, "At least one init should succeed");

    // Verify the database is in a consistent state by checking triggers exist
    let storage = PostgresStorage::new(&db_url, 5).await.unwrap();

    // Check DELETE trigger exists
    let delete_trigger: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM pg_trigger WHERE tgname = 'prevent_urls_delete_trigger'",
    )
    .fetch_one(storage.pool.as_ref())
    .await
    .unwrap();

    assert_eq!(
        delete_trigger.0, 1,
        "DELETE trigger should exist exactly once"
    );

    // Check TRUNCATE trigger exists
    let truncate_trigger: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM pg_trigger WHERE tgname = 'prevent_urls_truncate_trigger'",
    )
    .fetch_one(storage.pool.as_ref())
    .await
    .unwrap();

    assert_eq!(
        truncate_trigger.0, 1,
        "TRUNCATE trigger should exist exactly once"
    );
}

#[tokio::test]
async fn test_url_update_history_sqlite() {
    if !should_test_backend("sqlite") {
        return;
    }

    let storage = create_sqlite_storage().await;

    // Create the initial URL.
    storage
        .create_with_code("hist1", "https://v1.example.com", Some("owner"))
        .await
        .unwrap();

    // No history before any update.
    assert!(storage.get_url_history("hist1").await.unwrap().is_empty());

    // Update the destination; the previous URL is recorded in history.
    let updated = storage
        .update_url("hist1", "https://v2.example.com", Some("owner"))
        .await
        .unwrap()
        .expect("update should return the URL");
    assert_eq!(updated.original_url, "https://v2.example.com");

    // The active record reflects the new destination (read path unchanged).
    let active = storage
        .get_authoritative("hist1")
        .await
        .unwrap()
        .expect("URL should exist");
    assert_eq!(active.original_url, "https://v2.example.com");

    // Update again to build up history.
    storage
        .update_url("hist1", "https://v3.example.com", Some("owner"))
        .await
        .unwrap()
        .expect("update should return the URL");

    // History holds both previous destinations, newest first.
    let history = storage.get_url_history("hist1").await.unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].historic_url, "https://v2.example.com");
    assert_eq!(history[1].historic_url, "https://v1.example.com");
    assert!(history[0].changed_at >= history[1].changed_at);

    // Updating a non-existent code returns None.
    assert!(storage
        .update_url("missing", "https://nope.example.com", None)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn test_url_update_history_postgres() {
    if !should_test_backend("postgres") {
        return;
    }

    // Acquire lock to serialize all Postgres tests (shared database)
    let lock = POSTGRES_TABLE_LOCK
        .get_or_init(|| async { Arc::new(tokio::sync::Mutex::new(())) })
        .await;
    let _guard = lock.lock().await;

    let storage = match create_postgres_storage().await {
        Some(storage) => storage,
        None => {
            println!("SKIPPED: DATABASE_URL not set");
            return;
        }
    };

    // Use a unique short code to avoid collisions in the shared database.
    let code = format!("pg_hist_{}", std::process::id());

    storage
        .create_with_code(&code, "https://v1.example.com", Some("owner"))
        .await
        .unwrap();

    assert!(storage.get_url_history(&code).await.unwrap().is_empty());

    storage
        .update_url(&code, "https://v2.example.com", Some("owner"))
        .await
        .unwrap()
        .expect("update should return the URL");

    storage
        .update_url(&code, "https://v3.example.com", Some("owner"))
        .await
        .unwrap()
        .expect("update should return the URL");

    let active = storage
        .get_authoritative(&code)
        .await
        .unwrap()
        .expect("URL should exist");
    assert_eq!(active.original_url, "https://v3.example.com");

    let history = storage.get_url_history(&code).await.unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].historic_url, "https://v2.example.com");
    assert_eq!(history[1].historic_url, "https://v1.example.com");
}

/// Edits one link from many tasks at once. History must hold every destination
/// the link ever had except the one it has now.
async fn assert_simultaneous_edits_keep_history(storage: Arc<dyn Storage>) {
    let code = format!("edits-{}", rand::random::<u32>());
    let first = "https://example.com/first".to_string();
    storage
        .create_with_code(&code, &first, Some("owner"))
        .await
        .unwrap();

    let mut edits = tokio::task::JoinSet::new();
    let mut destinations = vec![first];
    for n in 0..20 {
        let (storage, code) = (Arc::clone(&storage), code.clone());
        let url = format!("https://example.com/{n}");
        destinations.push(url.clone());
        edits.spawn(async move { storage.update_url(&code, &url, Some("owner")).await });
    }
    while let Some(edit) = edits.join_next().await {
        assert!(edit.unwrap().unwrap().is_some());
    }

    let current = storage.get_authoritative(&code).await.unwrap().unwrap();
    destinations.retain(|url| *url != current.original_url);
    let history = storage.get_url_history(&code).await.unwrap();
    let mut recorded: Vec<_> = history
        .into_iter()
        .map(|entry| entry.historic_url)
        .collect();
    recorded.sort();
    destinations.sort();
    assert_eq!(recorded, destinations);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_simultaneous_edits_keep_history_sqlite() {
    if !should_test_backend("sqlite") {
        return;
    }

    // A file, as deployed: connections to a memory database lock differently.
    let path = concat!(env!("CARGO_TARGET_TMPDIR"), "/simultaneous-edits.db");
    let _ = std::fs::remove_file(path);
    let storage = SqliteStorage::new(&format!("sqlite://{path}"), 5)
        .await
        .unwrap();
    storage.init().await.unwrap();
    assert_simultaneous_edits_keep_history(Arc::new(storage)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_simultaneous_edits_keep_history_postgres() {
    if !should_test_backend("postgres") {
        return;
    }

    if let Some(storage) = create_postgres_storage().await {
        let lock = POSTGRES_TABLE_LOCK
            .get_or_init(|| async { Arc::new(tokio::sync::Mutex::new(())) })
            .await;
        let _guard = lock.lock().await;
        assert_simultaneous_edits_keep_history(storage).await;
    }
}

/// Filters without text: every link they allow, newest first, page by page, and
/// for a user who is not an admin only their own.
async fn check_filters_alone(storage: Arc<dyn Storage>) {
    let mine = format!("browse-{}", rand::random::<u32>());
    let other = format!("{mine}-other");
    for i in 0..25 {
        let owner = if i % 5 == 0 { &other } else { &mine };
        let code = format!("{mine}-{i}");
        storage
            .create_with_code(&code, "https://example.com", Some(owner))
            .await
            .unwrap();
        if i % 3 == 0 {
            storage.deactivate(&code).await.unwrap();
        }
    }
    let codes = async |created_by: Option<&str>, is_active, is_admin, user: &str| {
        let mut found = Vec::new();
        let mut cursor = None;
        loop {
            let params = SearchParams {
                q: String::new(),
                created_by: created_by.map(str::to_owned),
                created_from: Some(0),
                created_to: Some(i64::MAX),
                is_active,
                limit: 4,
                cursor,
            };
            let page = storage.search(&params, is_admin, Some(user)).await.unwrap();
            found.extend(page.items.iter().map(|url| url.short_code.clone()));
            cursor = page.next_cursor;
            if cursor.is_none() {
                return found;
            }
        }
    };
    let expected = |keep: fn(i32) -> bool| -> Vec<String> {
        let newest_first = (0..25).rev().filter(|&i| keep(i));
        newest_first.map(|i| format!("{mine}-{i}")).collect()
    };

    assert_eq!(
        codes(Some(&mine), None, true, "admin").await,
        expected(|i| i % 5 != 0)
    );
    assert_eq!(
        codes(Some(&other), Some(false), true, "admin").await,
        expected(|i| i % 5 == 0 && i % 3 == 0)
    );
    // Asking for someone else's links gives a user their own.
    assert_eq!(
        codes(Some(&other), Some(true), false, &mine).await,
        expected(|i| i % 5 != 0 && i % 3 != 0)
    );
}

#[tokio::test]
async fn filters_alone_find_links_sqlite() {
    if should_test_backend("sqlite") {
        check_filters_alone(create_sqlite_storage().await).await;
    }
}

#[tokio::test]
async fn filters_alone_find_links_postgres() {
    if !should_test_backend("postgres") {
        return;
    }
    let lock = POSTGRES_TABLE_LOCK
        .get_or_init(|| async { Arc::new(tokio::sync::Mutex::new(())) })
        .await;
    let _guard = lock.lock().await;
    if let Some(storage) = create_postgres_storage().await {
        check_filters_alone(storage).await;
    }
}
