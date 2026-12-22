use crate::models::{location_header, ShortenedUrl, UrlHistoryEntry, MAX_SHORT_CODE_BYTES};
use crate::storage::{
    ClickIncrement, OwnedClickError, SearchParams, SearchResult, Storage, StorageError,
    StorageResult,
};
use anyhow::Result;
use async_trait::async_trait;
use axum::http::HeaderValue;
use dashmap::DashMap;
use moka::future::Cache;
use std::collections::HashMap;
use std::future::Future;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, mpsc::error::TrySendError};
use tokio::task::JoinHandle;
use tokio::time;

/// Message types for the ClickCounterActor
enum ActorMessage {
    /// Increment a short code's click count by the given amount
    BatchIncrement(String, u64),
    /// Shutdown signal - flush all data
    Shutdown,
}

fn enqueue_click_increment(
    actor_tx: &mpsc::Sender<ActorMessage>,
    read_view: &DashMap<String, u64>,
    short_code: String,
    amount: u64,
) -> Result<(), OwnedClickError> {
    if amount == 0 {
        return Ok(());
    }

    match actor_tx.try_send(ActorMessage::BatchIncrement(short_code, amount)) {
        Ok(()) => Ok(()),
        Err(TrySendError::Full(message)) => {
            let ActorMessage::BatchIncrement(short_code, amount) = message else {
                unreachable!("only batch increments are sent by this function")
            };
            read_view
                .entry(short_code)
                .and_modify(|count| *count += amount)
                .or_insert(amount);
            Ok(())
        }
        Err(TrySendError::Closed(message)) => {
            let ActorMessage::BatchIncrement(short_code, _) = message else {
                unreachable!("only batch increments are sent by this function")
            };
            Err(OwnedClickError::new(
                short_code,
                anyhow::anyhow!("click counter actor channel closed"),
            ))
        }
    }
}

/// Actor that manages click counting with a lock-free buffer
struct ClickCounterActor {
    /// Channel receiver for incoming click events
    receiver: mpsc::Receiver<ActorMessage>,
    /// Lock-free HashMap buffer (Layer 1) - single-threaded access only
    buffer: HashMap<String, u64>,
    /// Shared DashMap for concurrent reads (Layer 2)
    read_view: Arc<DashMap<String, u64>>,
    /// Underlying storage for persistence (Layer 3)
    storage: Arc<dyn Storage>,
    /// Fast flush interval (Layer 1 → Layer 2)
    fast_flush_interval: Duration,
    /// Slow flush interval (Layer 2 → Layer 3)
    slow_flush_interval: Duration,
}

impl ClickCounterActor {
    async fn run(mut self) {
        let mut fast_flush_ticker = time::interval(self.fast_flush_interval);
        let mut slow_flush_ticker = time::interval(self.slow_flush_interval);
        let mut flush_tasks = Vec::new();

        // Skip the first tick which fires immediately
        fast_flush_ticker.tick().await;
        slow_flush_ticker.tick().await;

        loop {
            tokio::select! {
                // Handle incoming click events
                Some(msg) = self.receiver.recv() => {
                    match msg {
                        ActorMessage::BatchIncrement(short_code, count) => {
                            // Fast local increment in Layer 1 (no locks!)
                            *self.buffer.entry(short_code).or_insert(0) += count;
                        }
                        ActorMessage::Shutdown => {
                            tracing::info!("Actor received shutdown signal, flushing all data...");
                            // Flush Layer 1 → Layer 2
                            self.flush_buffer_to_read_view();
                            // Flush Layer 2 → Layer 3 and await every in-flight write.
                            if let Some(handle) = self.flush_read_view_to_storage() {
                                flush_tasks.push(handle);
                            }
                            finish_flush_tasks(&mut flush_tasks).await;
                            tracing::info!("All data flushed successfully on shutdown");
                            break;
                        }
                    }
                }
                // Fast flush: Layer 1 → Layer 2 (100ms default)
                _ = fast_flush_ticker.tick() => {
                    self.flush_buffer_to_read_view();
                }
                // Slow flush: Layer 2 → Layer 3 (5s default)
                _ = slow_flush_ticker.tick() => {
                    // Spawns background task, doesn't block the actor
                    if let Some(handle) = self.flush_read_view_to_storage() {
                        flush_tasks.push(handle);
                    }
                    reap_finished_flush_tasks(&mut flush_tasks).await;
                }
                // Channel closed without shutdown message
                else => {
                    tracing::warn!("Actor channel closed unexpectedly, flushing data...");
                    self.flush_buffer_to_read_view();
                    // Flush to storage and await every in-flight write.
                    if let Some(handle) = self.flush_read_view_to_storage() {
                        flush_tasks.push(handle);
                    }
                    finish_flush_tasks(&mut flush_tasks).await;
                    break;
                }
            }
        }
    }

