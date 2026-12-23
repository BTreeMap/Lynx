//! Links as redirects see them: a cache in front of the database that every
//! change of a link goes through, and the clicks that wait to be saved.

mod clicks;

use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::Result;
use axum::http::HeaderValue;
use moka::future::Cache;
use sqlx::PgPool;

use crate::config::CacheConfig;
use crate::db::{self, links::Filter};
use crate::models::{location_header, ShortenedUrl, MAX_SHORT_CODE_BYTES};
use clicks::Clicks;
pub use clicks::CounterStopped;

pub struct LinkCache {
    db: PgPool,
    links: Cache<String, Stamped>,
    /// Change counters. Codes that hash to the same one share it, so a change
    /// makes the others reload once: enough counters keep that rare.
    changes: Box<[AtomicU64]>,
    epoch: AtomicU64,
    clicks: Clicks,
}

const CHANGE_COUNTERS: usize = 1 << 16;

/// A cached answer, `None` for an unknown code, and the value of the code's
/// change counter from before the database was read.
#[derive(Clone)]
struct Stamped {
    stamp: u64,
    link: Option<RedirectTarget>,
}

/// What a redirect needs from a link, shared with the cache entry.
#[derive(Clone)]
pub struct RedirectTarget(Arc<Target>);

struct Target {
    short_code: Arc<str>,
    location: Option<HeaderValue>,
    is_active: bool,
}

impl From<&ShortenedUrl> for RedirectTarget {
    fn from(link: &ShortenedUrl) -> Self {
        Self(Arc::new(Target {
            short_code: link.short_code.as_str().into(),
            location: location_header(&link.original_url),
            is_active: link.is_active,
        }))
    }
}

impl RedirectTarget {
    pub fn is_active(&self) -> bool {
        self.0.is_active
    }

    pub fn short_code(&self) -> &str {
        &self.0.short_code
    }

    pub fn shared_code(&self) -> Arc<str> {
        Arc::clone(&self.0.short_code)
    }

    /// The destination as validated header bytes; `None` if it cannot be a header value.
    pub fn location(&self) -> Option<&[u8]> {
        self.0.location.as_ref().map(HeaderValue::as_bytes)
    }
}

impl LinkCache {
    /// Starts the click counter, so it needs a runtime.
    pub fn new(db: PgPool, config: &CacheConfig) -> Self {
        Self {
            clicks: Clicks::start(db.clone(), config),
            db,
            links: Cache::builder().max_capacity(config.max_entries).build(),
            changes: (0..CHANGE_COUNTERS).map(|_| AtomicU64::new(0)).collect(),
            epoch: AtomicU64::new(0),
        }
    }

    /// Saves the clicks that wait.
    pub async fn shutdown(&self) {
        self.clicks.stop().await;
    }

    /// Counts clicks without waiting for the database.
    pub fn add_clicks(&self, short_code: String, clicks: u64) -> Result<(), CounterStopped> {
        self.clicks.add(short_code, clicks)
    }

    /// Changes whenever a cached link may have changed; copies held outside
    /// this cache are stale once it differs from the value they were read under.
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    pub async fn redirect(&self, short_code: &str) -> Result<Option<RedirectTarget>> {
        if short_code.len() > MAX_SHORT_CODE_BYTES {
            return Ok(None);
        }
        self.read_through(short_code, || db::links::get(&self.db, short_code))
            .await
    }

    /// Callers that miss at once share one `load`. One that began before a
    /// change may have read the old link, so callers after the change refuse
    /// its result and load again.
    async fn read_through<F, Fut>(
        &self,
        short_code: &str,
        load: F,
    ) -> Result<Option<RedirectTarget>>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = sqlx::Result<Option<ShortenedUrl>>>,
    {
        let changes = self.changes(short_code);
        let needed = changes.load(Ordering::Acquire);
        loop {
            let stamp = changes.load(Ordering::Acquire);
            let answer = self
                .links
                .try_get_with_by_ref(short_code, async {
                    let link = load().await?.as_ref().map(RedirectTarget::from);
                    Ok::<_, sqlx::Error>(Stamped { stamp, link })
                })
                .await?;
            if answer.stamp >= needed {
                return Ok(answer.link);
            }
            self.links.invalidate(short_code).await;
        }
    }

