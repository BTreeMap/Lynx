pub mod links;
pub mod users;
pub mod visits;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

pub async fn connect(url: &str, max_connections: u32) -> Result<PgPool, sqlx::Error> {
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .connect(url)
        .await?;
    // Applied migrations are recorded with checksums; an edited one fails here.
    sqlx::migrate!().run(&pool).await?;
    Ok(pool)
}
