//! Caller is admin. Who may do what: `src/api/handlers.rs`.

use axum::{http::StatusCode, Router};
use serde_json::{json, Value};
use sqlx::PgPool;
use support::{api, config, encoded, send};

mod support;

async fn create_url(app: &Router, code: &str, url: &str) {
    let (status, _) = send(
        app,
        "POST",
        "/api/urls",
        json!({ "url": url, "custom_code": code }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "URL creation should succeed");
}

#[sqlx::test]
async fn test_update_records_history_and_changes_destination(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "hist", "https://v1.example.com").await;

    let encoded = encoded("hist");

    let (status, body) = send(
        &app,
        "GET",
        &format!("/api/urls/{encoded}/history"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 0);

    let (status, body) = send(
        &app,
        "PATCH",
        &format!("/api/urls/{encoded}"),
        json!({ "url": "https://v2.example.com" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["original_url"], "https://v2.example.com");

    let (status, body) = send(&app, "GET", &format!("/api/urls/{encoded}"), Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["original_url"], "https://v2.example.com");

    let (status, body) = send(
        &app,
        "GET",
        &format!("/api/urls/{encoded}/history"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = body.as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["historic_url"], "https://v1.example.com");

    // Same destination again: nothing changed, so nothing to remember.
    let same = json!({ "url": " https://v2.example.com" });
    let (status, body) = send(&app, "PATCH", &format!("/api/urls/{encoded}"), same).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["original_url"], "https://v2.example.com");
    let (_, body) = send(
        &app,
        "GET",
        &format!("/api/urls/{encoded}/history"),
        Value::Null,
    )
    .await;
    assert_eq!(body.as_array().unwrap().len(), 1);
}

#[sqlx::test]
async fn test_history_is_ordered_newest_first(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "multi", "https://v1.example.com").await;
    let encoded = encoded("multi");

    for next in ["https://v2.example.com", "https://v3.example.com"] {
        let (status, _) = send(
            &app,
            "PATCH",
            &format!("/api/urls/{encoded}"),
            json!({ "url": next }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let (status, body) = send(
        &app,
        "GET",
        &format!("/api/urls/{encoded}/history"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = body.as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["historic_url"], "https://v2.example.com");
    assert_eq!(entries[1]["historic_url"], "https://v1.example.com");
}

#[sqlx::test]
async fn test_update_missing_code_returns_404(db: PgPool) {
    let app = api(&db, config(), None).await;
    let encoded = encoded("nope");
    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/urls/{encoded}"),
        json!({ "url": "https://example.com" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn test_update_empty_url_returns_400(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "empty", "https://v1.example.com").await;
    let encoded = encoded("empty");
    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/urls/{encoded}"),
        json!({ "url": "   " }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// Header cannot carry it raw.
const UNSERVABLE: &str = "https://example.com/caf\u{e9}";
const ENCODED: &str = "https://example.com/caf%C3%A9";

#[sqlx::test]
async fn test_create_refuses_a_destination_http_cannot_carry(db: PgPool) {
    let app = api(&db, config(), None).await;
    let bodies = [
        json!({ "url": UNSERVABLE, "custom_code": "raw" }),
        json!({ "url": UNSERVABLE }),
        json!({ "url": "https://example.com/\u{7f}", "custom_code": "ctl" }),
    ];
    for body in bodies {
        let (status, error) = send(&app, "POST", "/api/urls", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(error["error"].as_str().unwrap().contains("percent-encoded"));
    }
    let (status, _) = send(
        &app,
        "GET",
        &format!("/api/urls/{}", encoded("raw")),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    create_url(&app, "encoded", ENCODED).await;
}

#[sqlx::test]
async fn test_lengths_are_limited_in_bytes(db: PgPool) {
    let app = api(&db, config(), None).await;
    let url = |bytes: usize| format!("https://example.com/{}", "a".repeat(bytes - 20));
    // longest code that page allows, in script that takes most bytes
    create_url(&app, &"\u{5b57}".repeat(64), &url(16_384)).await;
    create_url(&app, &"a".repeat(256), &url(65_536)).await;
    let longest = format!("/api/urls/{}", encoded(&"a".repeat(256)));
    let (status, _) = send(&app, "GET", &longest, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    for body in [
        json!({ "url": url(20), "custom_code": "a".repeat(257) }),
        json!({ "url": url(65_537) }),
    ] {
        let (status, error) = send(&app, "POST", "/api/urls", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(error["error"].as_str().unwrap().contains("is too long"));
    }
    for (bytes, expected) in [(1024, StatusCode::OK), (1025, StatusCode::BAD_REQUEST)] {
        let uri = format!("/api/urls/search?q={}", "a".repeat(bytes));
        assert_eq!(send(&app, "GET", &uri, Value::Null).await.0, expected);
    }
    let (status, error) = send(&app, "POST", "/api/urls", json!({ "url": url(2 << 20) })).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(error["error"].is_string());
}

#[sqlx::test]
async fn test_space_around_a_code_does_not_count(db: PgPool) {
    let app = api(&db, config(), None).await;
    let create = |code: &str| {
        let body = json!({ "url": "https://example.com", "custom_code": code });
        let app = app.clone();
        async move { send(&app, "POST", "/api/urls", body).await.1 }
    };
    assert_eq!(create(" talk ").await["short_code"], "talk");
    let drawn = create("  ").await;
    assert_eq!(drawn["short_code"].as_str().unwrap().len(), 3);
}

/// Browser asks for `/` instead of `/..`, and for `/b` instead of `/a/../b`.
#[sqlx::test]
async fn test_a_browser_can_open_every_code(db: PgPool) {
    let app = api(&db, config(), None).await;
    for code in [".", "..", "a/../b", "./a", "a/.."] {
        let body = json!({ "url": "https://example.com", "custom_code": code });
        let (status, error) = send(&app, "POST", "/api/urls", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{code}");
        assert_eq!(error["error"], "Not a usable short code.");
    }
    for code in ["...", ".a", "a.", "a/b", "a/..b", "%2e%2e"] {
        create_url(&app, code, "https://example.com").await;
    }
}

/// Browser would look for it below short link's own host.
#[sqlx::test]
async fn test_a_destination_names_its_scheme(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "link", "https://example.com").await;
    let link = format!("/api/urls/{}", encoded("link"));
    let ask = |method: &'static str, uri: &str, url: &str| {
        let (app, uri, body) = (app.clone(), uri.to_owned(), json!({ "url": url }));
        async move { send(&app, method, &uri, body).await }
    };

    for url in [
        " ",
        "example.com",
        "/path",
        "//example.com",
        "example.com:80/x",
        "https://",
    ] {
        for (method, uri) in [("POST", "/api/urls"), ("PATCH", &link)] {
            let (status, _) = ask(method, uri, url).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {url:?}");
        }
    }
    for url in [
        "HTTP://localhost:3000/a?b#c",
        "mailto:ann@example.com",
        "tel:123",
        "magnet:?xt=urn:x",
        "com.example.app:/open",
        " https://example.com ",
    ] {
        for (method, uri) in [("POST", "/api/urls"), ("PATCH", &link)] {
            let (_, saved) = ask(method, uri, url).await;
            assert_eq!(saved["original_url"], url.trim(), "{method}");
        }
    }
}

#[sqlx::test]
async fn test_update_refuses_a_destination_http_cannot_carry(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "keep", ENCODED).await;
    let encoded = encoded("keep");

    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/urls/{encoded}"),
        json!({ "url": UNSERVABLE }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, body) = send(&app, "GET", &format!("/api/urls/{encoded}"), Value::Null).await;
    assert_eq!(body["original_url"], ENCODED);
    let (_, history) = send(
        &app,
        "GET",
        &format!("/api/urls/{encoded}/history"),
        Value::Null,
    )
    .await;
    assert_eq!(history.as_array().unwrap().len(), 0);
}

#[sqlx::test]
async fn test_every_filter_works_alone(db: PgPool) {
    let app = api(&db, config(), None).await;
    sqlx::raw_sql(
        "INSERT INTO urls (short_code, original_url, created_at, created_by, is_active) VALUES
             ('old', 'https://example.com/a', 100, NULL, TRUE),
             ('off', 'https://example.com/b', 200, 'ann', FALSE),
             ('new', 'https://example.org/a', 300, 'ann', TRUE)",
    )
    .execute(&db)
    .await
    .unwrap();
    for (query, codes) in [
        ("q=example.com", vec!["off", "old"]),
        ("q=%20new%20", vec!["new"]),
        ("q=_", vec![]),
        ("created_by=ann", vec!["new", "off"]),
        ("created_by=__null__", vec!["old"]),
        ("created_from=200", vec!["new", "off"]),
        ("created_to=200", vec!["old"]),
        ("is_active=false", vec!["off"]),
        ("q=/a&is_active=true&created_from=101", vec!["new"]),
    ] {
        let uri = format!("/api/urls/search?{query}");
        let (_, found) = send(&app, "GET", &uri, Value::Null).await;
        assert_eq!(codes_of(&found["items"]), codes, "{query}");
    }
    for query in ["", "q=", "q=%20"] {
        let uri = format!("/api/urls/search?{query}");
        let (status, _) = send(&app, "GET", &uri, Value::Null).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
    }
}

fn codes_of(links: &Value) -> Vec<&str> {
    let links = links.as_array().unwrap().iter();
    links
        .map(|link| link["short_code"].as_str().unwrap())
        .collect()
}

/// Links of one second go by id.
#[sqlx::test]
async fn test_pages_hold_every_link_once(db: PgPool) {
    let app = api(&db, config(), None).await;
    sqlx::raw_sql(
        "INSERT INTO urls (short_code, original_url, created_at)
         SELECT 'link' || n, 'https://example.com', 100 + n / 3 FROM generate_series(1, 7) n",
    )
    .execute(&db)
    .await
    .unwrap();
    for (uri, links) in [
        ("/api/urls?limit=", "urls"),
        ("/api/urls/search?q=link&limit=", "items"),
    ] {
        for (limit, pages) in [(1, 7), (3, 3), (6, 2), (7, 1), (8, 1)] {
            let mut seen = Vec::new();
            let mut next = String::new();
            for page in 1..=pages {
                let (_, got) = send(&app, "GET", &format!("{uri}{limit}{next}"), Value::Null).await;
                seen.extend(codes_of(&got[links]).into_iter().map(str::to_owned));
                assert_eq!(seen.len(), 7.min(page * limit), "{uri}{limit}");
                assert_eq!(got["has_more"], page < pages, "{uri}{limit}");
                let cursor = got["next_cursor"].as_str();
                assert_eq!(cursor.is_some(), page < pages, "{uri}{limit}");
                next = format!("&cursor={}", cursor.unwrap_or_default());
            }
            let all: Vec<_> = (1..=7).rev().map(|n| format!("link{n}")).collect();
            assert_eq!(seen, all, "{uri}{limit}");
        }
    }
}

/// Database takes no code shorter than this, as if all of them were taken.
#[sqlx::test]
async fn test_a_random_code_is_as_short_as_it_can_be(db: PgPool) {
    let app = api(&db, config(), None).await;
    sqlx::raw_sql(
        "CREATE TABLE least (length INTEGER);
         INSERT INTO least VALUES (0);
         CREATE FUNCTION taken() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
             IF length(NEW.short_code) < (SELECT length FROM least) THEN RETURN NULL; END IF;
             RETURN NEW;
         END $$;
         CREATE TRIGGER taken BEFORE INSERT ON urls FOR EACH ROW EXECUTE FUNCTION taken()",
    )
    .execute(&db)
    .await
    .unwrap();
    for (least, expected) in [
        (0, 3),
        (4, 4),
        (0, 3),
        (5, 5),
        (6, 6),
        (7, 7),
        (40, 40),
        (0, 3),
        (256, 256),
    ] {
        sqlx::query("UPDATE least SET length = $1")
            .bind(least)
            .execute(&db)
            .await
            .unwrap();
        for _ in 0..3 {
            let body = json!({ "url": "https://example.com" });
            let (status, link) = send(&app, "POST", "/api/urls", body).await;
            assert_eq!(status, StatusCode::CREATED);
            let code = link["short_code"].as_str().unwrap();
            assert_eq!(code.len(), expected, "{code}");
            assert!(code.bytes().all(|b| b.is_ascii_alphanumeric()), "{code}");
        }
    }
    sqlx::query("UPDATE least SET length = 1000")
        .execute(&db)
        .await
        .unwrap();
    let body = json!({ "url": "https://example.com" });
    let (status, _) = send(&app, "POST", "/api/urls", body).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[sqlx::test]
async fn test_no_link_has_a_nul(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "link", "https://example.com").await;

    let (status, _) = send(
        &app,
        "POST",
        "/api/urls",
        json!({ "url": "https://example.com", "custom_code": "a\0b" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let link = format!("/api/urls/{}", encoded("a\0b"));
    let change = json!({ "url": "https://example.com" });
    for (method, uri, body) in [
        ("GET", link.clone(), Value::Null),
        ("PATCH", link.clone(), change),
        ("PUT", format!("{link}/deactivate"), Value::Null),
        ("PUT", format!("{link}/reactivate"), Value::Null),
        ("GET", format!("{link}/history"), Value::Null),
        (
            "GET",
            format!("/api/analytics/{}", encoded("a\0b")),
            Value::Null,
        ),
    ] {
        let (status, _) = send(&app, method, &uri, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
    for query in ["q=a%00b", "created_by=a%00b"] {
        let (status, body) = send(
            &app,
            "GET",
            &format!("/api/urls/search?{query}"),
            Value::Null,
        )
        .await;
        assert_eq!(
            (status, &body["items"]),
            (StatusCode::OK, &json!([])),
            "{query}"
        );
    }
}
