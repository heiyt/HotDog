//! A stream has one producer (the microphone loop) and one network worker.
//! Once Finish is queued, the next phrase can start without waiting for the
//! previous final transcript. Only deliver results in microphone order.
use super::{
    doubao::{self, Input},
    task::Task,
};
use hotdog::Result;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender, TrySendError},
        Arc,
    },
    time::{Duration, Instant},
};

// Bounded even while the resolver or TLS handshake is stalled.
const CHANNEL_SIZE: usize = 25;
const MAX_PENDING: usize = 2;

struct Request {
    tx: SyncSender<Input>,
    cancel: Arc<AtomicBool>,
    job: Task<String>,
    started: Instant,
    finished: Option<Instant>,
}

impl Drop for Request {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl Request {
    fn poll(&self) -> Result<Option<String>> {
        let Some(text) = self.job.poll()? else {
            if self
                .finished
                .is_some_and(|t| t.elapsed() > Duration::from_secs(15))
            {
                return Err("豆包流式识别等待最终结果超时".into());
            }
            return Ok(None);
        };
        let end = self.finished.ok_or("豆包流式识别提前结束，请重新说一次")?;
        if std::env::var_os("HOTDOG_ASR_TIMING").is_some() {
            eprintln!(
                "ASR doubao capture_ms={} final_wait_ms={}",
                end.duration_since(self.started).as_millis(),
                end.elapsed().as_millis()
            );
        }
        Ok(Some(text))
    }

    fn send(&self, message: Input) -> Result<()> {
        match self.tx.try_send(message) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err("豆包流式识别上传积压，请检查网络".into()),
            // The worker has dropped its receiver and is returning the real
            // service error. Let poll report it instead of masking it.
            Err(TrySendError::Disconnected(_)) => Ok(()),
        }
    }
}

pub(super) struct Streams {
    key: String,
    pending: VecDeque<Request>,
    backlog_dropped: bool,
    #[cfg(test)]
    pub mock: Option<std::net::SocketAddr>,
}

impl Streams {
    pub fn new(key: String) -> Self {
        Self {
            key,
            pending: VecDeque::new(),
            backlog_dropped: false,
            #[cfg(test)]
            mock: None,
        }
    }

    pub fn start(&mut self) -> Result<()> {
        let key = self.key.clone();
        let (tx, rx) = mpsc::sync_channel(CHANNEL_SIZE);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker = cancel.clone();
        #[cfg(test)]
        let mock = self.mock;
        let job = Task::start("豆包流式识别", Duration::from_secs(145), move || {
            #[cfg(test)]
            if let Some(addr) = mock {
                return doubao::recognize_test(addr, &key, rx, &worker);
            }
            doubao::recognize(&key, rx, &worker)
        })?;
        self.enqueue(Request {
            tx,
            cancel,
            job,
            started: Instant::now(),
            finished: None,
        });
        Ok(())
    }

    fn enqueue(&mut self, request: Request) {
        if self.pending.len() >= MAX_PENDING {
            // A fresh onset must still carry its entire pre-roll. Discard the
            // stalled group together, never submit a fragment from the middle.
            self.pending.clear();
            self.backlog_dropped = true;
        }
        self.pending.push_back(request);
    }

    pub fn push(&mut self, pcm: Vec<i16>, last: bool) -> Result<()> {
        // After an error, drain this utterance locally. Never re-send its
        // remaining words as a new question or retry via another provider.
        if let Some(req) = self.pending.back_mut().filter(|r| r.finished.is_none()) {
            if !pcm.is_empty() {
                req.send(Input::Audio(pcm))?;
            }
            if last {
                req.send(Input::Finish)?;
                req.finished = Some(Instant::now());
            }
        }
        Ok(())
    }

    pub fn poll(&mut self) -> Result<Option<String>> {
        if std::mem::take(&mut self.backlog_dropped) {
            return Err("豆包流式识别积压，已跳过上一轮，正在听新问题".into());
        }
        let Some(req) = self.pending.front() else {
            return Ok(None);
        };
        let result = req.poll();
        // A failed final packet belongs to the oldest request only.
        if !matches!(result, Ok(None)) {
            self.pending.pop_front();
        }
        result
    }

    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn cancel(&mut self) {
        self.pending.clear();
        self.backlog_dropped = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Request {
        let (tx, rx) = mpsc::sync_channel(3);
        let job = Task::start("mock", Duration::from_secs(5), move || {
            let mut audio = Vec::new();
            while let Ok(input) = rx.recv() {
                match input {
                    Input::Audio(pcm) => audio.extend(pcm),
                    Input::Finish if audio.is_empty() => return Err("前一轮识别失败".into()),
                    Input::Finish => return Ok(format!("{audio:?}")),
                }
            }
            Err("取消".into())
        })
        .unwrap();
        Request {
            tx,
            job,
            cancel: Arc::new(AtomicBool::new(false)),
            started: Instant::now(),
            finished: None,
        }
    }
    fn result(streams: &mut Streams) -> Result<String> {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(text) = streams.poll()? {
                return Ok(text);
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    fn failed_final_and_queue_overflow_both_preserve_new_onset() {
        let mut streams = Streams::new(String::new());
        for stale in 1..=2 {
            for _ in 0..stale {
                streams.enqueue(request());
                streams.push(Vec::new(), true).unwrap();
            }
            streams.enqueue(request());
            streams.push(vec![1, 2], false).unwrap();
            let error = result(&mut streams).unwrap_err();
            assert!(error.contains(if stale == 1 { "失败" } else { "积压" }));
            streams.push(vec![3], true).unwrap();
            assert_eq!(result(&mut streams).unwrap(), "[1, 2, 3]");
            assert!(!streams.busy());
        }
    }
}
