use std::sync::Arc;

use sqlx::{PgPool, QueryBuilder, Result};

use crate::clock::unix_now;
use crate::models::{ShortenedUrl, UrlHistoryEntry};
use crate::tally::Sums;

/// `None`: code is taken.
pub async fn create(
    db: &PgPool,
    short_code: &str,
    original_url: &str,
    created_by: &str,
) -> Result<Option<ShortenedUrl>> {
    sqlx::query_as(
        "INSERT INTO urls (short_code, original_url, created_at, created_by)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (short_code) DO NOTHING
         RETURNING id, short_code, original_url, created_at, created_by, clicks, is_active",
    )
    .bind(short_code)
    .bind(original_url)
    .bind(unix_now())
    .bind(created_by)
    .fetch_optional(db)
    .await
}

/// Takes first of `short_codes` that is free, in one statement. `None`: none is.
/// Scalar subquery, not `EXISTS`: that becomes join, which may look up all codes first.
pub async fn create_first_free(
    db: &PgPool,
    short_codes: &[String],
    original_url: &str,
    created_by: &str,
) -> Result<Option<ShortenedUrl>> {
    sqlx::query_as(
        "INSERT INTO urls (short_code, original_url, created_at, created_by)
         SELECT short_code, $2, $3, $4
         FROM UNNEST($1::text[]) WITH ORDINALITY AS drawn (short_code, place)
         WHERE (SELECT id FROM urls WHERE urls.short_code = drawn.short_code) IS NULL
         ORDER BY place LIMIT 1
         ON CONFLICT (short_code) DO NOTHING
         RETURNING id, short_code, original_url, created_at, created_by, clicks, is_active",
    )
    .bind(short_codes)
    .bind(original_url)
    .bind(unix_now())
    .bind(created_by)
    .fetch_optional(db)
    .await
}

pub async fn get(db: &PgPool, short_code: &str) -> Result<Option<ShortenedUrl>> {
    // PostgreSQL text cannot hold NUL, and refuses question about it
    if short_code.contains('\0') {
        return Ok(None);
    }
    sqlx::query_as(
        "SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
         FROM urls WHERE short_code = $1",
    )
    .bind(short_code)
    .fetch_optional(db)
    .await
}

/// False: no such link.
pub async fn set_active(db: &PgPool, short_code: &str, active: bool) -> Result<bool> {
    let changed = sqlx::query("UPDATE urls SET is_active = $2 WHERE short_code = $1")
        .bind(short_code)
        .bind(active)
        .execute(db)
        .await?;
    Ok(changed.rows_affected() > 0)
}

/// Old destination goes to history, unless new one is same. `None`: no such link.
pub async fn update(
    db: &PgPool,
    short_code: &str,
    original_url: &str,
    updated_by: &str,
) -> Result<Option<ShortenedUrl>> {
    // Lock makes second edit wait, then record first one's destination.
    sqlx::query_as(
        "WITH previous AS (
             SELECT short_code, original_url FROM urls WHERE short_code = $1 FOR NO KEY UPDATE
         ), recorded AS (
             INSERT INTO url_history (short_code, historic_url, changed_at, changed_by)
             SELECT short_code, original_url, $3, $4 FROM previous WHERE original_url <> $2
         )
         UPDATE urls SET original_url = $2
         FROM previous
         WHERE urls.short_code = previous.short_code
         RETURNING urls.id, urls.short_code, urls.original_url, urls.created_at,
                   urls.created_by, urls.clicks, urls.is_active",
    )
    .bind(short_code)
    .bind(original_url)
    .bind(unix_now())
    .bind(updated_by)
    .fetch_optional(db)
    .await
}

/// Newest first. By id, which `update` gives under lock: `changed_at` is read before it, so of two edits at once later one may have
/// earlier second.
pub async fn history(db: &PgPool, short_code: &str) -> Result<Vec<UrlHistoryEntry>> {
    sqlx::query_as(
        "SELECT id, short_code, historic_url, changed_at, changed_by
         FROM url_history WHERE short_code = $1
         ORDER BY id DESC",
    )
    .bind(short_code)
    .fetch_all(db)
    .await
}

