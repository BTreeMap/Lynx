//! A request asks the database as often as it must, and no more: once, and before that whose link it is. Counted on the
//! wire, where a pool that tests its connections first and a loop over rows both show.

use axum::http::StatusCode;
use lynx::cache::LinkCache;
use serde_json::{json, Value};
use sqlx::PgPool;
use support::{api, config, send};

mod relay;
mod support;

#[sqlx::test]
async fn requests_ask_the_database_no_more_than_they_must(db: PgPool) {
    let (url, done) = relay::start(&db).await;
    let through = lynx::db::connect(&url, 1).await.unwrap();
    let app = api(&through, config(), None).await;
    let link = json!({ "url": "https://example.com", "custom_code": "link" });
    let (at, moved) = (
        "/api/urls/bGluaw",
        json!({ "url": "https://example.com/2" }),
    );
    let clicks = "/api/analytics/bGluaw";
    let cases = [
        ("POST", "/api/urls".to_owned(), link, 1),
        ("POST", "/api/urls".into(), moved.clone(), 1),
        ("GET", "/api/urls?limit=50".into(), Value::Null, 1),
        ("GET", "/api/urls/search?q=example".into(), Value::Null, 1),
        ("GET", at.into(), Value::Null, 1),
        ("PATCH", at.into(), moved, 2),
        ("PUT", format!("{at}/deactivate"), Value::Null, 1),
        ("GET", format!("{at}/history"), Value::Null, 2),
        ("GET", clicks.into(), Value::Null, 2),
        ("GET", format!("{clicks}/aggregate"), Value::Null, 2),
    ];
    for (method, uri, body, expected) in cases {
        let before = done.statements();
        let (status, answer) = send(&app, method, &uri, body).await;
        assert!(status.is_success(), "{method} {uri}: {status} {answer}");
        let asked = done.statements() - before;
        assert_eq!(asked, expected, "{method} {uri}");
    }

    // Sqlx asks a connection that comes back if it still works. It must not ask before use, too.
    let before = done.turns();
    for _ in 0..20 {
        let (status, _) = send(&app, "GET", "/api/urls", Value::Null).await;
        assert_eq!(status, StatusCode::OK);
    }
    let turns = done.turns() - before;
    assert!((39..=41).contains(&turns), "{turns} turns for 20 requests");
}

/// One day every code of three characters is taken.
#[sqlx::test]
async fn a_random_code_grows_and_still_takes_one_statement(db: PgPool) {
    sqlx::query(
        "WITH letters AS (SELECT chr(n) AS c FROM generate_series(48, 122) n WHERE chr(n) ~ '[0-9A-Za-z]')
         INSERT INTO urls (short_code, original_url, created_by, created_at)
         SELECT a.c || b.c || c.c, 'https://example.com', 'ann', 0 FROM letters a, letters b, letters c",
    )
    .execute(&db)
    .await
    .unwrap();
    let (url, done) = relay::start(&db).await;
    let through = lynx::db::connect(&url, 1).await.unwrap();
    let app = api(&through, config(), None).await;
    for expected in [2, 1, 1] {
        let before = done.statements();
        let link = json!({ "url": "https://example.com" });
        let (_, made) = send(&app, "POST", "/api/urls", link).await;
        assert_eq!(made["short_code"].as_str().map(str::len), Some(4));
        assert_eq!(done.statements() - before, expected);
    }
}

/// Its first visitor asks memory alone, though code was unknown a moment before.
#[sqlx::test]
async fn a_new_link_is_in_memory(db: PgPool) {
    let links = LinkCache::new(db, &config().cache);
    let codes = ["talk", "next"].map(String::from);
    for code in &codes {
        assert!(links.redirect(code).await.unwrap().is_none());
    }
    let made = links.create(&codes[0], "https://example.com", "ann").await;
    assert!(made.unwrap().is_some());
    let made = links
        .create_first_free(&codes, "https://example.com", "ann")
        .await;
    assert_eq!(made.unwrap().unwrap().short_code, codes[1]);
    for code in &codes {
        assert!(links.cached(code).await.flatten().is_some(), "{code}");
    }
}