    /// Flush Layer 1 (buffer) → Layer 2 (read_view DashMap)
    /// This is fast and non-blocking
    fn flush_buffer_to_read_view(&mut self) {
        if self.buffer.is_empty() {
            return;
        }

        for (short_code, count) in self.buffer.drain() {
            self.read_view
                .entry(short_code)
                .and_modify(|v| *v += count)
                .or_insert(count);
        }
    }

    /// Flush Layer 2 (read_view) → Layer 3 (database)
    /// This can be slow but doesn't block Layer 1 ingestion
    /// Returns a JoinHandle to the background flush task
    fn flush_read_view_to_storage(&self) -> Option<tokio::task::JoinHandle<()>> {
        // Atomically collect and zero out counts from DashMap
        // This is fast and happens synchronously to maintain data consistency
        let pending_updates: Vec<ClickIncrement> = self
            .read_view
            .iter_mut()
            .filter_map(|mut entry| {
                let count = *entry.value();
                if count == 0 {
                    return None;
                }
                // Atomically zero the entry - any new increments will be added to 0
                *entry.value_mut() = 0;
                Some(ClickIncrement::new(
                    entry.key().clone(),
                    NonZeroU64::new(count).expect("zero counts were filtered"),
                ))
            })
            .collect();

        // Remove zero entries (fast operation)
        self.read_view.retain(|_, v| *v > 0);

        // Skip spawning if there's nothing to flush
        if pending_updates.is_empty() {
            return None;
        }

        // Spawn the slow database writes in a separate task
        // This doesn't block the actor from processing new clicks
        // Return the JoinHandle so callers can optionally wait for completion
        let storage = Arc::clone(&self.storage);
        let read_view = Arc::clone(&self.read_view);
        Some(tokio::spawn(async move {
            if let Err(error) = storage.increment_clicks_batch(&pending_updates).await {
                tracing::error!(%error, "failed to persist click batch; requeueing it");
                for increment in pending_updates {
                    let (short_code, amount) = increment.into_parts();
                    read_view
                        .entry(short_code)
                        .and_modify(|count| *count += amount.get())
                        .or_insert(amount.get());
                }
            }
        }))
    }
}

async fn reap_finished_flush_tasks(flush_tasks: &mut Vec<JoinHandle<()>>) {
    while let Some(index) = flush_tasks.iter().position(JoinHandle::is_finished) {
        let handle = flush_tasks.swap_remove(index);
        if let Err(error) = handle.await {
            tracing::error!(%error, "background click flush task panicked");
        }
    }
}

async fn finish_flush_tasks(flush_tasks: &mut Vec<JoinHandle<()>>) {
    for handle in flush_tasks.drain(..) {
        if let Err(error) = handle.await {
            tracing::error!(%error, "background click flush task panicked during shutdown");
        }
    }
}

/// Cached storage wrapper that implements read caching and write buffering
pub struct CachedStorage {
    /// Underlying storage implementation
    inner: Arc<dyn Storage>,
    /// Read cache for URL lookups (Moka cache)
    read_cache: Cache<String, Stamped>,
    /// Change counters. Codes that hash to the same one share it, so a change
    /// makes the others reload once: enough counters keep that rare.
    changes: Box<[AtomicU64]>,
    /// Shared read view for real-time click statistics (Layer 2)
    read_view: Arc<DashMap<String, u64>>,
    /// Actor message sender
    actor_tx: mpsc::Sender<ActorMessage>,
    /// Long-lived actor task, joined during graceful shutdown.
    actor_handle: Mutex<Option<JoinHandle<()>>>,
    cache_epoch: AtomicU64,
}

const CHANGE_COUNTERS: usize = 1 << 16;

/// A cached answer, `None` for an unknown code, and the value of the code's
/// change counter from before the database was read.
#[derive(Clone)]
struct Stamped {
    stamp: u64,
    link: Option<Arc<CachedUrl>>,
}

