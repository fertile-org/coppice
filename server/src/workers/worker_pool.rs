//! Live worker-count target. Raising spawns more loops; lowering lets surplus
//! workers exit after their current job (never cancels in-flight runs).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

#[derive(Debug)]
pub struct WorkerPool {
    target: AtomicU32,
    active: AtomicU32,
    next_id: AtomicU32,
    wake: Notify,
}

impl WorkerPool {
    pub fn new(initial: u32) -> Arc<Self> {
        Arc::new(Self {
            target: AtomicU32::new(initial.max(1)),
            active: AtomicU32::new(0),
            next_id: AtomicU32::new(0),
            wake: Notify::new(),
        })
    }

    /// Wake idle workers so a newly posted chat message is claimed at once.
    pub fn wake(&self) {
        self.wake.notify_one();
        self.wake.notify_waiters();
    }

    /// Wait until a job is posted or the idle poll interval elapses.
    pub async fn wait_for_work(&self) {
        tokio::select! {
            _ = self.wake.notified() => {}
            _ = tokio::time::sleep(Duration::from_millis(500)) => {}
        }
    }

    pub fn target(&self) -> u32 {
        self.target.load(Ordering::SeqCst)
    }

    pub fn active(&self) -> u32 {
        self.active.load(Ordering::SeqCst)
    }

    pub fn set_target(&self, count: u32) {
        self.target.store(count.max(1), Ordering::SeqCst);
    }

    /// Reserve a slot before spawning. Returns a unique worker id, or `None`
    /// when the pool is already at the target.
    pub fn try_reserve(&self) -> Option<u32> {
        loop {
            let active = self.active.load(Ordering::SeqCst);
            let target = self.target.load(Ordering::SeqCst);
            if active >= target {
                return None;
            }
            if self
                .active
                .compare_exchange(active, active + 1, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                return Some(self.next_id.fetch_add(1, Ordering::SeqCst));
            }
        }
    }

    /// After finishing a job, exit when this process is surplus.
    pub fn release_if_surplus(&self) -> bool {
        loop {
            let active = self.active.load(Ordering::SeqCst);
            let target = self.target.load(Ordering::SeqCst);
            if active <= target {
                return false;
            }
            match self.active.compare_exchange(
                active,
                active - 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => return true,
                Err(_) => continue,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[tokio::test]
    async fn wake_unblocks_an_idle_waiter_before_the_poll_interval() {
        let pool = WorkerPool::new(1);
        let waiter = pool.clone();
        let started = Instant::now();
        let task = tokio::spawn(async move {
            waiter.wait_for_work().await;
        });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        pool.wake();
        task.await.expect("waiter");
        assert!(started.elapsed() < std::time::Duration::from_millis(400));
    }
}
