use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::hex::hex_encode;
use crate::pool_connection::{
    target_to_difficulty, Job, PoolConnection, PoolStatus, WorkerIdentity,
    MIN_BLOB_LEN,
};
use crate::randomx::dataset::RandomXDataset;
use crate::randomx::vm::RandomXVm;

/// Shared dataset cache — generated once per seed_hash, shared across all workers.
///
/// Generic only so the rotation ordering can be tested without building a real
/// 2 GiB dataset; production uses `T = RandomXDataset` throughout.
struct DatasetCache<T = RandomXDataset> {
    seed_hash: Vec<u8>,
    dataset: Arc<T>,
}

type SharedDatasetCache<T = RandomXDataset> = Arc<Mutex<Option<DatasetCache<T>>>>;

/// How long the worker that builds a new seed's dataset waits for the other
/// workers to let go of the previous one before building anyway (issue #69).
///
/// A liveness backstop, not a tuning knob. Every worker releases its hold
/// before it waits on the cache, and notices a new job within one hash, so in
/// practice the wait ends in milliseconds. The bound exists for the case where
/// a worker legitimately keeps the old dataset — a job that flips back to the
/// previous seed while it is still mining it — where waiting forever under the
/// cache mutex would stall every worker. (A worker whose job is merely *stale*
/// no longer reaches this wait: `get_or_generate_dataset` declines to evict for
/// a seed the pool has moved off, issue #90.)
const PREVIOUS_DATASET_RELEASE_TIMEOUT: Duration = Duration::from_secs(5);

/// Tracks the best (lowest) hash top-4-bytes seen across all workers.
struct MiningStats {
    best_hash_val: AtomicU32,
    current_difficulty: AtomicU64,
    shares_found: AtomicU64,
    /// Epoch millis of last share found (0 = never)
    last_share_time_ms: AtomicU64,
    start_time_ms: AtomicU64,
    /// Shares the native loop produced that the reference path disagreed with.
    /// Must always be 0. Anything else means the JIT is miscomputing and the
    /// share was withheld rather than submitted.
    verify_failures: AtomicU64,
}

// ============================================================================
// What the miner is doing, for the stats line
// ============================================================================

/// What the miner is doing right now. For display only (#106).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinerState {
    /// Every worker thread has ended. Only a restart helps.
    WorkersStopped,
    /// No logged-in pool session.
    Reconnecting,
    /// The pool's current job is for an algorithm this miner cannot mine.
    JobRefused,
    /// A worker is generating the dataset; the others wait for it.
    BuildingDataset,
    /// Logged in, but the pool has sent no job.
    WaitingForJob,
    /// The workers skip the current job because its blob is too short.
    JobTooShort,
    Mining,
}

impl MinerState {
    /// When several apply, the earlier variant wins.
    fn derive(workers_stopped: bool, pool: PoolStatus, building_dataset: bool) -> Self {
        if workers_stopped {
            Self::WorkersStopped
        } else if !pool.logged_in {
            Self::Reconnecting
        } else if pool.job_refused {
            Self::JobRefused
        } else if building_dataset {
            Self::BuildingDataset
        } else if !pool.has_job {
            Self::WaitingForJob
        } else if pool.job_too_short {
            Self::JobTooShort
        } else {
            Self::Mining
        }
    }

    /// The start of the stats line: empty while mining.
    pub fn line_prefix(self) -> &'static str {
        match self {
            Self::WorkersStopped => "NOT MINING: all worker threads have stopped, restart | ",
            Self::Reconnecting => "NOT MINING: reconnecting to the pool | ",
            Self::JobRefused => "NOT MINING: pool job refused, not rx/0 | ",
            Self::BuildingDataset => "NOT MINING: building the dataset | ",
            Self::WaitingForJob => "NOT MINING: waiting for a job from the pool | ",
            Self::JobTooShort => "NOT MINING: malformed pool job, blob too short | ",
            Self::Mining => "",
        }
    }
}

/// Holds the "building dataset" flag up; dropping it, including on a panic,
/// takes it down.
struct BuildingFlag<'a>(&'a AtomicBool);

impl<'a> BuildingFlag<'a> {
    fn raise(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::SeqCst);
        Self(flag)
    }
}

impl Drop for BuildingFlag<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Run `build` with `flag` raised.
///
/// Meant to be the `build` of `get_or_generate_dataset`, which runs it under
/// the cache mutex: builds are serialised, so a finishing build cannot take
/// down the flag of the next one.
fn build_flagged<T>(flag: &AtomicBool, seed_hash: &[u8], build: impl FnOnce(&[u8]) -> T) -> T {
    let _building = BuildingFlag::raise(flag);
    build(seed_hash)
}

/// A pool address without anything before an `@`. Such an address cannot
/// connect, but it is accepted as an argument and may hold credentials.
fn without_userinfo(address: &str) -> &str {
    address.rsplit_once('@').map_or(address, |(_, host)| host)
}

// ============================================================================
// Rolling hashrate tracker
// ============================================================================

/// A timestamped hash count sample.
struct HashSample {
    time: Instant,
    hashes: u64,
    /// `PoolConnection::interruptions` when the sample was taken.
    interruptions: u64,
    /// The miner was not mining when the sample was taken, or was interrupted
    /// since the previous one.
    paused: bool,
}

/// Tracks hashrate over rolling 1m, 5m, and 10m windows.
/// Call `record()` periodically (e.g. every 5s) with the current cumulative hash count.
pub struct HashrateTracker {
    samples: VecDeque<HashSample>,
}

impl HashrateTracker {
    fn new() -> Self {
        Self {
            samples: VecDeque::new(),
        }
    }

    fn record(&mut self, hashes: u64, mining: bool, interruptions: u64) {
        let interrupted = self.samples.back().is_some_and(|s| s.interruptions != interruptions);
        self.samples.push_back(HashSample {
            time: Instant::now(),
            hashes,
            interruptions,
            paused: !mining || interrupted,
        });
        // Keep at most 10 minutes + a little margin of samples
        let cutoff = Instant::now() - std::time::Duration::from_secs(660);
        while self.samples.front().is_some_and(|s| s.time < cutoff) {
            self.samples.pop_front();
        }
    }

    /// Compute hashrate over the given window (seconds).
    /// Returns None if there aren't enough samples.
    fn rate_over(&self, window_secs: u64) -> Option<f64> {
        if self.samples.len() < 2 {
            return None;
        }
        let now = Instant::now();
        let cutoff = now - std::time::Duration::from_secs(window_secs);

        // Find the oldest sample within the window
        let oldest = self.samples.iter().find(|s| s.time >= cutoff)?;
        let newest = self.samples.back()?;

        let elapsed = newest.time.duration_since(oldest.time).as_secs_f64();
        if elapsed < 1.0 {
            return None;
        }
        let delta_hashes = newest.hashes.saturating_sub(oldest.hashes);
        Some(delta_hashes as f64 / elapsed)
    }

    /// Whether the window holds a paused sample, so that its rate averages
    /// over time spent not hashing. Errs towards marking: a pause just before
    /// the window's oldest sample still counts, for one more sample.
    fn paused_within(&self, window_secs: u64) -> bool {
        let cutoff = Instant::now() - Duration::from_secs(window_secs);
        self.samples.iter().any(|s| s.time >= cutoff && s.paused)
    }
}

/// Snapshot of rolling hashrates returned to the caller.
pub struct HashrateSnapshot {
    pub state: MinerState,
    pub rate_1m: Option<f64>,
    pub rate_5m: Option<f64>,
    pub rate_10m: Option<f64>,
    /// Whether each rate above averages over time spent not mining.
    pub paused_1m: bool,
    pub paused_5m: bool,
    pub paused_10m: bool,
}

impl HashrateSnapshot {
    /// The stats line's rates. A rate that covers time not mining is marked,
    /// so that it does not read as a slow miner.
    pub fn rates(&self) -> String {
        let windows = [
            ("1m", self.rate_1m, self.paused_1m),
            ("5m", self.rate_5m, self.paused_5m),
            ("10m", self.rate_10m, self.paused_10m),
        ];
        let mut out = "H/s".to_string();
        let mut marked = false;
        for (name, rate, paused) in windows {
            match rate {
                Some(rate) => {
                    marked |= paused;
                    out += &format!(" {name}:{rate:.1}{}", if paused { "*" } else { "" });
                }
                None => out += &format!(" {name}:-"),
            }
        }
        if marked {
            out += " (*includes time not mining)";
        }
        out
    }

    /// The expected seconds between shares at the current rate, and whether
    /// that rate averages over time spent not mining.
    pub fn share_interval(&self, difficulty: u64) -> Option<(f64, bool)> {
        let (rate, paused) = match self.rate_1m {
            Some(rate) => (rate, self.paused_1m),
            None => (self.rate_5m?, self.paused_5m),
        };
        (rate > 0.0 && difficulty > 0).then(|| (difficulty as f64 / rate, paused))
    }
}

/// Tracks shares found and timing for the CLI display.
pub struct ShareStats {
    pub total_found: u64,
    pub last_found_elapsed_secs: Option<f64>,
}


pub struct Miner {
    /// Whether workers use the native-loop JIT. Runtime kill switch: a JIT
    /// defect here does not crash, it silently produces wrong hashes, and the
    /// only symptom is shares being rejected by the pool. Being able to fall
    /// back without a rebuild is the point. See `RandomXVm::set_native_loop`.
    native_loop: bool,
    /// Re-check every candidate share on the reference path before submitting.
    verify_shares: bool,
    /// The login `pass` and rig-id for the user's own logins (#73).
    identity: WorkerIdentity,
    backup_pools: Vec<String>,
    pool_connection: Option<Arc<PoolConnection>>,
    workers: Vec<JoinHandle<()>>,
    thread_count: u32,
    hashrate_bits: Arc<AtomicU64>,
    mining_active: Arc<AtomicBool>,
    /// Raised while a worker generates the dataset; see `build_flagged`.
    building_dataset: Arc<AtomicBool>,
    start_time: Option<Instant>,
    total_hashes: Arc<AtomicU64>,
    stats: Option<Arc<MiningStats>>,
    hashrate_tracker: HashrateTracker,
}

impl Miner {
    pub fn new(mining_active: Arc<AtomicBool>) -> Self {
        Self {
            native_loop: true,
            verify_shares: true,
            identity: WorkerIdentity::default(),
            backup_pools: Vec::new(),
            pool_connection: None,
            workers: Vec::new(),
            thread_count: 2,
            hashrate_bits: Arc::new(AtomicU64::new(0)),
            mining_active,
            building_dataset: Arc::new(AtomicBool::new(false)),
            start_time: None,
            total_hashes: Arc::new(AtomicU64::new(0)),
            stats: None,
            hashrate_tracker: HashrateTracker::new(),
        }
    }

    /// Enable or disable the native-loop JIT for all workers. Must be called
    /// before [`Miner::start`]; workers capture the value when they spawn.
    ///
    /// Only has an effect on aarch64 with rx/0 in full mode — every other
    /// configuration runs the per-iteration body JIT or the interpreter
    /// regardless.
    pub fn set_native_loop(&mut self, enabled: bool) {
        self.native_loop = enabled;
    }

    /// Re-check every candidate share on the reference (body-JIT) path before
    /// submitting it, and withhold any share the two paths disagree on.
    ///
    /// Costs one extra hash per share found — roughly 0.005% of mining time,
    /// because shares are rare. Has no effect when the native loop is off,
    /// since then the mining path already *is* the reference path.
    pub fn set_verify_shares(&mut self, enabled: bool) {
        self.verify_shares = enabled;
    }

    /// Set the login `pass` and rig-id. Must be called before
    /// [`Miner::initialize`], which logs in.
    pub fn set_worker_identity(&mut self, identity: WorkerIdentity) {
        self.identity = identity;
    }

    /// Pools to fail over to, in order, after the one given to
    /// [`Miner::initialize`]. Must be called before it.
    pub fn set_backup_pools(&mut self, pools: Vec<String>) {
        self.backup_pools = pools;
    }

    pub fn initialize(
        &mut self,
        pool: &str,
        wallet: &str,
        threads: u32,
        donate_level: u8,
        tls_fingerprint: Option<crate::pool_connection::CertPins>,
    ) -> Result<(), String> {
        let max_threads = thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(4);
        self.thread_count = threads.clamp(1, max_threads);

        // Using every core for mining starves the pool receiver thread: it can't
        // update the current job promptly, so shares are submitted against
        // superseded jobs and rejected as "Invalid job id". Measured on M2 Max,
        // all 12 cores gives ~15% rejects while 11 gives ~0% at the same hashrate.
        // Leave one core free.
        if self.thread_count >= max_threads && max_threads > 1 {
            log::warn!(
                "Using all {} cores leaves none for the pool receiver, which causes \
                 stale-share (\"Invalid job id\") rejects under load. Consider \
                 THREADS={} — near-zero rejects at essentially the same hashrate.",
                max_threads,
                max_threads - 1,
            );
        }

        let mut connection = PoolConnection::with_tls_pins(donate_level, tls_fingerprint);
        connection.set_worker_identity(self.identity.clone());
        let mut pools = vec![pool.to_string()];
        pools.extend(self.backup_pools.iter().cloned());
        connection.set_pools(pools);
        let connection = Arc::new(connection);
        connection.connect_first(wallet)?;
        connection.start_receiver();

        connection.reset_share_counters();
        let in_use = connection.current_pool();
        self.pool_connection = Some(connection);
        self.total_hashes.store(0, Ordering::SeqCst);
        self.hashrate_bits.store(0, Ordering::SeqCst);

        log::info!(
            "Miner initialized: pool={}, threads={}",
            in_use,
            self.thread_count
        );
        Ok(())
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.start_with(build_dataset)
    }

