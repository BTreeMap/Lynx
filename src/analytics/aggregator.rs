//! GeoIP lookup waits for flush: request path only records event.
//! Actor owns `buffer`, no lock. Every `fast_flush_interval` it hands over to shared map, which flush and dashboard read.

use dashmap::DashMap;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, mpsc::error::TrySendError, watch};
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use crate::analytics::models::{AnalyticsEvent, AnalyticsKey, AnalyticsRecord, AnalyticsValue};
use crate::analytics::{AnalyticsGroupBy, Common};

enum ActorMessage {
    RecordEvent(AnalyticsEvent),
    Shutdown,
}

fn enqueue_event(
    actor_tx: &mpsc::Sender<ActorMessage>,
    shared_buffer: &DashMap<Arc<str>, Vec<AnalyticsEvent>>,
    event: AnalyticsEvent,
) {
    match actor_tx.try_send(ActorMessage::RecordEvent(event)) {
        Ok(()) => {}
        Err(TrySendError::Full(ActorMessage::RecordEvent(event))) => {
            use dashmap::mapref::entry::Entry;
            match shared_buffer.entry(Arc::clone(&event.short_code)) {
                Entry::Occupied(mut events) => events.get_mut().push(event),
                Entry::Vacant(events) => {
                    events.insert(vec![event]);
                }
            }
        }
        Err(TrySendError::Closed(ActorMessage::RecordEvent(event))) => {
            warn!(short_code = %event.short_code, "analytics actor closed; dropping event");
        }
        Err(
            TrySendError::Full(ActorMessage::Shutdown)
            | TrySendError::Closed(ActorMessage::Shutdown),
        ) => {
            unreachable!("enqueue_event only sends analytics events")
        }
    }
}

struct AnalyticsActor {
    receiver: mpsc::Receiver<ActorMessage>,
    buffer: HashMap<Arc<str>, Vec<AnalyticsEvent>>,
    shared_buffer: Arc<DashMap<Arc<str>, Vec<AnalyticsEvent>>>,
    fast_flush_interval: Duration,
}

impl AnalyticsActor {
    async fn run(mut self) {
        let mut fast_flush_ticker = tokio::time::interval(self.fast_flush_interval);

        // First tick comes at once.
        fast_flush_ticker.tick().await;

        loop {
            tokio::select! {
                Some(msg) = self.receiver.recv() => {
                    match msg {
                        ActorMessage::RecordEvent(event) => {
                            self.buffer
                                .entry(event.short_code.clone())
                                .or_default()
                                .push(event);
                        }
                        ActorMessage::Shutdown => {
                            info!("Analytics actor received shutdown signal, flushing...");
                            self.flush_buffer_to_shared();
                            break;
                        }
                    }
                }
                _ = fast_flush_ticker.tick() => {
                    self.flush_buffer_to_shared();
                }
                else => {
                    warn!("Analytics actor channel closed unexpectedly, flushing...");
                    self.flush_buffer_to_shared();
                    break;
                }
            }
        }
    }

    fn flush_buffer_to_shared(&mut self) {
        if self.buffer.is_empty() {
            return;
        }

        for (short_code, mut events) in self.buffer.drain() {
            use dashmap::mapref::entry::Entry;
            match self.shared_buffer.entry(short_code) {
                Entry::Occupied(mut existing) => existing.get_mut().append(&mut events),
                Entry::Vacant(slot) => {
                    slot.insert(events);
                }
            }
        }
    }
}

pub struct AnalyticsAggregator {
    aggregates: Arc<DashMap<AnalyticsKey, AnalyticsValue>>,

    actor_tx: mpsc::Sender<ActorMessage>,

    shared_buffer: Arc<DashMap<Arc<str>, Vec<AnalyticsEvent>>>,

    shutdown_tx: watch::Sender<bool>,
    actor_handle: Mutex<Option<JoinHandle<()>>>,
}

impl AnalyticsAggregator {
    pub fn new_with_config(buffer_size: usize, fast_flush_interval_ms: u64) -> Self {
        let (actor_tx, actor_rx) = mpsc::channel(buffer_size);
        let (shutdown_tx, _) = watch::channel(false);
        let shared_buffer = Arc::new(DashMap::new());

        let actor = AnalyticsActor {
            receiver: actor_rx,
            buffer: HashMap::new(),
            shared_buffer: Arc::clone(&shared_buffer),
            fast_flush_interval: Duration::from_millis(fast_flush_interval_ms),
        };

        let actor_handle = tokio::spawn(async move {
            actor.run().await;
        });

        Self {
            aggregates: Arc::new(DashMap::new()),
            actor_tx,
            shared_buffer,
            shutdown_tx,
            actor_handle: Mutex::new(Some(actor_handle)),
        }
    }

