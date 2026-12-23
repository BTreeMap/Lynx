//! What happens to a database whose tables Lynx made without migrations.
//! `upgrade/before_migrations.sql` is a dump of one.

use lynx::db;
use sqlx::PgPool;

const JOE: &str = "53810659-6c0e-4b7d-9a52-1f83d6e0c4b7";
const ANN: &str = "9c41e07b-5d2f-4a86-b1c3-7e0f4d9a2b69";

async fn upgrade(db: &PgPool) {
    sqlx::raw_sql(include_str!("upgrade/before_migrations.sql"))
        .execute(db)
        .await
        .unwrap();
    sqlx::migrate!().run(db).await.unwrap();
}

/// Every column, dropped ones included, and every index, constraint, trigger
/// and function that is not an extension's.
async fn schema(db: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "WITH tables AS (
             SELECT oid, relname FROM pg_class
             WHERE relnamespace = 'public'::regnamespace AND relkind = 'r'
         )
         SELECT format('%s %s %s: %s %s %s', relname, attnum, attname, format_type(atttypid, atttypmod),
                       attnotnull, pg_get_expr(adbin, adrelid))
         FROM tables JOIN pg_attribute ON attrelid = oid AND attnum > 0
         LEFT JOIN pg_attrdef ON adrelid = attrelid AND adnum = attnum
         UNION ALL
         SELECT pg_get_indexdef(indexrelid) FROM tables JOIN pg_index ON indrelid = oid
         UNION ALL
         SELECT format('%s %s: %s', relname, conname, pg_get_constraintdef(pg_constraint.oid))
         FROM tables JOIN pg_constraint ON conrelid = tables.oid
         UNION ALL
         SELECT pg_get_triggerdef(pg_trigger.oid)
         FROM tables JOIN pg_trigger ON tgrelid = tables.oid WHERE NOT tgisinternal
         UNION ALL
         SELECT pg_get_functiondef(oid) FROM pg_proc
         WHERE pronamespace = 'public'::regnamespace
           AND NOT EXISTS (SELECT FROM pg_depend WHERE objid = pg_proc.oid AND deptype = 'e')
         ORDER BY 1",
    )
    .fetch_all(db)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn it_ends_with_the_schema_of_a_new_one(db: PgPool) {
    upgrade(&db).await;
    let upgraded = schema(&db).await;

    sqlx::raw_sql("DROP SCHEMA public CASCADE; CREATE SCHEMA public")
        .execute(&db)
        .await
        .unwrap();
    sqlx::migrate!().run(&db).await.unwrap();

    assert!(upgraded.len() > 20);
    assert_eq!(upgraded, schema(&db).await);
}

#[sqlx::test(migrations = false)]
async fn it_keeps_its_links_and_their_history(db: PgPool) {
    upgrade(&db).await;

    let links = db::links::find(&db, &Default::default(), 10).await.unwrap();
    let codes: Vec<_> = links.iter().map(|link| link.short_code.as_str()).collect();
    assert_eq!(codes, ["off", "café / 50%", "Docs", "docs"]);
    let docs = &links[3];
    assert_eq!(docs.original_url, "https://example.com/docs/3");
    assert_eq!(docs.created_by.as_deref(), Some(JOE));
    assert_eq!((docs.clicks, docs.is_active), (3, true));
    assert!(!links[0].is_active);

    let history = db::links::history(&db, "docs").await.unwrap();
    let earlier: Vec<_> = history.iter().map(|e| e.historic_url.as_str()).collect();
    assert_eq!(
        earlier,
        ["https://example.com/docs/2", "https://example.com/docs"]
    );

    let next = db::links::create(&db, "next", "https://example.com", None).await;
    assert_eq!(next.unwrap().unwrap().id, 5);
}

#[sqlx::test(migrations = false)]
async fn it_keeps_its_users_and_admins(db: PgPool) {
    upgrade(&db).await;

    let users = db::users::page(&db, 10, 0).await.unwrap();
    let people: Vec<_> = users
        .iter()
        .map(|user| (user.user_id.as_str(), user.auth_method.as_str()))
        .collect();
    assert_eq!(
        people,
        [
            ("never-signed-in", "oauth"),
            (ANN, "oauth"),
            (ANN, "cloudflare"),
            (JOE, "cloudflare")
        ]
    );
    assert_eq!(users[3].created_at, 1_760_000_000);

    let admins = db::users::admins(&db).await.unwrap();
    let promoted: Vec<_> = admins
        .iter()
        .map(|admin| (admin.user_id.as_str(), admin.promoted_at))
        .collect();
    assert_eq!(
        promoted,
        [
            ("never-signed-in", Some(1_762_000_000)),
            (JOE, Some(1_761_000_000))
        ]
    );
}

#[sqlx::test(migrations = false)]
async fn it_keeps_every_visit_and_adds_up_the_same_ones(db: PgPool) {
    upgrade(&db).await;

    let stored = |code: &'static str| {
        let db = db.clone();
        async move {
            let visits = db::visits::recent(&db, code, Default::default(), 10).await;
            let mut rows: Vec<_> = visits
                .unwrap()
                .into_iter()
                .map(|v| {
                    (
                        v.country_code,
                        v.region,
                        v.city,
                        v.ip_version,
                        v.visit_count,
                    )
                })
                .collect();
            rows.sort();
            rows
        }
    };
    let text = |value: &str| Some(value.to_owned());
    assert_eq!(
        stored("docs").await,
        [
            (None, None, None, 6, 2),
            (text("CA"), text("Ontario"), None, 4, 5),
            (text("CA"), text("Ontario"), text("Toronto"), 4, 5),
        ]
    );
    // Its city and region had been forgotten.
    assert_eq!(stored("off").await, [(text("FI"), None, None, 4, 7)]);
}
