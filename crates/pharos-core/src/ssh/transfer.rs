//! Limits how many file transfers run at once (`transferConcurrency`).
//! The limit is read on every wake-up, so changing the setting applies to
//! queued transfers without restarting anything.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;

use super::sftp::FsError;

pub const DEFAULT_CONCURRENCY: u8 = 1;
pub const MAX_CONCURRENCY: u8 = 8;
const POLL: Duration = Duration::from_millis(150);

pub fn clamp_concurrency(value: u8) -> u8 {
    value.clamp(1, MAX_CONCURRENCY)
}

#[derive(Default)]
pub struct TransferGate {
    active: Mutex<usize>,
    released: Notify,
}

pub struct TransferPermit {
    gate: Arc<TransferGate>,
}

impl Drop for TransferPermit {
    fn drop(&mut self) {
        if let Ok(mut active) = self.gate.active.lock() {
            *active = active.saturating_sub(1);
        }
        self.gate.released.notify_waiters();
    }
}

impl TransferGate {
    /// Waits for a free slot. Returns `Cancelled` if `cancel` is set while queued.
    pub async fn acquire(
        self: &Arc<Self>,
        limit: impl Fn() -> u8,
        cancel: &AtomicBool,
    ) -> Result<TransferPermit, FsError> {
        loop {
            let released = self.released.notified();
            {
                let mut active = self
                    .active
                    .lock()
                    .map_err(|_| FsError::Other("verrou des transferts".into()))?;
                if *active < usize::from(clamp_concurrency(limit())) {
                    *active += 1;
                    return Ok(TransferPermit {
                        gate: Arc::clone(self),
                    });
                }
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(FsError::Cancelled);
            }
            tokio::select! {
                _ = released => {}
                _ = tokio::time::sleep(POLL) => {}
            }
        }
    }

    pub fn active(&self) -> usize {
        self.active.lock().map(|a| *a).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU8, AtomicUsize};

    async fn run_batch(limit: u8, jobs: usize) -> usize {
        let gate = Arc::new(TransferGate::default());
        let running = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..jobs {
            let (gate, running, peak) = (gate.clone(), running.clone(), peak.clone());
            handles.push(tokio::spawn(async move {
                let cancel = AtomicBool::new(false);
                let _permit = gate.acquire(|| limit, &cancel).await.unwrap();
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(20)).await;
                running.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        assert_eq!(gate.active(), 0);
        peak.load(Ordering::SeqCst)
    }

    #[tokio::test]
    async fn default_runs_one_at_a_time() {
        assert_eq!(run_batch(DEFAULT_CONCURRENCY, 5).await, 1);
    }

    #[tokio::test]
    async fn higher_limits_run_in_parallel_up_to_the_cap() {
        assert_eq!(run_batch(3, 9).await, 3);
        assert_eq!(run_batch(50, 12).await, MAX_CONCURRENCY as usize);
        assert_eq!(run_batch(0, 3).await, 1);
    }

    #[tokio::test]
    async fn queued_transfer_can_be_cancelled_and_limit_change_applies() {
        let gate = Arc::new(TransferGate::default());
        let limit = Arc::new(AtomicU8::new(1));
        let never = AtomicBool::new(false);
        let first = gate
            .acquire(|| limit.load(Ordering::SeqCst), &never)
            .await
            .unwrap();

        let cancel = AtomicBool::new(true);
        let err = gate
            .acquire(|| limit.load(Ordering::SeqCst), &cancel)
            .await
            .err();
        assert_eq!(err, Some(FsError::Cancelled));

        // Raising the limit lets a queued transfer start without releasing the first.
        let (g, l) = (gate.clone(), limit.clone());
        let waiter = tokio::spawn(async move {
            let never = AtomicBool::new(false);
            g.acquire(|| l.load(Ordering::SeqCst), &never)
                .await
                .map(|_| ())
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiter.is_finished());
        limit.store(2, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(2), waiter)
            .await
            .expect("queued transfer did not start")
            .unwrap()
            .unwrap();
        drop(first);
        assert_eq!(gate.active(), 0);
    }
}
