//! Links as redirects see them. Every change of link goes through here, else redirects stay stale.

use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::http::HeaderValue;
use moka::future::Cache;
use sqlx::PgPool;

use crate::config::CacheConfig;
use crate::db::{self, links::Filter};
use crate::models::{location_header, ShortenedUrl, MAX_SHORT_CODE_BYTES};
use crate::tally::{Sums, Tally, Waiting};

/// Code, and how many.
pub type Clicks = (Arc<str>, i64);

pub struct LinkCache {
    db: PgPool,
    links: Cache<String, Stamped>,
    /// Codes of same slot share counter: change makes others reload once.
    changes: Box<[AtomicU64]>,
    epoch: AtomicU64,
    clicks: Tally<Clicks, Arc<str>>,
}

const CHANGE_COUNTERS: usize = 1 << 16;

/// `link` is `None`: unknown code. Change counter was read before database.
#[derive(Clone)]
struct Stamped {
    stamp: u64,
    link: Option<RedirectTarget>,
}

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

    /// `None`: not a header value.
    pub fn location(&self) -> Option<&[u8]> {
        self.0.location.as_ref().map(HeaderValue::as_bytes)
    }
}

impl LinkCache {
    /// Starts click counter: needs runtime.
    pub fn new(db: PgPool, config: &CacheConfig) -> Self {
        let save_every = Duration::from_secs(config.flush_interval_secs);
        let to = db.clone();
        let save = move |sums: Arc<Sums<Arc<str>>>| {
            let db = to.clone();
            async move { db::links::add_clicks(&db, &sums).await }
        };
        Self {
            clicks: Tally::start(save_every, |clicks| clicks, save),
            db,
            links: Cache::builder().max_capacity(config.max_entries).build(),
            changes: (0..CHANGE_COUNTERS).map(|_| AtomicU64::new(0)).collect(),
            epoch: AtomicU64::new(0),
        }
    }

    pub async fn shutdown(&self) {
        self.clicks.stop().await;
    }

    pub fn add_clicks(&self, batch: Vec<Clicks>) {
        self.clicks.add(batch);
    }

    /// Copy held outside is stale once this differs from value it was read under.
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Without database, so redirect core need not hand it over. `None`: only database knows.
    pub async fn cached(&self, short_code: &str) -> Option<Option<RedirectTarget>> {
        if short_code.len() > MAX_SHORT_CODE_BYTES {
            return Some(None);
        }
        let needed = self.changes(short_code).load(Ordering::Acquire);
        let held = self.links.get(short_code).await?;
        (held.stamp >= needed).then_some(held.link)
    }

    pub async fn redirect(&self, short_code: &str) -> Result<Option<RedirectTarget>> {
        if short_code.len() > MAX_SHORT_CODE_BYTES {
            return Ok(None);
        }
        self.read_through(short_code, || db::links::get(&self.db, short_code))
            .await
    }

    /// Misses at once share one `load`. Load that began before a change may hold old link: callers after change refuse it.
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

    /// Epoch last: core that sees it must already miss here.
    async fn invalidate(&self, short_code: &str) {
        self.changes(short_code).fetch_add(1, Ordering::AcqRel);
        self.links.invalidate(short_code).await;
        self.epoch.fetch_add(1, Ordering::Release);
    }

    pub async fn get(&self, short_code: &str) -> sqlx::Result<Option<ShortenedUrl>> {
        if short_code.len() > MAX_SHORT_CODE_BYTES {
            return Ok(None);
        }
        let stamp = self.changes(short_code).load(Ordering::Acquire);
        let read = || db::links::get(&self.db, short_code);
        let found = self.with_waiting(short_code, read).await?;
        let link = found.as_ref().map(RedirectTarget::from);
        self.links
            .insert(short_code.to_owned(), Stamped { stamp, link })
            .await;
        Ok(found)
    }

    async fn with_waiting<R>(
        &self,
        short_code: &str,
        read: impl FnMut() -> R,
    ) -> sqlx::Result<Option<ShortenedUrl>>
    where
        R: Future<Output = sqlx::Result<Option<ShortenedUrl>>>,
    {
        let add = |found: &mut Option<ShortenedUrl>, waiting: &Waiting<_>| {
            if let Some(link) = found {
                link.clicks += waiting.of(short_code);
            }
        };
        self.clicks.with_waiting(read, add).await
    }

    pub async fn find(&self, filter: &Filter, limit: i64) -> sqlx::Result<Vec<ShortenedUrl>> {
        let read = || db::links::find(&self.db, filter, limit);
        let found = self.clicks.with_waiting(read, |found, waiting| {
            for link in found {
                link.clicks += waiting.of(link.short_code.as_str());
            }
        });
        found.await
    }

