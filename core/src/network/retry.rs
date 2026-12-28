use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Jitter strategy applied to exponential backoff delays to avoid thundering herds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JitterMode {
    /// No jitter (exact exponential cap) — useful for deterministic assertions.
    None,
    /// Uniform random in `[0, cap]` (AWS recommended Full Jitter).
    Full,
    /// Uniform random in `[cap / 2, cap]` (guaranteed minimum wait + spread).
    Equal,
}

/// Configurable exponential backoff retry policy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackoffPolicy {
    pub base_delay: Duration,
    pub max_delay: Duration,
    pub multiplier: f64,
    pub max_retries: usize,
    pub jitter: JitterMode,
}

impl BackoffPolicy {
    pub const fn new(
        base_delay: Duration,
        max_delay: Duration,
        max_retries: usize,
        jitter: JitterMode,
    ) -> Self {
        Self {
            base_delay,
            max_delay,
            multiplier: 2.0,
            max_retries,
            jitter,
        }
    }

    /// Computes the raw (unjittered) capped exponential delay for a 1-based failed attempt.
    /// Returns `None` once `failed_attempt > max_retries`.
    pub fn capped_delay(&self, failed_attempt: usize) -> Option<Duration> {
        if failed_attempt == 0 || failed_attempt > self.max_retries {
            return None;
        }
        let exp = (failed_attempt - 1).min(20) as i32;
        let factor = self.multiplier.max(1.0).powi(exp);
        let raw_ms = (self.base_delay.as_secs_f64() * 1000.0 * factor).min(u64::MAX as f64);
        let max_ms = self.max_delay.as_secs_f64() * 1000.0;
        let clamped_ms = raw_ms.min(max_ms).max(0.0).round() as u64;
        Some(Duration::from_millis(clamped_ms))
    }

    /// Computes jittered delay for a 1-based failed attempt using a caller-provided unit random
    /// scalar `random_unit` in `[0.0, 1.0]`.
    pub fn delay_for_attempt_with_random(
        &self,
        failed_attempt: usize,
        random_unit: f64,
    ) -> Option<Duration> {
        let cap = self.capped_delay(failed_attempt)?;
        if cap.is_zero() {
            return Some(Duration::ZERO);
        }
        let cap_ms = cap.as_millis() as f64;
        let u = random_unit.clamp(0.0, 1.0);
        let jittered_ms = match self.jitter {
            JitterMode::None => cap_ms,
            JitterMode::Full => cap_ms * u,
            JitterMode::Equal => cap_ms * (0.5 + 0.5 * u),
        };
        Some(Duration::from_millis(jittered_ms.round().max(1.0) as u64))
    }

    /// Computes jittered delay using a lightweight thread-safe entropy source.
    pub fn delay_for_attempt(&self, failed_attempt: usize) -> Option<Duration> {
        self.delay_for_attempt_with_random(failed_attempt, next_unit_random())
    }

    /// Computes retry delay honoring an optional server `Retry-After` header (clamped to
    /// `max_retry_after`), adding slight positive jitter (`0..250ms`) when `Retry-After` dominates.
    pub fn delay_with_retry_after(
        &self,
        failed_attempt: usize,
        retry_after: Option<Duration>,
        max_retry_after: Duration,
    ) -> Option<Duration> {
        let backoff = self.delay_for_attempt(failed_attempt)?;
        match retry_after {
            Some(server_delay) => {
                let clamped = server_delay.min(max_retry_after);
                if clamped >= backoff {
                    let stagger_ms = match self.jitter {
                        JitterMode::None => 0,
                        JitterMode::Full | JitterMode::Equal => {
                            (next_unit_random() * 250.0).round() as u64
                        }
                    };
                    Some(clamped.saturating_add(Duration::from_millis(stagger_ms)))
                } else {
                    Some(backoff)
                }
            }
            None => Some(backoff),
        }
    }
}

