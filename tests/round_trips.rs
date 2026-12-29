//! A request asks the database as often as it must, and no more: once, and before that whose link it is. Counted on the
//! wire, where a pool that tests its connections first and a loop over rows both show.

use axum::http::StatusCode;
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
