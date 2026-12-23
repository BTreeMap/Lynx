use crate::analytics::{
    AnalyticsGroupBy, AnalyticsRollup, DEFAULT_IP_VERSION, DROPPED_DIMENSION_MARKER,
};
use crate::models::{ShortenedUrl, UrlHistoryEntry};
use crate::storage::{
    ClickIncrement, SearchParams, SearchResult, Storage, StorageError, StorageResult,
};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::convert::TryFrom;
use std::sync::Arc;

pub struct PostgresStorage {
    pub pool: Arc<PgPool>,
}

impl From<PgPool> for PostgresStorage {
    fn from(pool: PgPool) -> Self {
        Self {
            pool: Arc::new(pool),
        }
    }
}

impl PostgresStorage {
    pub async fn new(database_url: &str, max_connections: u32) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .connect(database_url)
            .await?;
        Ok(pool.into())
    }

    // Helper methods for PostgreSQL search queries using pg_trgm
    async fn pg_search_with_created_by_cursor(
        &self,
        like_pattern: &str,
        created_by: &str,
        created_from: Option<i64>,
        created_to: Option<i64>,
        is_active: Option<bool>,
        cursor_created_at: i64,
        cursor_id: i64,
        fetch_limit: i64,
    ) -> Result<Vec<ShortenedUrl>> {
        match (created_from, created_to, is_active) {
            (Some(from), Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at >= $3 AND created_at < $4
                      AND is_active = $5
                      AND (created_at, id) < ($6, $7)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $8
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(from)
            .bind(to)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at >= $3 AND created_at < $4
                      AND (created_at, id) < ($5, $6)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $7
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(from)
            .bind(to)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at >= $3
                      AND is_active = $4
                      AND (created_at, id) < ($5, $6)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $7
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(from)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at >= $3
                      AND (created_at, id) < ($4, $5)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(from)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at < $3
                      AND is_active = $4
                      AND (created_at, id) < ($5, $6)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $7
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(to)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at < $3
                      AND (created_at, id) < ($4, $5)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(to)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND is_active = $3
                      AND (created_at, id) < ($4, $5)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND (created_at, id) < ($3, $4)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
        }
    }

    async fn pg_search_without_created_by_cursor(
        &self,
        like_pattern: &str,
        created_from: Option<i64>,
        created_to: Option<i64>,
        is_active: Option<bool>,
        cursor_created_at: i64,
        cursor_id: i64,
        fetch_limit: i64,
    ) -> Result<Vec<ShortenedUrl>> {
        match (created_from, created_to, is_active) {
            (Some(from), Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at >= $2 AND created_at < $3
                      AND is_active = $4
                      AND (created_at, id) < ($5, $6)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $7
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(to)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at >= $2 AND created_at < $3
                      AND (created_at, id) < ($4, $5)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(to)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at >= $2
                      AND is_active = $3
                      AND (created_at, id) < ($4, $5)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at >= $2
                      AND (created_at, id) < ($3, $4)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at < $2
                      AND is_active = $3
                      AND (created_at, id) < ($4, $5)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(to)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at < $2
                      AND (created_at, id) < ($3, $4)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(to)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND is_active = $2
                      AND (created_at, id) < ($3, $4)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND (created_at, id) < ($2, $3)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
        }
    }

    async fn pg_search_null_created_by_cursor(
        &self,
        like_pattern: &str,
        created_from: Option<i64>,
        created_to: Option<i64>,
        is_active: Option<bool>,
        cursor_created_at: i64,
        cursor_id: i64,
        fetch_limit: i64,
    ) -> Result<Vec<ShortenedUrl>> {
        match (created_from, created_to, is_active) {
            (Some(from), Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at >= $2 AND created_at < $3
                      AND is_active = $4
                      AND (created_at, id) < ($5, $6)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $7
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(to)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at >= $2 AND created_at < $3
                      AND (created_at, id) < ($4, $5)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(to)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at >= $2
                      AND is_active = $3
                      AND (created_at, id) < ($4, $5)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at >= $2
                      AND (created_at, id) < ($3, $4)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at < $2
                      AND is_active = $3
                      AND (created_at, id) < ($4, $5)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(to)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at < $2
                      AND (created_at, id) < ($3, $4)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(to)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND is_active = $2
                      AND (created_at, id) < ($3, $4)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(active)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND (created_at, id) < ($2, $3)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(cursor_created_at)
            .bind(cursor_id)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
        }
    }

    async fn pg_search_null_created_by_no_cursor(
        &self,
        like_pattern: &str,
        created_from: Option<i64>,
        created_to: Option<i64>,
        is_active: Option<bool>,
        fetch_limit: i64,
    ) -> Result<Vec<ShortenedUrl>> {
        match (created_from, created_to, is_active) {
            (Some(from), Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at >= $2 AND created_at < $3
                      AND is_active = $4
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(to)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at >= $2 AND created_at < $3
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(to)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at >= $2
                      AND is_active = $3
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at >= $2
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at < $2
                      AND is_active = $3
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(to)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND created_at < $2
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#,
            )
            .bind(like_pattern)
            .bind(to)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                      AND is_active = $2
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#,
            )
            .bind(like_pattern)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by IS NULL
                    ORDER BY created_at DESC, id DESC
                    LIMIT $2
                    "#,
            )
            .bind(like_pattern)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
        }
    }

    async fn pg_search_with_created_by_no_cursor(
        &self,
        like_pattern: &str,
        created_by: &str,
        created_from: Option<i64>,
        created_to: Option<i64>,
        is_active: Option<bool>,
        fetch_limit: i64,
    ) -> Result<Vec<ShortenedUrl>> {
        match (created_from, created_to, is_active) {
            (Some(from), Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at >= $3 AND created_at < $4
                      AND is_active = $5
                    ORDER BY created_at DESC, id DESC
                    LIMIT $6
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(from)
            .bind(to)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at >= $3 AND created_at < $4
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(from)
            .bind(to)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at >= $3
                      AND is_active = $4
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(from)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at >= $3
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(from)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at < $3
                      AND is_active = $4
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(to)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND created_at < $3
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(to)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                      AND is_active = $3
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_by = $2
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#,
            )
            .bind(like_pattern)
            .bind(created_by)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
        }
    }

    async fn pg_search_without_created_by_no_cursor(
        &self,
        like_pattern: &str,
        created_from: Option<i64>,
        created_to: Option<i64>,
        is_active: Option<bool>,
        fetch_limit: i64,
    ) -> Result<Vec<ShortenedUrl>> {
        match (created_from, created_to, is_active) {
            (Some(from), Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at >= $2 AND created_at < $3
                      AND is_active = $4
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(to)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at >= $2 AND created_at < $3
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(to)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at >= $2
                      AND is_active = $3
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (Some(from), None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at >= $2
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#,
            )
            .bind(like_pattern)
            .bind(from)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at < $2
                      AND is_active = $3
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
            )
            .bind(like_pattern)
            .bind(to)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, Some(to), None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND created_at < $2
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#,
            )
            .bind(like_pattern)
            .bind(to)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, Some(active)) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                      AND is_active = $2
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#,
            )
            .bind(like_pattern)
            .bind(active)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
            (None, None, None) => sqlx::query_as::<_, ShortenedUrl>(
                r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (short_code LIKE $1 OR lower(original_url) LIKE lower($1))
                    ORDER BY created_at DESC, id DESC
                    LIMIT $2
                    "#,
            )
            .bind(like_pattern)
            .bind(fetch_limit)
            .fetch_all(self.pool.as_ref())
            .await
            .map_err(Into::into),
        }
    }
}

#[async_trait]
impl Storage for PostgresStorage {
    async fn init(&self) -> Result<()> {
        sqlx::migrate!().run(self.pool.as_ref()).await?;
        Ok(())
    }