/// Progress-aware retry budget for long-running streaming tasks (e.g., multi-hour media streams).
///
/// Resets `consecutive_failures` whenever the stream advances by at least `progress_reset_threshold`,
/// while still enforcing `max_total_recoveries` so stuck or permanently broken streams cannot loop forever.
#[derive(Clone, Debug)]
pub struct ProgressRetryBudget {
    policy: BackoffPolicy,
    max_total_recoveries: usize,
    progress_reset_threshold: f64,
    consecutive_failures: usize,
    total_recoveries: usize,
    last_reset_cursor: f64,
}

impl ProgressRetryBudget {
    pub fn new(
        policy: BackoffPolicy,
        max_total_recoveries: usize,
        progress_reset_threshold: f64,
        initial_cursor: f64,
    ) -> Self {
        Self {
            policy,
            max_total_recoveries,
            progress_reset_threshold: progress_reset_threshold.max(0.0),
            consecutive_failures: 0,
            total_recoveries: 0,
            last_reset_cursor: initial_cursor.max(0.0),
        }
    }

    /// Call as the stream makes forward progress (e.g. seconds of audio processed).
    /// Resets `consecutive_failures` once forward progress exceeds `progress_reset_threshold`.
    pub fn record_progress(&mut self, current_cursor: f64) {
        if current_cursor - self.last_reset_cursor >= self.progress_reset_threshold {
            self.consecutive_failures = 0;
            self.last_reset_cursor = current_cursor;
        }
    }

    /// Records a recovery attempt failure and returns the next backoff delay, or `None` if
    /// either the consecutive or total recovery budget has been exhausted.
    pub fn record_failure(&mut self) -> Option<Duration> {
        self.record_failure_with_random(next_unit_random())
    }

    pub fn record_failure_with_random(&mut self, random_unit: f64) -> Option<Duration> {
        if self.total_recoveries >= self.max_total_recoveries {
            return None;
        }
        self.consecutive_failures += 1;
        let delay = self
            .policy
            .delay_for_attempt_with_random(self.consecutive_failures, random_unit)?;
        self.total_recoveries += 1;
        Some(delay)
    }

    pub fn consecutive_failures(&self) -> usize {
        self.consecutive_failures
    }

    pub fn total_recoveries(&self) -> usize {
        self.total_recoveries
    }
}

/// Lock-free process-wide cooldown gate for concurrent workers hitting a shared upstream
/// (such as free translation endpoints) during `429` or brief network outages.
pub struct SharedCooldownGate {
    cooldown_until_ms: AtomicU64,
}

impl SharedCooldownGate {
    pub const fn new() -> Self {
        Self {
            cooldown_until_ms: AtomicU64::new(0),
        }
    }

    /// Extends the shared cooldown window to at least `now + duration` using a monotonic clock.
    pub fn trigger(&self, duration: Duration) {
        let now = monotonic_now_ms();
        let target = now.saturating_add(duration.as_millis().min(u64::MAX as u128) as u64);
        self.cooldown_until_ms.fetch_max(target, Ordering::Relaxed);
    }

    /// Returns the remaining wait duration if the gate is currently cooling down, plus a small
    /// random stagger (`0..max_stagger_ms`) so waiting workers do not wake up in lockstep.
    pub fn remaining_wait(&self, max_stagger_ms: u64) -> Option<Duration> {
        let until = self.cooldown_until_ms.load(Ordering::Relaxed);
        let now = monotonic_now_ms();
        if until <= now {
            return None;
        }
        let base_ms = until - now;
        let stagger_ms = if max_stagger_ms > 0 {
            (next_unit_random() * max_stagger_ms as f64).round() as u64
        } else {
            0
        };
        Some(Duration::from_millis(base_ms.saturating_add(stagger_ms)))
    }
}

