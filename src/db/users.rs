use sqlx::{FromRow, PgPool, Result};

use crate::clock::unix_now;

/// Id is unique per sign-in method only.
#[derive(Debug, FromRow)]
pub struct User {
    pub user_id: String,
    pub auth_method: String,
    pub created_at: i64,
    /// Made admin by hand.
    pub promoted_at: Option<i64>,
}

/// Returns whether they are admin. `updated_at` tells to a day when they were here: every page asks this, and a write each
/// time would make it wait for disk.
pub async fn seen(db: &PgPool, user_id: &str, auth_method: &str) -> Result<bool> {
    let now = unix_now();
    let known: Option<bool> = sqlx::query_scalar(
        "SELECT promoted_at IS NOT NULL FROM users
         WHERE user_id = $1 AND auth_method = $2 AND updated_at > $3",
    )
    .bind(user_id)
    .bind(auth_method)
    .bind(now - 86_400)
    .fetch_optional(db)
    .await?;
    if let Some(is_admin) = known {
        return Ok(is_admin);
    }
    sqlx::query_scalar(
        "INSERT INTO users (user_id, auth_method, created_at, updated_at)
         VALUES ($1, $2, $3, $3)
         ON CONFLICT (user_id, auth_method) DO UPDATE SET updated_at = EXCLUDED.updated_at
         RETURNING promoted_at IS NOT NULL",
    )
    .bind(user_id)
    .bind(auth_method)
    .bind(now)
    .fetch_one(db)
    .await
}

pub async fn page(db: &PgPool, limit: i64, offset: i64) -> Result<Vec<User>> {
    sqlx::query_as(
        "SELECT user_id, auth_method, created_at, promoted_at FROM users
         ORDER BY created_at DESC LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await
}

pub async fn is_admin(db: &PgPool, user_id: &str, auth_method: &str) -> Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT FROM users
             WHERE user_id = $1 AND auth_method = $2 AND promoted_at IS NOT NULL
         )",
    )
    .bind(user_id)
    .bind(auth_method)
    .fetch_one(db)
    .await
}

pub async fn admins(db: &PgPool) -> Result<Vec<User>> {
    sqlx::query_as(
        "SELECT user_id, auth_method, created_at, promoted_at FROM users
         WHERE promoted_at IS NOT NULL ORDER BY promoted_at DESC",
    )
    .fetch_all(db)
    .await
}

/// Also for someone yet to sign in.
pub async fn promote(db: &PgPool, user_id: &str, auth_method: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO users (user_id, auth_method, created_at, updated_at, promoted_at)
         VALUES ($1, $2, $3, $3, $3)
         ON CONFLICT (user_id, auth_method) DO UPDATE SET promoted_at = EXCLUDED.promoted_at
         WHERE users.promoted_at IS NULL",
    )
    .bind(user_id)
    .bind(auth_method)
    .bind(unix_now())
    .execute(db)
    .await?;
    Ok(())
}

/// False: was no admin.
pub async fn demote(db: &PgPool, user_id: &str, auth_method: &str) -> Result<bool> {
    let demoted = sqlx::query(
        "UPDATE users SET promoted_at = NULL
         WHERE user_id = $1 AND auth_method = $2 AND promoted_at IS NOT NULL",
    )
    .bind(user_id)
    .bind(auth_method)
    .execute(db)
    .await?;
    Ok(demoted.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test]
    async fn people_are_told_apart_by_id_and_sign_in_method(db: PgPool) {
        seen(&db, "ann", "oauth").await.unwrap();
        seen(&db, "ann", "cloudflare").await.unwrap();
        seen(&db, "ann", "oauth").await.unwrap();

        assert_eq!(page(&db, 10, 0).await.unwrap().len(), 2);
        assert_eq!(page(&db, 1, 1).await.unwrap().len(), 1);
    }

    #[sqlx::test]
    async fn a_visit_is_noted_once_a_day(db: PgPool) {
        let noted = async || {
            let visit = sqlx::query_as("SELECT created_at, updated_at, xmin::text FROM users");
            visit.fetch_one(&db).await.unwrap()
        };
        seen(&db, "ann", "oauth").await.unwrap();
        let first: (i64, i64, String) = noted().await;
        seen(&db, "ann", "oauth").await.unwrap();
        // Same version of row: nothing was written.
        assert_eq!(noted().await, first);

        let day_before = "UPDATE users SET created_at = 7, updated_at = updated_at - 86400";
        sqlx::query(day_before).execute(&db).await.unwrap();
        seen(&db, "ann", "oauth").await.unwrap();
        let (created, updated, _) = noted().await;
        assert_eq!(created, 7);
        assert!(updated >= first.1);
    }

    #[sqlx::test]
    async fn an_admin_is_promoted_and_demoted(db: PgPool) {
        assert!(!is_admin(&db, "ann", "oauth").await.unwrap());
        promote(&db, "ann", "oauth").await.unwrap();
        promote(&db, "ann", "oauth").await.unwrap();

        assert!(is_admin(&db, "ann", "oauth").await.unwrap());
        assert!(!is_admin(&db, "ann", "cloudflare").await.unwrap());
        let promoted = admins(&db).await.unwrap();
        assert_eq!(promoted.len(), 1);
        assert_eq!(promoted[0].user_id, "ann");
        assert!(seen(&db, "ann", "oauth").await.unwrap());
        assert!(!seen(&db, "ann", "cloudflare").await.unwrap());
        assert!(is_admin(&db, "ann", "oauth").await.unwrap());

        assert!(demote(&db, "ann", "oauth").await.unwrap());
        assert!(!demote(&db, "ann", "oauth").await.unwrap());
        assert!(!is_admin(&db, "ann", "oauth").await.unwrap());
    }
}