struct CachedUrl {
    url: Arc<ShortenedUrl>,
    location: Option<HeaderValue>,
    analytics_code: Arc<str>,
}

impl CachedUrl {
    fn new(url: Arc<ShortenedUrl>) -> Arc<Self> {
        Arc::new(Self {
            location: location_header(&url.original_url),
            analytics_code: Arc::from(url.short_code.as_str()),
            url,
        })
    }
}

/// What a redirect needs from a cached link, shared with the cache entry.
#[derive(Clone)]
pub struct RedirectTarget {
    cached: Arc<CachedUrl>,
}

impl RedirectTarget {
    fn new(cached: Arc<CachedUrl>) -> Self {
        Self { cached }
    }

    pub fn is_active(&self) -> bool {
        self.cached.url.is_active
    }

    pub fn short_code(&self) -> &str {
        &self.cached.url.short_code
    }

    /// The destination as validated header bytes; `None` if it cannot be a header value.
    pub fn location(&self) -> Option<&[u8]> {
        self.cached.location.as_ref().map(HeaderValue::as_bytes)
    }

    pub fn analytics_code(&self) -> Arc<str> {
        Arc::clone(&self.cached.analytics_code)
    }

    #[cfg(test)]
    pub(crate) fn for_test(short_code: &str) -> Self {
        Self::new(CachedUrl::new(Arc::new(ShortenedUrl {
            id: 0,
            short_code: short_code.to_owned(),
            original_url: format!("https://example.com/{short_code}"),
            created_at: 0,
            created_by: None,
            clicks: 0,
            is_active: true,
        })))
    }
}

impl CachedStorage {
    pub fn new(
        inner: Arc<dyn Storage>,
        max_cache_entries: u64,
        flush_interval_secs: u64,
        actor_buffer_size: usize,
        actor_flush_interval_ms: u64,
    ) -> Self {
        let read_cache = Cache::builder().max_capacity(max_cache_entries).build();
        let read_view = Arc::new(DashMap::new());

        // Create actor channel with large buffer to prevent message loss
        let (actor_tx, actor_rx) = mpsc::channel(actor_buffer_size);

        // Spawn the click counter actor
        let actor = ClickCounterActor {
            receiver: actor_rx,
            buffer: HashMap::new(),
            read_view: Arc::clone(&read_view),
            storage: Arc::clone(&inner),
            fast_flush_interval: Duration::from_millis(actor_flush_interval_ms),
            slow_flush_interval: Duration::from_secs(flush_interval_secs),
        };

        let actor_handle = tokio::spawn(async move {
            actor.run().await;
        });

        Self {
            inner,
            read_cache,
            changes: (0..CHANGE_COUNTERS).map(|_| AtomicU64::new(0)).collect(),
            read_view,
            actor_tx,
            actor_handle: Mutex::new(Some(actor_handle)),
            cache_epoch: AtomicU64::new(0),
        }
    }

    /// Flush buffered clicks and wait for the long-lived actor to stop.
    pub async fn shutdown(&self) {
        let actor_handle = self
            .actor_handle
            .lock()
            .expect("click actor handle mutex poisoned")
            .take();
        let Some(actor_handle) = actor_handle else {
            return;
        };

        if let Err(error) = self.actor_tx.send(ActorMessage::Shutdown).await {
            tracing::warn!(%error, "click counter actor stopped before shutdown signal");
        }
        if let Err(error) = actor_handle.await {
            tracing::error!(%error, "click counter actor panicked during shutdown");
        }
    }

    /// Enqueue a click without awaiting channel capacity.
    ///
    /// The bounded actor queue is the uncontended fast path. Saturated queues
    /// merge counts into the actor's existing shared flush layer, preserving
    /// clicks without creating a task per redirect or growing an unbounded queue.
    pub fn buffer_click_owned(
        &self,
        short_code: String,
        amount: u64,
    ) -> Result<(), OwnedClickError> {
        enqueue_click_increment(&self.actor_tx, &self.read_view, short_code, amount)
    }

    async fn get_cached(&self, short_code: &str) -> Result<Option<Arc<CachedUrl>>> {
        if short_code.len() > MAX_SHORT_CODE_BYTES {
            return Ok(None);
        }
        self.read_through(short_code, || self.inner.get(short_code))
            .await
    }

