//! Clicks on their way to the database. One task owns a queue and merges what
//! arrives into `pending`, which dashboard reads add to the stored count and
//! which is saved as one batch every few seconds.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dashmap::DashMap;
use sqlx::PgPool;
use thiserror::Error;
use tokio::sync::mpsc::{self, error::TrySendError};
use tokio::task::JoinHandle;
use tokio::time::interval;

use crate::config::CacheConfig;
use crate::db;

enum Message {
    Add(String, u64),
    Stop,
}

#[derive(Debug, Error)]
#[error("the click counter has stopped")]
pub struct CounterStopped {
    pub short_code: String,
}

pub(super) struct Clicks {
    queue: mpsc::Sender<Message>,
    pending: Arc<DashMap<String, u64>>,
    counter: Mutex<Option<JoinHandle<()>>>,
}

impl Clicks {
    pub(super) fn start(db: PgPool, config: &CacheConfig) -> Self {
        let (queue, arrivals) = mpsc::channel(config.actor_buffer_size);
        let pending = Arc::new(DashMap::new());
        let counter = Counter {
            arrivals,
            merged: HashMap::new(),
            pending: Arc::clone(&pending),
            db,
            saves: Vec::new(),
        };
        let publish_every = Duration::from_millis(config.actor_flush_interval_ms);
        let save_every = Duration::from_secs(config.flush_interval_secs);
        let counter = tokio::spawn(counter.run(publish_every, save_every));
        Self {
            queue,
            pending,
            counter: Mutex::new(Some(counter)),
        }
    }

    /// Never waits: a full queue adds to `pending` at once.
    pub(super) fn add(&self, short_code: String, clicks: u64) -> Result<(), CounterStopped> {
        if clicks == 0 {
            return Ok(());
        }
        match self.queue.try_send(Message::Add(short_code, clicks)) {
            Err(TrySendError::Full(Message::Add(short_code, clicks))) => {
                *self.pending.entry(short_code).or_insert(0) += clicks;
                Ok(())
            }
            Err(TrySendError::Closed(Message::Add(short_code, _))) => {
                Err(CounterStopped { short_code })
            }
            _ => Ok(()),
        }
    }

    pub(super) fn pending(&self, short_code: &str) -> u64 {
        self.pending.get(short_code).map_or(0, |clicks| *clicks)
    }

    /// Saves what is pending and waits for the counter to end.
    pub(super) async fn stop(&self) {
        let counter = self.counter.lock().expect("never poisoned").take();
        let Some(counter) = counter else {
            return;
        };
        if let Err(error) = self.queue.send(Message::Stop).await {
            tracing::warn!(%error, "click counter ended before shutdown");
        }
        if let Err(error) = counter.await {
            tracing::error!(%error, "click counter panicked during shutdown");
        }
    }
}

struct Counter {
    arrivals: mpsc::Receiver<Message>,
    merged: HashMap<String, u64>,
    pending: Arc<DashMap<String, u64>>,
    db: PgPool,
    saves: Vec<JoinHandle<()>>,
}

impl Counter {
    async fn run(mut self, publish_every: Duration, save_every: Duration) {
        let mut publish = interval(publish_every);
        let mut save = interval(save_every);
        // The first tick of an interval comes at once.
        publish.tick().await;
        save.tick().await;

        loop {
            tokio::select! {
                message = self.arrivals.recv() => match message {
                    Some(Message::Add(short_code, clicks)) => {
                        *self.merged.entry(short_code).or_insert(0) += clicks;
                    }
                    Some(Message::Stop) | None => break,
                },
                _ = publish.tick() => self.publish(),
                _ = save.tick() => {
                    self.save();
                    self.saves.retain(|save| !save.is_finished());
                }
            }
        }

        self.publish();
        self.save();
        for save in self.saves {
            if let Err(error) = save.await {
                tracing::error!(%error, "saving clicks panicked");
            }
        }
        tracing::info!("clicks saved");
    }

    fn publish(&mut self) {
        for (short_code, clicks) in self.merged.drain() {
            *self.pending.entry(short_code).or_insert(0) += clicks;
        }
    }

    /// Runs beside the counter, so a slow database does not hold up arrivals.
    fn save(&mut self) {
        let mut short_codes = Vec::new();
        let mut clicks = Vec::new();
        self.pending.retain(|short_code, count| {
            short_codes.push(short_code.clone());
            clicks.push(*count as i64);
            false
        });
        if short_codes.is_empty() {
            return;
        }

        let db = self.db.clone();
        let pending = Arc::clone(&self.pending);
        self.saves.push(tokio::spawn(async move {
            if let Err(error) = db::links::add_clicks(&db, &short_codes, &clicks).await {
                tracing::error!(%error, "failed to save clicks; trying again with the next batch");
                for (short_code, clicks) in short_codes.into_iter().zip(clicks) {
                    *pending.entry(short_code).or_insert(0) += clicks as u64;
                }
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds arrivals back: one place in the queue, and no timer that fires.
    const STILL: CacheConfig = CacheConfig {
        max_entries: 1,
        flush_interval_secs: 3_600,
        actor_buffer_size: 1,
        actor_flush_interval_ms: 3_600_000,
    };

    async fn stored(db: &PgPool) -> i64 {
        db::links::get(db, "link").await.unwrap().unwrap().clicks
    }

    #[sqlx::test]
    async fn a_burst_past_the_queue_is_saved_whole(db: PgPool) {
        db::links::create(&db, "link", "https://example.com", None)
            .await
            .unwrap();
        let clicks = Clicks::start(db.clone(), &STILL);

        // No await in between, so the queue fills at the first one.
        for _ in 0..1_000 {
            clicks.add("link".to_owned(), 1).unwrap();
        }
        clicks.stop().await;

        assert_eq!(stored(&db).await, 1_000);
    }

    #[sqlx::test]
    async fn a_failed_save_is_tried_again(db: PgPool) {
        db::links::create(&db, "link", "https://example.com", None)
            .await
            .unwrap();
        let config = CacheConfig {
            flush_interval_secs: 1,
            actor_flush_interval_ms: 1,
            ..STILL
        };
        sqlx::query("ALTER TABLE urls RENAME TO away")
            .execute(&db)
            .await
            .unwrap();
        let clicks = Clicks::start(db.clone(), &config);
        clicks.add("link".to_owned(), 5).unwrap();
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        sqlx::query("ALTER TABLE away RENAME TO urls")
            .execute(&db)
            .await
            .unwrap();
        clicks.stop().await;

        assert_eq!(stored(&db).await, 5);
    }

    #[sqlx::test]
    async fn a_stopped_counter_names_the_link_it_could_not_count(db: PgPool) {
        let clicks = Clicks::start(db, &STILL);
        clicks.stop().await;

        let error = clicks.add("late".to_owned(), 1).unwrap_err();
        assert_eq!(error.short_code, "late");
        clicks.add("none".to_owned(), 0).unwrap();
    }
}