    /// `start` with the dataset builder as a parameter, so that tests can run
    /// the real workers without the 2 GiB build.
    fn start_with<B>(&mut self, build: B) -> Result<(), String>
    where
        B: Fn(&[u8]) -> RandomXDataset + Clone + Send + 'static,
    {
        let pool = match &self.pool_connection {
            Some(p) => p.clone(),
            None => return Err("Pool connection not initialized".into()),
        };

        self.start_time = Some(Instant::now());
        self.total_hashes.store(0, Ordering::SeqCst);

        let thread_count = self.thread_count;
        let dataset_cache: SharedDatasetCache = Arc::new(Mutex::new(None));
        log::info!("Starting in full mode (2 GiB dataset, shared across workers)");
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let stats = Arc::new(MiningStats {
            best_hash_val: AtomicU32::new(u32::MAX),
            current_difficulty: AtomicU64::new(0),
            shares_found: AtomicU64::new(0),
            last_share_time_ms: AtomicU64::new(0),
            start_time_ms: AtomicU64::new(now_ms),
            verify_failures: AtomicU64::new(0),
        });

        for thread_id in 0..thread_count {
            let mining_active = self.mining_active.clone();
            let pool_conn = pool.clone();
            let total_hashes = self.total_hashes.clone();
            let hashrate_bits = self.hashrate_bits.clone();
            let ds_cache = dataset_cache.clone();
            let building_dataset = self.building_dataset.clone();
            let build = build.clone();
            let native_loop = self.native_loop;
            let verify_shares = self.verify_shares;

            let stats = stats.clone();

            let handle = thread::Builder::new()
                .name(format!("miner-worker-{}", thread_id))
                .spawn(move || {
                    worker_loop(
                        thread_id,
                        thread_count,
                        mining_active,
                        pool_conn,
                        total_hashes,
                        hashrate_bits,
                        ds_cache,
                        stats,
                        native_loop,
                        verify_shares,
                        building_dataset,
                        build,
                    );
                })
                .map_err(|e| format!("Failed to spawn worker {}: {}", thread_id, e))?;

            self.workers.push(handle);
        }

        self.stats = Some(stats);

        log::info!("Started {} mining worker threads", thread_count);
        Ok(())
    }

