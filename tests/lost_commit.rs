//! Connection to database breaks during commit: clicks and visits count once all the same.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use lynx::analytics::{AnalyticsKey, Place};
use lynx::db;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use support::link;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

mod support;

/// Pool whose first commit loses its connection: after PostgreSQL has done it, or before it hears of it.
async fn breaking(db: &PgPool, is_heard: bool) -> PgPool {
    let options = db.connect_options();
    let there = format!("{}:{}", options.get_host(), options.get_port());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let breaks = Arc::new(AtomicBool::new(true));
    tokio::spawn(async move {
        while let Ok((near, _)) = listener.accept().await {
            let far = TcpStream::connect(&there).await.unwrap();
            tokio::spawn(relay(near, far, Arc::clone(&breaks), is_heard));
        }
    });
    let options = (*options).clone().host("127.0.0.1").port(port);
    PgPoolOptions::new().connect_with(options).await.unwrap()
}

async fn relay(mut near: TcpStream, mut far: TcpStream, breaks: Arc<AtomicBool>, is_heard: bool) {
    let (mut asked, mut told) = ([0; 65_536], [0; 65_536]);
    loop {
        tokio::select! {
            Ok(n) = near.read(&mut asked) => {
                if n == 0 {
                    return;
                }
                let is_commit = asked[..n].windows(6).any(|part| part == b"COMMIT");
                let ends = is_commit && breaks.swap(false, Ordering::SeqCst);
                if !ends || is_heard {
                    far.write_all(&asked[..n]).await.unwrap();
                }
                if ends {
                    if is_heard {
                        // It answers once it is done.
                        far.read_u8().await.unwrap();
                    }
                    return;
                }
            }
            Ok(n) = far.read(&mut told) => {
                if n == 0 || near.write_all(&told[..n]).await.is_err() {
                    return;
                }
            }
            else => return,
        }
    }
}

#[sqlx::test]
async fn counts_are_saved_once(db: PgPool) {
    link(&db, "link").await;
    let stored = async || {
        let visits = db::visits::recent(&db, "link", Default::default(), 10).await;
        let visits: i64 = visits.unwrap().iter().map(|entry| entry.visit_count).sum();
        let link = db::links::get(&db, "link").await.unwrap().unwrap();
        (link.clicks, visits)
    };
    let clicks = HashMap::from([(Arc::from("link"), 3)]);
    let visits = HashMap::from([(AnalyticsKey::new("link".into(), 0, Place::default()), 3)]);

    for (is_heard, expected) in [(true, (3, 3)), (false, (3, 3))] {
        let saved = db::links::add_clicks(&breaking(&db, is_heard).await, &clicks).await;
        assert_eq!(saved.is_ok(), is_heard);
        let saved = db::visits::add(&breaking(&db, is_heard).await, &visits).await;
        assert_eq!(saved.is_ok(), is_heard);
        assert_eq!(stored().await, expected);
    }
}