    pub fn new() -> Self {
        Self::new_with_config(100_000, 100)
    }

    pub fn record_event(&self, event: AnalyticsEvent) {
        enqueue_event(&self.actor_tx, &self.shared_buffer, event);
    }

    pub fn record(&self, record: AnalyticsRecord) {
        let key = AnalyticsKey::from_record(&record);

        self.aggregates
            .entry(key)
            .and_modify(|v| v.count += 1)
            .or_insert_with(|| AnalyticsValue { count: 1 });
    }

    pub fn drain(&self) -> Vec<(AnalyticsKey, AnalyticsValue)> {
        let mut result = Vec::new();

        let keys: Vec<AnalyticsKey> = self
            .aggregates
            .iter()
            .map(|entry| entry.key().clone())
            .collect();

        for key in keys {
            if let Some((_, value)) = self.aggregates.remove(&key) {
                result.push((key, value));
            }
        }

        result
    }

    pub fn drain_events(&self) -> Vec<AnalyticsEvent> {
        let mut result = Vec::new();

        let keys: Vec<Arc<str>> = self
            .shared_buffer
            .iter()
            .map(|entry| entry.key().clone())
            .collect();

        for key in keys {
            if let Some((_, mut events)) = self.shared_buffer.remove(&key) {
                result.append(&mut events);
            }
        }

        result
    }

    pub fn start_flush_task_with_storage<F>(
        &self,
        flush_interval_secs: u64,
        flush_fn: F,
    ) -> tokio::task::JoinHandle<()>
    where
        F: Fn(
                Vec<(AnalyticsKey, AnalyticsValue)>,
            )
                -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send>>
            + Send
            + 'static,
    {
        let aggregates = Arc::clone(&self.aggregates);
        let shared_buffer = Arc::clone(&self.shared_buffer);
        let mut shutdown_rx = self.shutdown_tx.subscribe();

        tokio::spawn(async move {
            let mut interval =
                tokio::time::interval(tokio::time::Duration::from_secs(flush_interval_secs));
            let mut shutdown_requested = *shutdown_rx.borrow_and_update();

            loop {
                if !shutdown_requested {
                    tokio::select! {
                        _ = interval.tick() => {}
                        result = shutdown_rx.changed() => {
                            shutdown_requested = result.is_err() || *shutdown_rx.borrow_and_update();
                        }
                    }
                }

                // Without GeoIP visits still count, place unknown.
                let event_keys: Vec<Arc<str>> = shared_buffer
                    .iter()
                    .map(|entry| Arc::clone(entry.key()))
                    .collect();
                for key in event_keys {
                    if let Some((_, events)) = shared_buffer.remove(&key) {
                        for event in events {
                            let analytics_key = AnalyticsKey::from_event(
                                &event,
                                &crate::analytics::GeoLocation::default(),
                            );
                            aggregates
                                .entry(analytics_key)
                                .and_modify(|value| value.count += 1)
                                .or_insert_with(|| AnalyticsValue { count: 1 });
                        }
                    }
                }

                let mut flush_failed = false;

                let count = aggregates.len();
                if count > 0 {
                    debug!("Draining {} analytics aggregates", count);

                    let mut entries = Vec::new();
                    let keys: Vec<AnalyticsKey> =
                        aggregates.iter().map(|entry| entry.key().clone()).collect();

                    for key in keys {
                        if let Some((k, v)) = aggregates.remove(&key) {
                            entries.push((k, v));
                        }
                    }

                    if !entries.is_empty() {
                        let retry = entries.clone();
                        if let Err(error) = flush_fn(entries).await {
                            tracing::error!(%error, "analytics flush failed; requeueing aggregates");
                            merge_aggregates(&aggregates, retry);
                            flush_failed = true;
                        }
                    }
                }

                if shutdown_requested {
                    if flush_failed {
                        tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
                        continue;
                    }
                    info!("Analytics aggregator flush task shut down");
                    break;
                }
            }
        })
    }

