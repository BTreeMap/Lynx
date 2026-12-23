//! A database with stored emails keeps its users and loses the emails, down to
//! the bytes in its files.

use lynx::storage::{PostgresStorage, SqliteStorage, Storage};
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool, SqlitePool};

const OLD_USERS: &str = "CREATE TABLE users (
    user_id TEXT NOT NULL, auth_method TEXT NOT NULL, email TEXT,
    created_at BIGINT NOT NULL, updated_at BIGINT NOT NULL,
    PRIMARY KEY (user_id, auth_method))";

/// 300 users with an email each, as many again without one, and one email per
/// user that an update replaced.
fn fill() -> Vec<String> {
    let mut steps = vec![OLD_USERS.to_owned()];
    for id in 0..300 {
        steps.push(format!(
            "INSERT INTO users VALUES ('u{id}', 'oauth', 'first{id}@example.com', {id}, {id}), ('n{id}', 'oauth', NULL, {id}, {id})"
        ));
        steps.push(format!(
            "UPDATE users SET email = 'second{id}@example.com' WHERE user_id = 'u{id}'"
        ));
    }
    steps
}

async fn assert_users_kept(storage: &dyn Storage) {
    let users = storage.list_all_users(1000, 0).await.unwrap();
    assert_eq!(users.len(), 600);
    assert!(users.contains(&("u7".into(), "oauth".into(), 7)));
    assert!(users.contains(&("n299".into(), "oauth".into(), 299)));
    storage.upsert_user("u7", "oauth").await.unwrap();
    assert_eq!(storage.list_all_users(1000, 0).await.unwrap().len(), 600);
}

fn holds_email(bytes: &[u8]) -> bool {
    bytes.windows(12).any(|w| w == b"@example.com")
}

#[tokio::test]
async fn sqlite_forgets_stored_emails() {
    for journal in ["DELETE", "WAL"] {
        let name = format!("lynx-emails-{journal}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("lynx.db");
        let url = format!("sqlite://{}", path.display());
        let files = || -> Vec<u8> {
            let files = std::fs::read_dir(&dir).unwrap();
            files
                .flat_map(|f| std::fs::read(f.unwrap().path()).unwrap())
                .collect()
        };

        let pool = SqlitePool::connect(&format!("{url}?mode=rwc"))
            .await
            .unwrap();
        sqlx::query(AssertSqlSafe(format!("PRAGMA journal_mode = {journal}")))
            .execute(&pool)
            .await
            .unwrap();
        for step in fill() {
            sqlx::query(AssertSqlSafe(step))
                .execute(&pool)
                .await
                .unwrap();
        }
        pool.close().await;
        assert!(holds_email(&files()), "the test looks in the right place");

        for _ in 0..2 {
            let storage = SqliteStorage::new(&url, 5).await.unwrap();
            storage.init().await.unwrap();
            assert!(!holds_email(&files()), "{journal}");
            assert_users_kept(&storage).await;
            storage.pool.close().await;
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[tokio::test]
async fn postgres_forgets_stored_emails() {
    if std::env::var("DATABASE_BACKEND").as_deref() != Ok("postgres") {
        return;
    }
    // A database of its own: the others share one, and this one starts from an old table.
    let shared = std::env::var("DATABASE_URL").unwrap();
    let (server, _) = shared.rsplit_once('/').unwrap();
    let mut admin = PgConnection::connect(&shared).await.unwrap();
    for step in [
        "DROP DATABASE IF EXISTS lynx_emails",
        "CREATE DATABASE lynx_emails",
    ] {
        sqlx::query(step).execute(&mut admin).await.unwrap();
    }
    let url = format!("{server}/lynx_emails");
    let pool = PgPool::connect(&url).await.unwrap();
    for step in fill() {
        sqlx::query(AssertSqlSafe(step))
            .execute(&pool)
            .await
            .unwrap();
    }
    let table = async || -> Vec<u8> {
        sqlx::query("CHECKPOINT").execute(&pool).await.unwrap();
        sqlx::query_scalar("SELECT pg_read_binary_file(pg_relation_filepath('users'))")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert!(
        holds_email(&table().await),
        "the test looks in the right place"
    );

    for _ in 0..2 {
        let storage = PostgresStorage::new(&url, 5).await.unwrap();
        storage.init().await.unwrap();
        assert!(!holds_email(&table().await));
        assert_users_kept(&storage).await;
    }
}
