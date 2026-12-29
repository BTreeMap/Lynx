//! Counts on their way to database. Redirect cores hand over events in batches, one task adds them up, another saves sums.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

pub type Sums<K> = HashMap<K, i64>;

/// `saving` waits too, until database says that it has it.
pub struct Waiting<K> {
    new: Sums<K>,
    saving: Arc<Sums<K>>,
    /// Batches that database has.
    saved: u64,
}

impl<K: Eq + Hash> Waiting<K> {
    pub fn of<Q>(&self, key: &Q) -> i64
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let of = |sums: &Sums<K>| sums.get(key).copied().unwrap_or(0);
        of(&self.new) + of(&self.saving)
    }

    /// Key may come twice.
    pub fn each(&self, mut each: impl FnMut(&K, i64)) {
        for (key, count) in self.new.iter().chain(&*self.saving) {
            each(key, *count);
        }
    }
}

pub struct Tally<E, K> {
    /// `None`: stopped.
    batches: Mutex<Option<mpsc::UnboundedSender<Vec<E>>>>,
    waiting: Arc<Mutex<Waiting<K>>>,
    tasks: Mutex<Option<Tasks>>,
}

struct Tasks {
    collector: JoinHandle<()>,
    saver: JoinHandle<()>,
    stop: oneshot::Sender<()>,
}

/// Panic while it was held leaves sums that are still sums.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<E, K> Tally<E, K>
where
    E: Send + 'static,
    K: Eq + Hash + Clone + Send + Sync + 'static,
{
    /// `count`: key of an event and how much it adds. If `save` fails, next try follows within a second.
    pub fn start<S, F>(
        every: Duration,
        count: impl FnMut(E) -> (K, i64) + Send + 'static,
        save: S,
    ) -> Self
    where
        S: Fn(Arc<Sums<K>>) -> F + Send + Sync + 'static,
        F: Future<Output = sqlx::Result<()>> + Send + 'static,
    {
        let waiting = Arc::new(Mutex::new(Waiting {
            new: HashMap::new(),
            saving: Arc::default(),
            saved: 0,
        }));
        let (batches, arrivals) = mpsc::unbounded_channel();
        let (stop, stopping) = oneshot::channel();
        let tasks = Tasks {
            collector: tokio::spawn(collect(arrivals, Arc::clone(&waiting), count)),
            saver: tokio::spawn(keep(Arc::clone(&waiting), every, save, stopping)),
            stop,
        };
        Self {
            batches: Mutex::new(Some(batches)),
            waiting,
            tasks: Mutex::new(Some(tasks)),
        }
    }

    /// Waits for nothing.
    pub fn add(&self, batch: Vec<E>) {
        let events = batch.len();
        let batches = lock(&self.batches);
        if batches.as_ref().is_none_or(|to| to.send(batch).is_err()) {
            tracing::error!(events, "too late to be counted");
        }
    }

    /// What `read` finds in database, and what waits for it. Batch that got there between these two would be in neither:
    /// then `read` again.
    pub async fn with_waiting<T, R>(
        &self,
        mut read: impl FnMut() -> R,
        add: impl FnOnce(&mut T, &Waiting<K>),
    ) -> sqlx::Result<T>
    where
        R: Future<Output = sqlx::Result<T>>,
    {
        loop {
            let before = lock(&self.waiting).saved;
            let mut found = read().await?;
            let waiting = lock(&self.waiting);
            if waiting.saved == before {
                add(&mut found, &waiting);
                return Ok(found);
            }
        }
    }

    /// Returns once all is saved, however long database takes.
    pub async fn stop(&self) {
        let Some(tasks) = lock(&self.tasks).take() else {
            return;
        };
        // Ends collector after last batch.
        lock(&self.batches).take();
        let collected = tasks.collector.await;
        let _ = tasks.stop.send(());
        for ended in [collected, tasks.saver.await] {
            if let Err(error) = ended {
                tracing::error!(%error, "counts are lost");
            }
        }
    }
}

async fn collect<E, K: Eq + Hash>(
    mut arrivals: mpsc::UnboundedReceiver<Vec<E>>,
    waiting: Arc<Mutex<Waiting<K>>>,
    mut count: impl FnMut(E) -> (K, i64),
) {
    while let Some(batch) = arrivals.recv().await {
        // Before lock: `count` may take its time.
        let counted: Vec<_> = batch.into_iter().map(&mut count).collect();
        let mut waiting = lock(&waiting);
        for (key, count) in counted {
            *waiting.new.entry(key).or_insert(0) += count;
        }
    }
}

async fn keep<K, S, F>(
    waiting: Arc<Mutex<Waiting<K>>>,
    every: Duration,
    save: S,
    mut stopping: oneshot::Receiver<()>,
) where
    K: Eq + Hash + Clone,
    S: Fn(Arc<Sums<K>>) -> F,
    F: Future<Output = sqlx::Result<()>>,
{
    let soon = every.min(Duration::from_secs(1));
    let mut stops = false;
    while !stops {
        stops = tokio::time::timeout(every, &mut stopping).await.is_ok();
        while !save_all(&waiting, &save).await {
            tokio::time::sleep(soon).await;
        }
    }
}

