use sqlx::{FromRow, PgPool, Result};

use crate::clock::unix_now;

/// A person is an id from one sign-in method.
#[derive(Debug, FromRow)]
pub struct User {
    pub user_id: String,
    pub auth_method: String,
    pub email: Option<String>,
}

#[derive(Debug, FromRow)]
pub struct SeenUser {
    #[sqlx(flatten)]
    pub user: User,
    pub created_at: i64,
}

/// Records that someone signed in.
pub async fn seen(
    db: &PgPool,
    user_id: &str,
    auth_method: &str,
    email: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO users (user_id, auth_method, email, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $4)
         ON CONFLICT (user_id, auth_method) DO UPDATE SET
             email = COALESCE(EXCLUDED.email, users.email),
             updated_at = EXCLUDED.updated_at",
    )
    .bind(user_id)
    .bind(auth_method)
    .bind(email)
    .bind(unix_now())
    .execute(db)
    .await?;
    Ok(())
}

/// One page of the people who signed in, newest first.
pub async fn page(db: &PgPool, limit: i64, offset: i64) -> Result<Vec<SeenUser>> {
    sqlx::query_as(
        "SELECT user_id, auth_method, email, created_at FROM users
         ORDER BY created_at DESC LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await
}

pub async fn is_admin(db: &PgPool, user_id: &str, auth_method: &str) -> Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM admin_users WHERE user_id = $1 AND auth_method = $2)",
    )
    .bind(user_id)
    .bind(auth_method)
    .fetch_one(db)
    .await
}

/// The people promoted by hand, latest first.
pub async fn admins(db: &PgPool) -> Result<Vec<User>> {
    sqlx::query_as(
        "SELECT user_id, auth_method, email
         FROM admin_users LEFT JOIN users USING (user_id, auth_method)
         ORDER BY promoted_at DESC",
    )
    .fetch_all(db)
    .await
}

pub async fn promote(db: &PgPool, user_id: &str, auth_method: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO admin_users (user_id, auth_method, promoted_at) VALUES ($1, $2, $3)
         ON CONFLICT (user_id, auth_method) DO NOTHING",
    )
    .bind(user_id)
    .bind(auth_method)
    .bind(unix_now())
    .execute(db)
    .await?;
    Ok(())
}

/// Returns whether the person was an admin.
pub async fn demote(db: &PgPool, user_id: &str, auth_method: &str) -> Result<bool> {
    let removed = sqlx::query("DELETE FROM admin_users WHERE user_id = $1 AND auth_method = $2")
        .bind(user_id)
        .bind(auth_method)
        .execute(db)
        .await?;
    Ok(removed.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test]
    async fn people_are_told_apart_by_id_and_sign_in_method(db: PgPool) {
        seen(&db, "ann", "oauth", Some("ann@example.com"))
            .await
            .unwrap();
        seen(&db, "ann", "cloudflare", None).await.unwrap();
        seen(&db, "ann", "oauth", Some("new@example.com"))
            .await
            .unwrap();

        let all = page(&db, 10, 0).await.unwrap();
        assert_eq!(all.len(), 2);
        let oauth = all.iter().find(|u| u.user.auth_method == "oauth").unwrap();
        assert_eq!(oauth.user.email.as_deref(), Some("new@example.com"));
        assert_eq!(page(&db, 1, 1).await.unwrap().len(), 1);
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

        assert!(demote(&db, "ann", "oauth").await.unwrap());
        assert!(!demote(&db, "ann", "oauth").await.unwrap());
        assert!(!is_admin(&db, "ann", "oauth").await.unwrap());
    }
}
