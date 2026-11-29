//! Runs work in the background and caches the results.
mod runtime;

use std::{hash::Hash, num::NonZeroUsize};

use egui::Context;
use futures::{
    SinkExt, StreamExt,
    channel::mpsc::{Receiver, Sender, TryRecvError, channel},
};
use lru::LruCache;

use runtime::Runtime;

/// Number of results the cache keeps. An arbitrary value which seemed right.
const CACHE_SIZE: NonZeroUsize = NonZeroUsize::new(256).expect("256 is not zero");

/// `Send`, except on the web, where everything runs on one thread.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) trait MaybeSend: Send {}

#[cfg(not(target_arch = "wasm32"))]
impl<T: Send> MaybeSend for T {}

/// `Send`, except on the web, where everything runs on one thread.
#[cfg(target_arch = "wasm32")]
pub(crate) trait MaybeSend {}

#[cfg(target_arch = "wasm32")]
impl<T> MaybeSend for T {}

/// State of the job for one key.
pub(crate) enum Job<V> {
    /// Requested, but not finished yet.
    Pending,
    Done(V),
    Failed,
}

/// Runs jobs in the background and caches their results by key `K`. Each job takes an input
/// `I` and gives a `V`. The cache keeps the most recently used results.
pub(crate) struct Jobs<K: Hash + Eq, I, V> {
    /// Jobs sent to the background, with their input.
    request_tx: Sender<(K, I)>,

    /// Finished jobs, `None` if the job failed.
    result_rx: Receiver<(K, Option<V>)>,

    cache: LruCache<K, Job<V>>,

    /// Jobs requested, but not finished yet.
    in_progress: usize,

    #[allow(dead_code)] // Significant Drop
    runtime: Runtime,
}

impl<K, I, V> Jobs<K, I, V>
where
    K: Hash + Eq + Clone + MaybeSend + 'static,
    I: MaybeSend + 'static,
    V: MaybeSend + 'static,
{
    /// Runs `work` on up to `concurrency` jobs at once, with up to `queue_size` more in the queue.
    /// Repaints `egui_ctx` when a job finishes.
    pub(crate) fn new<W, F>(
        concurrency: usize,
        queue_size: usize,
        work: W,
        egui_ctx: Context,
    ) -> Self
    where
        W: Fn(K, I) -> F + MaybeSend + 'static,
        F: Future<Output = Option<V>> + MaybeSend + 'static,
    {
        let (request_tx, request_rx) = channel(queue_size);
        let (result_tx, result_rx) = channel(queue_size);

        Self {
            request_tx,
            result_rx,
            cache: LruCache::new(CACHE_SIZE),
            in_progress: 0,
            runtime: Runtime::new(work_continuously(
                request_rx,
                result_tx,
                concurrency,
                work,
                egui_ctx,
            )),
        }
    }

    /// Moves one finished job into the cache, if there is one.
    pub(crate) fn receive(&mut self) {
        match self.result_rx.try_recv() {
            Ok((key, value)) => {
                self.cache.put(key, value.map_or(Job::Failed, Job::Done));
                self.in_progress -= 1;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Closed) => {
                log::error!("Background work is dead.");
            }
        }
    }

    /// State of the job for `key`, or `None` if it was never requested or was dropped from the
    /// cache.
    pub(crate) fn get(&mut self, key: &K) -> Option<&Job<V>> {
        self.cache.get(key)
    }

    /// Whether `key` is in the cache.
    pub(crate) fn contains(&self, key: &K) -> bool {
        self.cache.contains(key)
    }

    /// Starts a job for `key`. If the queue is full, nothing happens and the job has to be
    /// requested again.
    pub(crate) fn request(&mut self, key: K, input: I) {
        match self.request_tx.try_send((key.clone(), input)) {
            Ok(()) => {
                self.cache.put(key, Job::Pending);
                self.in_progress += 1;
            }
            Err(err) if err.is_full() => {
                log::trace!("Background work queue is full.");
            }
            Err(err) => {
                panic!("Background work is dead: {err}");
            }
        }
    }

    /// Number of jobs requested but not finished yet.
    pub(crate) fn in_progress(&self) -> usize {
        self.in_progress
    }
}

/// Runs `work` on each request from `request_rx`, until either channel is closed.
async fn work_continuously<K, I, V, W, F>(
    request_rx: Receiver<(K, I)>,
    mut result_tx: Sender<(K, Option<V>)>,
    concurrency: usize,
    work: W,
    egui_ctx: Context,
) where
    K: Clone,
    W: Fn(K, I) -> F,
    F: Future<Output = Option<V>>,
{
    let mut results = request_rx
        .map(move |(key, input)| {
            let done = work(key.clone(), input);
            async move { (key, done.await) }
        })
        .buffer_unordered(concurrency);

    while let Some(result) = results.next().await {
        if result_tx.send(result).await.is_err() {
            break;
        }
        egui_ctx.request_repaint();
    }

    log::debug!("Background work finished.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Doubles the input, and fails on odd ones.
    fn doubling() -> Jobs<u32, u32, u32> {
        Jobs::new(
            1,
            8,
            |_, input: u32| async move { (input % 2 == 0).then_some(input * 2) },
            Context::default(),
        )
    }

    /// Receives results until no job is in progress.
    fn wait_for_all(jobs: &mut Jobs<u32, u32, u32>) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while jobs.in_progress() > 0 {
            assert!(Instant::now() < deadline, "still in progress");
            jobs.receive();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn job_is_pending_until_it_is_done() {
        let mut jobs = doubling();

        jobs.request(1, 2);
        assert!(matches!(jobs.get(&1), Some(Job::Pending)));
        assert_eq!(jobs.in_progress(), 1);

        wait_for_all(&mut jobs);
        assert!(matches!(jobs.get(&1), Some(Job::Done(4))));
    }

    /// A failed job stays in the cache, so it is not requested again.
    #[test]
    fn failed_job_is_kept_and_no_longer_in_progress() {
        let mut jobs = doubling();

        jobs.request(1, 3);
        wait_for_all(&mut jobs);

        assert!(matches!(jobs.get(&1), Some(Job::Failed)));
    }

    #[test]
    fn job_not_asked_for_is_not_there() {
        let mut jobs = doubling();
        assert!(jobs.get(&1).is_none());
        assert!(!jobs.contains(&1));
    }

    /// A request that does not fit in the queue is not marked pending, so it can be requested
    /// again.
    #[test]
    fn job_which_does_not_fit_in_the_queue_is_not_pending() {
        let mut jobs: Jobs<u32, (), ()> =
            Jobs::new(1, 1, |_, _| futures::future::pending(), Context::default());

        for key in 0..100 {
            jobs.request(key, ());
        }

        let pending = (0..100).filter(|key| jobs.contains(key)).count();
        assert!(pending < 100);
        assert_eq!(pending, jobs.in_progress());
    }

    #[test]
    fn up_to_running_jobs_are_done_at_once() {
        let started = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut jobs: Jobs<u32, (), ()> = Jobs::new(
            3,
            8,
            {
                let started = started.clone();
                move |_, _| {
                    started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    futures::future::pending()
                }
            },
            Context::default(),
        );

        for key in 0..8 {
            jobs.request(key, ());
        }

        let deadline = Instant::now() + Duration::from_secs(5);
        while started.load(std::sync::atomic::Ordering::SeqCst) < 3 {
            assert!(Instant::now() < deadline, "not started");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(started.load(std::sync::atomic::Ordering::SeqCst), 3);
    }
}