    pub fn start_flush_task_with_geoip<F>(
        &self,
        flush_interval_secs: u64,
        geoip_service: Arc<crate::analytics::GeoIpService>,
        flush_fn: F,
    ) -> tokio::task::JoinHandle<()>
    where
        F: Fn(
                Vec<(AnalyticsKey, AnalyticsValue)>,
            )
                -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send>>
            + Send
            + 'static,
    {
        let shared_buffer = Arc::clone(&self.shared_buffer);
        let aggregates = Arc::clone(&self.aggregates);
        let mut shutdown_rx = self.shutdown_tx.subscribe();

        tokio::spawn(async move {
            let mut interval =
                tokio::time::interval(tokio::time::Duration::from_secs(flush_interval_secs));
            let mut shutdown_requested = *shutdown_rx.borrow_and_update();

            loop {
                if !shutdown_requested {
                    tokio::select! {
                        _ = interval.tick() => {}
                        result = shutdown_rx.changed() => {
                            shutdown_requested = result.is_err() || *shutdown_rx.borrow_and_update();
                        }
                    }
                }

                let event_count = shared_buffer.len();
                if event_count > 0 {
                    debug!("Processing {} analytics event buffers", event_count);

                    let keys: Vec<Arc<str>> = shared_buffer
                        .iter()
                        .map(|entry| entry.key().clone())
                        .collect();

                    for key in keys {
                        if let Some((_, events)) = shared_buffer.remove(&key) {
                            for event in events {
                                let geo_location = geoip_service.lookup(event.client_ip);
                                let analytics_key = AnalyticsKey::from_event(&event, &geo_location);

                                aggregates
                                    .entry(analytics_key)
                                    .and_modify(|v| v.count += 1)
                                    .or_insert_with(|| AnalyticsValue { count: 1 });
                            }
                        }
                    }
                }

                let mut flush_failed = false;

                let agg_count = aggregates.len();
                if agg_count > 0 {
                    debug!("Flushing {} analytics aggregates", agg_count);

                    let mut entries = Vec::new();
                    let keys: Vec<AnalyticsKey> =
                        aggregates.iter().map(|entry| entry.key().clone()).collect();

                    for key in keys {
                        if let Some((k, v)) = aggregates.remove(&key) {
                            entries.push((k, v));
                        }
                    }

                    if !entries.is_empty() {
                        let retry = entries.clone();
                        if let Err(error) = flush_fn(entries).await {
                            tracing::error!(%error, "analytics flush failed; requeueing aggregates");
                            merge_aggregates(&aggregates, retry);
                            flush_failed = true;
                        }
                    }
                }

                if shutdown_requested {
                    if flush_failed {
                        tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
                        continue;
                    }
                    info!("Analytics aggregator GeoIP flush task shut down");
                    break;
                }
            }
        })
    }

    pub fn get_in_memory_aggregate(
        &self,
        short_code: &str,
        group_by: AnalyticsGroupBy,
    ) -> Vec<(String, i64)> {
        use std::collections::HashMap;

        let mut grouped: HashMap<String, i64> = HashMap::new();

        for entry in self.aggregates.iter() {
            let key = entry.key();
            if key.short_code.as_ref() != short_code {
                continue;
            }

            let dimension = group_by.name(&Common {
                time_bucket: key.time_bucket,
                country_code: key.country_code.as_deref(),
                region: key.region.as_deref(),
                city: key.city.as_deref(),
                asn: key.asn.map(i64::from),
            });
            *grouped.entry(dimension).or_insert(0) += entry.value().count;
        }

        // Not looked up yet: shown as "Unknown".
        let unknown_count: i64 = self
            .shared_buffer
            .iter()
            .filter(|entry| entry.key().as_ref() == short_code)
            .map(|entry| entry.value().len() as i64)
            .sum();

        if unknown_count > 0 {
            *grouped.entry("Unknown".to_string()).or_insert(0) += unknown_count;
        }

        let mut result: Vec<(String, i64)> = grouped.into_iter().collect();
        result.sort_by_key(|entry| std::cmp::Reverse(entry.1));
        result
    }

    pub async fn shutdown(&self) {
        let actor_handle = self
            .actor_handle
            .lock()
            .expect("analytics actor handle mutex poisoned")
            .take();
        if let Some(actor_handle) = actor_handle {
            let _ = self.actor_tx.send(ActorMessage::Shutdown).await;
            if let Err(error) = actor_handle.await {
                tracing::error!(%error, "analytics actor panicked during shutdown");
            }
        }
        self.shutdown_tx.send_replace(true);
    }

    pub fn len(&self) -> usize {
        self.aggregates.len()
    }

    pub fn is_empty(&self) -> bool {
        self.aggregates.is_empty()
    }
}

