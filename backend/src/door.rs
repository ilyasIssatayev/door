use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

/// How long a client's open request stays valid.
pub const ARM_WINDOW: Duration = Duration::from_secs(15);
/// How long an incoming intercom call waits for a client to arm the door.
pub const MAX_CALL_WAIT: Duration = Duration::from_secs(30);

/// Single-use "should the door open" flag shared between clients and the ESP32.
/// In-memory: the backend must run as a single instance.
pub struct DoorLatch {
    armed_at: Mutex<Option<Instant>>,
    armed: Notify,
}

impl DoorLatch {
    pub fn new() -> Self {
        Self {
            armed_at: Mutex::new(None),
            armed: Notify::new(),
        }
    }

    pub fn arm(&self) {
        *self.armed_at.lock().unwrap() = Some(Instant::now());
        self.armed.notify_waiters();
    }

    fn try_consume(&self) -> bool {
        let mut armed_at = self.armed_at.lock().unwrap();
        match *armed_at {
            Some(t) if t.elapsed() <= ARM_WINDOW => {
                *armed_at = None;
                true
            }
            _ => false,
        }
    }

    /// Resolves `true` (and disarms) as soon as the door is armed, or `false` after `max_wait`.
    pub async fn await_open(&self, max_wait: Duration) -> bool {
        let deadline = Instant::now() + max_wait;
        loop {
            // Register for notification before checking, so an arm() between the
            // check and the await isn't missed.
            let notified = self.armed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            if self.try_consume() {
                return true;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test(start_paused = true)]
    async fn opens_when_armed_shortly_before_call() {
        let latch = DoorLatch::new();
        latch.arm();
        tokio::time::advance(Duration::from_secs(10)).await;
        assert!(latch.await_open(MAX_CALL_WAIT).await);
    }

    #[tokio::test(start_paused = true)]
    async fn stale_arm_does_not_open() {
        let latch = DoorLatch::new();
        latch.arm();
        tokio::time::advance(Duration::from_secs(16)).await;
        assert!(!latch.await_open(Duration::ZERO).await);
    }

    #[tokio::test(start_paused = true)]
    async fn opens_when_armed_during_call() {
        let latch = Arc::new(DoorLatch::new());
        let waiter = tokio::spawn({
            let latch = latch.clone();
            async move { latch.await_open(MAX_CALL_WAIT).await }
        });
        tokio::time::sleep(Duration::from_secs(20)).await;
        latch.arm();
        assert!(waiter.await.unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn declines_when_never_armed() {
        let latch = DoorLatch::new();
        let started = Instant::now();
        assert!(!latch.await_open(MAX_CALL_WAIT).await);
        assert_eq!(started.elapsed(), MAX_CALL_WAIT);
    }

    #[tokio::test(start_paused = true)]
    async fn opening_disarms() {
        let latch = DoorLatch::new();
        latch.arm();
        assert!(latch.await_open(MAX_CALL_WAIT).await);
        assert!(!latch.await_open(Duration::ZERO).await);
    }
}