    /// Get the current pool difficulty (0 if not yet known).
    pub fn get_difficulty(&self) -> u64 {
        self.stats.as_ref()
            .map(|s| s.current_difficulty.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    /// Get the best (lowest) hash value seen so far. Lower = closer to finding a share.
    pub fn get_best_hash_val(&self) -> u32 {
        self.stats.as_ref()
            .map(|s| s.best_hash_val.load(Ordering::Relaxed))
            .unwrap_or(u32::MAX)
    }

    /// Get share timing stats for display.
    /// Number of shares withheld because the reference path disagreed with the
    /// native loop. Any non-zero value means the JIT is producing wrong hashes.
    ///
    /// Zero is NOT by itself evidence that the JIT is correct: it is also what
    /// a worker reports when verification is disarmed — `--verify-shares off`,
    /// or a mining VM that is not on the native loop at all (issue #4). The
    /// per-worker startup line says which of the two a given run is in.
    pub fn get_verify_failures(&self) -> u64 {
        self.stats.as_ref()
            .map(|s| s.verify_failures.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    pub fn get_share_stats(&self) -> ShareStats {
        let stats = match &self.stats {
            Some(s) => s,
            None => return ShareStats { total_found: 0, last_found_elapsed_secs: None },
        };
        let total_found = stats.shares_found.load(Ordering::Relaxed);
        let last_ms = stats.last_share_time_ms.load(Ordering::Relaxed);
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let elapsed = if last_ms > 0 {
            Some((now_ms - last_ms) as f64 / 1000.0)
        } else {
            // Time since mining started
            let start_ms = stats.start_time_ms.load(Ordering::Relaxed);
            if start_ms > 0 {
                Some((now_ms - start_ms) as f64 / 1000.0)
            } else {
                None
            }
        };
        ShareStats { total_found, last_found_elapsed_secs: elapsed }
    }

    /// What the miner is doing right now.
    pub fn state(&self) -> MinerState {
        // `mining_active` is read last: it goes false before any worker ends
        // on a normal shutdown, so that is never reported as stopped workers.
        let workers_stopped = !self.workers.is_empty()
            && self.workers.iter().all(|w| w.is_finished())
            && self.mining_active.load(Ordering::SeqCst);
        let pool = self.pool_connection.as_ref().map(|p| p.status()).unwrap_or_default();
        let building_dataset = self.building_dataset.load(Ordering::SeqCst);
        MinerState::derive(workers_stopped, pool, building_dataset)
    }

    /// The pool in use, for display, or `None` when no backups are configured.
    /// While reconnecting it is the pool being tried.
    pub fn active_pool(&self) -> Option<String> {
        if self.backup_pools.is_empty() {
            return None;
        }
        let pool = self.pool_connection.as_ref()?.current_pool();
        Some(without_userinfo(&pool).to_string())
    }

    /// Record a sample and return rolling hashrate snapshots.
    pub fn snapshot_hashrates(&mut self) -> HashrateSnapshot {
        let state = self.state();
        let hashes = self.total_hashes.load(Ordering::Relaxed);
        let interruptions = self.pool_connection.as_ref().map_or(0, |p| p.interruptions());
        self.hashrate_tracker.record(hashes, state == MinerState::Mining, interruptions);
        HashrateSnapshot {
            state,
            paused_1m: self.hashrate_tracker.paused_within(60),
            paused_5m: self.hashrate_tracker.paused_within(300),
            paused_10m: self.hashrate_tracker.paused_within(600),
            rate_1m: self.hashrate_tracker.rate_over(60),
            rate_5m: self.hashrate_tracker.rate_over(300),
            rate_10m: self.hashrate_tracker.rate_over(600),
        }
    }

    pub fn stop(&mut self) {
        self.mining_active.store(false, Ordering::SeqCst);

        let workers = std::mem::take(&mut self.workers);
        for handle in workers {
            if let Err(e) = handle.join() {
                log::error!("Worker thread panicked: {:?}", e);
            }
        }

        log::info!("All mining workers stopped");
    }

    pub fn get_hashrate(&self) -> f64 {
        f64::from_bits(self.hashrate_bits.load(Ordering::Relaxed))
    }

    pub fn get_accepted_shares(&self) -> u32 {
        self.pool_connection
            .as_ref()
            .map(|p| p.get_accepted_shares())
            .unwrap_or(0)
    }

    pub fn get_rejected_shares(&self) -> u32 {
        self.pool_connection
            .as_ref()
            .map(|p| p.get_rejected_shares())
            .unwrap_or(0)
    }

    /// Shares submitted whose connection was torn down and replaced before
    /// the pool ever answered — neither accepted nor rejected, just unheard
    /// from (#17).
    pub fn get_lost_shares(&self) -> u32 {
        self.pool_connection
            .as_ref()
            .map(|p| p.get_lost_shares())
            .unwrap_or(0)
    }

    /// Shares `submit_share` was asked to send but never wrote at all — no
    /// stream, a write error, or a job from a replaced connection (stale
    /// generation, #41). Distinct from
    /// `get_lost_shares`, which the pool at least received (#32).
    pub fn get_unsent_shares(&self) -> u32 {
        self.pool_connection
            .as_ref()
            .map(|p| p.get_unsent_shares())
            .unwrap_or(0)
    }

    /// Submissions written to the pool with no response yet. See
    /// `PoolConnection::get_pending_shares`.
    pub fn get_pending_shares(&self) -> usize {
        self.pool_connection
            .as_ref()
            .map(|p| p.get_pending_shares())
            .unwrap_or(0)
    }

    pub fn set_thread_count(&mut self, count: u32) {
        let max_threads = thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(4);
        self.thread_count = count.clamp(1, max_threads);
        log::info!("Thread count set to {}", self.thread_count);
    }
}

/// Owns the reference-path VM used to re-check candidate shares.
///
/// This exists as a type purely so its state machine is testable. It previously
/// lived as three loose locals inside `worker_loop`, which needs a live pool
/// connection and a 2 GiB dataset, so the two things most likely to go wrong —
/// the lazy build and the reset on seed rotation — could not be exercised at
/// all. A stale verifier surviving a rotation would withhold **every** share
/// from that point on, which is the worst failure this feature can have: it
/// looks exactly like the JIT fault it is supposed to detect.
pub(crate) struct ShareVerifier {
    /// Built on the first share, not on construction: most workers never find
    /// one for a given seed, and building costs a VM plus a 2 MiB scratchpad.
    vm: Option<RandomXVm>,
    /// The dataset the current seed resolved to. `None` before the first job.
    dataset: Option<Arc<RandomXDataset>>,
    key: Vec<u8>,
    enabled: bool,
}

impl ShareVerifier {
    pub(crate) fn new(enabled: bool) -> Self {
        Self { vm: None, dataset: None, key: Vec::new(), enabled }
    }

    /// Point the verifier at a new seed and its dataset.
    ///
    /// **Drops any cached VM.** In full mode the *dataset* is what determines
    /// the hash — the key reaches `RandomXVm` only through `cache_memory` and
    /// `ss_programs`, and the sole read of either during hashing is the
    /// light-mode arm of `execute_vm_inner`'s `match dataset`. So a VM held
    /// across a rotation would verify against the previous seed's data and
    /// disagree with every share the miner found.
    ///
    /// That holds only while the full/light split stays absolute. A future
    /// lazily-filled dataset with a compute-on-miss path would make the key
    /// load-bearing again and silently weaken the rotation test, which
    /// deliberately leans on the dataset being the only staleness vector
    /// (review round 10).
    pub(crate) fn rekey(&mut self, key: &[u8], dataset: Arc<RandomXDataset>) {
        self.vm = None;
        self.dataset = Some(dataset);
        self.key.clear();
        self.key.extend_from_slice(key);
    }

    /// Let go of the current dataset — both the `Arc` and the cached VM that
    /// holds another — ahead of a seed rotation, so the previous seed's 2 GiB
    /// can be freed before the next one is built (issue #69).
    ///
    /// Leaves `enabled` alone: until `rekey` runs, `reference` returns `None`
    /// and `classify_share` fails *open and loudly* rather than silently
    /// skipping verification. No share can be found in that window anyway,
    /// since the worker has no mining VM until `rekey`'s caller builds one.
    pub(crate) fn release(&mut self) {
        self.vm = None;
        self.dataset = None;
    }

    /// The reference hash for `blob`, or `None` if verification does not apply
    /// — disabled, or no dataset seen yet.
    ///
    /// `calculate_hash` refills the scratchpad from the blob, so this neither
    /// disturbs nor is disturbed by the mining VM's pipeline state.
    pub(crate) fn reference(&mut self, blob: &[u8]) -> Option<[u8; 32]> {
        if !self.enabled {
            return None;
        }
        let ds = self.dataset.clone()?;
        let key = &self.key;
        let vm = self.vm.get_or_insert_with(|| {
            let mut v = RandomXVm::new_full(key, ds);
            v.set_native_loop(false);
            v
        });
        Some(vm.calculate_hash(blob))
    }

    /// Arm or disarm the verifier from the mining VM's *actual* state.
    ///
    /// Called once the worker's VM exists, because that is the first moment all
    /// four native-loop preconditions are knowable. Verification is only
    /// meaningful when the mining path differs from the reference path, so a VM
    /// that fell back to the interpreter — a failed `mmap(MAP_JIT)`, a non-v1
    /// program, light mode, or a non-aarch64 build — disarms it rather than
    /// letting it compare the interpreter against itself and report a clean
    /// counter forever (issues #4 and #3).
    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Whether verification is switched on for this worker.
    ///
    /// Deliberately **not** `enabled && dataset.is_some()`. Using the stricter
    /// form as `classify_share`'s first argument made
    /// `SubmitVerifierUnavailable` unreachable — `is_armed` would have implied
    /// `reference()` is `Some` — which silently retired the fail-open branch
    /// instead of enforcing it (review round 9, R9-F1). No share was at risk,
    /// since both verdicts submit, but a defence that cannot be reached is not
    /// a defence.
    ///
    /// To be precise about what this buys: the arm is still not reachable from
    /// `worker_loop` as the code stands, because a share cannot exist before
    /// `rekey` has run. Restoring the distinction makes it reachable *in
    /// principle*, so a future edit that separates those two facts fails open
    /// rather than silently submitting unverified (R11-F2).
    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Whether a mismatch could actually be detected right now: switched on
    /// *and* holding a dataset. Test-only — deliberately not what
    /// `worker_loop` passes to `classify_share`; see `is_enabled`.
    #[cfg(test)]
    pub(crate) fn is_armed(&self) -> bool {
        self.enabled && self.dataset.is_some()
    }

    #[cfg(test)]
    pub(crate) fn has_cached_vm(&self) -> bool {
        self.vm.is_some()
    }

    /// Whether the cached VM is on the reference path. `None` if none is built.
    /// See `RandomXVm::uses_native_loop` for why this is asserted rather than
    /// assumed (R9-F7).
    #[cfg(test)]
    pub(crate) fn vm_is_on_reference_path(&self) -> Option<bool> {
        self.vm.as_ref().map(|v| !v.uses_native_loop())
    }

    #[cfg(test)]
    pub(crate) fn holds_dataset(&self, other: &Arc<RandomXDataset>) -> bool {
        self.dataset.as_ref().is_some_and(|d| Arc::ptr_eq(d, other))
    }
}

/// What to do with a candidate share once the reference path has had its say.
///
/// Split out of `worker_loop` because that function needs a live pool
/// connection and a 2 GiB dataset, which makes its branches untestable. This
/// carries the whole decision and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShareVerdict {
    /// Verification did not apply — either switched off, or the native loop is
    /// off and the mining path already *is* the reference path, so checking
    /// would compare it against itself.
    SubmitUnverified,
    /// The reference path agreed. Normal case.
    SubmitVerified,
    /// Verification applied but the verifier could not run. **Fails open**: a
    /// genuine share is worth more than the check, and withholding here would
    /// turn a bookkeeping slip into lost revenue.
    SubmitVerifierUnavailable,
    /// The two paths disagree. The JIT is miscomputing; do not submit.
    Withhold,
}

impl ShareVerdict {
    pub(crate) fn should_submit(self) -> bool {
        !matches!(self, ShareVerdict::Withhold)
    }
}

pub(crate) fn classify_share(
    verification_applies: bool,
    mined: &[u8; 32],
    reference: Option<&[u8; 32]>,
) -> ShareVerdict {
    if !verification_applies {
        return ShareVerdict::SubmitUnverified;
    }
    match reference {
        None => ShareVerdict::SubmitVerifierUnavailable,
        Some(r) if r == mined => ShareVerdict::SubmitVerified,
        Some(_) => ShareVerdict::Withhold,
    }
}

/// Whether `fetched` is a different job object from the one the worker's
/// cached blob was copied from (#53).
///
/// Identity, not content: `PoolConnection` installs every job as a fresh
/// `Arc::new(..)` (`login`, `handle_pool_message`) and never mutates or
/// re-wraps one, so a new `Arc` is exactly "the pool sent a job". Comparing
/// `job_id` alone missed a pool reusing an id, either across connections
/// (the fresh `Job` then carries the new `generation`, so #41's stale check
/// cannot see the stale blob) or within one. A byte-identical re-send costs
/// one scratchpad prepare and nothing else; the nonce is not reset.
///
/// Takes `&Arc<Job>`, not a pointer value: the caller must keep the cached
/// `Arc` alive, or a freed job's address could be reused (ABA).
fn is_new_job(cached: Option<&Arc<Job>>, fetched: &Arc<Job>) -> bool {
    !cached.is_some_and(|c| Arc::ptr_eq(c, fetched))
}

/// Whether the pool's current job (`current`, from `get_work`) is on
/// `seed_hash`: the `is_current` test `get_or_generate_dataset` applies before
/// it evicts the cached dataset (issue #90).
///
/// No current job counts as **not** current. The pool clears its job on a
/// reconnect, a wallet switch or a job for another algorithm; building a 2 GiB
/// dataset then would be for a seed nobody has asked for yet, and the worker
/// loop idles on `get_work() == None` anyway.
fn job_is_on_seed(current: Option<&Job>, seed_hash: &[u8]) -> bool {
    current.is_some_and(|job| job.seed_hash == seed_hash)
}

/// Whether the worker must (re)build its VM before hashing this job.
///
/// `vm_is_none` is load-bearing (issue #90): a refused stale rotation leaves
/// no VM while `current_key` still names the old seed, so if the pool flips
/// back to that seed the seeds compare equal and only this clause rebuilds.
fn needs_rotation(job_seed: &[u8], current_key: &[u8], vm_is_none: bool) -> bool {
    job_seed != current_key || vm_is_none
}

#[allow(clippy::too_many_arguments)]
fn worker_loop(
    thread_id: u32,
    thread_count: u32,
    mining_active: Arc<AtomicBool>,
    pool: Arc<PoolConnection>,
    total_hashes: Arc<AtomicU64>,
    hashrate_bits: Arc<AtomicU64>,
    dataset_cache: SharedDatasetCache,
    stats: Arc<MiningStats>,
    native_loop: bool,
    verify_shares: bool,
    building_dataset: Arc<AtomicBool>,
    build: impl Fn(&[u8]) -> RandomXDataset,
) {
    log::info!("Worker {} started", thread_id);

    let mut vm: Option<RandomXVm> = None;
    let mut current_key: Vec<u8> = Vec::new();
    let mut current_job: Option<Arc<Job>> = None;
    let mut job_blob_current: Vec<u8> = Vec::new();
    let mut job_blob_next: Vec<u8> = Vec::new();
    let mut warned_short_blob_for_job = false;
    let mut nonce: u64 = thread_id as u64;
    let mut local_hashes: u64 = 0;
    let start_time = Instant::now();
    let mut last_hashrate_update = Instant::now();
    let mut pipeline_ready = false;
    // Reference-path verifier. Built lazily on the first share, and re-pointed
    // whenever the seed rotates — see `ShareVerifier`.
    //
    // Starts DISARMED regardless of the switches: whether verification can
    // detect anything depends on the mining VM's real state, which does not
    // exist yet. It is armed from `native_loop_effective()` below, before any
    // share can be found. Composing it here from `verify_shares && native_loop`
    // was how it came to be armed on x86_64 against a mining path that was
    // already the reference path (issue #3), and how a failed JIT allocation
    // left it comparing the interpreter against itself (issue #4).
    let mut verifier = ShareVerifier::new(false);
    // The effective-state line is per worker and printed once, not per rotation.
    let mut reported_effective_state = false;

    while mining_active.load(Ordering::Relaxed) {
        let job = match pool.get_work() {
            Some(job) => job,
            None => {
                thread::sleep(std::time::Duration::from_millis(100));
                continue;
            }
        };

        if is_new_job(current_job.as_ref(), &job) {
            current_job = Some(Arc::clone(&job));
            pipeline_ready = false;
            warned_short_blob_for_job = false;

            job_blob_current.clear();
            job_blob_current.extend_from_slice(&job.blob);
            job_blob_next.clear();
            job_blob_next.extend_from_slice(&job.blob);
        }

        // Reinitialize VM if the seed hash changed
        if needs_rotation(&job.seed_hash, &current_key, vm.is_none()) {
            // `None`: the pool moved off this job's seed while we waited for
            // the cache (issue #90). `vm` is now `None` and `current_key` is
            // left alone, so the next iteration re-reads the job and rotates
            // again; nothing below runs without a VM for this job's seed.
            let Some(native_effective) = rotate_to_seed(
                &mut vm,
                &mut verifier,
                &dataset_cache,
                &job.seed_hash,
                thread_id,
                native_loop,
                verify_shares,
                PREVIOUS_DATASET_RELEASE_TIMEOUT,
                |seed| job_is_on_seed(pool.get_work().as_deref(), seed),
                |seed| {
                    pool.note_interruption();
                    build_flagged(&building_dataset, seed, &build)
                },
            ) else {
                continue;
            };
            if !reported_effective_state {
                reported_effective_state = true;
                let on_off = |b: bool| if b { "on" } else { "off" };
                log::info!(
                    "Worker {}: native-loop JIT {} | share verification {}",
                    thread_id,
                    on_off(native_effective),
                    on_off(verify_shares && native_effective),
                );
                if native_loop && !native_effective {
                    // The loud path. The startup line announced the native loop
                    // and this worker is not running it, which also means its
                    // share verification measures nothing (issue #4, R13-F2).
                    // Deliberately says nothing that depends on the target.
                    // Re-deriving "does this build even have a native loop?"
                    // here would put a `cfg!` term back into the reporting of
                    // an enablement decision, which is precisely issue #3. So
                    // the text lists every cause instead of predicting one.
                    log::warn!(
                        "Worker {}: native-loop JIT was requested but is NOT active — \
                         running the per-iteration body JIT / interpreter. Share \
                         verification is off for it, because the mining path and the \
                         reference path are now the same and a zero failure count would \
                         mean nothing. Possible causes: this build targets an \
                         architecture with no native loop (nothing is lost there — it \
                         has none to run), the program is not rx/0, the VM is in light \
                         mode, or `mmap(MAP_JIT)` failed (logged as a 'JIT allocation \
                         failed' error above). Wherever the native loop does exist, \
                         running without it costs this worker a large fraction of its \
                         hashrate.",
                        thread_id
                    );
                }
            }

            current_key = job.seed_hash.clone();
            pipeline_ready = false;
        }

        let rx_vm = vm.as_mut().unwrap();

        if job_blob_current.len() < MIN_BLOB_LEN || job_blob_next.len() < MIN_BLOB_LEN {
            if !warned_short_blob_for_job {
                log::warn!(
                    "Skipping malformed job {}: blob too short ({} bytes, expected >= {})",
                    job.job_id,
                    job.blob.len(),
                    MIN_BLOB_LEN
                );
                warned_short_blob_for_job = true;
            }
            thread::sleep(std::time::Duration::from_millis(100));
            continue;
        }

        // Overlap final hashing of the current nonce with scratchpad fill for the next one.
        let next_nonce = nonce + thread_count as u64;
        write_nonce_le(&mut job_blob_current, nonce as u32, job.nicehash);
        write_nonce_le(&mut job_blob_next, next_nonce as u32, job.nicehash);

        let hash = if pipeline_ready {
            rx_vm.calculate_hash_pipelined(&job_blob_next)
        } else {
            rx_vm.prepare_scratchpad(&job_blob_current);
            pipeline_ready = true;
            rx_vm.calculate_hash_pipelined(&job_blob_next)
        };
        local_hashes += 1;
        nonce += thread_count as u64;

        // Track best hash and difficulty for progress reporting
        let hash_val = u32::from_le_bytes([hash[28], hash[29], hash[30], hash[31]]);
        let _ = stats.best_hash_val.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            if hash_val < current { Some(hash_val) } else { None }
        });
        let difficulty = target_to_difficulty(&job.target);
        if difficulty > 0 {
            stats.current_difficulty.store(difficulty, Ordering::Relaxed);
        }

        // Compare hash to target (little-endian comparison)
        if meets_target(&hash, &job.target) {
            let found_at = Instant::now();
            let nonce_hex = hex_encode(&job_blob_current[39..43]);
            let result_hex = hex_encode(&hash);

            // Record share timing
            stats.shares_found.fetch_add(1, Ordering::Relaxed);
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            stats.last_share_time_ms.store(now_ms, Ordering::Relaxed);

            log::info!(
                "Worker {} SHARE FOUND! job_id={}, nonce={}, hash_val={}, difficulty={}, hash={}",
                thread_id,
                job.job_id,
                nonce_hex,
                hash_val,
                difficulty,
                result_hex
            );

            // Re-check the share on the reference path before submitting.
            //
            // A JIT defect here does not crash and does not corrupt memory — it
            // produces a wrong-but-plausible hash, so the miner keeps reporting a
            // healthy hashrate while the pool bins everything it sends. Shares are
            // rare (one per ~2-20 s for the whole rig), so recomputing exactly the
            // ones we are about to submit costs on the order of 0.005% of mining
            // time and turns that silent failure into a loud one.
            //
            // Skipped when the native loop is off: the mining path is then already
            // the reference path, so this would compare it against itself.
            //
            // LIMIT, so nobody mistakes this for a general correctness net: the
            // two paths are not independent. Both run `emit_body`, so a defect
            // in the shared instruction emitter produces the same wrong hash on
            // both sides and passes. What this catches is defects in the
            // native-loop scaffolding specifically — the prologue, the
            // per-iteration pre/post, the loop control and the register
            // residency — which is where all the new code in MR !1 lives.
            // (MR !1 review round 7, R7-F6.)
            // The decision itself lives in `classify_share` so every branch is
            // reachable from a test; only the expensive recomputation is here.
            let verify_start = Instant::now();
            let reference = verifier.reference(&job_blob_current);
            let verify_elapsed = verify_start.elapsed();
            // `is_enabled`, not `is_armed`: the distinction keeps the
            // "verification wanted but unavailable" case *logically* reachable
            // so it fails open loudly instead of being folded into "not
            // verified".
            //
            // It is not reachable in this binary today, and the comment says so
            // rather than implying coverage: `vm` is assigned only inside the
            // block that calls `rekey`, so by the time a share exists the
            // verifier always holds a dataset. This is a guard for future
            // edits, pinned by `an_enabled_but_unfed_verifier_fails_open`
            // (review round 11, R11-F2).
            let verdict = classify_share(verifier.is_enabled(), &hash, reference.as_ref());
            match verdict {
                ShareVerdict::Withhold => {
                    stats.verify_failures.fetch_add(1, Ordering::Relaxed);
                    log::error!(
                        "Worker {} WITHHELD a share: the native-loop JIT and the \
                         reference path disagree. native={} reference={} job_id={} \
                         nonce={}. This is a JIT correctness failure — restart with \
                         --native-loop off (or NATIVE_LOOP=off in mining.conf) and \
                         report it.",
                        thread_id,
                        result_hex,
                        reference.as_ref().map(|r| hex_encode(r)).unwrap_or_default(),
                        job.job_id,
                        nonce_hex,
                    );
                }
                ShareVerdict::SubmitVerifierUnavailable => {
                    log::warn!(
                        "Worker {} submitting a share unverified: no dataset recorded \
                         for the verifier. This should not happen.",
                        thread_id
                    );
                }
                ShareVerdict::SubmitVerified | ShareVerdict::SubmitUnverified => {}
            }
            let verified = verdict.should_submit();

            if verified {
                let submit_start = Instant::now();
                let submit_result = pool.submit_share(&job.job_id, &nonce_hex, &result_hex, job.generation);
                let submit_call_elapsed = submit_start.elapsed();
                if let Err(e) = submit_result {
                    // A stale-generation refusal (#41) is an expected local-lifecycle
                    // event, already logged by `submit_share` itself — error-level here
                    // would misrepresent it as a surprise. Every other failure (no
                    // stream, a write error) still warrants it.
                    if e.starts_with("Stale job") {
                        log::warn!("Share not submitted (stale generation): {}", e);
                    } else {
                        log::error!("Failed to submit share: {}", e);
                    }
                }
                log::info!(
                    "Worker {} share timing: job_id={} nonce={} verdict={:?} \
                     verify_ms={:.3} submit_call_ms={:.3} found_to_submit_ms={:.3}",
                    thread_id,
                    job.job_id,
                    nonce_hex,
                    verdict,
                    verify_elapsed.as_secs_f64() * 1000.0,
                    submit_call_elapsed.as_secs_f64() * 1000.0,
                    found_at.elapsed().as_secs_f64() * 1000.0,
                );
            }
        }

        // All threads flush their local hashes periodically
        if last_hashrate_update.elapsed().as_secs() >= 5 {
            total_hashes.fetch_add(local_hashes, Ordering::Relaxed);
            local_hashes = 0;
            last_hashrate_update = Instant::now();

            // Thread 0 computes and stores the hashrate
            if thread_id == 0 {
                let global_hashes = total_hashes.load(Ordering::Relaxed);
                let elapsed = start_time.elapsed().as_secs_f64();
                if elapsed > 0.0 {
                    let rate = global_hashes as f64 / elapsed;
                    hashrate_bits.store(rate.to_bits(), Ordering::Relaxed);
                }
            }
        }
    }

    // Flush remaining local hashes
    total_hashes.fetch_add(local_hashes, Ordering::Relaxed);

    log::info!("Worker {} stopped", thread_id);
}

/// Point this worker's mining VM and share verifier at `seed_hash`, fetching
/// (or building) the shared dataset for it. Returns whether the native loop is
/// effective on the resulting VM.
///
/// Returns `None` when `seed_hash` is no longer the pool's current seed and is
/// not cached (issue #90; see `get_or_generate_dataset`). The worker then has
/// **no** mining VM (`*vm` is `None`) and a released verifier: it must not
/// hash, and should re-read its job.
///
/// Lifted out of `worker_loop` so the ordering against the shared cache is
/// testable with N real VMs and verifiers and a cheap `build`.
///
/// **Releases before it waits (issue #69).** The mining VM and the verifier
/// (its dataset `Arc` and its cached VM) are dropped *before* the cache mutex
/// is taken. Otherwise each worker blocked on the mutex during a rebuild pins
/// the previous seed's 2 GiB, and the builder cannot free it.
///
/// That means the VM is rebuilt rather than `reinit`ed on every rotation, so:
/// `set_native_loop` is applied to every new VM, and each rotation makes a
/// fresh `mmap(MAP_JIT)`. A failure there is logged by `new_jit` and disarms
/// the verifier through `set_enabled` below — but `worker_loop`'s
/// effective-state warning is printed once per worker, so a JIT fallback on a
/// *later* rotation is reported only by `new_jit`'s own error.
///
/// An in-flight share verification cannot lose its reference path here: each
/// worker owns its verifier, and `worker_loop` finishes `verifier.reference`
/// for a share in the same iteration that found it, before its next
/// `get_work` can lead back to this function.
#[allow(clippy::too_many_arguments)]
fn rotate_to_seed(
    vm: &mut Option<RandomXVm>,
    verifier: &mut ShareVerifier,
    dataset_cache: &Mutex<Option<DatasetCache>>,
    seed_hash: &[u8],
    thread_id: u32,
    native_loop: bool,
    verify_shares: bool,
    release_timeout: Duration,
    is_current: impl FnOnce(&[u8]) -> bool,
    build: impl FnOnce(&[u8]) -> RandomXDataset,
) -> Option<bool> {
    *vm = None;
    verifier.release();

    let dataset = get_or_generate_dataset(
        dataset_cache,
        seed_hash,
        thread_id,
        release_timeout,
        is_current,
        build,
    )?;
    log::info!("Worker {} ready with full dataset", thread_id);
    let mut new_vm = RandomXVm::new_full(seed_hash, dataset.clone());
    new_vm.set_native_loop(native_loop);
    *vm = Some(new_vm);
    // Re-point the verifier at the new seed. This must happen on every
    // rotation: in full mode the dataset determines the hash, so a
    // verifier left on the old one would reject every share found.
    verifier.rekey(seed_hash, dataset);

    // Arm the verifier from what the VM actually does. Re-derived on every
    // rotation because the VM is new each time, and its JIT allocation can
    // fail independently of the previous one's.
    let native_effective = vm.as_ref().is_some_and(|v| v.native_loop_effective());
    verifier.set_enabled(verify_shares && native_effective);
    Some(native_effective)
}

/// The production dataset builder: the full RandomX dataset for `seed_hash`.
fn build_dataset(seed_hash: &[u8]) -> RandomXDataset {
    // Build cache + programs (needed for dataset generation)
    let vm = RandomXVm::new(seed_hash);
    let (cache_memory, ss_programs) = vm.cache_and_programs();

    let num_cpus = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    RandomXDataset::generate(cache_memory, ss_programs, num_cpus)
}

/// Get a cached dataset or generate one. The first thread to encounter a new
/// seed_hash generates the dataset (using all CPU cores); other threads block
/// until it's ready.
///
/// **The previous seed's dataset is freed before the next is built** (issue
/// #69): it is taken out of the slot and dropped on this thread once every
/// other holder has let go — see `free_previous_dataset`.
///
/// **Slot invariant:** the slot holds either `None` or a *complete* dataset for
/// the seed it names. It is emptied before `build` runs and written only after
/// `build` returns. So a panic inside `build` leaves `None`, and a poisoned
/// mutex is safe to recover: the next worker to lock it builds again rather
/// than every worker panicking on `PoisonError` in turn.
///
/// **A stale request evicts nothing (issue #90).** A worker reads its job, then
/// can wait here through a whole build (~46 s). If the pool's seed changed in
/// that window, the seed it asks for is no longer current. Evicting the cached
/// dataset to build it would throw away the current seed's dataset, and a
/// second copy of that would be built when the worker caught up. So, once the
/// lock is held and the request is not a cache hit, `is_current(seed_hash)` is
/// asked; if it says no, this returns `None` without touching the slot. A hit
/// is returned even when stale: it is the dataset for the seed asked for, and
/// costs nothing. `is_current` runs under the cache mutex, so it must not take
/// that mutex itself. In production it reads the pool's current job, and "no
/// current job" counts as stale. That check narrows the window but cannot close
/// it: the seed can still change during a build that was current when it began.
fn get_or_generate_dataset<T>(
    cache: &Mutex<Option<DatasetCache<T>>>,
    seed_hash: &[u8],
    thread_id: u32,
    release_timeout: Duration,
    is_current: impl FnOnce(&[u8]) -> bool,
    build: impl FnOnce(&[u8]) -> T,
) -> Option<Arc<T>> {
    let mut guard = cache.lock().unwrap_or_else(PoisonError::into_inner);

    // Already generated for this seed_hash?
    if let Some(ref cached) = *guard
        && cached.seed_hash == seed_hash
    {
        return Some(cached.dataset.clone());
    }

    if !is_current(seed_hash) {
        log::info!(
            "Worker {}: the seed this job needs is no longer the current job's \
             (it changed, or there is no job); not building it (issue #90).",
            thread_id,
        );
        return None;
    }

    if let Some(previous) = guard.take() {
        free_previous_dataset(previous.dataset, release_timeout, thread_id);
    }

    // We're the first thread — generate the dataset
    log::info!(
        "Worker {} generating full RandomX dataset (~2 GiB)...",
        thread_id,
    );
    let gen_start = Instant::now();

    let dataset = Arc::new(build(seed_hash));

    log::info!(
        "Dataset generated in {:.1}s",
        gen_start.elapsed().as_secs_f64(),
    );

    *guard = Some(DatasetCache {
        seed_hash: seed_hash.to_vec(),
        dataset: dataset.clone(),
    });

    Some(dataset)
}

/// Drop the previous seed's dataset on *this* thread, once no one else holds it.
///
/// `Arc::try_unwrap` rather than waiting for a `Weak`'s strong count to reach
/// zero: the count hits zero when another thread's decrement lands, which can
/// be before that thread has finished freeing the 2 GiB. Unwrapping here makes
/// the free happen-before the next allocation.
///
/// Gives up after `timeout` and lets the last holder free it instead; see
/// `PREVIOUS_DATASET_RELEASE_TIMEOUT` for why the wait is bounded.
fn free_previous_dataset<T>(mut previous: Arc<T>, timeout: Duration, thread_id: u32) {
    let deadline = Instant::now() + timeout;
    loop {
        match Arc::try_unwrap(previous) {
            Ok(inner) => {
                drop(inner);
                return;
            }
            Err(still_shared) => {
                if Instant::now() >= deadline {
                    log::warn!(
                        "Worker {}: {} other reference(s) to the previous seed's dataset \
                         were not released within {:?}; building the next one anyway, so \
                         both may be resident until they are (issue #69).",
                        thread_id,
                        Arc::strong_count(&still_shared) - 1,
                        timeout,
                    );
                    return;
                }
                previous = still_shared;
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

/// Compare a 32-byte hash against a target in little-endian order.
/// The hash meets the target if it is less than or equal to the expanded target.
/// Pools send either a 4-byte compact target (upper 32 bits of the threshold)
/// or a full 8-byte target (upper 64 bits).
fn meets_target(hash: &[u8; 32], target: &[u8]) -> bool {
    if target.len() >= 8 {
        let target_val = u64::from_le_bytes(target[0..8].try_into().unwrap());
        if target_val == 0 {
            return false;
        }
        let hash_val = u64::from_le_bytes(hash[24..32].try_into().unwrap());
        return hash_val <= target_val;
    }
    if target.len() >= 4 {
        let target_val = u32::from_le_bytes(target[0..4].try_into().unwrap());
        if target_val == 0 {
            return false;
        }
        let hash_val = u32::from_le_bytes(hash[28..32].try_into().unwrap());
        return hash_val <= target_val;
    }
    false
}

/// Write `nonce` into the blob's 4-byte nonce field, little-endian.
///
/// In nicehash mode (#66) the pool owns `blob[42]`: it is left as the job
/// supplied it and only the low 24 bits of `nonce` are written (xmrig's
/// `nonceMask` 0xFFFFFF). Because 2^24 divides 2^32 the caller's plain
/// `nonce += thread_count` counter wraps correctly inside that space once
/// masked; no caller-side change is needed.
#[inline(always)]
fn write_nonce_le(blob: &mut [u8], nonce: u32, nicehash: bool) {
    let nonce_bytes = nonce.to_le_bytes();
    blob[39] = nonce_bytes[0];
    blob[40] = nonce_bytes[1];
    blob[41] = nonce_bytes[2];
    if !nicehash {
        blob[42] = nonce_bytes[3];
    }
}

/// Number of performance ("P") cores, if the platform can report it.
/// On Apple Silicon macOS this reads `hw.perflevel0.logicalcpu`; other
/// platforms return `None` (callers fall back to total parallelism).
#[cfg(target_os = "macos")]
pub fn performance_core_count() -> Option<u32> {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_void};

    unsafe extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *mut c_void,
            newlen: usize,
        ) -> c_int;
    }

    let name = CString::new("hw.perflevel0.logicalcpu").ok()?;
    let mut value: i32 = 0;
    let mut len = std::mem::size_of::<i32>();
    let ret = unsafe {
        sysctlbyname(
            name.as_ptr(),
            &mut value as *mut i32 as *mut c_void,
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if ret == 0 && value > 0 {
        Some(value as u32)
    } else {
        None
    }
}

#[cfg(not(target_os = "macos"))]
pub fn performance_core_count() -> Option<u32> {
    None
}

/// Recommended default thread count: one fewer than the number of logical cores,
/// leaving a core free for the pool receiver thread (which otherwise starves under
/// full-core mining and causes stale-share rejects). Measured on M2 Max, this
/// matches all-core hashrate with ~0% rejects instead of ~15%.
pub fn recommended_thread_count() -> u32 {
    let total = thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4);
    total.saturating_sub(1).max(1)
}

#[cfg(test)]
mod verify_tests {
    use super::*;

    const A: [u8; 32] = [0xAA; 32];
    const B: [u8; 32] = [0xBB; 32];

    /// Every branch of `classify_share`. The mismatch branch in particular has
    /// no way to occur in production without a JIT defect, so it would
    /// otherwise ship having never executed — which is exactly how the last
    /// several defects in this feature got in.
    #[test]
    fn classify_share_covers_every_branch() {
        // Verification off (or native loop off): submit, do not consult the
        // reference even if one is somehow present.
        assert_eq!(classify_share(false, &A, None), ShareVerdict::SubmitUnverified);
        assert_eq!(classify_share(false, &A, Some(&B)), ShareVerdict::SubmitUnverified);

        // Applies, verifier unavailable: fail OPEN. A genuine share is worth
        // more than the check.
        assert_eq!(classify_share(true, &A, None), ShareVerdict::SubmitVerifierUnavailable);

        // Applies, paths agree: the normal path.
        assert_eq!(classify_share(true, &A, Some(&A)), ShareVerdict::SubmitVerified);

        // Applies, paths disagree: withhold. This is the branch that has never
        // run in the field.
        assert_eq!(classify_share(true, &A, Some(&B)), ShareVerdict::Withhold);
    }

    /// Only `Withhold` blocks submission. Asserted separately from the
    /// classification so a future variant cannot be added and silently default
    /// to blocking shares — the failure mode that costs money.
    #[test]
    fn only_a_mismatch_blocks_submission() {
        assert!(ShareVerdict::SubmitUnverified.should_submit());
        assert!(ShareVerdict::SubmitVerified.should_submit());
        assert!(ShareVerdict::SubmitVerifierUnavailable.should_submit());
        assert!(!ShareVerdict::Withhold.should_submit());
    }

    /// A single differing byte, anywhere, must withhold — the realistic shape
    /// of a JIT fault is one wrong limb, not a wholly different hash.
    #[test]
    fn a_single_differing_byte_is_enough_to_withhold() {
        for i in 0..32 {
            let mut near = A;
            near[i] ^= 0x01;
            assert_eq!(
                classify_share(true, &A, Some(&near)),
                ShareVerdict::Withhold,
                "byte {i} differing was not caught"
            );
        }
    }

    /// The fail-open arm, composed the way `worker_loop` composes it.
    ///
    /// Round 9 restored the *independence* of `classify_share`'s two arguments
    /// by passing `is_enabled()` rather than `is_armed()`. Round 10 pointed out
    /// that this makes the arm reachable as a matter of logic but still not in
    /// the current binary, because `vm.is_some()` implies `rekey` has run — so
    /// the defence is real only for future edits. This pins the composition
    /// itself, with no dataset and in microseconds, so the arm cannot quietly
    /// become unsatisfiable again (R10-F1).
    #[test]
    fn an_enabled_but_unfed_verifier_fails_open() {
        let mut v = ShareVerifier::new(true);
        assert!(v.is_enabled(), "enabled verifier reported itself disabled");
        assert!(!v.is_armed(), "armed with no dataset");

        let reference = v.reference(&[0u8; 76]);
        assert_eq!(reference, None, "produced a reference with no dataset");

        assert_eq!(
            classify_share(v.is_enabled(), &A, reference.as_ref()),
            ShareVerdict::SubmitVerifierUnavailable,
            "verification was wanted but unavailable; this must fail OPEN and \
             be reported, not be folded into the unverified case"
        );
        assert!(
            classify_share(v.is_enabled(), &A, reference.as_ref()).should_submit(),
            "a genuine share was withheld because the verifier was unavailable"
        );
    }

    /// Arming is a decision taken from the mining VM, not from the switches.
    ///
    /// `worker_loop` now constructs the verifier disarmed and calls
    /// `set_enabled(verify_shares && vm.native_loop_effective())` once the VM
    /// exists. This pins both ends of that: a disarmed verifier must fold into
    /// the unverified verdict rather than the unavailable one (it is not that
    /// the check failed — no check was wanted), and arming must restore the
    /// fail-open arm (issues #4 and #3).
    #[test]
    fn arming_follows_the_vm_not_the_switches() {
        let mut v = ShareVerifier::new(false);
        assert!(!v.is_enabled(), "a verifier built disarmed reported itself armed");
        assert_eq!(
            classify_share(v.is_enabled(), &A, None),
            ShareVerdict::SubmitUnverified,
            "a disarmed verifier must not claim verification was attempted"
        );

        v.set_enabled(true);
        assert!(v.is_enabled());
        assert_eq!(
            classify_share(v.is_enabled(), &A, None),
            ShareVerdict::SubmitVerifierUnavailable,
            "arming must make the fail-open arm reachable again"
        );

        v.set_enabled(false);
        assert!(!v.is_enabled(), "disarming did not take effect");
    }

    /// A fresh `Miner` has no stats yet; the counter must read 0 rather than
    /// panicking on the `None` branch.
    #[test]
    fn verify_failure_counter_is_zero_before_start() {
        let m = Miner::new(std::sync::Arc::new(AtomicBool::new(false)));
        assert_eq!(m.get_verify_failures(), 0);
    }

    /// Both switches default on, and the setters take effect.
    #[test]
    fn switch_defaults_and_setters() {
        let mut m = Miner::new(std::sync::Arc::new(AtomicBool::new(false)));
        assert!(m.native_loop);
        assert!(m.verify_shares);
        m.set_native_loop(false);
        m.set_verify_shares(false);
        assert!(!m.native_loop);
        assert!(!m.verify_shares);
    }
}

#[cfg(test)]
mod job_change_tests {
    use super::*;

    /// A fixed small job, distinguishable by `job_id` and `generation` only
    /// -- content (blob/target/seed_hash) is irrelevant to `is_new_job`,
    /// which never reads them.
    fn job(id: &str, generation: u64) -> Arc<Job> {
        Arc::new(Job {
            blob: vec![0u8; 76],
            target: vec![0u8; 4],
            job_id: id.to_string(),
            seed_hash: vec![0u8; 32],
            generation,
            nicehash: false,
        })
    }

    /// The normal mid-job case: the same `Arc` the worker already cached its
    /// blob from must not be treated as a new job.
    #[test]
    fn the_same_job_object_is_not_a_new_job() {
        let a = job("1", 1);
        assert!(!is_new_job(Some(&a), &a.clone()));
    }

    /// #53 itself: a pool reusing a job_id across connections. The fresh
    /// `Job` then carries a new generation, but comparing by job_id alone
    /// would miss it.
    #[test]
    fn a_reused_job_id_from_a_new_connection_is_a_new_job() {
        let a = job("1", 1);
        let b = job("1", 2);
        assert!(is_new_job(Some(&a), &b));
    }

    /// The pre-existing, already-correct case: a different job_id is always
    /// a new job, regardless of generation.
    #[test]
    fn a_different_job_id_is_a_new_job() {
        let a = job("1", 1);
        let b = job("2", 1);
        assert!(is_new_job(Some(&a), &b));

        let c = job("1", 1);
        let d = job("2", 2);
        assert!(is_new_job(Some(&c), &d));
    }

    /// The case that tells identity-based comparison apart from a
    /// job_id+generation-based one: byte-identical content reinstalled as a
    /// new `Arc` (same job_id, same generation) must still count as a new
    /// job. A generation-only alternative would miss this.
    #[test]
    fn an_identical_reinstall_is_a_new_job() {
        let a = job("1", 1);
        let b = Arc::new((*a).clone());
        assert!(is_new_job(Some(&a), &b));
    }

    /// No cached job (worker just started) must always count as new.
    #[test]
    fn no_cached_job_means_a_new_job() {
        let a = job("1", 1);
        assert!(is_new_job(None, &a));
    }
}

#[cfg(test)]
mod nicehash_nonce_tests {
    use super::*;

    fn blob_with_pool_byte(b42: u8) -> Vec<u8> {
        let mut blob = vec![0xAAu8; 76];
        blob[39..42].fill(0);
        blob[42] = b42;
        blob
    }

    /// Nicehash: byte 42 is the pool's, across many iterations of the worker's
    /// own counter pattern (start at thread_id, step thread_count) including
    /// across the 24-bit wrap, and the low 24 bits follow the counter modulo
    /// 2^24 (so the wrap is correct, not merely byte-preserving).
    #[test]
    fn nicehash_preserves_byte_42_across_the_24_bit_wrap() {
        let thread_count: u64 = 7;
        let mut nonce: u64 = 3;
        // Start just under the wrap so the loop crosses it several times.
        nonce += (1u64 << 24) - 50 * thread_count;
        let mut blob = blob_with_pool_byte(0x5C);
        let mut wrapped = false;
        let mut prev_low = u32::MAX;
        for _ in 0..200_000 {
            write_nonce_le(&mut blob, nonce as u32, true);
            assert_eq!(blob[42], 0x5C, "nicehash must never touch byte 42");
            let low = u32::from_le_bytes([blob[39], blob[40], blob[41], 0]);
            assert_eq!(u64::from(low), nonce & 0xFF_FFFF, "low 24 bits track the counter");
            if prev_low != u32::MAX && low < prev_low {
                wrapped = true;
            }
            prev_low = low;
            nonce += thread_count;
        }
        assert!(wrapped, "the loop must actually cross the 24-bit wrap");
    }

    /// Non-nicehash is unchanged: all four bytes are the u32 little-endian.
    #[test]
    fn non_nicehash_writes_all_four_bytes() {
        let mut blob = blob_with_pool_byte(0x5C);
        for nonce in [0u32, 1, 0x00FF_FFFF, 0x0100_0000, 0xDEAD_BEEF, u32::MAX] {
            write_nonce_le(&mut blob, nonce, false);
            assert_eq!(&blob[39..43], &nonce.to_le_bytes(), "nonce {nonce:#x}");
            assert_eq!(blob[38], 0xAA);
            assert_eq!(blob[43], 0xAA);
        }
        // Byte 42 genuinely varies (not stuck): 0x01000000 sets it.
        write_nonce_le(&mut blob, 0x0100_0000, false);
        assert_eq!(blob[42], 0x01);
    }
}

#[cfg(test)]
mod rotation_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Barrier, Weak};

    const WORKERS: usize = 4;
    const SEED_A: &[u8] = b"rotation seed A";
    const SEED_B: &[u8] = b"rotation seed B";
    /// Long enough that a correct run never reaches it; short enough that a
    /// break-test which does reach it finishes promptly instead of hanging.
    const TEST_TIMEOUT: Duration = Duration::from_secs(2);

    fn blob() -> Vec<u8> {
        let mut b = vec![0u8; 76];
        b[0] = 16;
        b
    }

    /// A stand-in for the 2 GiB build. `zeroed_for_test` is `alloc_zeroed` and
    /// never written, so it costs address space, not resident memory.
    fn cheap_build(_seed: &[u8]) -> RandomXDataset {
        RandomXDataset::zeroed_for_test()
    }

    /// `is_current` for the tests where the pool is on the requested seed.
    fn pool_on_requested_seed(_seed: &[u8]) -> bool {
        true
    }

    /// One worker's dataset-holding state, as `worker_loop` keeps it.
    struct WorkerState {
        vm: Option<RandomXVm>,
        verifier: ShareVerifier,
    }

    /// A worker that has mined on `SEED_A` and verified one share, so every
    /// holder `worker_loop` can have is populated: the mining VM, the
    /// verifier's dataset and the verifier's cached reference VM.
    fn worker_on_seed_a(cache: &Mutex<Option<DatasetCache>>, id: u32) -> WorkerState {
        let mut w = WorkerState { vm: None, verifier: ShareVerifier::new(false) };
        rotate_to_seed(
            &mut w.vm, &mut w.verifier, cache, SEED_A, id, true, true, TEST_TIMEOUT,
            pool_on_requested_seed, cheap_build,
        )
        .expect("the pool is on SEED_A");
        // Arm unconditionally: on x86_64 the native loop is never effective,
        // so `rotate_to_seed` leaves the verifier disarmed and its VM would
        // never be built — which would hide the third holder from this test.
        w.verifier.set_enabled(true);
        assert!(w.verifier.reference(&blob()).is_some());
        assert!(w.verifier.has_cached_vm(), "the verifier's VM was not built");
        w
    }

    /// The property issue #69 is about: when the seed rotates, the previous
    /// seed's dataset is **freed** before the next one is built, with every
    /// worker rotating at once. Each worker holds the old dataset three ways
    /// (mining VM, verifier, verifier's cached VM) and the cache slot a fourth.
    #[test]
    fn the_old_dataset_is_freed_before_the_new_one_is_built() {
        let cache: Mutex<Option<DatasetCache>> = Mutex::new(None);
        let workers: Vec<WorkerState> =
            (0..WORKERS as u32).map(|id| worker_on_seed_a(&cache, id)).collect();
        let old: Weak<RandomXDataset> =
            Arc::downgrade(&cache.lock().unwrap().as_ref().unwrap().dataset);
        assert_eq!(old.strong_count(), 1 + 3 * WORKERS, "test setup: holders of A");

        let builds = AtomicUsize::new(0);
        // usize::MAX = never observed.
        let old_alive_at_build = AtomicUsize::new(usize::MAX);
        let barrier = Barrier::new(WORKERS);

        let workers: Vec<WorkerState> = thread::scope(|s| {
            let handles: Vec<_> = workers
                .into_iter()
                .enumerate()
                .map(|(id, mut w)| {
                    let (cache, builds, seen, barrier, old) =
                        (&cache, &builds, &old_alive_at_build, &barrier, &old);
                    s.spawn(move || {
                        barrier.wait();
                        rotate_to_seed(
                            &mut w.vm, &mut w.verifier, cache, SEED_B, id as u32, true, true, TEST_TIMEOUT,
                            pool_on_requested_seed,
                            |seed| {
                                builds.fetch_add(1, Ordering::SeqCst);
                                seen.store(old.strong_count(), Ordering::SeqCst);
                                cheap_build(seed)
                            },
                        )
                        .expect("the pool is on SEED_B");
                        w
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });

        assert_eq!(builds.load(Ordering::SeqCst), 1, "the new dataset was built more than once");
        assert_eq!(
            old_alive_at_build.load(Ordering::SeqCst),
            0,
            "the previous seed's dataset still had this many strong references when \
             the next one was built — two 2 GiB datasets resident at once (issue #69)"
        );
        assert!(old.upgrade().is_none(), "the old dataset outlived the rotation");

        // Every worker is now on the new dataset: the slot, plus each worker's
        // mining VM and verifier. The verifier's cached VM is rebuilt lazily.
        let new = cache.lock().unwrap().as_ref().unwrap().dataset.clone();
        assert_eq!(Arc::strong_count(&new), 1 + 1 + 2 * WORKERS);
        for w in &workers {
            assert!(w.verifier.holds_dataset(&new), "a verifier is not on the new dataset");
            assert!(w.vm.is_some(), "a worker was left without a mining VM");
        }
    }

    /// Run `f` on its own thread, catching a panic, and hand back a receiver
    /// for its result — so a stuck worker fails the test on a `recv_timeout`
    /// instead of hanging the suite.
    fn spawn_caught<R: Send + 'static>(
        f: impl FnOnce() -> R + Send + 'static,
    ) -> std::sync::mpsc::Receiver<thread::Result<R>> {
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)));
        });
        rx
    }

    /// A panic inside the dataset build must not leave the other workers stuck
    /// or dead. The panicking worker poisons the mutex; the slot is empty
    /// (taken before `build`, written only after it), so the next worker must
    /// recover the lock and build the dataset itself.
    #[test]
    fn a_panic_during_generation_leaves_the_other_workers_able_to_rotate() {
        let cache: Arc<Mutex<Option<DatasetCache<Vec<u8>>>>> = Arc::new(Mutex::new(None));
        let builds = Arc::new(AtomicUsize::new(0));

        let handles: Vec<_> = (0..WORKERS as u32)
            .map(|id| {
                let (cache, builds) = (cache.clone(), builds.clone());
                // Serialised by the cache mutex, so exactly one build panics:
                // whichever thread gets there first.
                spawn_caught(move || {
                    get_or_generate_dataset(
                        &cache, SEED_B, id, TEST_TIMEOUT, pool_on_requested_seed,
                        |seed| {
                            if builds.fetch_add(1, Ordering::SeqCst) == 0 {
                                panic!("simulated failure inside dataset generation");
                            }
                            seed.to_vec()
                        },
                    )
                    .expect("the pool is on SEED_B")
                })
            })
            .collect();

        let results: Vec<_> = handles
            .into_iter()
            .map(|rx| rx.recv_timeout(Duration::from_secs(30)).expect("a worker is stuck"))
            .collect();
        let panicked = results.iter().filter(|r| r.is_err()).count();
        assert_eq!(panicked, 1, "expected only the generating worker to panic");
        for got in results.into_iter().flatten() {
            assert_eq!(got.as_slice(), SEED_B, "a worker got a dataset for the wrong seed");
        }
        assert_eq!(builds.load(Ordering::SeqCst), 2, "one failed build, then one good one");
    }

    /// The wait for the previous dataset to be released is bounded. A holder
    /// that never lets go — a worker still legitimately mining the old seed —
    /// delays the build by the timeout and no more; it must not stall every
    /// worker behind the cache mutex.
    #[test]
    fn a_holder_that_never_releases_delays_the_build_but_does_not_block_it() {
        let cache: Arc<Mutex<Option<DatasetCache<Vec<u8>>>>> = Arc::new(Mutex::new(None));
        let straggler = get_or_generate_dataset(
            &cache, SEED_A, 0, TEST_TIMEOUT, pool_on_requested_seed, |seed| seed.to_vec(),
        )
        .expect("the pool is on SEED_A");

        let timeout = Duration::from_millis(100);
        let c = cache.clone();
        let started = Instant::now();
        let got = spawn_caught(move || {
            get_or_generate_dataset(&c, SEED_B, 1, timeout, pool_on_requested_seed, |seed| {
                seed.to_vec()
            })
            .expect("the pool is on SEED_B")
        })
        .recv_timeout(Duration::from_secs(30))
        .expect("the build is stuck behind a holder that never releases")
        .expect("the build panicked");
        assert!(started.elapsed() >= timeout, "did not wait for the holder at all");
        assert_eq!(got.as_slice(), SEED_B);
        // The straggler still has its (old) dataset, and is now its only owner.
        assert_eq!(straggler.as_slice(), SEED_A);
        assert_eq!(Arc::strong_count(&straggler), 1);
    }

    /// A stand-in for the pool's current job: only its seed matters here.
    struct FakePool {
        seed: Mutex<Option<&'static [u8]>>,
    }

    impl FakePool {
        fn on(seed: Option<&'static [u8]>) -> Self {
            FakePool { seed: Mutex::new(seed) }
        }
        fn set(&self, seed: Option<&'static [u8]>) {
            *self.seed.lock().unwrap() = seed;
        }
        fn current(&self) -> Option<&'static [u8]> {
            *self.seed.lock().unwrap()
        }
        /// The production predicate, over this pool's job.
        fn is_current(&self, seed: &[u8]) -> bool {
            job_is_on_seed(self.current().map(job_with_seed).as_ref(), seed)
        }
    }

    /// The flip-back after a refused rotation: the seeds match again but there
    /// is no VM, and the worker must still rotate.
    #[test]
    fn a_worker_without_a_vm_rotates_even_on_its_current_seed() {
        assert!(needs_rotation(SEED_A, SEED_A, true));
        assert!(needs_rotation(SEED_B, SEED_A, false));
        assert!(!needs_rotation(SEED_A, SEED_A, false));
    }

    /// Issue #90, the reviewer's probe as a test. W0 and W1 have moved to B.
    /// W2 and W3 still hold a job for A, read before the pool moved. Run
    /// sequentially because the check runs under the cache lock: a worker that
    /// sat blocked on the mutex through B's build and one that arrives
    /// afterwards are indistinguishable once they hold it.
    ///
    /// Before the fix this built 4 times (A, B, A again, B again), and W2/W3
    /// ended on a second copy of B, two B datasets resident until the next
    /// seed (about 2.8 days).
    #[test]
    fn a_stale_request_neither_evicts_nor_builds() {
        let cache: Mutex<Option<DatasetCache<Vec<u8>>>> = Mutex::new(None);
        let pool = FakePool::on(Some(SEED_A));
        let builds = AtomicUsize::new(0);
        // Short: before the fix the stale A build waited this long for W0/W1.
        let timeout = Duration::from_millis(50);
        let get = |seed: &[u8], id: u32| {
            get_or_generate_dataset(&cache, seed, id, timeout, |s| pool.is_current(s), |s| {
                builds.fetch_add(1, Ordering::SeqCst);
                s.to_vec()
            })
        };

        drop(get(SEED_A, 0).expect("startup: the pool is on A"));
        pool.set(Some(SEED_B));
        let w0_b = get(SEED_B, 0).expect("W0 is on the current seed");
        let w1_b = get(SEED_B, 1).expect("W1 is on the current seed");

        let started = Instant::now();
        let w2_stale = get(SEED_A, 2);
        let w3_stale = get(SEED_A, 3);
        let stale_elapsed = started.elapsed();
        assert!(w2_stale.is_none(), "W2 was handed a dataset for a seed the pool left");
        assert!(w3_stale.is_none(), "W3 was handed a dataset for a seed the pool left");
        assert!(
            stale_elapsed < timeout,
            "a stale request waited {stale_elapsed:?} for the current dataset's holders"
        );

        let w2_b = get(SEED_B, 2).expect("W2 re-read its job");
        let w3_b = get(SEED_B, 3).expect("W3 re-read its job");
        assert_eq!(builds.load(Ordering::SeqCst), 2, "built A and B once each, nothing else");
        for (id, b) in [(1, &w1_b), (2, &w2_b), (3, &w3_b)] {
            assert!(Arc::ptr_eq(&w0_b, b), "W{id} is on a second copy of B");
        }
        assert_eq!(w0_b.as_slice(), SEED_B);
    }

    /// A worker drives its own rotations the way `worker_loop` does: rotate
    /// for the job's seed, then re-read the job; stop once on the current
    /// seed. Capped, so a livelock fails instead of hanging.
    fn rotate_like_worker_loop(
        w: &mut WorkerState,
        first_seed: &[u8],
        cache: &Mutex<Option<DatasetCache>>,
        pool: &FakePool,
        id: u32,
        build: &(dyn Fn(&[u8]) -> RandomXDataset + Sync),
        stale_returns: &AtomicUsize,
    ) {
        let mut seed = first_seed.to_vec();
        for _ in 0..10 {
            let rotated = rotate_to_seed(
                &mut w.vm, &mut w.verifier, cache, &seed, id, true, true, TEST_TIMEOUT,
                |s| pool.is_current(s), build,
            );
            if rotated.is_some() {
                assert!(w.vm.is_some(), "W{id}: rotated but has no VM");
            } else {
                stale_returns.fetch_add(1, Ordering::SeqCst);
                assert!(w.vm.is_none(), "W{id}: a stale rotation left a mining VM behind");
                assert!(!w.verifier.has_cached_vm(), "W{id}: stale rotation kept a verifier VM");
            }
            let current = pool.current().expect("the pool has a job");
            if rotated.is_some() && current == seed.as_slice() {
                return;
            }
            seed = current.to_vec();
        }
        panic!("W{id}: still rotating after 10 attempts");
    }

    /// Issue #90 with real VMs and verifiers, `WORKERS` threads at once. All
    /// mine A; the pool moves to B. W0 rotates for B. The others hold a stale
    /// job for A: they let go of A (as `rotate_to_seed` does first), and ask
    /// for A once W0 is inside B's build, so they queue on the cache mutex
    /// behind it. That is the #90 interleaving, made deterministic: A has left
    /// the slot, so a request for it can no longer be a cache hit. The result
    /// must be one B build, no A rebuild, and every worker on the same B.
    #[test]
    fn workers_holding_a_stale_job_end_on_the_one_current_dataset() {
        let cache: Mutex<Option<DatasetCache>> = Mutex::new(None);
        let pool = FakePool::on(Some(SEED_A));
        let workers: Vec<WorkerState> =
            (0..WORKERS as u32).map(|id| worker_on_seed_a(&cache, id)).collect();
        pool.set(Some(SEED_B));

        let builds_a = AtomicUsize::new(0);
        let builds_b = AtomicUsize::new(0);
        let stale_returns = AtomicUsize::new(0);
        let building_b = AtomicBool::new(false);
        let build = |seed: &[u8]| {
            if seed == SEED_A {
                builds_a.fetch_add(1, Ordering::SeqCst);
            } else {
                builds_b.fetch_add(1, Ordering::SeqCst);
                building_b.store(true, Ordering::SeqCst);
                // Give the stale workers time to reach the mutex.
                thread::sleep(Duration::from_millis(50));
            }
            cheap_build(seed)
        };
        let barrier = Barrier::new(WORKERS);

        let workers: Vec<WorkerState> = thread::scope(|s| {
            let handles: Vec<_> = workers
                .into_iter()
                .enumerate()
                .map(|(id, mut w)| {
                    let (cache, pool, build, barrier, stale_returns, building_b) =
                        (&cache, &pool, &build, &barrier, &stale_returns, &building_b);
                    s.spawn(move || {
                        let first = if id == 0 { SEED_B } else { SEED_A };
                        if id != 0 {
                            w.vm = None;
                            w.verifier.release();
                        }
                        barrier.wait();
                        if id != 0 {
                            let deadline = Instant::now() + Duration::from_secs(30);
                            while !building_b.load(Ordering::SeqCst) {
                                assert!(Instant::now() < deadline, "W0 never started B");
                                thread::sleep(Duration::from_millis(1));
                            }
                        }
                        rotate_like_worker_loop(
                            &mut w, first, cache, pool, id as u32, build, stale_returns,
                        );
                        w
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });

        assert_eq!(builds_a.load(Ordering::SeqCst), 0, "the stale seed was rebuilt");
        assert_eq!(builds_b.load(Ordering::SeqCst), 1, "the current seed was built more than once");
        assert_eq!(
            stale_returns.load(Ordering::SeqCst),
            WORKERS - 1,
            "each stale worker should be turned away exactly once"
        );
        let b = cache.lock().unwrap().as_ref().unwrap().dataset.clone();
        for (id, w) in workers.iter().enumerate() {
            assert!(w.verifier.holds_dataset(&b), "W{id} is not on the one B dataset");
        }
        assert_eq!(Arc::strong_count(&b), 1 + 1 + 2 * WORKERS, "a second B is referenced");
    }

    /// The check must not refuse a *legitimate* build. A seed the pool has
    /// flipped back to is current, so it evicts the newer one and builds; so
    /// is the first seed on an empty cache.
    #[test]
    fn a_current_seed_is_built_after_a_flip_back_and_at_startup() {
        let cache: Mutex<Option<DatasetCache<Vec<u8>>>> = Mutex::new(None);
        let pool = FakePool::on(Some(SEED_A));
        let builds = AtomicUsize::new(0);
        let get = |seed: &[u8]| {
            get_or_generate_dataset(&cache, seed, 0, TEST_TIMEOUT, |s| pool.is_current(s), |s| {
                builds.fetch_add(1, Ordering::SeqCst);
                s.to_vec()
            })
        };

        let a = get(SEED_A).expect("startup: empty cache, pool on A, must build");
        assert_eq!(a.as_slice(), SEED_A);
        drop(a);
        pool.set(Some(SEED_B));
        drop(get(SEED_B).expect("the pool moved to B"));
        pool.set(Some(SEED_A));
        let a = get(SEED_A).expect("the pool flipped back to A, which is current again");
        assert_eq!(a.as_slice(), SEED_A);
        assert_eq!(builds.load(Ordering::SeqCst), 3, "A, B, A");
        assert_eq!(cache.lock().unwrap().as_ref().unwrap().seed_hash, SEED_A);
    }

    /// A stale request that *is* the cached seed is a hit, not a refusal: the
    /// dataset matches the seed asked for, and nothing is evicted or built.
    #[test]
    fn a_stale_request_for_the_cached_seed_is_still_served() {
        let cache: Mutex<Option<DatasetCache<Vec<u8>>>> = Mutex::new(None);
        let pool = FakePool::on(Some(SEED_A));
        let a = get_or_generate_dataset(
            &cache, SEED_A, 0, TEST_TIMEOUT, |s| pool.is_current(s), |s| s.to_vec(),
        )
        .expect("the pool is on A");
        pool.set(Some(SEED_B));
        let again = get_or_generate_dataset(
            &cache, SEED_A, 1, TEST_TIMEOUT, |s| pool.is_current(s),
            |_| panic!("a cache hit must not build"),
        )
        .expect("a hit is served even when the pool has moved on");
        assert!(Arc::ptr_eq(&a, &again));
    }

    /// With no current job (a reconnect, a wallet switch, a job for another
    /// algorithm) nothing is current, so an uncached seed is not built.
    #[test]
    fn no_current_job_means_no_seed_is_current() {
        assert!(job_is_on_seed(Some(&job_with_seed(SEED_A)), SEED_A));
        assert!(!job_is_on_seed(Some(&job_with_seed(SEED_B)), SEED_A));
        assert!(!job_is_on_seed(None, SEED_A), "no job must not count as current");

        let cache: Mutex<Option<DatasetCache<Vec<u8>>>> = Mutex::new(None);
        let pool = FakePool::on(None);
        let got = get_or_generate_dataset(
            &cache, SEED_A, 0, TEST_TIMEOUT, |s| pool.is_current(s),
            |_| panic!("built a dataset while the pool had no job"),
        );
        assert!(got.is_none());
        assert!(cache.lock().unwrap().is_none());
    }

    fn job_with_seed(seed: &[u8]) -> Job {
        Job {
            blob: blob(),
            target: vec![0u8; 4],
            job_id: "j".into(),
            seed_hash: seed.to_vec(),
            generation: 0,
            nicehash: false,
        }
    }

    /// The verifier is armed from the *new* VM on every rotation, and the
    /// `--native-loop` switch reaches every new VM, not just the first. The VM
    /// is now rebuilt rather than `reinit`ed, so both of these used to be true
    /// by construction and now depend on `rotate_to_seed` doing them.
    #[test]
    fn rotation_arms_the_verifier_from_the_new_vm_and_keeps_the_switch() {
        let cache: Mutex<Option<DatasetCache>> = Mutex::new(None);
        for native_loop in [true, false] {
            for verify_shares in [true, false] {
                let mut vm = None;
                let mut verifier = ShareVerifier::new(false);
                for seed in [SEED_A, SEED_B] {
                    let effective = rotate_to_seed(
                        &mut vm, &mut verifier, &cache, seed, 0, native_loop, verify_shares,
                        TEST_TIMEOUT, pool_on_requested_seed, cheap_build,
                    )
                    .expect("the pool is on the requested seed");
                    let case = format!(
                        "native_loop={native_loop} verify={verify_shares} seed={}",
                        String::from_utf8_lossy(seed)
                    );
                    assert_eq!(
                        effective,
                        vm.as_ref().unwrap().native_loop_effective(),
                        "{case}: reported a different state than the VM's"
                    );
                    if !native_loop {
                        assert!(!effective, "{case}: --native-loop off did not reach the new VM");
                        // `native_loop_effective()` is false on every non-aarch64
                        // target anyway, so also check the switch itself.
                        assert!(
                            !vm.as_ref().unwrap().uses_native_loop(),
                            "{case}: the new VM still has the native-loop switch on"
                        );
                    }
                    assert_eq!(
                        verifier.is_enabled(),
                        verify_shares && effective,
                        "{case}: verifier armed wrongly"
                    );
                }
            }
        }
    }

    /// Measurement harness for issue #69, not a correctness test: two *real*
    /// datasets (~2 GiB each, ~45 s each at full CPU) and a seed change across
    /// `WORKERS` concurrent workers, each holding the first dataset three ways.
    ///
    /// It asserts only the ordering. The peak-RSS figure is read from outside,
    /// in a process that runs nothing else — `ru_maxrss` is a lifetime peak,
    /// and the suite's `LazyLock` datasets would otherwise be counted:
    ///
    /// ```text
    /// cargo test --release --lib -- --ignored --exact \
    ///     miner::rotation_tests::peak_rss_across_a_real_seed_change
    /// /usr/bin/time -l target/release/deps/minertim-<hash> --ignored --exact \
    ///     miner::rotation_tests::peak_rss_across_a_real_seed_change
    /// ```
    #[test]
    #[ignore]
    fn peak_rss_across_a_real_seed_change() {
        let cache: Mutex<Option<DatasetCache>> = Mutex::new(None);
        let blob = blob();
        let workers: Vec<WorkerState> = (0..WORKERS as u32)
            .map(|id| {
                let mut w = WorkerState { vm: None, verifier: ShareVerifier::new(false) };
                rotate_to_seed(
                    &mut w.vm, &mut w.verifier, &cache, SEED_A, id, true, true,
                    PREVIOUS_DATASET_RELEASE_TIMEOUT, pool_on_requested_seed, build_dataset,
                )
                .expect("the pool is on SEED_A");
                w.verifier.set_enabled(true);
                assert!(w.verifier.reference(&blob).is_some());
                w
            })
            .collect();
        let old: Weak<RandomXDataset> =
            Arc::downgrade(&cache.lock().unwrap().as_ref().unwrap().dataset);
        let old_alive_at_build = AtomicUsize::new(usize::MAX);
        let barrier = Barrier::new(WORKERS);

        thread::scope(|s| {
            for (id, mut w) in workers.into_iter().enumerate() {
                let (cache, seen, barrier, old) = (&cache, &old_alive_at_build, &barrier, &old);
                s.spawn(move || {
                    barrier.wait();
                    rotate_to_seed(
                        &mut w.vm, &mut w.verifier, cache, SEED_B, id as u32, true, true,
                        PREVIOUS_DATASET_RELEASE_TIMEOUT, pool_on_requested_seed,
                        |seed| {
                            seen.store(old.strong_count(), Ordering::SeqCst);
                            build_dataset(seed)
                        },
                    )
                    .expect("the pool is on SEED_B");
                });
            }
        });
        eprintln!(
            "old dataset strong refs when the new one was built: {}",
            old_alive_at_build.load(Ordering::SeqCst)
        );
        assert_eq!(old_alive_at_build.load(Ordering::SeqCst), 0);
    }
}

#[cfg(test)]
mod worker_identity_tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    /// `initialize` builds the connection and logs in, so it is where a
    /// configured pass and rig-id could be dropped on the way (#73).
    #[test]
    fn initialize_logs_in_with_the_configured_pass_and_rig_id() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().unwrap().to_string();
        let (tx, rx) = mpsc::channel::<String>();
        thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let mut line = String::new();
            BufReader::new(sock.try_clone().expect("clone"))
                .read_line(&mut line)
                .expect("a login request line");
            let _ = tx.send(line);
            let _ = sock.write_all(
                b"{\"id\":1,\"result\":{\"id\":\"sess\",\"status\":\"OK\"}}\n",
            );
            thread::sleep(Duration::from_secs(2));
        });

        let mut miner = Miner::new(Arc::new(AtomicBool::new(false)));
        miner.set_worker_identity(WorkerIdentity {
            pass: Some("s3cret-pass".into()),
            rig_id: Some("attic-rig".into()),
        });
        miner
            .initialize(&addr, "4user", 1, crate::donate::DEFAULT_DONATE_LEVEL, None)
            .expect("initialize against the local listener");

        let line = rx.recv_timeout(Duration::from_secs(5)).expect("login line");
        let request: serde_json::Value = serde_json::from_str(&line).expect("JSON");
        assert_eq!(request["params"]["pass"], "s3cret-pass");
        assert_eq!(request["params"]["rigid"], "attic-rig");
    }

    #[test]
    fn initialize_fails_over_to_a_backup_when_the_primary_is_down() {
        // Bound then dropped: nothing is listening there.
        let dead = TcpListener::bind("127.0.0.1:0")
            .expect("bind")
            .local_addr()
            .unwrap()
            .to_string();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let backup = listener.local_addr().unwrap().to_string();
        thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let mut line = String::new();
            BufReader::new(sock.try_clone().expect("clone"))
                .read_line(&mut line)
                .expect("a login request line");
            let _ = sock.write_all(
                b"{\"id\":1,\"result\":{\"id\":\"sess\",\"status\":\"OK\"}}\n",
            );
            thread::sleep(Duration::from_secs(2));
        });

        let mut miner = Miner::new(Arc::new(AtomicBool::new(false)));
        miner.set_backup_pools(vec![backup]);
        miner
            .initialize(&dead, "4user", 1, crate::donate::DEFAULT_DONATE_LEVEL, None)
            .expect("the backup accepts the login");
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::sync::mpsc;

    const LIMIT: Duration = Duration::from_secs(20);

    /// Every combination of inputs, against the precedence written as a list.
    #[test]
    fn the_state_follows_the_precedence_for_every_combination() {
        use MinerState::*;
        for bits in 0..64u8 {
            let bit = |n: u8| bits & (1 << n) != 0;
            let (stopped, building) = (bit(0), bit(1));
            let pool = PoolStatus {
                logged_in: bit(2),
                job_refused: bit(3),
                has_job: bit(4),
                job_too_short: bit(5),
            };
            let applicable = [
                (stopped, WorkersStopped),
                (!pool.logged_in, Reconnecting),
                (pool.job_refused, JobRefused),
                (building, BuildingDataset),
                (!pool.has_job, WaitingForJob),
                (pool.job_too_short, JobTooShort),
                (true, Mining),
            ];
            let expected = applicable.iter().find(|(applies, _)| *applies).unwrap().1;
            assert_eq!(
                MinerState::derive(stopped, pool, building),
                expected,
                "{pool:?} stopped={stopped} building={building}"
            );
        }
    }

    #[test]
    fn every_state_but_mining_is_named_on_the_line() {
        use MinerState::*;
        assert_eq!(Reconnecting.line_prefix(), "NOT MINING: reconnecting to the pool | ");
        assert_eq!(JobRefused.line_prefix(), "NOT MINING: pool job refused, not rx/0 | ");
        assert_eq!(BuildingDataset.line_prefix(), "NOT MINING: building the dataset | ");
        assert_eq!(WaitingForJob.line_prefix(), "NOT MINING: waiting for a job from the pool | ");
        assert_eq!(
            WorkersStopped.line_prefix(),
            "NOT MINING: all worker threads have stopped, restart | "
        );
        assert_eq!(
            JobTooShort.line_prefix(),
            "NOT MINING: malformed pool job, blob too short | "
        );
        assert_eq!(Mining.line_prefix(), "");
    }

    /// The flag is up during a build and down after it, whether it returns or
    /// panics, and a request that builds nothing never raises it.
    #[test]
    fn the_building_flag_covers_the_build_and_nothing_else() {
        let flag = AtomicBool::new(false);
        let cache: Mutex<Option<DatasetCache<Vec<u8>>>> = Mutex::new(None);
        let up = || flag.load(Ordering::SeqCst);
        let request = |current: bool, build: &dyn Fn(&[u8]) -> Vec<u8>| {
            get_or_generate_dataset(&cache, b"seed", 0, LIMIT, |_| current, |seed| {
                build_flagged(&flag, seed, build)
            })
        };

        assert!(request(false, &|_| panic!("a stale request must not build")).is_none());
        assert!(!up(), "raised by a refused request");

        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            request(true, &|_| {
                assert!(up(), "not raised during the build");
                panic!("simulated build failure")
            })
        }));
        let message = *panicked.expect_err("the build panics").downcast::<&str>().unwrap();
        assert_eq!(message, "simulated build failure");
        assert!(!up(), "still raised after a panic");

        let built = request(true, &|seed| {
            assert!(up(), "not raised during the next build");
            seed.to_vec()
        });
        assert_eq!(built.unwrap().as_slice(), b"seed");
        assert!(!up(), "still raised after a successful build");
    }

    /// Samples as `(age in seconds, hashes, paused)`.
    fn tracker(samples: &[(u64, u64, bool)]) -> HashrateTracker {
        let now = Instant::now();
        let mut tracker = HashrateTracker::new();
        for &(age, hashes, paused) in samples {
            let time = now - Duration::from_secs(age);
            tracker.samples.push_back(HashSample { time, hashes, interruptions: 0, paused });
        }
        tracker
    }

    #[test]
    fn a_window_is_marked_only_while_it_covers_time_not_mining() {
        let t = tracker(&[(200, 0, false), (100, 0, true), (30, 700, false), (5, 950, false)]);
        assert!(!t.paused_within(60), "the pause has left this window");
        assert!(t.paused_within(300));
        assert!(!tracker(&[(100, 0, false), (5, 950, false)]).paused_within(300));
    }

    #[test]
    fn rates_are_marked_per_window_and_explained_once() {
        let mut snap = HashrateSnapshot {
            state: MinerState::Mining,
            rate_1m: Some(1000.04),
            rate_5m: Some(400.0),
            rate_10m: None,
            paused_1m: false,
            paused_5m: false,
            paused_10m: false,
        };
        assert_eq!(snap.rates(), "H/s 1m:1000.0 5m:400.0 10m:-");
        snap.paused_10m = true;
        assert_eq!(snap.rates(), "H/s 1m:1000.0 5m:400.0 10m:-", "no rate, nothing to mark");
        snap.paused_5m = true;
        assert_eq!(
            snap.rates(),
            "H/s 1m:1000.0 5m:400.0* 10m:- (*includes time not mining)"
        );
        snap.paused_1m = true;
        assert!(snap.rates().starts_with("H/s 1m:1000.0* 5m:400.0* 10m:- (*"));
    }

    #[test]
    fn the_share_interval_is_marked_with_the_rate_it_comes_from() {
        let mut snap = HashrateSnapshot {
            state: MinerState::Mining,
            rate_1m: Some(100.0),
            rate_5m: Some(50.0),
            rate_10m: None,
            paused_1m: false,
            paused_5m: true,
            paused_10m: true,
        };
        assert_eq!(snap.share_interval(1000), Some((10.0, false)));
        assert_eq!(snap.share_interval(0), None);
        snap.paused_1m = true;
        assert_eq!(snap.share_interval(1000), Some((10.0, true)));
        snap.rate_1m = Some(0.0);
        assert_eq!(snap.share_interval(1000), None);
        (snap.rate_1m, snap.paused_1m) = (None, false);
        assert_eq!(snap.share_interval(1000), Some((20.0, true)));
        snap.rate_5m = None;
        assert_eq!(snap.share_interval(1000), None);
    }

    #[test]
    fn a_displayed_pool_address_carries_no_credentials() {
        assert_eq!(without_userinfo("pool.example:3333"), "pool.example:3333");
        assert_eq!(without_userinfo("stratum+tcp://h:1"), "stratum+tcp://h:1");
        assert_eq!(without_userinfo("user:s3cret@h:1"), "h:1");
        assert_eq!(without_userinfo("stratum+ssl://user:p@ss@h:1"), "h:1");
    }

    /// Accept one connection and answer its login, with `job` if given.
    fn accept_login(listener: &TcpListener, job: Option<&str>) -> TcpStream {
        let (mut sock, _) = listener.accept().expect("accept");
        let mut line = String::new();
        BufReader::new(sock.try_clone().unwrap()).read_line(&mut line).expect("login");
        let id = &serde_json::from_str::<serde_json::Value>(&line).expect("JSON")["id"];
        let job = job.map(|j| format!(r#","job":{j}"#)).unwrap_or_default();
        writeln!(sock, r#"{{"id":{id},"result":{{"id":"sess","status":"OK"{job}}}}}"#).unwrap();
        sock
    }

    fn job(id: &str, algo: &str) -> String {
        let (blob, seed) = ("00".repeat(76), "ab".repeat(32));
        format!(
            r#"{{"blob":"{blob}","job_id":"{id}","target":"01000000","seed_hash":"{seed}","algo":"{algo}"}}"#
        )
    }

    fn send_job(sock: &mut TcpStream, id: &str, algo: &str) {
        writeln!(sock, r#"{{"method":"job","params":{}}}"#, job(id, algo)).unwrap();
    }

    #[track_caller]
    fn wait_for(miner: &Miner, state: MinerState) {
        let deadline = Instant::now() + LIMIT;
        while miner.state() != state {
            assert!(Instant::now() < deadline, "still {:?}, expected {state:?}", miner.state());
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Every state, through the real login, receiver thread and worker loop.
    /// Only the dataset build is replaced.
    #[test]
    fn a_running_miner_reports_each_state() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = format!("stratum+tcp://{}", listener.local_addr().unwrap());
        // Donation off the clock: a 1% level starts with 99 minutes of user time.
        let mut miner = Miner::new(Arc::new(AtomicBool::new(true)));
        let server = thread::spawn(move || (accept_login(&listener, None), listener));
        miner.initialize(&addr, "4user", 1, 1, None).expect("initialize");
        let (mut sock, listener) = server.join().unwrap();

        let (finish_build, build_may_finish) = mpsc::channel::<()>();
        let build_may_finish = Arc::new(Mutex::new(build_may_finish));
        miner
            .start_with(move |_| {
                build_may_finish.lock().unwrap().recv_timeout(LIMIT).expect("build released");
                RandomXDataset::zeroed_for_test()
            })
            .expect("start");
        assert_eq!(miner.state(), MinerState::WaitingForJob);

        send_job(&mut sock, "j1", "rx/0");
        wait_for(&miner, MinerState::BuildingDataset);
        send_job(&mut sock, "j2", "rx/2");
        wait_for(&miner, MinerState::JobRefused);
        send_job(&mut sock, "j3", "rx/0");
        wait_for(&miner, MinerState::BuildingDataset);
        finish_build.send(()).unwrap();
        wait_for(&miner, MinerState::Mining);
        assert!(!miner.snapshot_hashrates().paused_1m);

        sock.shutdown(Shutdown::Both).unwrap();
        wait_for(&miner, MinerState::Reconnecting);
        let snap = miner.snapshot_hashrates();
        assert_eq!(snap.state, MinerState::Reconnecting);
        assert!(snap.paused_1m && snap.paused_5m && snap.paused_10m);

        let _sock = accept_login(&listener, Some(&job("j4", "rx/0")));
        wait_for(&miner, MinerState::Mining);
        assert!(miner.snapshot_hashrates().paused_1m, "the pause is still in the window");
        miner.stop();
    }

    /// A miner with one worker, running `build`, logged in to a fake pool that
    /// has sent no job.
    fn running_miner(
        build: impl Fn(&[u8]) -> RandomXDataset + Clone + Send + 'static,
    ) -> (Miner, TcpStream, TcpListener) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = format!("stratum+tcp://{}", listener.local_addr().unwrap());
        let mut miner = Miner::new(Arc::new(AtomicBool::new(true)));
        let server = thread::spawn(move || (accept_login(&listener, None), listener));
        miner.initialize(&addr, "4user", 1, 1, None).expect("initialize");
        let (sock, listener) = server.join().unwrap();
        miner.start_with(build).expect("start");
        (miner, sock, listener)
    }

    /// Pauses that begin and end between two samples, both of which find the
    /// miner mining: a refused job, a dataset build and a reconnect.
    #[test]
    fn a_pause_between_two_samples_is_still_marked() {
        let builds = Arc::new(AtomicU32::new(0));
        let counter = builds.clone();
        let (mut miner, mut sock, listener) = running_miner(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            RandomXDataset::zeroed_for_test()
        });
        let mining_on = |miner: &Miner, id: &str, built: u32| {
            let deadline = Instant::now() + LIMIT;
            let current = || miner.pool_connection.as_ref().unwrap().get_work();
            while current().is_none_or(|j| j.job_id != id)
                || builds.load(Ordering::SeqCst) != built
                || miner.state() != MinerState::Mining
            {
                assert!(Instant::now() < deadline, "not mining {id}: {:?}", miner.state());
                thread::sleep(Duration::from_millis(5));
            }
        };
        // Start the window afresh, with one unmarked sample taken while mining.
        let baseline = |miner: &mut Miner| {
            miner.hashrate_tracker = HashrateTracker::new();
            let snap = miner.snapshot_hashrates();
            assert_eq!((snap.state, snap.paused_1m), (MinerState::Mining, false));
        };
        let assert_marked = |miner: &mut Miner, marked: bool, cause: &str| {
            let snap = miner.snapshot_hashrates();
            assert_eq!((snap.state, snap.paused_1m), (MinerState::Mining, marked), "{cause}");
        };

        send_job(&mut sock, "j1", "rx/0");
        mining_on(&miner, "j1", 1);
        baseline(&mut miner);
        send_job(&mut sock, "j2", "rx/0");
        mining_on(&miner, "j2", 1);
        assert_marked(&mut miner, false, "an ordinary new job is no pause");

        send_job(&mut sock, "j3", "rx/2");
        send_job(&mut sock, "j4", "rx/0");
        mining_on(&miner, "j4", 1);
        assert_marked(&mut miner, true, "a refused job");

        baseline(&mut miner);
        let other_seed = job("j5", "rx/0").replace(&"ab".repeat(32), &"cd".repeat(32));
        writeln!(sock, r#"{{"method":"job","params":{other_seed}}}"#).unwrap();
        mining_on(&miner, "j5", 2);
        assert_marked(&mut miner, true, "a dataset build");

        baseline(&mut miner);
        sock.shutdown(Shutdown::Both).unwrap();
        let same_seed = other_seed.replace("j5", "j6");
        let _sock = accept_login(&listener, Some(&same_seed));
        mining_on(&miner, "j6", 2);
        assert_marked(&mut miner, true, "a reconnect");
        miner.stop();
    }

    #[test]
    fn a_job_the_workers_skip_is_not_reported_as_mining() {
        let (mut miner, mut sock, _listener) =
            running_miner(|_| RandomXDataset::zeroed_for_test());
        let short = job("j1", "rx/0").replace(&"00".repeat(76), &"00".repeat(MIN_BLOB_LEN - 1));
        writeln!(sock, r#"{{"method":"job","params":{short}}}"#).unwrap();
        wait_for(&miner, MinerState::JobTooShort);
        assert!(miner.snapshot_hashrates().paused_1m);
        send_job(&mut sock, "j2", "rx/0");
        wait_for(&miner, MinerState::Mining);
        miner.stop();
    }

    #[test]
    fn a_miner_whose_workers_have_all_died_is_not_reported_as_mining() {
        let (mut miner, mut sock, _listener) =
            running_miner(|_| panic!("simulated build failure"));
        assert_eq!(miner.state(), MinerState::WaitingForJob);
        send_job(&mut sock, "j1", "rx/0");
        wait_for(&miner, MinerState::WorkersStopped);
        assert!(miner.snapshot_hashrates().paused_1m);
        // Workers that ended because the miner was told to stop are no fault.
        miner.mining_active.store(false, Ordering::SeqCst);
        assert_ne!(miner.state(), MinerState::WorkersStopped);
        miner.stop();
    }

    #[test]
    fn the_active_pool_is_shown_only_with_backups_and_follows_failover() {
        let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        for with_backup in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            let live = listener.local_addr().unwrap().to_string();
            thread::spawn(move || {
                let _sock = accept_login(&listener, None);
                thread::sleep(Duration::from_secs(2));
            });
            let mut miner = Miner::new(Arc::new(AtomicBool::new(false)));
            let primary = if with_backup {
                miner.set_backup_pools(vec![live.clone()]);
                dead.to_string()
            } else {
                live.clone()
            };
            miner.initialize(&primary, "4user", 1, 1, None).expect("initialize");
            assert_eq!(miner.active_pool(), with_backup.then_some(live));
        }
    }

    #[test]
    fn the_active_pool_hides_userinfo() {
        let mut miner = Miner::new(Arc::new(AtomicBool::new(false)));
        let mut pool = PoolConnection::new(1);
        pool.set_pools(vec!["user:s3cret@h:1".into(), "b:2".into()]);
        miner.pool_connection = Some(Arc::new(pool));
        miner.set_backup_pools(vec!["b:2".into()]);
        assert_eq!(miner.active_pool().as_deref(), Some("h:1"));
    }
}