    /// `None`: code is taken.
    pub async fn create(
        &self,
        short_code: &str,
        original_url: &str,
        created_by: Option<&str>,
    ) -> sqlx::Result<Option<ShortenedUrl>> {
        let changes = self.changes(short_code);
        let before = changes.load(Ordering::Acquire);
        let created = db::links::create(&self.db, short_code, original_url, created_by).await;
        match &created {
            Ok(Some(link)) => self.add(link, before).await,
            Ok(None) => {}
            Err(_) => _ = changes.fetch_add(1, Ordering::AcqRel),
        }
        created
    }

    /// Code is first free one of `short_codes`. `None`: all are taken.
    pub async fn create_first_free(
        &self,
        short_codes: &[String],
        original_url: &str,
        created_by: Option<&str>,
    ) -> sqlx::Result<Option<ShortenedUrl>> {
        let changes = short_codes.iter().map(|code| self.changes(code));
        let before: Vec<_> = changes.clone().map(|c| c.load(Ordering::Acquire)).collect();
        let created =
            db::links::create_first_free(&self.db, short_codes, original_url, created_by).await;
        match &created {
            Ok(Some(link)) => {
                let chosen = short_codes.iter().position(|code| *code == link.short_code);
                self.add(link, before[chosen.expect("it is one of them")])
                    .await;
            }
            Ok(None) => {}
            Err(_) => changes.for_each(|c| _ = c.fetch_add(1, Ordering::AcqRel)),
        }
        created
    }

    /// New link. Cached "unknown" is refused from here. Other change since `before`: this row may be old, leave it to next reader.
    async fn add(&self, link: &ShortenedUrl, before: u64) {
        let changes = self.changes(&link.short_code);
        if changes.fetch_add(1, Ordering::AcqRel) == before {
            let stamp = before + 1;
            let target = Some(RedirectTarget::from(link));
            self.links
                .insert(
                    link.short_code.clone(),
                    Stamped {
                        stamp,
                        link: target,
                    },
                )
                .await;
        }
    }

    /// False: no such link.
    pub async fn set_active(&self, short_code: &str, active: bool) -> sqlx::Result<bool> {
        let changed = db::links::set_active(&self.db, short_code, active).await;
        // After error too: change may be saved.
        if !matches!(changed, Ok(false)) {
            self.invalidate(short_code).await;
        }
        changed
    }

    /// Keeps earlier destination. `None`: no such link.
    pub async fn update(
        &self,
        short_code: &str,
        original_url: &str,
        updated_by: Option<&str>,
    ) -> sqlx::Result<Option<ShortenedUrl>> {
        let mut change = Some((original_url, updated_by));
        let read = || {
            // Only once: again, it could undo what someone else changed since.
            let change = change.take();
            async move {
                match change {
                    Some((url, by)) => db::links::update(&self.db, short_code, url, by).await,
                    None => db::links::get(&self.db, short_code).await,
                }
            }
        };
        let updated = self.with_waiting(short_code, read).await;
        // After error too: change may be saved.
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

    /// Read that ends before a change and arrives after it.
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
        // Polled in this order: read is under way when change starts.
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

        // Old copy is there, and nobody takes it.
        assert!(links.links.get("link").await.is_some());
        assert!(links.cached("link").await.is_none());
        let new = Some(b"https://example.com/new".to_vec());
        assert_eq!(destination(&links).await, new);
        let kept = links.cached("link").await.flatten().unwrap();
        assert_eq!(kept.location(), new.as_deref());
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
        assert!(matches!(links.cached(&overlong).await, Some(None)));
        assert!(links.get(&overlong).await.unwrap().is_none());

        links.links.run_pending_tasks().await;
        assert_eq!(links.links.entry_count(), 1);
    }

    #[sqlx::test]
    async fn waiting_clicks_show_in_reads_and_are_saved_at_shutdown(db: PgPool) {
        let links = cache(db.clone());
        links
            .create("link", "https://example.com", None)
            .await
            .unwrap();
        links.add_clicks(vec![("link".into(), 2), ("link".into(), 1)]);
        while links.get("link").await.unwrap().unwrap().clicks < 3 {
            tokio::task::yield_now().await;
        }
        let found = links.find(&Filter::default(), 10).await.unwrap();
        assert_eq!(found[0].clicks, 3);
        let updated = links.update("link", "https://example.org", Some("owner"));
        assert_eq!(updated.await.unwrap().unwrap().clicks, 3);

        links.shutdown().await;
        let stored = db::links::get(&db, "link").await.unwrap().unwrap();
        assert_eq!(stored.clicks, 3);
        assert_eq!(links.get("link").await.unwrap().unwrap().clicks, 3);
    }
}