pub async fn add_clicks(db: &PgPool, sums: &Sums<Arc<str>>) -> Result<()> {
    let (short_codes, clicks): (Vec<&str>, Vec<i64>) =
        sums.iter().map(|(code, clicks)| (&**code, *clicks)).unzip();
    let add = sqlx::query(
        "UPDATE urls SET clicks = urls.clicks + added.clicks
         FROM UNNEST($1::text[], $2::bigint[]) AS added (short_code, clicks)
         WHERE urls.short_code = added.short_code",
    )
    .bind(short_codes)
    .bind(clicks);
    super::once(db, async |saving| add.execute(saving).await.map(drop)).await
}

#[derive(Debug, Clone, Default)]
pub enum Owner {
    #[default]
    Anyone,
    /// No creator on record.
    Nobody,
    User(String),
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Who asks. `None`: admin.
    pub visible_to: Option<String>,
    pub owner: Owner,
    /// In code with case, in destination without.
    pub text: Option<String>,
    pub created_from: Option<i64>,
    /// Exclusive.
    pub created_to: Option<i64>,
    pub active: Option<bool>,
    /// `created_at`, `id` of last link seen.
    pub after: Option<(i64, i64)>,
}

/// Newest first.
pub async fn find(db: &PgPool, filter: &Filter, limit: i64) -> Result<Vec<ShortenedUrl>> {
    let owner = match &filter.owner {
        Owner::User(id) => id,
        Owner::Anyone | Owner::Nobody => "",
    };
    if owner.contains('\0') || filter.text.as_deref().unwrap_or("").contains('\0') {
        return Ok(Vec::new());
    }
    let mut query = QueryBuilder::new(
        "SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
         FROM urls WHERE TRUE",
    );
    if let Some(text) = &filter.text {
        let pattern = format!("%{}%", escape_like(text));
        query
            .push(" AND (short_code LIKE ")
            .push_bind(&pattern)
            .push(" OR lower(original_url) LIKE lower(")
            .push_bind(&pattern)
            .push("))");
    }
    if let Some(id) = &filter.visible_to {
        query.push(" AND created_by = ").push_bind(id);
    }
    match &filter.owner {
        Owner::Anyone => {}
        Owner::Nobody => {
            query.push(" AND created_by IS NULL");
        }
        Owner::User(id) => {
            query.push(" AND created_by = ").push_bind(id);
        }
    }
    if let Some(from) = filter.created_from {
        query.push(" AND created_at >= ").push_bind(from);
    }
    if let Some(to) = filter.created_to {
        query.push(" AND created_at < ").push_bind(to);
    }
    if let Some(active) = filter.active {
        query.push(" AND is_active = ").push_bind(active);
    }
    if let Some((created_at, id)) = filter.after {
        query
            .push(" AND (created_at, id) < (")
            .push_bind(created_at)
            .push(", ")
            .push_bind(id)
            .push(")");
    }
    query
        .push(" ORDER BY created_at DESC, id DESC LIMIT ")
        .push_bind(limit);
    query.build_query_as().fetch_all(db).await
}

