//! Hardware is opt-in. Only a finite vocabulary reaches UART, never model text.
use serde_json::{json, Value};
use std::{
    sync::{mpsc, Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};
pub const EXPRESSIONS: &[&str] = &[
    "neutral",
    "happy",
    "sad",
    "surprised",
    "angry",
    "playful",
    "sleepy",
    "comfort",
    "thinking",
    "blink",
];
pub fn expression(s: &str) -> bool {
    EXPRESSIONS.contains(&s)
}

#[cfg(not(target_os = "android"))]
mod board;

enum Action {
    Send(String),
    Flush(mpsc::Sender<()>),
}
#[derive(Default)]
struct Queue {
    actions: std::collections::VecDeque<Action>,
    level: Option<u8>,
    closed: bool,
}

impl Queue {
    fn speak(&mut self, face: &str) -> crate::Result<()> {
        if !expression(face) {
            return Err("未知表情".into());
        }
        // Enqueue under one lock. With only one slot left, prioritize speech.
        if self.actions.len() < 7 {
            self.push(Action::Send(face.to_owned()))?
        }
        self.push(Action::Send("mouth_start".into()))?;
        self.level = None;
        Ok(())
    }
    fn push(&mut self, action: Action) -> crate::Result<()> {
        if self.actions.len() >= 8 {
            if !matches!(&action,Action::Send(s) if s=="mouth_stop") {
                return Err("控制板繁忙".into());
            }
            // A stalled bridge must not lose the final stop or replay old mouth events.
            self.actions.retain(|a| !matches!(a,Action::Send(s) if matches!(s.as_str(),"mouth_start"|"mouth_stop"|"pulse")));
            self.actions.push_front(action);
        } else {
            self.actions.push_back(action);
        }
        Ok(())
    }
}

#[derive(Default)]
struct Worker {
    queue: Mutex<Queue>,
    ready: Condvar,
}
pub struct Robot {
    worker: Arc<Worker>,
    status: Arc<Mutex<Status>>,
    extended: bool,
}
struct Status {
    hardware: Value,
    last_sample: Option<Instant>,
}

impl Drop for Robot {
    fn drop(&mut self) {
        self.worker.queue.lock().unwrap().closed = true;
        self.worker.ready.notify_one();
    }
}

enum Link {
    Preview,
    #[cfg(not(target_os = "android"))]
    Serial(String, Option<Box<dyn serialport::SerialPort>>),
    #[cfg(target_os = "linux")]
    Bridge(String),
}

impl Link {
    fn send(&mut self, cmd: &str) -> std::io::Result<()> {
        #[cfg(target_os = "android")]
        let _ = cmd;
        match self {
            Self::Preview => Ok(()),
            #[cfg(not(target_os = "android"))]
            Self::Serial(path, port) => {
                use std::io::Write;
                if port.is_none() {
                    let p = serialport::new(&*path, 115200)
                        .timeout(Duration::from_millis(250))
                        .data_bits(serialport::DataBits::Eight)
                        .parity(serialport::Parity::None)
                        .stop_bits(serialport::StopBits::One)
                        .flow_control(serialport::FlowControl::None)
                        .open()?;
                    *port = Some(p);
                }
                let p = port.as_mut().unwrap();
                // v1 has no unsolicited messages. Discard a late/partial reply
                // before the next query so it cannot masquerade as a new sample.
                let res = (|| -> std::io::Result<()> {
                    if cmd == "power?" {
                        p.clear(serialport::ClearBuffer::Input)?;
                    }
                    p.write_all(format!("{cmd}\n").as_bytes())
                })();
                if res.is_err() {
                    *port = None;
                }
                res
            }
            #[cfg(target_os = "linux")]
            Self::Bridge(exe) => board::bridge(exe, cmd).map(|_| ()),
        }
    }
}

fn deliver(link: &mut Link, shared: &Mutex<Status>, cmd: &str) {
    let mut ok = link.send(cmd).is_ok();
    if !ok && cmd == "mouth_stop" {
        ok = link.send(cmd).is_ok()
    }
    let status = &mut shared.lock().unwrap().hardware;
    if !cmd.starts_with("mouth ") {
        status["action"] = json!(cmd)
    }
    status["ok"] = json!(ok);
}

impl Robot {
    pub fn new() -> Self {
        let link = Link::Preview;
        #[cfg(not(target_os = "android"))]
        let link = match std::env::var("HOTDOG_SERIAL").or_else(|_| std::env::var("XIAOWEI_SERIAL"))
        {
            Ok(port) if !port.is_empty() => Link::Serial(port, None),
            _ => link,
        };
        #[cfg(target_os = "linux")]
        let link = match std::env::var("HOTDOG_CPPBOX_BRIDGE")
            .or_else(|_| std::env::var("XIAOWEI_CPPBOX_BRIDGE"))
        {
            Ok(path) if std::path::Path::new(&path).is_absolute() => Link::Bridge(path),
            _ => link,
        };
        let mode = match &link {
            Link::Preview => "模拟",
            #[cfg(not(target_os = "android"))]
            Link::Serial(..) => "串口",
            #[cfg(target_os = "linux")]
            Link::Bridge(_) => "cppbox",
        };

        let extended = mode != "模拟" && std::env::var("HOTDOG_BOARD_V1").as_deref() == Ok("1");
        let status = Arc::new(Mutex::new(Status {
            hardware: json!({"mode":mode,"action":"neutral","ok":true,"boardV1":extended,"power":null}),
            last_sample: None,
        }));
        let shared = status.clone();

        let worker = Arc::new(Worker::default());
        let state = worker.clone();
        thread::spawn(move || {
            let mut link = link;
            let mut deadline = None::<Instant>;
            #[cfg(not(target_os = "android"))]
            let mut next_power = Instant::now();
            loop {
                if deadline.is_some_and(|t| Instant::now() >= t) {
                    deliver(&mut link, &shared, "mouth_stop");
                    deadline = None;
                }
                let mut q = state.queue.lock().unwrap();
                if let Some(action) = q.actions.pop_front() {
                    drop(q);
                    match action {
                        Action::Send(cmd) => {
                            if cmd == "pulse" {
                                if deadline.is_some() {
                                    deadline = Some(Instant::now() + Duration::from_secs(4))
                                }
                                continue;
                            }
                            deliver(&mut link, &shared, &cmd);
                            if cmd == "mouth_start" {
                                deadline = Some(Instant::now() + Duration::from_secs(4))
                            }
                            if cmd == "mouth_stop" {
                                deadline = None
                            }
                        }
                        Action::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                    continue;
                }
                if q.closed {
                    drop(q);
                    if deadline.is_some() {
                        deliver(&mut link, &shared, "mouth_stop")
                    }
                    break;
                }
                #[cfg(not(target_os = "android"))]
                if extended && Instant::now() >= next_power {
                    drop(q);
                    let reading = link
                        .power()
                        .ok()
                        .map(|p| json!({"currentMa":p.ma,"powerMw":p.mw}));
                    let mut status = shared.lock().unwrap();
                    status.last_sample = reading.as_ref().map(|_| Instant::now());
                    status.hardware["power"] = json!(reading);
                    next_power = Instant::now() + Duration::from_secs(2);
                    continue;
                }
                if let Some(level) = q.level.take() {
                    drop(q);
                    if deadline.is_some() {
                        deliver(&mut link, &shared, &format!("mouth {level}"))
                    }
                    continue;
                }
                if extended || deadline.is_some() {
                    drop(
                        state
                            .ready
                            .wait_timeout(q, Duration::from_millis(100))
                            .unwrap(),
                    );
                } else {
                    drop(state.ready.wait(q).unwrap());
                }
            }
        });
        Self {
            worker,
            status,
            extended,
        }
    }
    pub fn level(&self, value: u64) -> crate::Result<()> {
        if !self.extended || value > 100 {
            return Err("请启用控制板 v1 并指定 0–100 的开合度".into());
        }
        self.worker.queue.lock().unwrap().level = Some(value as u8);
        self.worker.ready.notify_one();
        Ok(())
    }
    pub fn speak(&self, face: &str) -> crate::Result<()> {
        self.worker.queue.lock().unwrap().speak(face)?;
        self.worker.ready.notify_one();
        Ok(())
    }
    pub fn command(&self, cmd: &str) -> crate::Result<()> {
        if !expression(cmd) && !matches!(cmd, "mouth_start" | "mouth_stop" | "pulse") {
            return Err("未知动作".into());
        }
        let mut queue = self.worker.queue.lock().unwrap();
        queue.push(Action::Send(cmd.to_owned()))?;
        if matches!(cmd, "mouth_start" | "mouth_stop") {
            queue.level = None
        }
        self.worker.ready.notify_one();
        Ok(())
    }
    pub fn flush(&self) -> crate::Result<()> {
        let (tx, rx) = mpsc::channel();
        let mut q = self.worker.queue.lock().unwrap();
        if q.actions.len() >= 12 {
            return Err("控制板繁忙".into());
        }
        q.actions.push_back(Action::Flush(tx));
        drop(q);
        self.worker.ready.notify_one();
        rx.recv_timeout(Duration::from_secs(3))
            .map_err(|_| "等待表情发送超时".into())
    }
    pub fn state(&self) -> Value {
        let status = self.status.lock().unwrap();
        let mut hw = status.hardware.clone();
        if status
            .last_sample
            .is_some_and(|t| t.elapsed() > Duration::from_secs(5))
        {
            hw["power"] = Value::Null;
        }
        hw
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speech_does_not_queue_only_a_face() {
        let mut q = Queue::default();
        for _ in 0..7 {
            q.push(Action::Send("neutral".into())).unwrap()
        }
        q.speak("happy").unwrap();
        assert!(matches!(q.actions.back(),Some(Action::Send(cmd)) if cmd=="mouth_start"));
        assert!(q.speak("sad").is_err());
        assert_eq!(q.actions.len(), 8);
    }
    #[test]
    fn preserve_order_and_stop_when_full() {
        let mut q = Queue::default();
        let send = |s: &str| Action::Send(s.into());
        for cmd in ["playful", "mouth_start", "mouth_stop"] {
            q.push(send(cmd)).unwrap()
        }
        for cmd in ["playful", "mouth_start", "mouth_stop"] {
            assert!(matches!(q.actions.pop_front(),Some(Action::Send(s)) if s==cmd));
        }
        for _ in 0..4 {
            q.push(send("happy")).unwrap();
            q.push(send("mouth_start")).unwrap()
        }
        assert!(q.push(send("angry")).is_err());
        q.push(send("mouth_stop")).unwrap();
        assert!(matches!(q.actions.pop_front(),Some(Action::Send(s)) if s=="mouth_stop"));
        assert!(q
            .actions
            .iter()
            .all(|a| matches!(a,Action::Send(s) if s=="happy")));
    }
}