impl Default for SharedCooldownGate {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns true if an HTTP status code represents a transient condition worth retrying.
pub fn is_retryable_http_status(status_code: u16) -> bool {
    matches!(status_code, 408 | 425 | 429 | 500 | 502 | 503 | 504)
}

fn monotonic_now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let elapsed = EPOCH.get_or_init(Instant::now).elapsed().as_millis();
    elapsed.min((u64::MAX - 1) as u128) as u64 + 1
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

/// Fast, dependency-free xorshift64* PRNG returning a scalar in `[0.0, 1.0]`.
fn next_unit_random() -> f64 {
    static STATE: AtomicU64 = AtomicU64::new(0);
    let mut prev = STATE.load(Ordering::Relaxed);
    loop {
        let seed = if prev == 0 {
            now_epoch_ms() ^ 0x9E37_79B9_7F4A_7C15
        } else {
            prev
        };
        let mut x = seed;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        match STATE.compare_exchange_weak(prev, x, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => {
                let out = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
                let top53 = out >> 11;
                return (top53 as f64) / ((1u64 << 53) as f64);
            }
            Err(actual) => prev = actual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_policy_caps_and_enforces_max_retries() {
        let policy = BackoffPolicy::new(
            Duration::from_secs(2),
            Duration::from_secs(30),
            5,
            JitterMode::None,
        );

        assert_eq!(policy.delay_for_attempt(0), None);
        assert_eq!(policy.delay_for_attempt(1), Some(Duration::from_secs(2)));
        assert_eq!(policy.delay_for_attempt(2), Some(Duration::from_secs(4)));
        assert_eq!(policy.delay_for_attempt(3), Some(Duration::from_secs(8)));
        assert_eq!(policy.delay_for_attempt(4), Some(Duration::from_secs(16)));
        assert_eq!(policy.delay_for_attempt(5), Some(Duration::from_secs(30)));
        assert_eq!(policy.delay_for_attempt(6), None);
    }

    #[test]
    fn jitter_modes_stay_within_expected_bounds() {
        let full = BackoffPolicy::new(
            Duration::from_secs(10),
            Duration::from_secs(30),
            3,
            JitterMode::Full,
        );
        assert_eq!(
            full.delay_for_attempt_with_random(1, 0.0),
            Some(Duration::from_millis(1))
        );
        assert_eq!(
            full.delay_for_attempt_with_random(1, 0.5),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            full.delay_for_attempt_with_random(1, 1.0),
            Some(Duration::from_secs(10))
        );

        let equal = BackoffPolicy::new(
            Duration::from_secs(10),
            Duration::from_secs(30),
            3,
            JitterMode::Equal,
        );
        assert_eq!(
            equal.delay_for_attempt_with_random(1, 0.0),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            equal.delay_for_attempt_with_random(1, 1.0),
            Some(Duration::from_secs(10))
        );
    }

    #[test]
    fn progress_retry_budget_resets_consecutive_on_progress_but_caps_total() {
        let policy = BackoffPolicy::new(
            Duration::from_secs(2),
            Duration::from_secs(30),
            2,
            JitterMode::None,
        );
        let mut budget = ProgressRetryBudget::new(policy, 4, 30.0, 0.0);

        assert_eq!(budget.record_failure(), Some(Duration::from_secs(2)));
        assert_eq!(budget.record_failure(), Some(Duration::from_secs(4)));
        // Consecutive budget exhausted before progress.
        assert_eq!(budget.record_failure(), None);

        // Advance >= 30s resets consecutive failures.
        budget.record_progress(45.0);
        assert_eq!(budget.consecutive_failures(), 0);
        assert_eq!(budget.record_failure(), Some(Duration::from_secs(2)));
        assert_eq!(budget.record_failure(), Some(Duration::from_secs(4)));

        // Advance again, but total_recoveries == 4 hits hard ceiling.
        budget.record_progress(120.0);
        assert_eq!(budget.total_recoveries(), 4);
        assert_eq!(budget.record_failure(), None);
    }

    #[test]
    fn shared_cooldown_gate_reports_remaining_wait_after_trigger() {
        let gate = SharedCooldownGate::new();
        assert!(gate.remaining_wait(0).is_none());
        gate.trigger(Duration::from_millis(200));
        let wait = gate.remaining_wait(0).expect("cooldown should be active");
        assert!(wait <= Duration::from_millis(250));
    }

    #[test]
    fn retryable_http_status_matches_transient_codes() {
        for code in [408, 425, 429, 500, 502, 503, 504] {
            assert!(is_retryable_http_status(code));
        }
        for code in [200, 206, 400, 401, 403, 404, 410] {
            assert!(!is_retryable_http_status(code));
        }
    }
}
