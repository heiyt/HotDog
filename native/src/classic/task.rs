//! Provider I/O must never block microphone polling. Each task owns its reply
//! channel. Dropping the receiver isolates a superseded or timed-out turn.
use hotdog::Result;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

// A synchronous DNS lookup or socket write can outlive the HTTP timeout.
// Count workers until they exit, even across hangups and subsequent calls.
static WORKERS: AtomicUsize = AtomicUsize::new(0);
const MAX_WORKERS: usize = 8;
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        WORKERS.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(super) struct Task<T> {
    rx: Receiver<(Instant, Result<T>)>,
    deadline: Instant,
    service: &'static str,
}
impl<T: Send + 'static> Task<T> {
    pub fn start(
        service: &'static str,
        budget: Duration,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        WORKERS
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < MAX_WORKERS).then_some(n + 1)
            })
            .map_err(|_| "语音服务积压，请稍后重试")?;
        let permit = Permit;
        let (tx, rx) = mpsc::sync_channel(1);
        let deadline = Instant::now() + budget;
        thread::Builder::new()
            .name(format!("voice-{service}"))
            .spawn(move || {
                let _permit = permit;
                let result = work();
                let _ = tx.send((Instant::now(), result));
            })
            .map_err(|e| format!("{service}任务启动失败 · {e}"))?;
        Ok(Self {
            rx,
            deadline,
            service,
        })
    }

    pub fn poll(&self) -> Result<Option<T>> {
        match self.rx.try_recv() {
            Ok((done, result)) if done <= self.deadline => result.map(Some),
            Err(TryRecvError::Empty) if Instant::now() < self.deadline => Ok(None),
            Err(TryRecvError::Disconnected) => Err(format!("{}任务意外结束", self.service)),
            _ => Err(format!("{}响应超时，请重试", self.service)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_and_disconnected_workers_do_not_stall_polling() {
        let now = Instant::now();
        let (tx, rx) = mpsc::sync_channel(1);
        let task = Task {
            rx,
            deadline: now,
            service: "识别服务",
        };
        assert!(task.poll().unwrap_err().contains("超时"));
        tx.send((now + Duration::from_secs(1), Ok(1))).unwrap();
        assert!(task.poll().unwrap_err().contains("超时"));
        drop(tx);
        assert!(task.poll().unwrap_err().contains("意外结束"));
    }
}