    /// Callers that miss at once share one `load`. One that began before a
    /// change may have read the old link, so callers after the change refuse
    /// its result and load again.
    async fn read_through<F, Fut>(
        &self,
        short_code: &str,
        load: F,
    ) -> Result<Option<Arc<CachedUrl>>>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<Option<Arc<ShortenedUrl>>>>,
    {
        let changes = self.changes(short_code);
        let needed = changes.load(Ordering::Acquire);
        loop {
            let stamp = changes.load(Ordering::Acquire);
            let answer = self
                .read_cache
                .try_get_with_by_ref(short_code, async {
                    let link = load().await?.map(CachedUrl::new);
                    Ok::<_, anyhow::Error>(Stamped { stamp, link })
                })
                .await
                .map_err(|error| anyhow::anyhow!(error.to_string()))?;
            if answer.stamp >= needed {
                return Ok(answer.link);
            }
            self.read_cache.invalidate(short_code).await;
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

    pub async fn get_redirect(&self, short_code: &str) -> Result<Option<RedirectTarget>> {
        Ok(self.get_cached(short_code).await?.map(RedirectTarget::new))
    }

    /// Changes whenever a cached link may have changed; copies held outside
    /// this cache are stale once it differs from the value they were read under.
    pub fn cache_epoch(&self) -> u64 {
        self.cache_epoch.load(Ordering::Acquire)
    }

    /// Get buffered click count for a short code from Layer 2 (read_view)
    fn get_buffered_clicks(&self, short_code: &str) -> u64 {
        self.read_view
            .get(short_code)
            .map(|entry| *entry.value())
            .unwrap_or(0)
    }

    /// Runs after every change of a link. The epoch goes last: a core that
    /// sees it must already miss here.
    async fn invalidate_cache(&self, short_code: &str) {
        self.changes(short_code).fetch_add(1, Ordering::AcqRel);
        self.read_cache.invalidate(short_code).await;
        self.cache_epoch.fetch_add(1, Ordering::Release);
    }

    async fn invalidate_all(&self) {
        for changes in &self.changes {
            changes.fetch_add(1, Ordering::AcqRel);
        }
        self.read_cache.invalidate_all();
        self.cache_epoch.fetch_add(1, Ordering::Release);
        self.read_cache.run_pending_tasks().await;
    }
}

#[async_trait]
impl Storage for CachedStorage {
    async fn init(&self) -> Result<()> {
        self.inner.init().await
    }

    async fn create_with_code(
        &self,
        short_code: &str,
        original_url: &str,
        created_by: Option<&str>,
    ) -> StorageResult<Arc<ShortenedUrl>> {
        let changes = self.changes(short_code);
        let before = changes.load(Ordering::Acquire);
        let result = self
            .inner
            .create_with_code(short_code, original_url, created_by)
            .await;
        if matches!(result, Err(StorageError::Conflict)) {
            return result;
        }

        // From here on a cached "unknown" is refused. If something else changed
        // meanwhile, this row may be old already: leave it to the next reader.
        let unchanged = changes.fetch_add(1, Ordering::AcqRel) == before;
        if let (Ok(url), true) = (&result, unchanged) {
            let link = Some(CachedUrl::new(Arc::clone(url)));
            let stamp = before + 1;
            self.read_cache
                .insert(short_code.to_string(), Stamped { stamp, link })
                .await;
        }

        result
    }

    async fn get(&self, short_code: &str) -> Result<Option<Arc<ShortenedUrl>>> {
        Ok(self
            .get_cached(short_code)
            .await?
            .map(|cached| Arc::clone(&cached.url)))
    }

    async fn get_authoritative(&self, short_code: &str) -> Result<Option<Arc<ShortenedUrl>>> {
        if short_code.len() > MAX_SHORT_CODE_BYTES {
            return Ok(None);
        }
        let stamp = self.changes(short_code).load(Ordering::Acquire);
        let mut result = self.inner.get_authoritative(short_code).await?;

        let link = if let Some(url) = result.as_mut() {
            let buffered = self.get_buffered_clicks(short_code);
            if buffered > 0 {
                Arc::make_mut(url).clicks += buffered as i64;
            }
            Some(CachedUrl::new(Arc::clone(url)))
        } else {
            None
        };
        self.read_cache
            .insert(short_code.to_string(), Stamped { stamp, link })
            .await;

        Ok(result)
    }

    async fn deactivate(&self, short_code: &str) -> Result<bool> {
        let result = self.inner.deactivate(short_code).await;
        // An error can come after the change was saved.
        if !matches!(result, Ok(false)) {
            self.invalidate_cache(short_code).await;
        }
        result
    }

    async fn reactivate(&self, short_code: &str) -> Result<bool> {
        let result = self.inner.reactivate(short_code).await;
        // An error can come after the change was saved.
        if !matches!(result, Ok(false)) {
            self.invalidate_cache(short_code).await;
        }
        result
    }

    async fn update_url(
        &self,
        short_code: &str,
        new_url: &str,
        updated_by: Option<&str>,
    ) -> StorageResult<Option<Arc<ShortenedUrl>>> {
        let result = self.inner.update_url(short_code, new_url, updated_by).await;
        // An error can come after the change was saved.
        self.invalidate_cache(short_code).await;
        result
    }

    async fn get_url_history(&self, short_code: &str) -> Result<Vec<UrlHistoryEntry>> {
        self.inner.get_url_history(short_code).await
    }

    async fn increment_clicks(&self, short_code: &str, amount: u64) -> Result<()> {
        self.buffer_click_owned(short_code.to_owned(), amount)
            .map_err(anyhow::Error::from)
    }

    async fn increment_clicks_owned(
        &self,
        short_code: String,
        amount: u64,
    ) -> Result<(), OwnedClickError> {
        self.buffer_click_owned(short_code, amount)
    }

    async fn increment_clicks_batch(&self, increments: &[ClickIncrement]) -> Result<()> {
        for increment in increments {
            self.buffer_click_owned(increment.short_code().to_owned(), increment.amount().get())
                .map_err(anyhow::Error::from)?;
        }
        Ok(())
    }

    async fn list_with_cursor(
        &self,
        limit: i64,
        cursor: Option<(i64, i64)>,
        is_admin: bool,
        user_id: Option<&str>,
    ) -> Result<Vec<Arc<ShortenedUrl>>> {
        // Get results from database
        let mut urls = self
            .inner
            .list_with_cursor(limit, cursor, is_admin, user_id)
            .await?;

        // Add buffered clicks to each URL
        for url in &mut urls {
            let buffered = self.get_buffered_clicks(&url.short_code);
            if buffered > 0 {
                Arc::make_mut(url).clicks += buffered as i64;
            }
        }

        Ok(urls)
    }

    async fn upsert_user(
        &self,
        user_id: &str,
        email: Option<&str>,
        auth_method: &str,
    ) -> Result<()> {
        self.inner.upsert_user(user_id, email, auth_method).await
    }

    async fn is_manual_admin(&self, user_id: &str, auth_method: &str) -> Result<bool> {
        self.inner.is_manual_admin(user_id, auth_method).await
    }

    async fn promote_to_admin(&self, user_id: &str, auth_method: &str) -> Result<()> {
        self.inner.promote_to_admin(user_id, auth_method).await
    }

    async fn demote_from_admin(&self, user_id: &str, auth_method: &str) -> Result<bool> {
        self.inner.demote_from_admin(user_id, auth_method).await
    }

    async fn list_manual_admins(&self) -> Result<Vec<(String, String, String)>> {
        self.inner.list_manual_admins().await
    }

    async fn patch_created_by(&self, short_code: &str, new_created_by: &str) -> Result<bool> {
        // No cache invalidation is needed, as read_cache only needs to ensure the correctness of URL redirects.
        self.inner
            .patch_created_by(short_code, new_created_by)
            .await
    }

    async fn patch_all_malformed_created_by(&self, new_created_by: &str) -> Result<i64> {
        // No cache invalidation is needed, as read_cache only needs to ensure the correctness of URL redirects.
        self.inner
            .patch_all_malformed_created_by(new_created_by)
            .await
    }

    async fn list_all_users(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<(String, String, String, i64)>> {
        self.inner.list_all_users(limit, offset).await
    }

    async fn list_user_links(
        &self,
        user_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Arc<ShortenedUrl>>> {
        self.inner.list_user_links(user_id, limit, offset).await
    }

    async fn bulk_deactivate_user_links(&self, user_id: &str) -> Result<i64> {
        let changed = self.inner.bulk_deactivate_user_links(user_id).await?;
        if changed > 0 {
            self.invalidate_all().await;
        }
        Ok(changed)
    }

    async fn bulk_reactivate_user_links(&self, user_id: &str) -> Result<i64> {
        let changed = self.inner.bulk_reactivate_user_links(user_id).await?;
        if changed > 0 {
            self.invalidate_all().await;
        }
        Ok(changed)
    }

    async fn upsert_analytics_batch(
        &self,
        records: Vec<crate::analytics::AnalyticsRollup>,
    ) -> Result<()> {
        // Analytics are not cached, pass through to storage
        self.inner.upsert_analytics_batch(records).await
    }

    async fn get_analytics(
        &self,
        short_code: &str,
        start_time: Option<i64>,
        end_time: Option<i64>,
        limit: i64,
    ) -> Result<Vec<crate::analytics::AnalyticsEntry>> {
        // Analytics are not cached, pass through to storage
        self.inner
            .get_analytics(short_code, start_time, end_time, limit)
            .await
    }

    async fn get_analytics_aggregate(
        &self,
        short_code: &str,
        start_time: Option<i64>,
        end_time: Option<i64>,
        group_by: crate::analytics::AnalyticsGroupBy,
        limit: i64,
    ) -> Result<Vec<crate::analytics::AnalyticsAggregate>> {
        // Analytics aggregates are not cached, pass through to storage
        self.inner
            .get_analytics_aggregate(short_code, start_time, end_time, group_by, limit)
            .await
    }

    async fn prune_analytics(
        &self,
        retention_days: i64,
        drop_dimensions: &[String],
    ) -> Result<(i64, i64)> {
        // Pass through to inner storage
        self.inner
            .prune_analytics(retention_days, drop_dimensions)
            .await
    }

    async fn search(
        &self,
        params: &SearchParams,
        is_admin: bool,
        user_id: Option<&str>,
    ) -> Result<SearchResult> {
        // Get search results from database
        let mut result = self.inner.search(params, is_admin, user_id).await?;

        // Add buffered clicks to each URL in the result
        for url in &mut result.items {
            let buffered = self.get_buffered_clicks(&url.short_code);
            if buffered > 0 {
                Arc::make_mut(url).clicks += buffered as i64;
            }
        }

        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::SqliteStorage;

    #[tokio::test]
    async fn owned_click_recovers_code_when_actor_is_closed() {
        let (actor_tx, actor_rx) = mpsc::channel(1);
        drop(actor_rx);
        let read_view = DashMap::new();

        let error =
            enqueue_click_increment(&actor_tx, &read_view, "recover-me".to_owned(), 1).unwrap_err();

        assert_eq!(error.short_code(), "recover-me");
    }

    #[tokio::test]
    async fn zero_owned_click_does_not_require_a_live_actor() {
        let (actor_tx, actor_rx) = mpsc::channel(1);
        drop(actor_rx);
        let read_view = DashMap::new();

        enqueue_click_increment(&actor_tx, &read_view, "no-op".to_owned(), 0).unwrap();
    }

    #[tokio::test]
    async fn full_actor_queue_merges_click_into_flush_layer() {
        let (actor_tx, _actor_rx) = mpsc::channel(1);
        let read_view = DashMap::new();
        actor_tx
            .try_send(ActorMessage::BatchIncrement("queued".to_owned(), 1))
            .unwrap();

        enqueue_click_increment(&actor_tx, &read_view, "overflow".to_owned(), 7).unwrap();

        assert_eq!(read_view.get("overflow").map(|count| *count), Some(7));
    }

    #[tokio::test]
    async fn concurrent_full_queue_merges_every_click() {
        let (actor_tx, _actor_rx) = mpsc::channel(1);
        actor_tx
            .try_send(ActorMessage::BatchIncrement("queued".to_owned(), 1))
            .unwrap();
        let actor_tx = Arc::new(actor_tx);
        let read_view = Arc::new(DashMap::new());
        let mut workers = tokio::task::JoinSet::new();

        for _ in 0..100 {
            let actor_tx = Arc::clone(&actor_tx);
            let read_view = Arc::clone(&read_view);
            workers.spawn(async move {
                enqueue_click_increment(&actor_tx, &read_view, "overflow".to_owned(), 1).unwrap();
            });
        }
        while let Some(result) = workers.join_next().await {
            result.unwrap();
        }

        assert_eq!(read_view.get("overflow").map(|count| *count), Some(100));
    }

    #[tokio::test]
    async fn graceful_shutdown_persists_queued_and_overflow_clicks() {
        let inner = Arc::new(SqliteStorage::new("sqlite::memory:", 1).await.unwrap());
        inner.init().await.unwrap();
        inner
            .create_with_code("durable", "https://example.com", None)
            .await
            .unwrap();
        let storage = CachedStorage::new(inner.clone(), 10, 3_600, 1, 3_600_000);

        storage.buffer_click_owned("durable".to_owned(), 1).unwrap();
        storage.buffer_click_owned("durable".to_owned(), 7).unwrap();
        storage.shutdown().await;

        let url = inner.get_authoritative("durable").await.unwrap().unwrap();
        assert_eq!(url.clicks, 8);
    }

    /// A database read that finished before a change and arrives after it.
    async fn late_read(
        storage: &CachedStorage,
        answer: Option<Arc<ShortenedUrl>>,
        change: impl Future<Output = ()>,
    ) {
        let arrives = tokio::sync::Semaphore::new(0);
        let load = || async {
            arrives.acquire().await.unwrap().forget();
            Ok(answer.clone())
        };
        let read = storage.read_through("link", load);
        let change = async {
            change.await;
            arrives.add_permits(1);
        };
        // Polled in this order: the read is under way when the change starts.
        let (read, ()) = tokio::join!(biased; read, change);
        read.unwrap();
    }

    async fn on_one_link() -> CachedStorage {
        let inner = Arc::new(SqliteStorage::new("sqlite::memory:", 1).await.unwrap());
        inner.init().await.unwrap();
        CachedStorage::new(inner, 10, 3_600, 1, 3_600_000)
    }

    async fn destination(storage: &CachedStorage) -> Option<Vec<u8>> {
        let link = storage.get_redirect("link").await.unwrap()?;
        Some(link.location().unwrap().to_vec())
    }

    #[tokio::test]
    async fn a_read_that_a_change_overtook_is_not_served_after_it() {
        let storage = on_one_link().await;
        let old = storage
            .create_with_code("link", "https://example.com/old", None)
            .await
            .unwrap();
        storage.invalidate_cache("link").await;

        late_read(&storage, Some(old), async {
            storage
                .update_url("link", "https://example.com/new", None)
                .await
                .unwrap();
        })
        .await;

        let new = Some(b"https://example.com/new".to_vec());
        assert_eq!(destination(&storage).await, new);
    }

    #[tokio::test]
    async fn a_link_asked_for_while_it_is_created_is_found_afterwards() {
        let storage = on_one_link().await;

        late_read(&storage, None, async {
            storage
                .create_with_code("link", "https://example.com/new", None)
                .await
                .unwrap();
        })
        .await;

        let new = Some(b"https://example.com/new".to_vec());
        assert_eq!(destination(&storage).await, new);
    }

    #[tokio::test]
    async fn a_read_that_a_bulk_change_overtook_is_not_served_after_it() {
        let storage = on_one_link().await;
        let old = storage
            .create_with_code("link", "https://example.com/old", Some("owner"))
            .await
            .unwrap();
        storage.invalidate_cache("link").await;

        late_read(&storage, Some(old), async {
            assert_eq!(
                storage.bulk_deactivate_user_links("owner").await.unwrap(),
                1
            );
        })
        .await;

        let link = storage.get_redirect("link").await.unwrap().unwrap();
        assert!(!link.is_active());
    }

    #[tokio::test]
    async fn an_overlong_code_reaches_neither_the_cache_nor_the_database() {
        let inner = Arc::new(SqliteStorage::new("sqlite::memory:", 1).await.unwrap());
        inner.init().await.unwrap();
        let longest = "a".repeat(MAX_SHORT_CODE_BYTES);
        let overlong = "a".repeat(MAX_SHORT_CODE_BYTES + 1);
        for code in [&longest, &overlong] {
            inner
                .create_with_code(code, "https://example.com", None)
                .await
                .unwrap();
        }
        let storage = CachedStorage::new(inner, 10, 3_600, 1, 3_600_000);

        assert!(storage.get_redirect(&longest).await.unwrap().is_some());
        assert!(storage.get_redirect(&overlong).await.unwrap().is_none());
        assert!(storage
            .get_authoritative(&overlong)
            .await
            .unwrap()
            .is_none());

        storage.read_cache.run_pending_tasks().await;
        assert_eq!(storage.read_cache.entry_count(), 1);
    }
}
