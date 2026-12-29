//! Who sees and changes what, through real routes. Sign-in is stood in for by claims.

use std::sync::Arc;

use axum::{
    body::{to_bytes, Body},
    http::{header::CONTENT_TYPE, Request, StatusCode},
    Extension, Router,
};
use lynx::api::{analytics::AnalyticsState, handlers::AppState, signed_in};
use lynx::auth::AuthClaims;
use lynx::cache::LinkCache;
use serde_json::{json, Value};
use sqlx::PgPool;
use support::config;
use tower::ServiceExt;

mod support;

fn routes(db: PgPool) -> Router {
    let config = config();
    let links = Arc::new(LinkCache::new(db.clone(), &config.cache));
    let analytics = AnalyticsState {
        db: db.clone(),
        links: Arc::clone(&links),
        visits: None,
    };
    let state = AppState {
        db,
        links,
        config: Arc::new(config),
        crowded: false.into(),
    };
    signed_in(Arc::new(state), Arc::new(analytics))
}

async fn send(
    routes: &Router,
    user: &str,
    method: &str,
    uri: &str,
    body: Value,
) -> (StatusCode, Value) {
    let claims = AuthClaims(Arc::new(json!({
        "sub": user,
        "is_admin": user == "root",
        "auth_method": "oauth",
    })));
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let routes = routes.clone().layer(Extension(Some(claims)));
    let response = routes.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn create(routes: &Router, user: &str, code: &str) {
    let link = json!({ "url": "https://example.com", "custom_code": code });
    let (status, _) = send(routes, user, "POST", "/urls", link).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[sqlx::test]
async fn admins_list_and_search_everyone_and_others_themselves(db: PgPool) {
    let routes = routes(db);
    for (user, code) in [("ann", "ann-1"), ("joe", "joe-1"), ("root", "root-1")] {
        create(&routes, user, code).await;
    }

    let all: &[&str] = &["root-1", "joe-1", "ann-1"];
    let cases: [(&str, &str, &[&str]); 11] = [
        ("root", "", all),
        ("ann", "", &["ann-1"]),
        ("eve", "", &[]),
        ("root", "/search?q=example", all),
        ("ann", "/search?q=example", &["ann-1"]),
        ("ann", "/search?q=joe", &[]),
        ("root", "/search?created_by=joe", &["joe-1"]),
        ("root", "/search?created_by=joe&q=ann", &[]),
        ("ann", "/search?created_by=ann", &["ann-1"]),
        // Someone else's, asked for by name: narrows own ones to none.
        ("ann", "/search?created_by=joe", &[]),
        ("ann", "/search?created_by=__null__", &[]),
    ];
    for (user, query, expected) in cases {
        let uri = format!("/urls{query}");
        let (status, found) = send(&routes, user, "GET", &uri, Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        let links = found.get("urls").or(found.get("items")).unwrap();
        let links = links.as_array().unwrap().iter();
        let codes: Vec<_> = links.map(|l| l["short_code"].as_str().unwrap()).collect();
        assert_eq!(codes, expected, "{user} {query:?}");
    }
}

#[sqlx::test]
async fn a_code_stays_with_whoever_asked_for_it_first(db: PgPool) {
    let routes = routes(db);
    create(&routes, "ann", "talk").await;
    let ask = async |user: &str, url: &str| {
        let body = json!({ "url": url, "custom_code": "talk" });
        send(&routes, user, "POST", "/urls", body).await
    };
    // Its first answer was lost, so Ann sends it again.
    let (status, again) = ask("ann", "https://example.com").await;
    assert_eq!((status, &again["id"]), (StatusCode::OK, &json!(1)));
    for (user, url) in [
        ("ann", "https://example.com/2"),
        ("joe", "https://example.com"),
        ("root", "https://example.com"),
    ] {
        assert_eq!(ask(user, url).await.0, StatusCode::CONFLICT, "{user} {url}");
    }
    // `dGFsaw`: `talk`
    let off = "/urls/dGFsaw/deactivate";
    send(&routes, "root", "PUT", off, Value::Null).await;
    let (status, _) = ask("ann", "https://example.com").await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[sqlx::test]
async fn a_database_that_fails_turns_no_admin_into_somebody_else(db: PgPool) {
    let routes = routes(db.clone());
    create(&routes, "ann", "link").await;
    lynx::db::users::promote(&db, "joe", "oauth").await.unwrap();
    sqlx::query("ALTER TABLE users RENAME TO away")
        .execute(&db)
        .await
        .unwrap();
    for (method, uri) in [
        ("GET", "/urls"),
        ("GET", "/urls/bGluaw"),
        ("PUT", "/urls/bGluaw/deactivate"),
    ] {
        let (status, _) = send(&routes, "joe", method, uri, Value::Null).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{method} {uri}");
    }
}

#[sqlx::test]
async fn a_link_opens_for_its_creator_and_for_admins(db: PgPool) {
    let routes = routes(db);
    create(&routes, "ann", "link").await;

    let change = json!({ "url": "https://example.com/2" });
    // `bGluaw`: `link`
    for (method, uri, body, creator) in [
        ("GET", "/urls/bGluaw", Value::Null, true),
        ("PATCH", "/urls/bGluaw", change, true),
        ("GET", "/urls/bGluaw/history", Value::Null, true),
        ("GET", "/analytics/bGluaw", Value::Null, true),
        ("GET", "/analytics/bGluaw/aggregate", Value::Null, true),
        ("PUT", "/urls/bGluaw/deactivate", Value::Null, false),
        ("PUT", "/urls/bGluaw/reactivate", Value::Null, false),
    ] {
        for (user, may) in [("joe", false), ("ann", creator), ("root", true)] {
            let (status, _) = send(&routes, user, method, uri, body.clone()).await;
            let expected = if may {
                StatusCode::OK
            } else {
                StatusCode::FORBIDDEN
            };
            assert_eq!(status, expected, "{user} {method} {uri}");
        }
    }
}