    async fn create_with_code(
        &self,
        short_code: &str,
        original_url: &str,
        created_by: Option<&str>,
    ) -> StorageResult<Arc<ShortenedUrl>> {
        let created_at = crate::clock::unix_now();

        let result = sqlx::query(
            r#"
            INSERT INTO urls (short_code, original_url, created_at, created_by, is_active)
            VALUES ($1, $2, $3, $4, true)
            ON CONFLICT (short_code) DO NOTHING
            "#,
        )
        .bind(short_code)
        .bind(original_url)
        .bind(created_at)
        .bind(created_by)
        .execute(self.pool.as_ref())
        .await
        .map_err(|e| StorageError::Other(e.into()))?;

        if result.rows_affected() == 0 {
            return Err(StorageError::Conflict);
        }

        let row = sqlx::query_as::<_, ShortenedUrl>(
            r#"
            SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
            FROM urls
            WHERE short_code = $1
            "#,
        )
        .bind(short_code)
        .fetch_one(self.pool.as_ref())
        .await
        .map_err(|e| StorageError::Other(e.into()))?;

        Ok(Arc::new(row))
    }

    async fn get(&self, short_code: &str) -> Result<Option<Arc<ShortenedUrl>>> {
        self.get_authoritative(short_code).await
    }

    async fn get_authoritative(&self, short_code: &str) -> Result<Option<Arc<ShortenedUrl>>> {
        let url = sqlx::query_as::<_, ShortenedUrl>(
            r#"
            SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
            FROM urls
            WHERE short_code = $1
            "#,
        )
        .bind(short_code)
        .fetch_optional(self.pool.as_ref())
        .await?;

        Ok(url.map(Arc::new))
    }

    async fn deactivate(&self, short_code: &str) -> Result<bool> {
        let result = sqlx::query(
            r#"
            UPDATE urls
            SET is_active = false
            WHERE short_code = $1
            "#,
        )
        .bind(short_code)
        .execute(self.pool.as_ref())
        .await?;

        Ok(result.rows_affected() > 0)
    }

    async fn reactivate(&self, short_code: &str) -> Result<bool> {
        let result = sqlx::query(
            r#"
            UPDATE urls
            SET is_active = true
            WHERE short_code = $1
            "#,
        )
        .bind(short_code)
        .execute(self.pool.as_ref())
        .await?;

        Ok(result.rows_affected() > 0)
    }

    async fn update_url(
        &self,
        short_code: &str,
        new_url: &str,
        updated_by: Option<&str>,
    ) -> StorageResult<Option<Arc<ShortenedUrl>>> {
        let changed_at = crate::clock::unix_now();

        // The previous destination goes to history in the same statement. The
        // row lock makes a second edit of the same link wait and then record
        // the first one's destination.
        let updated = sqlx::query_as::<_, ShortenedUrl>(
            r#"
            WITH previous AS (
                SELECT short_code, original_url FROM urls WHERE short_code = $1 FOR NO KEY UPDATE
            ), recorded AS (
                INSERT INTO url_history (short_code, historic_url, changed_at, changed_by)
                SELECT short_code, original_url, $3, $4 FROM previous
            )
            UPDATE urls
            SET original_url = $2
            FROM previous
            WHERE urls.short_code = previous.short_code
            RETURNING urls.id, urls.short_code, urls.original_url, urls.created_at,
                      urls.created_by, urls.clicks, urls.is_active
            "#,
        )
        .bind(short_code)
        .bind(new_url)
        .bind(changed_at)
        .bind(updated_by)
        .fetch_optional(self.pool.as_ref())
        .await
        .map_err(|e| anyhow!(e))?;

        Ok(updated.map(Arc::new))
    }

    async fn get_url_history(&self, short_code: &str) -> Result<Vec<UrlHistoryEntry>> {
        let history = sqlx::query_as::<_, UrlHistoryEntry>(
            r#"
            SELECT id, short_code, historic_url, changed_at, changed_by
            FROM url_history
            WHERE short_code = $1
            ORDER BY changed_at DESC, id DESC
            "#,
        )
        .bind(short_code)
        .fetch_all(self.pool.as_ref())
        .await?;

        Ok(history)
    }

    async fn increment_clicks(&self, short_code: &str, amount: u64) -> Result<()> {
        if amount == 0 {
            return Ok(());
        }

        let amount = i64::try_from(amount).map_err(|_| anyhow!("increment amount exceeds i64"))?;

        sqlx::query(
            r#"
            UPDATE urls
            SET clicks = clicks + $2
            WHERE short_code = $1
            "#,
        )
        .bind(short_code)
        .bind(amount)
        .execute(self.pool.as_ref())
        .await?;

        Ok(())
    }

    async fn increment_clicks_batch(&self, increments: &[ClickIncrement]) -> Result<()> {
        if increments.is_empty() {
            return Ok(());
        }

        let short_codes: Vec<&str> = increments.iter().map(ClickIncrement::short_code).collect();
        let amounts: Vec<i64> = increments
            .iter()
            .map(|increment| {
                i64::try_from(increment.amount().get())
                    .map_err(|_| anyhow!("increment amount exceeds i64"))
            })
            .collect::<Result<_>>()?;

        sqlx::query(
            r#"
            UPDATE urls AS url
            SET clicks = url.clicks + increment.amount
            FROM UNNEST($1::text[], $2::bigint[]) AS increment(short_code, amount)
            WHERE url.short_code = increment.short_code
            "#,
        )
        .bind(short_codes)
        .bind(amounts)
        .execute(self.pool.as_ref())
        .await?;

        Ok(())
    }

    async fn list_with_cursor(
        &self,
        limit: i64,
        cursor: Option<(i64, i64)>,
        is_admin: bool,
        user_id: Option<&str>,
    ) -> Result<Vec<Arc<ShortenedUrl>>> {
        let urls = if is_admin || user_id.is_none() {
            // Admin sees all URLs, or when auth is disabled (no user_id), show all
            if let Some((cursor_created_at, cursor_id)) = cursor {
                sqlx::query_as::<_, ShortenedUrl>(
                    r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE (created_at, id) < ($1, $2)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#,
                )
                .bind(cursor_created_at)
                .bind(cursor_id)
                .bind(limit)
                .fetch_all(self.pool.as_ref())
                .await?
            } else {
                sqlx::query_as::<_, ShortenedUrl>(
                    r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    ORDER BY created_at DESC, id DESC
                    LIMIT $1
                    "#,
                )
                .bind(limit)
                .fetch_all(self.pool.as_ref())
                .await?
            }
        } else if let Some(uid) = user_id {
            // Regular user sees only their own URLs
            if let Some((cursor_created_at, cursor_id)) = cursor {
                sqlx::query_as::<_, ShortenedUrl>(
                    r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE created_by = $1 AND (created_at, id) < ($2, $3)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
                )
                .bind(uid)
                .bind(cursor_created_at)
                .bind(cursor_id)
                .bind(limit)
                .fetch_all(self.pool.as_ref())
                .await?
            } else {
                sqlx::query_as::<_, ShortenedUrl>(
                    r#"
                    SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
                    FROM urls
                    WHERE created_by = $1
                    ORDER BY created_at DESC, id DESC
                    LIMIT $2
                    "#,
                )
                .bind(uid)
                .bind(limit)
                .fetch_all(self.pool.as_ref())
                .await?
            }
        } else {
            // Should not reach here, but return empty list
            vec![]
        };

        Ok(urls.into_iter().map(Arc::new).collect())
    }