fn merge_aggregates(
    aggregates: &DashMap<AnalyticsKey, AnalyticsValue>,
    entries: Vec<(AnalyticsKey, AnalyticsValue)>,
) {
    for (key, value) in entries {
        aggregates
            .entry(key)
            .and_modify(|current| current.count += value.count)
            .or_insert(value);
    }
}

impl Default for AnalyticsAggregator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::models::GeoLocation;
    use std::sync::atomic::{AtomicI64, Ordering};

    #[tokio::test]
    async fn test_aggregator_record() {
        let aggregator = AnalyticsAggregator::new();

        let record = AnalyticsRecord {
            short_code: "test123".to_string(),
            timestamp: 1234567890,
            geo_location: GeoLocation {
                country_code: Some("US".to_string()),
                country_name: Some("United States".to_string()),
                region: Some("CA".to_string()),
                city: Some("San Francisco".to_string()),
                asn: None,
                asn_org: None,
                ip_version: 4,
            },
            client_ip: None,
        };

        aggregator.record(record.clone());
        assert_eq!(aggregator.len(), 1);

        aggregator.record(record);
        assert_eq!(aggregator.len(), 1);
    }

    #[tokio::test]
    async fn test_aggregator_drain() {
        let aggregator = AnalyticsAggregator::new();

        let record = AnalyticsRecord {
            short_code: "test123".to_string(),
            timestamp: 1234567890,
            geo_location: GeoLocation::default(),
            client_ip: None,
        };

        aggregator.record(record.clone());
        aggregator.record(record);

        let drained = aggregator.drain();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].1.count, 2);
        assert_eq!(aggregator.len(), 0);
    }

    #[tokio::test]
    async fn full_event_channel_preserves_event_in_shared_buffer() {
        let (actor_tx, _actor_rx) = mpsc::channel(1);
        actor_tx
            .try_send(ActorMessage::RecordEvent(AnalyticsEvent {
                short_code: "queued".into(),
                timestamp: 1,
                client_ip: "127.0.0.1".parse().unwrap(),
            }))
            .unwrap();
        let shared_buffer = DashMap::new();

        enqueue_event(
            &actor_tx,
            &shared_buffer,
            AnalyticsEvent {
                short_code: "overflow".into(),
                timestamp: 2,
                client_ip: "127.0.0.1".parse().unwrap(),
            },
        );

        assert_eq!(shared_buffer.get("overflow").unwrap().len(), 1);
    }

    #[tokio::test]
    async fn shutdown_flushes_pending_events_without_geoip() {
        let aggregator = AnalyticsAggregator::new();
        let persisted = Arc::new(AtomicI64::new(0));
        let persisted_by_flush = Arc::clone(&persisted);
        aggregator.record_event(AnalyticsEvent {
            short_code: "shutdown".into(),
            timestamp: 1,
            client_ip: "127.0.0.1".parse().unwrap(),
        });
        aggregator.shutdown().await;
        let flush_handle = aggregator.start_flush_task_with_storage(3_600, move |entries| {
            let persisted = Arc::clone(&persisted_by_flush);
            Box::pin(async move {
                let count = entries.into_iter().map(|(_, value)| value.count).sum();
                persisted.fetch_add(count, Ordering::Relaxed);
                Ok(())
            })
        });
        flush_handle.await.unwrap();

        assert_eq!(persisted.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn shutdown_retries_failed_final_flush() {
        let aggregator = AnalyticsAggregator::new();
        let attempts = Arc::new(AtomicI64::new(0));
        let attempts_by_flush = Arc::clone(&attempts);
        let persisted = Arc::new(AtomicI64::new(0));
        let persisted_by_flush = Arc::clone(&persisted);
        aggregator.record_event(AnalyticsEvent {
            short_code: "retry".into(),
            timestamp: 1,
            client_ip: "127.0.0.1".parse().unwrap(),
        });
        aggregator.shutdown().await;
        let flush_handle = aggregator.start_flush_task_with_storage(3_600, move |entries| {
            let attempts = Arc::clone(&attempts_by_flush);
            let persisted = Arc::clone(&persisted_by_flush);
            Box::pin(async move {
                if attempts.fetch_add(1, Ordering::Relaxed) == 0 {
                    anyhow::bail!("transient failure");
                }
                let count = entries.into_iter().map(|(_, value)| value.count).sum();
                persisted.fetch_add(count, Ordering::Relaxed);
                Ok(())
            })
        });
        flush_handle.await.unwrap();

        assert_eq!(attempts.load(Ordering::Relaxed), 2);
        assert_eq!(persisted.load(Ordering::Relaxed), 1);
    }
}