fn escape_like(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// Newest first.
pub async fn page_of(
    db: &PgPool,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<ShortenedUrl>> {
    sqlx::query_as(
        "SELECT id, short_code, original_url, created_at, created_by, clicks, is_active
         FROM urls WHERE created_by = $1
         ORDER BY created_at DESC, id DESC LIMIT $2 OFFSET $3",
    )
    .bind(user_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await
}

pub async fn set_all_active(db: &PgPool, user_id: &str, active: bool) -> Result<u64> {
    let changed =
        sqlx::query("UPDATE urls SET is_active = $2 WHERE created_by = $1 AND is_active <> $2")
            .bind(user_id)
            .bind(active)
            .execute(db)
            .await?;
    Ok(changed.rows_affected())
}

/// False: no such link.
pub async fn give(db: &PgPool, short_code: &str, user_id: &str) -> Result<bool> {
    let changed = sqlx::query("UPDATE urls SET created_by = $2 WHERE short_code = $1")
        .bind(short_code)
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(changed.rows_affected() > 0)
}

/// Links without creator, or with all-zero UUID.
pub async fn give_unowned(db: &PgPool, user_id: &str) -> Result<u64> {
    let changed = sqlx::query(
        "UPDATE urls SET created_by = $1
         WHERE created_by IS NULL
            OR created_by IN ('', '00000000-0000-0000-0000-000000000000')",
    )
    .bind(user_id)
    .execute(db)
    .await?;
    Ok(changed.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn link(db: &PgPool, code: &str, url: &str, created_by: &str) {
        let created = create(db, code, url, created_by).await.unwrap();
        assert!(created.is_some(), "{code} is taken");
    }

    /// As earlier releases could leave it.
    async fn disown(db: &PgPool, code: &str, owner: Option<&str>) {
        sqlx::query("UPDATE urls SET created_by = $2 WHERE short_code = $1")
            .bind(code)
            .bind(owner)
            .execute(db)
            .await
            .unwrap();
    }

    async fn one(db: &PgPool, code: &str) -> ShortenedUrl {
        get(db, code).await.unwrap().unwrap()
    }

    async fn codes(db: &PgPool, filter: Filter) -> Vec<String> {
        let found = find(db, &filter, 100).await.unwrap();
        found.into_iter().map(|link| link.short_code).collect()
    }

    #[sqlx::test]
    async fn one_of_many_simultaneous_creations_gets_the_code(db: PgPool) {
        let mut attempts = tokio::task::JoinSet::new();
        for n in 0..10 {
            let db = db.clone();
            attempts.spawn(async move {
                let owner = format!("user{n}");
                create(&db, "code", "https://example.com", &owner).await
            });
        }
        let results = attempts.join_all().await;

        let created: Vec<_> = results.into_iter().filter_map(|r| r.unwrap()).collect();
        assert_eq!(created.len(), 1);
        assert_eq!(one(&db, "code").await.created_by, created[0].created_by);
    }

    #[sqlx::test]
    async fn neither_links_nor_history_can_be_removed(db: PgPool) {
        link(&db, "kept", "https://example.com/1", "owner").await;
        update(&db, "kept", "https://example.com/2", "owner")
            .await
            .unwrap();

        for statement in [
            "DELETE FROM urls",
            "TRUNCATE urls CASCADE",
            "DELETE FROM url_history",
            "UPDATE url_history SET historic_url = ''",
            "TRUNCATE url_history",
        ] {
            let refused = sqlx::raw_sql(statement).execute(&db).await.unwrap_err();
            assert!(refused.to_string().contains("not allowed"), "{refused}");
        }
        assert!(get(&db, "kept").await.unwrap().is_some());
        assert_eq!(history(&db, "kept").await.unwrap().len(), 1);
    }

    #[sqlx::test]
    async fn an_update_records_the_destination_it_replaces(db: PgPool) {
        link(&db, "link", "https://example.com/1", "owner").await;
        assert!(history(&db, "link").await.unwrap().is_empty());

        for n in [2, 3] {
            let url = format!("https://example.com/{n}");
            let updated = update(&db, "link", &url, "editor").await.unwrap();
            assert_eq!(updated.unwrap().original_url, url);
        }

        let earlier = history(&db, "link").await.unwrap();
        let urls: Vec<_> = earlier.iter().map(|e| e.historic_url.as_str()).collect();
        assert_eq!(urls, ["https://example.com/2", "https://example.com/1"]);
        assert_eq!(earlier[0].changed_by.as_deref(), Some("editor"));
        assert!(update(&db, "none", "https://example.com", "owner")
            .await
            .unwrap()
            .is_none());
    }

    /// Edit reads its second first, then waits for link.
    #[sqlx::test]
    async fn history_follows_the_edits_not_their_seconds(db: PgPool) {
        link(&db, "link", "https://example.com/3", "owner").await;
        for (url, second) in [
            ("https://example.com/1", 100),
            ("https://example.com/2", 99),
        ] {
            sqlx::query("INSERT INTO url_history (short_code, historic_url, changed_at) VALUES ('link', $1, $2)")
                .bind(url)
                .bind(second)
                .execute(&db)
                .await
                .unwrap();
        }
        let earlier = history(&db, "link").await.unwrap();
        let urls: Vec<_> = earlier.iter().map(|e| e.historic_url.as_str()).collect();
        assert_eq!(urls, ["https://example.com/2", "https://example.com/1"]);
    }

    /// History = every destination link ever had, but not present one.
    #[sqlx::test]
    async fn simultaneous_updates_keep_every_destination(db: PgPool) {
        let mut destinations = vec!["https://example.com/first".to_owned()];
        link(&db, "link", &destinations[0], "owner").await;

        let mut edits = tokio::task::JoinSet::new();
        for n in 0..20 {
            let (db, url) = (db.clone(), format!("https://example.com/{n}"));
            destinations.push(url.clone());
            edits.spawn(async move { update(&db, "link", &url, "owner").await });
        }
        for edit in edits.join_all().await {
            assert!(edit.unwrap().is_some());
        }

        let current = one(&db, "link").await.original_url;
        destinations.retain(|url| *url != current);
        destinations.sort();
        let mut recorded: Vec<_> = history(&db, "link")
            .await
            .unwrap()
            .into_iter()
            .map(|entry| entry.historic_url)
            .collect();
        recorded.sort();
        assert_eq!(recorded, destinations);
    }

    #[sqlx::test]
    async fn clicks_are_added_to_each_link(db: PgPool) {
        for code in ["a", "b", "c"] {
            link(&db, code, "https://example.com", "owner").await;
        }
        let some = [("a".into(), 3), ("b".into(), 5), ("unknown".into(), 7)];
        add_clicks(&db, &some.into()).await.unwrap();
        add_clicks(&db, &[("a".into(), 1)].into()).await.unwrap();

        let mut clicks = Vec::new();
        for code in ["a", "b", "c"] {
            clicks.push(one(&db, code).await.clicks);
        }
        assert_eq!(clicks, [4, 5, 0]);
    }

    #[sqlx::test]
    async fn text_matches_code_by_case_and_destination_without(db: PgPool) {
        link(&db, "Docs", "https://example.com/1", "owner").await;
        link(&db, "docs", "https://GitHub.com/lynx", "owner").await;
        link(&db, "a_b%c\\d", "https://example.com/2", "owner").await;
        link(&db, "aXbYcZd", "https://example.com/3", "owner").await;
        let text = |text: &str| Filter {
            text: Some(text.to_owned()),
            ..Filter::default()
        };

        assert_eq!(codes(&db, text("Doc")).await, ["Docs"]);
        assert_eq!(codes(&db, text("github")).await, ["docs"]);
        assert_eq!(codes(&db, text("a_b")).await, ["a_b%c\\d"]);
        assert_eq!(codes(&db, text("b%c")).await, ["a_b%c\\d"]);
        assert_eq!(codes(&db, text("c\\d")).await, ["a_b%c\\d"]);
    }

    #[sqlx::test]
    async fn every_filter_narrows_the_result(db: PgPool) {
        link(&db, "ann1", "https://example.com/1", "ann").await;
        link(&db, "ann2", "https://example.com/2", "ann").await;
        link(&db, "joe1", "https://example.com/3", "joe").await;
        link(&db, "none", "https://example.com/4", "owner").await;
        disown(&db, "none", None).await;
        for (day, code) in ["ann1", "ann2", "joe1", "none"].iter().enumerate() {
            sqlx::query("UPDATE urls SET created_at = $2 WHERE short_code = $1")
                .bind(code)
                .bind(day as i64)
                .execute(&db)
                .await
                .unwrap();
        }
        assert!(set_active(&db, "ann1", false).await.unwrap());
        assert!(!set_active(&db, "unknown", false).await.unwrap());

        let ann = Owner::User("ann".to_owned());
        let cases = [
            (Filter::default(), vec!["none", "joe1", "ann2", "ann1"]),
            (
                Filter {
                    owner: ann.clone(),
                    ..Filter::default()
                },
                vec!["ann2", "ann1"],
            ),
            (
                Filter {
                    owner: Owner::Nobody,
                    ..Filter::default()
                },
                vec!["none"],
            ),
            (
                Filter {
                    visible_to: Some("ann".to_owned()),
                    ..Filter::default()
                },
                vec!["ann2", "ann1"],
            ),
            (
                Filter {
                    visible_to: Some("joe".to_owned()),
                    owner: ann.clone(),
                    ..Filter::default()
                },
                vec![],
            ),
            (
                Filter {
                    active: Some(false),
                    ..Filter::default()
                },
                vec!["ann1"],
            ),
            (
                Filter {
                    created_from: Some(1),
                    created_to: Some(3),
                    ..Filter::default()
                },
                vec!["joe1", "ann2"],
            ),
            (
                Filter {
                    owner: ann,
                    text: Some("example".to_owned()),
                    active: Some(true),
                    ..Filter::default()
                },
                vec!["ann2"],
            ),
        ];
        for (filter, expected) in cases {
            assert_eq!(codes(&db, filter.clone()).await, expected, "{filter:?}");
        }
    }

    #[sqlx::test]
    async fn pages_follow_each_other_without_gaps(db: PgPool) {
        // Same second: id decides.
        let mut expected = Vec::new();
        for n in 0..10 {
            let code = format!("link{n}");
            link(&db, &code, "https://example.com", "ann").await;
            expected.insert(0, code);
        }

        let mut filter = Filter::default();
        let mut seen = Vec::new();
        loop {
            let page = find(&db, &filter, 3).await.unwrap();
            let Some(last) = page.last() else { break };
            filter.after = Some((last.created_at, last.id));
            seen.extend(page.into_iter().map(|link| link.short_code));
        }
        assert_eq!(seen, expected);

        let mut seen = Vec::new();
        for offset in [0, 4, 8, 12] {
            let page = page_of(&db, "ann", 4, offset).await.unwrap();
            seen.extend(page.into_iter().map(|link| link.short_code));
        }
        assert_eq!(seen, expected);
        assert!(page_of(&db, "joe", 4, 0).await.unwrap().is_empty());
    }

    #[sqlx::test]
    async fn a_persons_links_change_together(db: PgPool) {
        for (code, owner) in [("a", "ann"), ("b", "ann"), ("c", "joe")] {
            link(&db, code, "https://example.com", owner).await;
        }

        assert_eq!(set_all_active(&db, "ann", false).await.unwrap(), 2);
        assert_eq!(set_all_active(&db, "ann", false).await.unwrap(), 0);
        assert!(!one(&db, "a").await.is_active);
        assert!(one(&db, "c").await.is_active);
        assert_eq!(set_all_active(&db, "ann", true).await.unwrap(), 2);
        assert!(one(&db, "a").await.is_active);
    }

    #[sqlx::test]
    async fn only_unowned_links_are_given_away(db: PgPool) {
        let nobody = "00000000-0000-0000-0000-000000000000";
        let owners = [None, Some(""), Some(nobody), Some("ann")];
        for (n, owner) in owners.into_iter().enumerate() {
            link(&db, &n.to_string(), "https://example.com", "owner").await;
            disown(&db, &n.to_string(), owner).await;
        }

        assert!(give(&db, "0", "joe").await.unwrap());
        assert!(!give(&db, "unknown", "joe").await.unwrap());
        assert_eq!(give_unowned(&db, "new").await.unwrap(), 2);

        let mut now = Vec::new();
        for n in 0..4 {
            now.push(one(&db, &n.to_string()).await.created_by.unwrap());
        }
        assert_eq!(now, ["joe", "new", "new", "ann"]);
    }
}