/// False: all of it waits again.
async fn save_all<K, S, F>(waiting: &Mutex<Waiting<K>>, save: &S) -> bool
where
    K: Eq + Hash + Clone,
    S: Fn(Arc<Sums<K>>) -> F,
    F: Future<Output = sqlx::Result<()>>,
{
    let saving = {
        let mut waiting = lock(waiting);
        waiting.saving = Arc::new(std::mem::take(&mut waiting.new));
        Arc::clone(&waiting.saving)
    };
    if saving.is_empty() {
        return true;
    }
    let saved = save(saving).await;
    let mut waiting = lock(waiting);
    let saving = std::mem::take(&mut waiting.saving);
    let Err(error) = saved else {
        waiting.saved += 1;
        return true;
    };
    tracing::error!(%error, "could not save counts, next try follows");
    for (key, count) in Arc::unwrap_or_clone(saving) {
        *waiting.new.entry(key).or_insert(0) += count;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Semaphore;

    const SOON: Duration = Duration::from_millis(1);

    /// Takes sums when `turns` allows, or refuses them.
    struct Store {
        saved: Mutex<Sums<&'static str>>,
        turns: Semaphore,
        refusals: Mutex<usize>,
    }

    fn start(every: Duration, refusals: usize) -> (Arc<Store>, Tally<&'static str, &'static str>) {
        let store = Arc::new(Store {
            saved: Mutex::default(),
            turns: Semaphore::new(0),
            refusals: Mutex::new(refusals),
        });
        let to = Arc::clone(&store);
        let save = move |sums: Arc<Sums<&'static str>>| {
            let to = Arc::clone(&to);
            async move {
                to.turns.acquire().await.unwrap().forget();
                let mut refusals = lock(&to.refusals);
                if *refusals > 0 {
                    *refusals -= 1;
                    return Err(sqlx::Error::PoolClosed);
                }
                for (key, count) in &*sums {
                    *lock(&to.saved).entry(key).or_insert(0) += count;
                }
                Ok(())
            }
        };
        (store, Tally::start(every, |event| (event, 1), save))
    }

    async fn until(what: impl Fn() -> bool) {
        while !what() {
            tokio::time::sleep(SOON).await;
        }
    }

    fn waiting(tally: &Tally<&'static str, &'static str>, key: &str) -> i64 {
        lock(&tally.waiting).of(key)
    }

    #[tokio::test]
    async fn counts_show_until_the_database_has_them() {
        let (store, tally) = start(SOON, 0);
        tally.add(vec!["a", "b", "a"]);
        // First save has begun, and does not end.
        until(|| !lock(&tally.waiting).saving.is_empty()).await;
        tally.add(vec!["a"]);
        until(|| waiting(&tally, "a") == 3).await;
        assert_eq!(waiting(&tally, "b"), 1);
        assert_eq!(waiting(&tally, "c"), 0);
        let mut all = 0;
        lock(&tally.waiting).each(|_, count| all += count);
        assert_eq!(all, 4);

        store.turns.add_permits(2);
        until(|| lock(&store.saved).get("a") == Some(&3)).await;
        until(|| waiting(&tally, "a") == 0).await;
        assert_eq!(lock(&store.saved)["b"], 1);
    }

    #[tokio::test]
    async fn a_batch_that_is_saved_during_a_read_is_in_its_answer() {
        let (store, tally) = start(SOON, 0);
        tally.add(vec!["a"; 3]);
        until(|| waiting(&tally, "a") == 3).await;
        let read = async || {
            let found = lock(&store.saved).get("a").copied().unwrap_or(0);
            store.turns.add_permits(1);
            until(|| waiting(&tally, "a") == 0).await;
            Ok(found)
        };
        let all = tally.with_waiting(read, |found, waiting| *found += waiting.of("a"));
        assert_eq!(all.await.unwrap(), 3);
    }

    #[tokio::test]
    async fn a_refused_save_is_tried_again_and_counts_once() {
        let (store, tally) = start(SOON, 3);
        store.turns.add_permits(100);
        tally.add(vec!["a"; 5]);
        until(|| lock(&store.saved).get("a") == Some(&5)).await;
        until(|| waiting(&tally, "a") == 0).await;
        assert_eq!(*lock(&store.refusals), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_save_does_not_wait_for_the_next_interval() {
        let (store, tally) = start(Duration::from_secs(60), 1);
        store.turns.add_permits(100);
        tally.add(vec!["a"]);
        tokio::time::sleep(Duration::from_secs(62)).await;
        assert_eq!(lock(&store.saved).get("a"), Some(&1));
    }

    #[tokio::test]
    async fn stopping_saves_everything_even_after_a_refusal() {
        let (store, tally) = start(Duration::from_secs(3600), 1);
        store.turns.add_permits(100);
        for _ in 0..1000 {
            tally.add(vec!["a", "b"]);
        }
        tally.stop().await;
        tally.stop().await;
        assert_eq!(
            *lock(&store.saved),
            HashMap::from([("a", 1000), ("b", 1000)])
        );
        tally.add(vec!["late"]);
        assert_eq!(waiting(&tally, "late"), 0);
    }
}
