//! `users` has no email column. A table that still has one loses it at startup,
//! and the bytes with it: dropping the column alone leaves every address
//! readable in the database file.

use anyhow::Result;
use sqlx::{Connection, PgPool, SqlitePool};

/// With `secure_delete`, emptying the table zeroes its pages, including what
/// earlier updates left behind in them. The checkpoint clears the log.
pub(super) async fn sqlite(pool: &SqlitePool) -> Result<()> {
    let found: bool = sqlx::query_scalar(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('users') WHERE name = 'email'",
    )
    .fetch_one(pool)
    .await?;
    if !found {
        return Ok(());
    }

    // The pragma lasts as long as its connection, so this one does not go back.
    let mut connection = pool.acquire().await?.detach();
    sqlx::query("PRAGMA secure_delete = ON")
        .execute(&mut connection)
        .await?;
    let mut transaction = connection.begin().await?;
    for step in [
        "CREATE TEMP TABLE kept AS SELECT user_id, auth_method, created_at, updated_at FROM users",
        "DELETE FROM users",
        "ALTER TABLE users DROP COLUMN email",
        "INSERT INTO users (user_id, auth_method, created_at, updated_at) SELECT * FROM kept",
        "DROP TABLE kept",
    ] {
        sqlx::query(step).execute(&mut *transaction).await?;
    }
    transaction.commit().await?;
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(&mut connection)
        .await?;
    connection.close().await?;
    Ok(())
}

/// `VACUUM FULL` writes the table anew without the old rows. The column goes
/// last: if startup stops halfway, the next one finds it and starts over.
pub(super) async fn postgres(pool: &PgPool) -> Result<()> {
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM pg_attribute WHERE attrelid = 'users'::regclass AND attname = 'email')",
    )
    .fetch_one(pool)
    .await?;
    if !found {
        return Ok(());
    }
    for step in [
        "UPDATE users SET email = NULL",
        "VACUUM (FULL) users",
        "ALTER TABLE users DROP COLUMN email",
    ] {
        sqlx::query(step).execute(pool).await?;
    }
    Ok(())
}