    async fn upsert_user(
        &self,
        user_id: &str,
        email: Option<&str>,
        auth_method: &str,
    ) -> Result<()> {
        let now = crate::clock::unix_now();

        sqlx::query(
            r#"
            INSERT INTO users (user_id, auth_method, email, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (user_id, auth_method) DO UPDATE SET
                email = COALESCE(EXCLUDED.email, users.email),
                updated_at = EXCLUDED.updated_at
            "#,
        )
        .bind(user_id)
        .bind(auth_method)
        .bind(email)
        .bind(now)
        .bind(now)
        .execute(self.pool.as_ref())
        .await?;

        Ok(())
    }

    async fn is_manual_admin(&self, user_id: &str, auth_method: &str) -> Result<bool> {
        let result = sqlx::query_scalar::<_, i64>(
            r#"
            SELECT COUNT(*) FROM admin_users
            WHERE user_id = $1 AND auth_method = $2
            "#,
        )
        .bind(user_id)
        .bind(auth_method)
        .fetch_one(self.pool.as_ref())
        .await?;

        Ok(result > 0)
    }

    async fn promote_to_admin(&self, user_id: &str, auth_method: &str) -> Result<()> {
        let now = crate::clock::unix_now();

        sqlx::query(
            r#"
            INSERT INTO admin_users (user_id, auth_method, promoted_at)
            VALUES ($1, $2, $3)
            ON CONFLICT (user_id, auth_method) DO NOTHING
            "#,
        )
        .bind(user_id)
        .bind(auth_method)
        .bind(now)
        .execute(self.pool.as_ref())
        .await?;

        Ok(())
    }

    async fn demote_from_admin(&self, user_id: &str, auth_method: &str) -> Result<bool> {
        let result = sqlx::query(
            r#"
            DELETE FROM admin_users
            WHERE user_id = $1 AND auth_method = $2
            "#,
        )
        .bind(user_id)
        .bind(auth_method)
        .execute(self.pool.as_ref())
        .await?;

        Ok(result.rows_affected() > 0)
    }

    async fn list_manual_admins(&self) -> Result<Vec<(String, String, String)>> {
        let admins = sqlx::query_as::<_, (String, String, Option<String>)>(
            r#"
            SELECT a.user_id, a.auth_method, u.email
            FROM admin_users a
            LEFT JOIN users u ON a.user_id = u.user_id AND a.auth_method = u.auth_method
            ORDER BY a.promoted_at DESC
            "#,
        )
        .fetch_all(self.pool.as_ref())
        .await?
        .into_iter()
        .map(|(user_id, auth_method, email)| {
            (
                user_id,
                auth_method,
                email.unwrap_or_else(|| "N/A".to_string()),
            )
        })
        .collect();

        Ok(admins)
    }

    async fn patch_created_by(&self, short_code: &str, new_created_by: &str) -> Result<bool> {
        let result = sqlx::query(
            r#"
            UPDATE urls
            SET created_by = $2
            WHERE short_code = $1
            "#,
        )
        .bind(short_code)
        .bind(new_created_by)
        .execute(self.pool.as_ref())
        .await?;

        Ok(result.rows_affected() > 0)
    }

    async fn patch_all_malformed_created_by(&self, new_created_by: &str) -> Result<i64> {
        let result = sqlx::query(
            r#"
            UPDATE urls
            SET created_by = $1
            WHERE created_by IS NULL 
               OR created_by = '' 
               OR created_by = '00000000-0000-0000-0000-000000000000'
            "#,
        )
        .bind(new_created_by)
        .execute(self.pool.as_ref())
        .await?;

        Ok(result.rows_affected() as i64)
    }

    async fn list_all_users(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<(String, String, String, i64)>> {
        let users = sqlx::query_as::<_, (String, String, Option<String>, i64)>(
            r#"
            SELECT user_id, auth_method, email, created_at
            FROM users
            ORDER BY created_at DESC
            LIMIT $1 OFFSET $2
            "#,
        )
        .bind(limit)
        .bind(offset)
        .fetch_all(self.pool.as_ref())
        .await?
        .into_iter()
        .map(|(user_id, auth_method, email, created_at)| {
            (
                user_id,
                auth_method,
                email.unwrap_or_else(|| "N/A".to_string()),
                created_at,
            )
        })
        .collect();

        Ok(users)
    }

    async fn list_user_links(
        &self,
        user_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Arc<ShortenedUrl>>> {
        let urls = sqlx::query_as::<_, ShortenedUrl>(
            r#"
            SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
            FROM urls
            WHERE created_by = $1
            ORDER BY created_at DESC
            LIMIT $2 OFFSET $3
            "#,
        )
        .bind(user_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(self.pool.as_ref())
        .await?;

        Ok(urls.into_iter().map(Arc::new).collect())
    }

    async fn bulk_deactivate_user_links(&self, user_id: &str) -> Result<i64> {
        let result = sqlx::query(
            r#"
            UPDATE urls
            SET is_active = false
            WHERE created_by = $1 AND is_active = true
            "#,
        )
        .bind(user_id)
        .execute(self.pool.as_ref())
        .await?;

        Ok(result.rows_affected() as i64)
    }

    async fn bulk_reactivate_user_links(&self, user_id: &str) -> Result<i64> {
        let result = sqlx::query(
            r#"
            UPDATE urls
            SET is_active = true
            WHERE created_by = $1 AND is_active = false
            "#,
        )
        .bind(user_id)
        .execute(self.pool.as_ref())
        .await?;

        Ok(result.rows_affected() as i64)
    }

    async fn upsert_analytics_batch(&self, records: Vec<AnalyticsRollup>) -> Result<()> {
        if records.is_empty() {
            return Ok(());
        }

        let now = crate::clock::unix_now();

        let mut short_codes = Vec::with_capacity(records.len());
        let mut time_buckets = Vec::with_capacity(records.len());
        let mut country_codes = Vec::with_capacity(records.len());
        let mut regions = Vec::with_capacity(records.len());
        let mut cities = Vec::with_capacity(records.len());
        let mut asns = Vec::with_capacity(records.len());
        let mut ip_versions = Vec::with_capacity(records.len());
        let mut visit_counts = Vec::with_capacity(records.len());
        for record in records {
            short_codes.push(record.short_code);
            time_buckets.push(record.time_bucket);
            country_codes.push(record.country_code);
            regions.push(record.region);
            cities.push(record.city);
            asns.push(record.asn);
            ip_versions.push(record.ip_version.as_i32());
            visit_counts.push(record.visit_count);
        }

        sqlx::query(
            r#"
            INSERT INTO analytics (
                short_code, time_bucket, country_code, region, city, asn,
                ip_version, visit_count, created_at, updated_at
            )
            SELECT batch.*, $9, $9
            FROM UNNEST(
                $1::text[], $2::bigint[], $3::text[], $4::text[],
                $5::text[], $6::bigint[], $7::integer[], $8::bigint[]
            ) AS batch(
                short_code, time_bucket, country_code, region, city, asn,
                ip_version, visit_count
            )
            ON CONFLICT(short_code, time_bucket, country_code, region, city, asn, ip_version)
            DO UPDATE SET
                visit_count = analytics.visit_count + EXCLUDED.visit_count,
                updated_at = EXCLUDED.updated_at
            "#,
        )
        .bind(short_codes)
        .bind(time_buckets)
        .bind(country_codes)
        .bind(regions)
        .bind(cities)
        .bind(asns)
        .bind(ip_versions)
        .bind(visit_counts)
        .bind(now)
        .execute(self.pool.as_ref())
        .await?;

        Ok(())
    }

    async fn get_analytics(
        &self,
        short_code: &str,
        start_time: Option<i64>,
        end_time: Option<i64>,
        limit: i64,
    ) -> Result<Vec<crate::analytics::AnalyticsEntry>> {
        let results = if let (Some(start), Some(end)) = (start_time, end_time) {
            sqlx::query_as::<_, crate::analytics::AnalyticsEntry>(
                "SELECT id, short_code, time_bucket, country_code, region, city, asn, ip_version, visit_count, created_at, updated_at FROM analytics WHERE short_code = $1 AND time_bucket >= $2 AND time_bucket <= $3 ORDER BY time_bucket DESC LIMIT $4"
            )
            .bind(short_code)
            .bind(start)
            .bind(end)
            .bind(limit)
            .fetch_all(self.pool.as_ref())
            .await?
        } else if let Some(start) = start_time {
            sqlx::query_as::<_, crate::analytics::AnalyticsEntry>(
                "SELECT id, short_code, time_bucket, country_code, region, city, asn, ip_version, visit_count, created_at, updated_at FROM analytics WHERE short_code = $1 AND time_bucket >= $2 ORDER BY time_bucket DESC LIMIT $3"
            )
            .bind(short_code)
            .bind(start)
            .bind(limit)
            .fetch_all(self.pool.as_ref())
            .await?
        } else if let Some(end) = end_time {
            sqlx::query_as::<_, crate::analytics::AnalyticsEntry>(
                "SELECT id, short_code, time_bucket, country_code, region, city, asn, ip_version, visit_count, created_at, updated_at FROM analytics WHERE short_code = $1 AND time_bucket <= $2 ORDER BY time_bucket DESC LIMIT $3"
            )
            .bind(short_code)
            .bind(end)
            .bind(limit)
            .fetch_all(self.pool.as_ref())
            .await?
        } else {
            sqlx::query_as::<_, crate::analytics::AnalyticsEntry>(
                "SELECT id, short_code, time_bucket, country_code, region, city, asn, ip_version, visit_count, created_at, updated_at FROM analytics WHERE short_code = $1 ORDER BY time_bucket DESC LIMIT $2"
            )
            .bind(short_code)
            .bind(limit)
            .fetch_all(self.pool.as_ref())
            .await?
        };

        Ok(results)
    }

    async fn get_analytics_aggregate(
        &self,
        short_code: &str,
        start_time: Option<i64>,
        end_time: Option<i64>,
        group_by: AnalyticsGroupBy,
        limit: i64,
    ) -> Result<Vec<crate::analytics::AnalyticsAggregate>> {
        let group_field = match group_by {
            AnalyticsGroupBy::Country => "country_code",
            AnalyticsGroupBy::Region => {
                // Don't format if region is <dropped>
                "CASE WHEN region = '<dropped>' THEN region ELSE CONCAT(COALESCE(region, 'Unknown'), ', ', COALESCE(country_code, 'Unknown')) END"
            }
            AnalyticsGroupBy::City => {
                // Don't format if city is <dropped>
                "CASE WHEN city = '<dropped>' THEN city ELSE CONCAT(COALESCE(city, 'Unknown'), ', ', COALESCE(region, 'Unknown'), ', ', COALESCE(country_code, 'Unknown')) END"
            }
            AnalyticsGroupBy::Asn => "CAST(asn AS TEXT)",
            AnalyticsGroupBy::Hour => "CAST(time_bucket AS TEXT)",
            AnalyticsGroupBy::Day => "CAST((time_bucket / 86400) * 86400 AS TEXT)",
        };

        let query_str = if let (Some(_start), Some(_end)) = (start_time, end_time) {
            format!(
                "SELECT {} as dimension, CAST(SUM(visit_count) AS BIGINT) as visit_count FROM analytics WHERE short_code = $1 AND time_bucket >= $2 AND time_bucket <= $3 AND {} IS NOT NULL GROUP BY {} ORDER BY visit_count DESC LIMIT $4",
                group_field, group_field, group_field
            )
        } else if let Some(_start) = start_time {
            format!(
                "SELECT {} as dimension, CAST(SUM(visit_count) AS BIGINT) as visit_count FROM analytics WHERE short_code = $1 AND time_bucket >= $2 AND {} IS NOT NULL GROUP BY {} ORDER BY visit_count DESC LIMIT $3",
                group_field, group_field, group_field
            )
        } else if let Some(_end) = end_time {
            format!(
                "SELECT {} as dimension, CAST(SUM(visit_count) AS BIGINT) as visit_count FROM analytics WHERE short_code = $1 AND time_bucket <= $2 AND {} IS NOT NULL GROUP BY {} ORDER BY visit_count DESC LIMIT $3",
                group_field, group_field, group_field
            )
        } else {
            format!(
                "SELECT {} as dimension, CAST(SUM(visit_count) AS BIGINT) as visit_count FROM analytics WHERE short_code = $1 AND {} IS NOT NULL GROUP BY {} ORDER BY visit_count DESC LIMIT $2",
                group_field, group_field, group_field
            )
        };

        let results = if let (Some(start), Some(end)) = (start_time, end_time) {
            sqlx::query_as::<_, crate::analytics::AnalyticsAggregate>(sqlx::AssertSqlSafe(
                query_str.as_str(),
            ))
            .bind(short_code)
            .bind(start)
            .bind(end)
            .bind(limit)
            .fetch_all(self.pool.as_ref())
            .await?
        } else if let Some(start) = start_time {
            sqlx::query_as::<_, crate::analytics::AnalyticsAggregate>(sqlx::AssertSqlSafe(
                query_str.as_str(),
            ))
            .bind(short_code)
            .bind(start)
            .bind(limit)
            .fetch_all(self.pool.as_ref())
            .await?
        } else if let Some(end) = end_time {
            sqlx::query_as::<_, crate::analytics::AnalyticsAggregate>(sqlx::AssertSqlSafe(
                query_str.as_str(),
            ))
            .bind(short_code)
            .bind(end)
            .bind(limit)
            .fetch_all(self.pool.as_ref())
            .await?
        } else {
            sqlx::query_as::<_, crate::analytics::AnalyticsAggregate>(sqlx::AssertSqlSafe(
                query_str.as_str(),
            ))
            .bind(short_code)
            .bind(limit)
            .fetch_all(self.pool.as_ref())
            .await?
        };

        Ok(results)
    }

    async fn prune_analytics(
        &self,
        retention_days: i64,
        drop_dimensions: &[String],
    ) -> Result<(i64, i64)> {
        // Compute cutoff_time and round to the start of an hour
        // This ensures time_bucket is always a valid hourly boundary
        let raw_cutoff_time = crate::clock::unix_now() - (retention_days * 86400);
        let cutoff_time = (raw_cutoff_time / 3600) * 3600;

        // Count old entries before pruning
        let count_query = "SELECT COUNT(*)::BIGINT FROM analytics WHERE time_bucket < $1";
        let old_count: (i64,) = sqlx::query_as(count_query)
            .bind(cutoff_time)
            .fetch_one(self.pool.as_ref())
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
                    select_fields
                        .push(format!("'{}'::TEXT as {}", DROPPED_DIMENSION_MARKER, field));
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

        let now = crate::clock::unix_now();
        let mut tx = self.pool.begin().await?;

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

    async fn search(
        &self,
        params: &SearchParams,
        is_admin: bool,
        user_id: Option<&str>,
    ) -> Result<SearchResult> {
        // Build the LIKE pattern for substring search
        // Escape backslashes first, then special LIKE characters
        let like_pattern = format!(
            "%{}%",
            params
                .q
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );

        // Build the query based on user permissions
        // Non-admin users can only search their own URLs
        let effective_created_by = if is_admin {
            params.created_by.clone()
        } else {
            // Non-admin must search only their own URLs
            user_id.map(|s| s.to_string())
        };

        // Fetch limit + 1 to determine if there are more results
        let fetch_limit = params.limit + 1;

        // Build and execute the query using pg_trgm LIKE/ILIKE
        let urls = if let Some((cursor_created_at, cursor_id)) = params.cursor {
            if let Some(ref created_by_filter) = effective_created_by {
                if created_by_filter == "__null__" {
                    // Filter for NULL created_by with cursor
                    self.pg_search_null_created_by_cursor(
                        &like_pattern,
                        params.created_from,
                        params.created_to,
                        params.is_active,
                        cursor_created_at,
                        cursor_id,
                        fetch_limit,
                    )
                    .await?
                } else {
                    // Filter for specific created_by with cursor
                    self.pg_search_with_created_by_cursor(
                        &like_pattern,
                        created_by_filter,
                        params.created_from,
                        params.created_to,
                        params.is_active,
                        cursor_created_at,
                        cursor_id,
                        fetch_limit,
                    )
                    .await?
                }
            } else {
                // No created_by filter with cursor
                self.pg_search_without_created_by_cursor(
                    &like_pattern,
                    params.created_from,
                    params.created_to,
                    params.is_active,
                    cursor_created_at,
                    cursor_id,
                    fetch_limit,
                )
                .await?
            }
        } else {
            // No cursor
            if let Some(ref created_by_filter) = effective_created_by {
                if created_by_filter == "__null__" {
                    // Filter for NULL created_by without cursor
                    self.pg_search_null_created_by_no_cursor(
                        &like_pattern,
                        params.created_from,
                        params.created_to,
                        params.is_active,
                        fetch_limit,
                    )
                    .await?
                } else {
                    // Filter for specific created_by without cursor
                    self.pg_search_with_created_by_no_cursor(
                        &like_pattern,
                        created_by_filter,
                        params.created_from,
                        params.created_to,
                        params.is_active,
                        fetch_limit,
                    )
                    .await?
                }
            } else {
                // No created_by filter without cursor
                self.pg_search_without_created_by_no_cursor(
                    &like_pattern,
                    params.created_from,
                    params.created_to,
                    params.is_active,
                    fetch_limit,
                )
                .await?
            }
        };

        // Check if there are more results
        let has_more = urls.len() > params.limit as usize;
        let items: Vec<Arc<ShortenedUrl>> = urls
            .into_iter()
            .take(params.limit as usize)
            .map(Arc::new)
            .collect();

        // Generate next cursor if there are more results
        let next_cursor = if has_more && !items.is_empty() {
            let last = items.last().unwrap();
            Some((last.created_at, last.id))
        } else {
            None
        };

        Ok(SearchResult {
            items,
            next_cursor,
            has_more,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::IpVersion;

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

    fn storage(pool: PgPool) -> Arc<dyn Storage> {
        Arc::new(PostgresStorage::from(pool))
    }

    async fn create_test_urls(storage: &Arc<dyn Storage>) {
        // Create URL with normal user
        storage
            .create_with_code("normal1", "https://example.com/1", Some("user123"))
            .await
            .unwrap();

        // Create URL with all-zero UUID (malformed)
        storage
            .create_with_code(
                "malformed1",
                "https://example.com/2",
                Some("00000000-0000-0000-0000-000000000000"),
            )
            .await
            .unwrap();

        // Create URL with empty string (malformed)
        storage
            .create_with_code("malformed2", "https://example.com/3", Some(""))
            .await
            .unwrap();

        // Create URL with null created_by (malformed)
        storage
            .create_with_code("malformed3", "https://example.com/4", None)
            .await
            .unwrap();

        // Create another normal URL
        storage
            .create_with_code("normal2", "https://example.com/5", Some("user456"))
            .await
            .unwrap();

        // Create another all-zero UUID URL
        storage
            .create_with_code(
                "malformed4",
                "https://example.com/6",
                Some("00000000-0000-0000-0000-000000000000"),
            )
            .await
            .unwrap();
    }

    #[sqlx::test]
    async fn test_patch_created_by_single_url(pool: PgPool) {
        let storage = storage(pool);
        create_test_urls(&storage).await;

        // Patch a single URL
        let updated = storage
            .patch_created_by("malformed1", "newuser789")
            .await
            .unwrap();
        assert!(updated, "Should have updated the URL");

        // Verify the patch
        let url = storage.get_authoritative("malformed1").await.unwrap();
        assert!(url.is_some());
        assert_eq!(url.unwrap().created_by, Some("newuser789".to_string()));

        // Verify other URLs are unchanged
        let url2 = storage.get_authoritative("normal1").await.unwrap();
        assert_eq!(url2.unwrap().created_by, Some("user123".to_string()));
    }

    #[sqlx::test]
    async fn test_patch_created_by_nonexistent_url(pool: PgPool) {
        let storage = storage(pool);

        // Try to patch a URL that doesn't exist
        let updated = storage
            .patch_created_by("nonexistent", "newuser789")
            .await
            .unwrap();
        assert!(!updated, "Should not have updated nonexistent URL");
    }

    #[sqlx::test]
    async fn test_patch_all_malformed_created_by(pool: PgPool) {
        let storage = storage(pool);
        create_test_urls(&storage).await;

        // Patch all malformed URLs
        let count = storage
            .patch_all_malformed_created_by("fixeduser")
            .await
            .unwrap();

        // Should have patched 4 malformed entries (2 all-zero UUID, 1 empty string, 1 null)
        assert_eq!(count, 4, "Should have patched exactly 4 malformed URLs");

        // Verify malformed URLs are now fixed
        let url1 = storage.get_authoritative("malformed1").await.unwrap();
        assert_eq!(url1.unwrap().created_by, Some("fixeduser".to_string()));

        let url2 = storage.get_authoritative("malformed2").await.unwrap();
        assert_eq!(url2.unwrap().created_by, Some("fixeduser".to_string()));

        let url3 = storage.get_authoritative("malformed3").await.unwrap();
        assert_eq!(url3.unwrap().created_by, Some("fixeduser".to_string()));

        let url4 = storage.get_authoritative("malformed4").await.unwrap();
        assert_eq!(url4.unwrap().created_by, Some("fixeduser".to_string()));

        // Verify normal URLs are unchanged
        let normal1 = storage.get_authoritative("normal1").await.unwrap();
        assert_eq!(normal1.unwrap().created_by, Some("user123".to_string()));

        let normal2 = storage.get_authoritative("normal2").await.unwrap();
        assert_eq!(normal2.unwrap().created_by, Some("user456".to_string()));
    }

    #[sqlx::test]
    async fn test_patch_all_malformed_no_malformed_urls(pool: PgPool) {
        let storage = storage(pool);

        // Create only normal URLs
        storage
            .create_with_code("normal1", "https://example.com/1", Some("user123"))
            .await
            .unwrap();
        storage
            .create_with_code("normal2", "https://example.com/2", Some("user456"))
            .await
            .unwrap();

        // Try to patch all malformed URLs
        let count = storage
            .patch_all_malformed_created_by("fixeduser")
            .await
            .unwrap();

        assert_eq!(count, 0, "Should have patched 0 URLs when all are normal");

        // Verify URLs are unchanged
        let url1 = storage.get_authoritative("normal1").await.unwrap();
        assert_eq!(url1.unwrap().created_by, Some("user123".to_string()));

        let url2 = storage.get_authoritative("normal2").await.unwrap();
        assert_eq!(url2.unwrap().created_by, Some("user456".to_string()));
    }

    #[sqlx::test]
    async fn test_patch_does_not_overwrite_valid_uuids(pool: PgPool) {
        let storage = storage(pool);

        // Create URLs with valid UUIDs and other user IDs
        storage
            .create_with_code(
                "valid_uuid",
                "https://example.com/1",
                Some("123e4567-e89b-12d3-a456-426614174000"),
            )
            .await
            .unwrap();

        storage
            .create_with_code(
                "email_user",
                "https://example.com/2",
                Some("user@example.com"),
            )
            .await
            .unwrap();

        storage
            .create_with_code("simple_id", "https://example.com/3", Some("admin"))
            .await
            .unwrap();

        // Create one malformed URL
        storage
            .create_with_code(
                "malformed",
                "https://example.com/4",
                Some("00000000-0000-0000-0000-000000000000"),
            )
            .await
            .unwrap();

        // Patch all malformed URLs
        let count = storage
            .patch_all_malformed_created_by("fixeduser")
            .await
            .unwrap();

        assert_eq!(count, 1, "Should have patched only 1 malformed URL");

        // Verify valid UUIDs and other IDs are unchanged
        let url1 = storage.get_authoritative("valid_uuid").await.unwrap();
        assert_eq!(
            url1.unwrap().created_by,
            Some("123e4567-e89b-12d3-a456-426614174000".to_string())
        );

        let url2 = storage.get_authoritative("email_user").await.unwrap();
        assert_eq!(
            url2.unwrap().created_by,
            Some("user@example.com".to_string())
        );

        let url3 = storage.get_authoritative("simple_id").await.unwrap();
        assert_eq!(url3.unwrap().created_by, Some("admin".to_string()));

        // Verify malformed URL is fixed
        let url4 = storage.get_authoritative("malformed").await.unwrap();
        assert_eq!(url4.unwrap().created_by, Some("fixeduser".to_string()));
    }

    #[sqlx::test]
    async fn test_patch_single_url_updates_only_target(pool: PgPool) {
        let storage = storage(pool);

        // Create multiple malformed URLs
        storage
            .create_with_code(
                "malformed1",
                "https://example.com/1",
                Some("00000000-0000-0000-0000-000000000000"),
            )
            .await
            .unwrap();

        storage
            .create_with_code("malformed2", "https://example.com/2", None)
            .await
            .unwrap();

        storage
            .create_with_code("malformed3", "https://example.com/3", Some(""))
            .await
            .unwrap();

        // Patch only one URL
        let updated = storage
            .patch_created_by("malformed2", "specificuser")
            .await
            .unwrap();
        assert!(updated);

        // Verify only the targeted URL is updated
        let url1 = storage.get_authoritative("malformed1").await.unwrap();
        assert_eq!(
            url1.unwrap().created_by,
            Some("00000000-0000-0000-0000-000000000000".to_string())
        );

        let url2 = storage.get_authoritative("malformed2").await.unwrap();
        assert_eq!(url2.unwrap().created_by, Some("specificuser".to_string()));

        let url3 = storage.get_authoritative("malformed3").await.unwrap();
        assert_eq!(url3.unwrap().created_by, Some("".to_string()));
    }

    #[sqlx::test]
    async fn test_list_all_users(pool: PgPool) {
        let storage = storage(pool);

        // Create test users
        storage
            .upsert_user("user1", Some("user1@example.com"), "oauth")
            .await
            .unwrap();
        storage
            .upsert_user("user2", Some("user2@example.com"), "oauth")
            .await
            .unwrap();
        storage
            .upsert_user("user3", None, "cloudflare")
            .await
            .unwrap();

        // List all users
        let users = storage.list_all_users(10, 0).await.unwrap();
        assert_eq!(users.len(), 3);

        // Test pagination
        let users_page1 = storage.list_all_users(2, 0).await.unwrap();
        assert_eq!(users_page1.len(), 2);

        let users_page2 = storage.list_all_users(2, 2).await.unwrap();
        assert_eq!(users_page2.len(), 1);
    }

    #[sqlx::test]
    async fn test_list_user_links(pool: PgPool) {
        let storage = storage(pool);

        // Create test URLs for different users
        storage
            .create_with_code("link1", "https://example.com/1", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("link2", "https://example.com/2", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("link3", "https://example.com/3", Some("user2"))
            .await
            .unwrap();

        // List links for user1
        let links = storage.list_user_links("user1", 10, 0).await.unwrap();
        assert_eq!(links.len(), 2);

        // List links for user2
        let links = storage.list_user_links("user2", 10, 0).await.unwrap();
        assert_eq!(links.len(), 1);

        // List links for non-existent user
        let links = storage.list_user_links("nonexistent", 10, 0).await.unwrap();
        assert_eq!(links.len(), 0);
    }

    #[sqlx::test]
    async fn test_bulk_deactivate_user_links(pool: PgPool) {
        let storage = storage(pool);

        // Create test URLs for a user
        storage
            .create_with_code("link1", "https://example.com/1", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("link2", "https://example.com/2", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("link3", "https://example.com/3", Some("user2"))
            .await
            .unwrap();

        // Deactivate all links for user1
        let count = storage.bulk_deactivate_user_links("user1").await.unwrap();
        assert_eq!(count, 2);

        // Verify user1's links are deactivated
        let link1 = storage.get_authoritative("link1").await.unwrap().unwrap();
        assert!(!link1.is_active);

        let link2 = storage.get_authoritative("link2").await.unwrap().unwrap();
        assert!(!link2.is_active);

        // Verify user2's link is still active
        let link3 = storage.get_authoritative("link3").await.unwrap().unwrap();
        assert!(link3.is_active);

        // Try to deactivate again (should return 0)
        let count = storage.bulk_deactivate_user_links("user1").await.unwrap();
        assert_eq!(count, 0);
    }

    #[sqlx::test]
    async fn test_bulk_reactivate_user_links(pool: PgPool) {
        let storage = storage(pool);

        // Create and deactivate test URLs for a user
        storage
            .create_with_code("link1", "https://example.com/1", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("link2", "https://example.com/2", Some("user1"))
            .await
            .unwrap();
        storage.deactivate("link1").await.unwrap();
        storage.deactivate("link2").await.unwrap();

        // Reactivate all links for user1
        let count = storage.bulk_reactivate_user_links("user1").await.unwrap();
        assert_eq!(count, 2);

        // Verify user1's links are reactivated
        let link1 = storage.get_authoritative("link1").await.unwrap().unwrap();
        assert!(link1.is_active);

        let link2 = storage.get_authoritative("link2").await.unwrap().unwrap();
        assert!(link2.is_active);

        // Try to reactivate again (should return 0)
        let count = storage.bulk_reactivate_user_links("user1").await.unwrap();
        assert_eq!(count, 0);
    }

    #[sqlx::test]
    async fn test_analytics_upsert_and_retrieval(pool: PgPool) {
        let storage = storage(pool);

        // Create a short code
        storage
            .create_with_code("test123", "https://example.com", Some("user1"))
            .await
            .unwrap();

        // Insert analytics records
        let time_bucket = 1698768000; // Some timestamp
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

        // Retrieve analytics
        let analytics = storage
            .get_analytics("test123", None, None, 100)
            .await
            .unwrap();

        assert_eq!(analytics.len(), 2);

        // Verify visit counts
        let total_visits: i64 = analytics.iter().map(|a| a.visit_count).sum();
        assert_eq!(total_visits, 8);
    }

    #[sqlx::test]
    async fn test_analytics_aggregate_by_country(pool: PgPool) {
        let storage = storage(pool);

        // Create a short code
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

        // Aggregate by country
        let aggregates = storage
            .get_analytics_aggregate("multi", None, None, AnalyticsGroupBy::Country, 10)
            .await
            .unwrap();

        assert_eq!(aggregates.len(), 2); // US and GB

        // Verify totals
        let total: i64 = aggregates.iter().map(|a| a.visit_count).sum();
        assert_eq!(total, 18);

        // Find US aggregate (should be 13 = 10 + 3)
        let us_agg = aggregates.iter().find(|a| a.dimension == "US").unwrap();
        assert_eq!(us_agg.visit_count, 13);

        // Find GB aggregate (should be 5)
        let gb_agg = aggregates.iter().find(|a| a.dimension == "GB").unwrap();
        assert_eq!(gb_agg.visit_count, 5);
    }

    #[sqlx::test]
    async fn test_analytics_aggregate_by_region(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        let time_bucket = 1698768000;
        let records = vec![
            rollup(
                "test",
                time_bucket,
                Some("US"),
                Some("CA"),
                Some("LA"),
                None,
                7,
            ),
            rollup(
                "test",
                time_bucket,
                Some("US"),
                Some("NY"),
                Some("NYC"),
                None,
                4,
            ),
            rollup(
                "test",
                time_bucket,
                Some("US"),
                Some("CA"),
                Some("SF"),
                None,
                2,
            ),
        ];

        storage.upsert_analytics_batch(records).await.unwrap();

        // Aggregate by region
        let aggregates = storage
            .get_analytics_aggregate("test", None, None, AnalyticsGroupBy::Region, 10)
            .await
            .unwrap();

        assert_eq!(aggregates.len(), 2); // CA and NY

        let total: i64 = aggregates.iter().map(|a| a.visit_count).sum();
        assert_eq!(total, 13);

        // CA should have 9 visits (7 + 2), formatted as "CA, US"
        let ca_agg = aggregates.iter().find(|a| a.dimension == "CA, US").unwrap();
        assert_eq!(ca_agg.visit_count, 9);
    }

    #[sqlx::test]
    async fn test_analytics_aggregate_by_asn(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        let time_bucket = 1698768000;
        let records = vec![
            rollup("test", time_bucket, Some("US"), None, None, Some(15169), 8),
            rollup("test", time_bucket, Some("US"), None, None, Some(16509), 3),
            rollup("test", time_bucket, Some("GB"), None, None, Some(15169), 2),
        ];

        storage.upsert_analytics_batch(records).await.unwrap();

        // Aggregate by ASN
        let aggregates = storage
            .get_analytics_aggregate("test", None, None, AnalyticsGroupBy::Asn, 10)
            .await
            .unwrap();

        assert_eq!(aggregates.len(), 2);

        let total: i64 = aggregates.iter().map(|a| a.visit_count).sum();
        assert_eq!(total, 13);

        // ASN 15169 should have 10 visits (8 + 2)
        let asn_agg = aggregates.iter().find(|a| a.dimension == "15169").unwrap();
        assert_eq!(asn_agg.visit_count, 10);
    }

    #[sqlx::test]
    async fn test_analytics_time_range_filtering(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        // Insert records with different time buckets
        let records = vec![
            rollup("test", 1000, Some("US"), None, None, None, 5),
            rollup("test", 2000, Some("US"), None, None, None, 3),
            rollup("test", 3000, Some("US"), None, None, None, 7),
        ];

        storage.upsert_analytics_batch(records).await.unwrap();

        // Query with start time
        let analytics = storage
            .get_analytics("test", Some(1500), None, 100)
            .await
            .unwrap();
        let total: i64 = analytics.iter().map(|a| a.visit_count).sum();
        assert_eq!(total, 10); // Only records from 2000 and 3000

        // Query with end time
        let analytics = storage
            .get_analytics("test", None, Some(2500), 100)
            .await
            .unwrap();
        let total: i64 = analytics.iter().map(|a| a.visit_count).sum();
        assert_eq!(total, 8); // Only records from 1000 and 2000

        // Query with both start and end time
        let analytics = storage
            .get_analytics("test", Some(1500), Some(2500), 100)
            .await
            .unwrap();
        let total: i64 = analytics.iter().map(|a| a.visit_count).sum();
        assert_eq!(total, 3); // Only record from 2000
    }

    #[sqlx::test]
    async fn test_analytics_upsert_increments_existing(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        let time_bucket = 1698768000;

        // Insert initial record - all fields need to match for the UNIQUE constraint to trigger
        let records = vec![rollup(
            "test",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("SF"),
            Some(15169),
            5,
        )];
        storage.upsert_analytics_batch(records).await.unwrap();

        // Upsert same key with more visits - all fields must match
        let records = vec![rollup(
            "test",
            time_bucket,
            Some("US"),
            Some("CA"),
            Some("SF"),
            Some(15169),
            3,
        )];
        storage.upsert_analytics_batch(records).await.unwrap();

        // Should have incremented, not replaced
        let analytics = storage
            .get_analytics("test", None, None, 100)
            .await
            .unwrap();

        assert_eq!(analytics.len(), 1);
        assert_eq!(analytics[0].visit_count, 8); // 5 + 3
    }

    #[sqlx::test]
    async fn test_analytics_aggregate_with_time_range(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        // Insert records with different time buckets
        let records = vec![
            rollup("test", 1000, Some("US"), None, None, None, 5),
            rollup("test", 2000, Some("GB"), None, None, None, 3),
            rollup("test", 3000, Some("US"), None, None, None, 7),
        ];

        storage.upsert_analytics_batch(records).await.unwrap();

        // Aggregate with time range that includes only middle record
        let aggregates = storage
            .get_analytics_aggregate(
                "test",
                Some(1500),
                Some(2500),
                AnalyticsGroupBy::Country,
                10,
            )
            .await
            .unwrap();

        assert_eq!(aggregates.len(), 1);
        assert_eq!(aggregates[0].dimension, "GB");
        assert_eq!(aggregates[0].visit_count, 3);
    }

    #[sqlx::test]
    async fn test_analytics_aggregate_by_city_formatting(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        let time_bucket = 1698768000;
        let records = vec![
            // Full geo data: city, region, country
            rollup(
                "test",
                time_bucket,
                Some("CA"),
                Some("Ontario"),
                Some("Toronto"),
                None,
                5,
            ),
            // Same city, different count
            rollup(
                "test",
                time_bucket,
                Some("CA"),
                Some("Ontario"),
                Some("Toronto"),
                None,
                3,
            ),
            // Different city, same region and country
            rollup(
                "test",
                time_bucket,
                Some("CA"),
                Some("Ontario"),
                Some("Ottawa"),
                None,
                2,
            ),
            // Missing region
            rollup(
                "test",
                time_bucket,
                Some("US"),
                None,
                Some("Portland"),
                None,
                1,
            ),
        ];

        storage.upsert_analytics_batch(records).await.unwrap();

        // Aggregate by city
        let aggregates = storage
            .get_analytics_aggregate("test", None, None, AnalyticsGroupBy::City, 10)
            .await
            .unwrap();

        assert_eq!(aggregates.len(), 3);

        let total: i64 = aggregates.iter().map(|a| a.visit_count).sum();
        assert_eq!(total, 11);

        // Toronto should be "Toronto, Ontario, CA" with 8 visits (5 + 3)
        let toronto_agg = aggregates
            .iter()
            .find(|a| a.dimension == "Toronto, Ontario, CA")
            .unwrap();
        assert_eq!(toronto_agg.visit_count, 8);

        // Ottawa should be "Ottawa, Ontario, CA" with 2 visits
        let ottawa_agg = aggregates
            .iter()
            .find(|a| a.dimension == "Ottawa, Ontario, CA")
            .unwrap();
        assert_eq!(ottawa_agg.visit_count, 2);

        // Portland should be "Portland, Unknown, US" (missing region)
        let portland_agg = aggregates
            .iter()
            .find(|a| a.dimension == "Portland, Unknown, US")
            .unwrap();
        assert_eq!(portland_agg.visit_count, 1);
    }

    #[sqlx::test]
    async fn test_analytics_aggregate_by_region_formatting(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        let time_bucket = 1698768000;
        let records = vec![
            // Full data: country and region
            rollup(
                "test",
                time_bucket,
                Some("CA"),
                Some("Ontario"),
                Some("Toronto"),
                None,
                5,
            ),
            rollup(
                "test",
                time_bucket,
                Some("CA"),
                Some("Ontario"),
                Some("Ottawa"),
                None,
                3,
            ),
            // Different region, same country
            rollup(
                "test",
                time_bucket,
                Some("CA"),
                Some("Quebec"),
                Some("Montreal"),
                None,
                2,
            ),
            // Missing country (edge case)
            rollup(
                "test",
                time_bucket,
                None,
                Some("Texas"),
                Some("Austin"),
                None,
                1,
            ),
        ];

        storage.upsert_analytics_batch(records).await.unwrap();

        // Aggregate by region
        let aggregates = storage
            .get_analytics_aggregate("test", None, None, AnalyticsGroupBy::Region, 10)
            .await
            .unwrap();

        assert_eq!(aggregates.len(), 3);

        let total: i64 = aggregates.iter().map(|a| a.visit_count).sum();
        assert_eq!(total, 11);

        // Ontario should be "Ontario, CA" with 8 visits (5 + 3)
        let ontario_agg = aggregates
            .iter()
            .find(|a| a.dimension == "Ontario, CA")
            .unwrap();
        assert_eq!(ontario_agg.visit_count, 8);

        // Quebec should be "Quebec, CA" with 2 visits
        let quebec_agg = aggregates
            .iter()
            .find(|a| a.dimension == "Quebec, CA")
            .unwrap();
        assert_eq!(quebec_agg.visit_count, 2);

        // Texas should be "Texas, Unknown" (missing country)
        let texas_agg = aggregates
            .iter()
            .find(|a| a.dimension == "Texas, Unknown")
            .unwrap();
        assert_eq!(texas_agg.visit_count, 1);
    }

    #[sqlx::test]
    async fn test_analytics_prune_drops_dimensions(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        // Create analytics data older than 30 days
        let old_time = crate::clock::unix_now() - (40 * 86400); // 40 days ago
        let recent_time = crate::clock::unix_now() - (10 * 86400); // 10 days ago

        let records = vec![
            // Old records (will be pruned)
            rollup(
                "test",
                old_time,
                Some("US"),
                Some("CA"),
                Some("SF"),
                Some(15169),
                5,
            ),
            rollup(
                "test",
                old_time + 3600,
                Some("US"),
                Some("CA"),
                Some("LA"),
                Some(15169),
                3,
            ),
            rollup(
                "test",
                old_time,
                Some("GB"),
                Some("England"),
                Some("London"),
                Some(16509),
                2,
            ),
            // Recent records (will not be pruned)
            rollup(
                "test",
                recent_time,
                Some("CA"),
                Some("Ontario"),
                Some("Toronto"),
                None,
                4,
            ),
        ];

        storage.upsert_analytics_batch(records).await.unwrap();

        // Prune with dropping city and region dimensions
        let (deleted, _inserted) = storage
            .prune_analytics(30, &["city".to_string(), "region".to_string()])
            .await
            .unwrap();

        assert_eq!(deleted, 3, "Should have deleted 3 old entries");
        // Aggregated entries with current timestamp are created and should remain
        // (they won't be deleted because their time_bucket is current time > cutoff)
    }

    #[sqlx::test]
    async fn test_analytics_prune_sets_time_bucket_to_cutoff(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        // Create analytics data with different hours
        let old_time = crate::clock::unix_now() - (40 * 86400); // 40 days ago

        let records = vec![
            rollup(
                "test",
                old_time,
                Some("US"),
                Some("CA"),
                Some("SF"),
                None,
                5,
            ),
            rollup(
                "test",
                old_time + 3600,
                Some("US"),
                Some("CA"),
                Some("SF"),
                None,
                3,
            ), // Different hour
            rollup(
                "test",
                old_time + 7200,
                Some("US"),
                Some("CA"),
                Some("SF"),
                None,
                2,
            ), // Another hour
        ];

        storage.upsert_analytics_batch(records).await.unwrap();

        // Prune (time_bucket is always set to cutoff_time now)
        let (deleted, inserted) = storage.prune_analytics(30, &[]).await.unwrap();

        assert_eq!(deleted, 3, "Should have deleted 3 old entries");
        assert_eq!(
            inserted, 1,
            "Should have created 1 aggregated entry with all data"
        );

        // Verify the aggregated entry has time_bucket set to cutoff_time
        let analytics = storage
            .get_analytics("test", None, None, 100)
            .await
            .unwrap();
        assert_eq!(analytics.len(), 1);
        assert_eq!(analytics[0].visit_count, 10); // 5 + 3 + 2

        // The time_bucket should be at the cutoff_time (rounded to hour start)
        let raw_cutoff = crate::clock::unix_now() - (30 * 86400);
        let expected_cutoff = (raw_cutoff / 3600) * 3600;
        assert_eq!(analytics[0].time_bucket, expected_cutoff);
    }

    #[sqlx::test]
    async fn test_analytics_aggregate_handles_dropped_markers(pool: PgPool) {
        let storage = storage(pool);

        storage
            .create_with_code("test", "https://example.com", Some("user1"))
            .await
            .unwrap();

        let time_bucket = 1698768000;
        let records = vec![
            // Normal entry
            rollup(
                "test",
                time_bucket,
                Some("US"),
                Some("CA"),
                Some("SF"),
                None,
                5,
            ),
            // Pruned entry with <dropped> markers
            rollup(
                "test",
                time_bucket,
                Some("US"),
                Some("<dropped>"),
                Some("<dropped>"),
                None,
                3,
            ),
        ];

        storage.upsert_analytics_batch(records).await.unwrap();

        // Aggregate by city
        let city_aggregates = storage
            .get_analytics_aggregate("test", None, None, AnalyticsGroupBy::City, 10)
            .await
            .unwrap();

        assert_eq!(city_aggregates.len(), 2);

        // Normal entry should be formatted as "SF, CA, US"
        let sf_agg = city_aggregates.iter().find(|a| a.dimension == "SF, CA, US");
        assert!(sf_agg.is_some(), "Should have SF, CA, US entry");
        assert_eq!(sf_agg.unwrap().visit_count, 5);

        // Dropped entry should remain as "<dropped>"
        let dropped_agg = city_aggregates.iter().find(|a| a.dimension == "<dropped>");
        assert!(dropped_agg.is_some(), "Should have <dropped> entry");
        assert_eq!(dropped_agg.unwrap().visit_count, 3);

        // Aggregate by region
        let region_aggregates = storage
            .get_analytics_aggregate("test", None, None, AnalyticsGroupBy::Region, 10)
            .await
            .unwrap();

        assert_eq!(region_aggregates.len(), 2);

        // Normal entry should be formatted as "CA, US"
        let ca_agg = region_aggregates.iter().find(|a| a.dimension == "CA, US");
        assert!(ca_agg.is_some(), "Should have CA, US entry");

        // Dropped entry should remain as "<dropped>"
        let dropped_region_agg = region_aggregates
            .iter()
            .find(|a| a.dimension == "<dropped>");
        assert!(
            dropped_region_agg.is_some(),
            "Should have <dropped> entry for region"
        );
    }

    // Search functionality tests
    #[sqlx::test]
    async fn test_search_by_short_code(pool: PgPool) {
        let storage = storage(pool);

        // Create test URLs
        storage
            .create_with_code("abc123", "https://example.com/1", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("xyz789", "https://example.com/2", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("abc456", "https://different.com/3", Some("user2"))
            .await
            .unwrap();

        // Search for "abc" - should find abc123 and abc456
        let params = SearchParams {
            q: "abc".to_string(),
            created_by: None,
            created_from: None,
            created_to: None,
            is_active: None,
            limit: 50,
            cursor: None,
        };

        let result = storage.search(&params, true, None).await.unwrap();
        assert_eq!(result.items.len(), 2);
        assert!(result.items.iter().any(|u| u.short_code == "abc123"));
        assert!(result.items.iter().any(|u| u.short_code == "abc456"));
    }

    #[sqlx::test]
    async fn test_search_by_original_url(pool: PgPool) {
        let storage = storage(pool);

        // Create test URLs
        storage
            .create_with_code("link1", "https://github.com/project", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("link2", "https://GITHUB.com/other", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("link3", "https://example.com/test", Some("user1"))
            .await
            .unwrap();

        // Search for "github" - should find both github URLs (case-insensitive)
        let params = SearchParams {
            q: "github".to_string(),
            created_by: None,
            created_from: None,
            created_to: None,
            is_active: None,
            limit: 50,
            cursor: None,
        };

        let result = storage.search(&params, true, None).await.unwrap();
        assert_eq!(result.items.len(), 2);
    }

    #[sqlx::test]
    async fn test_search_user_isolation(pool: PgPool) {
        let storage = storage(pool);

        // Create URLs for different users
        storage
            .create_with_code("user1link", "https://example.com/1", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("user2link", "https://example.com/2", Some("user2"))
            .await
            .unwrap();

        // Non-admin user1 searching should only see their own URLs
        let params = SearchParams {
            q: "link".to_string(),
            created_by: None,
            created_from: None,
            created_to: None,
            is_active: None,
            limit: 50,
            cursor: None,
        };

        // Non-admin user1 should only see user1link
        let result = storage.search(&params, false, Some("user1")).await.unwrap();
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].short_code, "user1link");

        // Admin should see all links
        let result = storage.search(&params, true, Some("admin")).await.unwrap();
        assert_eq!(result.items.len(), 2);
    }

    #[sqlx::test]
    async fn test_search_with_filters(pool: PgPool) {
        let storage = storage(pool);

        // Create test URLs
        storage
            .create_with_code("active1", "https://example.com/1", Some("user1"))
            .await
            .unwrap();

        // Deactivate one URL
        storage.deactivate("active1").await.unwrap();

        storage
            .create_with_code("active2", "https://example.com/2", Some("user1"))
            .await
            .unwrap();

        // Search for active URLs only
        let params = SearchParams {
            q: "example".to_string(),
            created_by: None,
            created_from: None,
            created_to: None,
            is_active: Some(true),
            limit: 50,
            cursor: None,
        };

        let result = storage.search(&params, true, None).await.unwrap();
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].short_code, "active2");

        // Search for inactive URLs only
        let params = SearchParams {
            q: "example".to_string(),
            created_by: None,
            created_from: None,
            created_to: None,
            is_active: Some(false),
            limit: 50,
            cursor: None,
        };

        let result = storage.search(&params, true, None).await.unwrap();
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].short_code, "active1");
    }

    #[sqlx::test]
    async fn test_search_pagination(pool: PgPool) {
        let storage = storage(pool);

        // Create multiple URLs
        for i in 0..5 {
            storage
                .create_with_code(
                    &format!("test{}", i),
                    &format!("https://example.com/{}", i),
                    Some("user1"),
                )
                .await
                .unwrap();
        }

        // Search with limit 2
        let params = SearchParams {
            q: "test".to_string(),
            created_by: None,
            created_from: None,
            created_to: None,
            is_active: None,
            limit: 2,
            cursor: None,
        };

        let result = storage.search(&params, true, None).await.unwrap();
        assert_eq!(result.items.len(), 2);
        assert!(result.has_more);
        assert!(result.next_cursor.is_some());

        // Fetch next page
        let params = SearchParams {
            q: "test".to_string(),
            created_by: None,
            created_from: None,
            created_to: None,
            is_active: None,
            limit: 2,
            cursor: result.next_cursor,
        };

        let result2 = storage.search(&params, true, None).await.unwrap();
        assert_eq!(result2.items.len(), 2);
        assert!(result2.has_more);
    }

    #[sqlx::test]
    async fn test_search_short_code_case_sensitive(pool: PgPool) {
        let storage = storage(pool);

        // Create URLs with mixed case short codes
        storage
            .create_with_code("AbCdEf", "https://example.com/1", Some("user1"))
            .await
            .unwrap();
        storage
            .create_with_code("abcdef", "https://example.com/2", Some("user1"))
            .await
            .unwrap();

        // Search for "AbC" (uppercase) - should only find AbCdEf
        let params = SearchParams {
            q: "AbC".to_string(),
            created_by: None,
            created_from: None,
            created_to: None,
            is_active: None,
            limit: 50,
            cursor: None,
        };

        let result = storage.search(&params, true, None).await.unwrap();
        // Short code search is case-sensitive, so only AbCdEf should match
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].short_code, "AbCdEf");
    }
}