    fn changes(&self, short_code: &str) -> &AtomicU64 {
        // FNV-1a
        let hash = short_code
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
            });
        &self.changes[(hash >> 32) as usize % CHANGE_COUNTERS]
    }

    /// Runs after every change of a link. The epoch goes last: a core that
    /// sees it must already miss here.
    async fn invalidate(&self, short_code: &str) {
        self.changes(short_code).fetch_add(1, Ordering::AcqRel);
        self.links.invalidate(short_code).await;
        self.epoch.fetch_add(1, Ordering::Release);
    }

    /// The link as stored, with the clicks that wait to be saved.
    pub async fn get(&self, short_code: &str) -> sqlx::Result<Option<ShortenedUrl>> {
        if short_code.len() > MAX_SHORT_CODE_BYTES {
            return Ok(None);
        }
        let stamp = self.changes(short_code).load(Ordering::Acquire);
        let mut found = db::links::get(&self.db, short_code).await?;
        let link = found.as_ref().map(RedirectTarget::from);
        self.links
            .insert(short_code.to_owned(), Stamped { stamp, link })
            .await;
        if let Some(link) = &mut found {
            self.add_pending(link);
        }
        Ok(found)
    }

    pub async fn find(&self, filter: &Filter, limit: i64) -> sqlx::Result<Vec<ShortenedUrl>> {
        let mut found = db::links::find(&self.db, filter, limit).await?;
        for link in &mut found {
            self.add_pending(link);
        }
        Ok(found)
    }

    fn add_pending(&self, link: &mut ShortenedUrl) {
        link.clicks += self.clicks.pending(&link.short_code) as i64;
    }

    /// `None` if the code is taken.
    pub async fn create(
        &self,
        short_code: &str,
        original_url: &str,
        created_by: Option<&str>,
    ) -> sqlx::Result<Option<ShortenedUrl>> {
        let changes = self.changes(short_code);
        let before = changes.load(Ordering::Acquire);
        let created = db::links::create(&self.db, short_code, original_url, created_by).await;
        if matches!(created, Ok(None)) {
            return created;
        }

        // From here on a cached "unknown" is refused. If something else changed
        // meanwhile, this row may be old already: leave it to the next reader.
        let unchanged = changes.fetch_add(1, Ordering::AcqRel) == before;
        if let (Ok(Some(link)), true) = (&created, unchanged) {
            let link = Some(RedirectTarget::from(link));
            let stamp = before + 1;
            self.links
                .insert(short_code.to_owned(), Stamped { stamp, link })
                .await;
        }
        created
    }

    /// Returns whether the link exists.
    pub async fn set_active(&self, short_code: &str, active: bool) -> sqlx::Result<bool> {
        let changed = db::links::set_active(&self.db, short_code, active).await;
        // An error can come after the change was saved.
        if !matches!(changed, Ok(false)) {
            self.invalidate(short_code).await;
        }
        changed
    }

    /// Changes the destination and keeps the earlier one; `None` if the link does not exist.
    pub async fn update(
        &self,
        short_code: &str,
        original_url: &str,
        updated_by: Option<&str>,
    ) -> sqlx::Result<Option<ShortenedUrl>> {
        let updated = db::links::update(&self.db, short_code, original_url, updated_by).await;
        // An error can come after the change was saved.
        if !matches!(updated, Ok(None)) {
            self.invalidate(short_code).await;
        }
        updated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(db: PgPool) -> LinkCache {
        LinkCache::new(db, &CacheConfig::default())
    }

    /// A database read that finished before a change and arrives after it.
    async fn late_read(
        links: &LinkCache,
        answer: Option<ShortenedUrl>,
        change: impl Future<Output = ()>,
    ) {
        let arrives = tokio::sync::Semaphore::new(0);
        let load = || async {
            arrives.acquire().await.unwrap().forget();
            Ok(answer.clone())
        };
        let read = links.read_through("link", load);
        let change = async {
            change.await;
            arrives.add_permits(1);
        };
        // Polled in this order: the read is under way when the change starts.
        let (read, ()) = tokio::join!(biased; read, change);
        read.unwrap();
    }

    async fn destination(links: &LinkCache) -> Option<Vec<u8>> {
        let link = links.redirect("link").await.unwrap()?;
        Some(link.location().unwrap().to_vec())
    }

    #[sqlx::test]
    async fn a_read_that_a_change_overtook_is_not_served_after_it(db: PgPool) {
        let links = cache(db);
        let old = links
            .create("link", "https://example.com/old", None)
            .await
            .unwrap();
        links.invalidate("link").await;

        late_read(&links, old, async {
            links
                .update("link", "https://example.com/new", None)
                .await
                .unwrap();
        })
        .await;

        let new = Some(b"https://example.com/new".to_vec());
        assert_eq!(destination(&links).await, new);
    }

    #[sqlx::test]
    async fn a_link_asked_for_while_it_is_created_is_found_afterwards(db: PgPool) {
        let links = cache(db);

        late_read(&links, None, async {
            links
                .create("link", "https://example.com/new", None)
                .await
                .unwrap();
        })
        .await;

        let new = Some(b"https://example.com/new".to_vec());
        assert_eq!(destination(&links).await, new);
    }

    #[sqlx::test]
    async fn an_overlong_code_reaches_neither_the_cache_nor_the_database(db: PgPool) {
        let longest = "a".repeat(MAX_SHORT_CODE_BYTES);
        let overlong = "a".repeat(MAX_SHORT_CODE_BYTES + 1);
        for code in [&longest, &overlong] {
            db::links::create(&db, code, "https://example.com", None)
                .await
                .unwrap();
        }
        let links = cache(db);

        assert!(links.redirect(&longest).await.unwrap().is_some());
        assert!(links.redirect(&overlong).await.unwrap().is_none());
        assert!(links.get(&overlong).await.unwrap().is_none());

        links.links.run_pending_tasks().await;
        assert_eq!(links.links.entry_count(), 1);
    }

    #[sqlx::test]
    async fn waiting_clicks_show_in_reads_and_are_saved_at_shutdown(db: PgPool) {
        let config = CacheConfig {
            actor_flush_interval_ms: 1,
            ..CacheConfig::default()
        };
        let links = LinkCache::new(db.clone(), &config);
        links
            .create("link", "https://example.com", None)
            .await
            .unwrap();
        links.add_clicks("link".to_owned(), 3).unwrap();
        while links.clicks.pending("link") == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }

        assert_eq!(links.get("link").await.unwrap().unwrap().clicks, 3);
        let found = links.find(&Filter::default(), 10).await.unwrap();
        assert_eq!(found[0].clicks, 3);

        links.shutdown().await;
        let stored = db::links::get(&db, "link").await.unwrap().unwrap();
        assert_eq!(stored.clicks, 3);
    }
}
