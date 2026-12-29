//! Same file in Lynx, Serval and Eider. A way to PostgreSQL that counts what goes over it.

use std::sync::Arc;

use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const ORDER: std::sync::atomic::Ordering = std::sync::atomic::Ordering::SeqCst;

/// What PostgreSQL has done for whoever is connected through [`start`].
#[derive(Default)]
pub struct Done {
    statements: std::sync::atomic::AtomicUsize,
    /// Every time it said that it is ready for more.
    turns: std::sync::atomic::AtomicUsize,
}

/// Address of `db` by a way that counts.
pub async fn start(db: &PgPool) -> (String, Arc<Done>) {
    let options = db.connect_options();
    let there = format!("{}:{}", options.get_host(), options.get_port());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let done = Arc::new(Done::default());
    let counts = Arc::clone(&done);
    tokio::spawn(async move {
        while let Ok((near, _)) = listener.accept().await {
            let far = TcpStream::connect(&there).await.unwrap();
            tokio::spawn(count(near, far, Arc::clone(&counts)));
        }
    });
    let url = std::env::var("DATABASE_URL").unwrap();
    let (user, _) = url.rsplit_once('@').unwrap();
    let name = options.get_database().unwrap();
    (
        format!("{user}@127.0.0.1:{port}/{name}?sslmode=disable"),
        done,
    )
}

impl Done {
    pub fn statements(&self) -> usize {
        self.statements.load(ORDER)
    }

    pub fn turns(&self) -> usize {
        self.turns.load(ORDER)
    }
}

async fn count(near: TcpStream, far: TcpStream, done: Arc<Done>) {
    let ((mut asks, mut hears), (far, mut hear)) = (near.into_split(), far.into_split());
    tokio::spawn(async move { tokio::io::copy(&mut asks, &mut hear).await });
    let mut far = BufReader::new(far);
    // Each message: kind, length, rest.
    while let (Ok(kind), Ok(length)) = (far.read_u8().await, far.read_u32().await) {
        let mut message = [&[kind], &length.to_be_bytes()[..]].concat();
        message.resize(1 + length as usize, 0);
        far.read_exact(&mut message[5..]).await.unwrap();
        match kind {
            b'C' => _ = done.statements.fetch_add(1, ORDER),
            b'Z' => _ = done.turns.fetch_add(1, ORDER),
            _ => {}
        }
        if hears.write_all(&message).await.is_err() {
            return;
        }
    }
}
