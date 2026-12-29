pub mod links;
pub mod users;
pub mod visits;

use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::{Connection, PgConnection, PgPool};

/// PostgreSQL that restarts leaves dead connections behind. One that worked a moment ago is not asked again: that would
/// be a second round trip for every query.
const TRUSTED: Duration = Duration::from_secs(1);

pub async fn connect(url: &str, max_connections: u32) -> Result<PgPool, sqlx::Error> {
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(10))
        .test_before_acquire(false)
        .before_acquire(|connection, use_| {
            Box::pin(async move { Ok(use_.idle_for < TRUSTED || connection.ping().await.is_ok()) })
        })
        .connect(url)
        .await?;
    // Edited migration fails here: checksums differ.
    sqlx::migrate!().run(&pool).await?;
    Ok(pool)
}

/// Error means: not saved. If connection breaks during commit, only PostgreSQL knows, so this asks until it hears.
/// For sums that would count twice if saved again.
pub(crate) async fn once(
    db: &PgPool,
    work: impl AsyncFnOnce(&mut PgConnection) -> sqlx::Result<()>,
) -> sqlx::Result<()> {
    let mut saving = db.begin().await?;
    let id: String = sqlx::query_scalar("SELECT pg_current_xact_id()::text")
        .fetch_one(&mut *saving)
        .await?;
    work(&mut saving).await?;
    let Err(error) = saving.commit().await else {
        return Ok(());
    };
    loop {
        let ends: sqlx::Result<Option<String>> =
            sqlx::query_scalar("SELECT pg_xact_status($1::text::xid8)")
                .bind(&id)
                .fetch_one(db)
                .await;
        match ends.as_ref().map(|end| end.as_deref()) {
            Ok(Some("committed")) => return Ok(()),
            Ok(Some("in progress")) | Err(_) => {
                tokio::time::sleep(Duration::from_millis(500)).await
            }
            Ok(_) => return Err(error),
        }
    }
}
