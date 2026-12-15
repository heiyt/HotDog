use crate::{
    audio::{self, Audio, Frame},
    classic,
    wake::Wake,
};
use hotdog::{App, Result};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tungstenite::Message;
#[path = "../../src/seed/protocol.rs"]
mod protocol;
#[path = "../../src/seed/resolve.rs"]
pub mod resolve;
#[cfg(not(test))]
fn addresses() -> Result<Vec<std::net::SocketAddr>> {
    resolve::addresses().map(|v| v.0)
}

#[derive(Default)]
pub struct Control {
    stop: AtomicBool,
    hangup: AtomicBool,
    direct: AtomicBool,
    pub waiting: AtomicBool,
    pub level: AtomicU32,
    pub phase: Mutex<String>,
    pub mood: Mutex<String>,
    pub dirty: AtomicBool,
    console: bool,
}
impl Control {
    pub fn new(console: bool, direct: bool) -> Self {
        Self {
            console,
            direct: AtomicBool::new(direct),
            ..Default::default()
        }
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release)
    }
    pub fn start(&self) {
        self.direct.store(true, Ordering::Release)
    }
    pub fn end_call(&self) {
        self.hangup.store(true, Ordering::Release)
    }
    pub fn ending(&self) -> bool {
        self.stopped() || self.hangup.load(Ordering::Acquire)
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    pub fn status(&self, s: &str) {
        let mut phase = self.phase.lock().unwrap();
        if *phase != s {
            if self.console {
                eprintln!("{}", s.replace(char::is_control, " "))
            }
            *phase = s.into();
        }
    }
}

pub struct Session<'a> {
    pub app: &'a Arc<App>,
    pub control: &'a Control,
    pub audio: Audio,
    pub settings: Value,
    speaking: bool,
    extended: bool,
    last_level: Instant,
    pulse: Instant,
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        self.silence();
    }
}
impl Session<'_> {
    pub fn silence(&mut self) {
        self.audio.stop();
        if self.speaking {
            let _ = self.app.api("/api/motion", &json!({"action":"mouth_stop"}));
            self.speaking = false;
        }
        self.control.level.store(0, Ordering::Relaxed);
    }
    pub fn tick(&mut self) -> Result<()> {
        let playing = self.audio.playing();
        if playing != self.speaking {
            if playing {
                let mood = self.control.mood.lock().unwrap().clone();
                self.app
                    .api("/api/motion", &json!({"action":"mouth_start","mood":mood}))?;
                self.control.status("正在说话");
                self.pulse = Instant::now();
                self.speaking = true;
            } else {
                self.silence()
            }
        }
        if playing && self.pulse.elapsed().as_secs() >= 1 {
            self.app.api("/api/motion", &json!({"action":"pulse"}))?;
            self.pulse = Instant::now()
        }
        if playing && self.last_level.elapsed() >= Duration::from_millis(40) {
            self.last_level = Instant::now();
            let level = self.audio.level();
            self.control.level.store(level, Ordering::Relaxed);
            if self.extended {
                self.app
                    .api("/api/motion", &json!({"action":"mouth","level":level}))?;
            }
        }
        Ok(())
    }
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(
            self.settings["waitSeconds"]
                .as_u64()
                .unwrap_or(25)
                .clamp(5, 120),
        )
    }
}

pub fn word(cfg: &Value) -> &str {
    cfg[if cfg["engine"] == "seeduplex" {
        "seedWord"
    } else {
        "wakeWord"
    }]
    .as_str()
    .unwrap_or("")
    .trim()
}
pub fn run(app: &Arc<App>, control: &Control, override_word: Option<&str>) -> Result<()> {
    let state = app.api("/api/state", &Value::Null)?;
    let cfg = &state["voice"];
    let seed = cfg["engine"] == "seeduplex";
    if seed {
        app.seed_config()?;
    } else {
        for (id, name) in [
            ("asr", "语音识别"),
            ("tts", "语音合成"),
            ("chat", "对话模型"),
        ] {
            if state["services"][id]["url"]
                .as_str()
                .unwrap_or("")
                .is_empty()
            {
                return Err(format!("请先设置{name}接口"));
            }
        }
    }
    let word = override_word.unwrap_or_else(|| word(cfg));
    let mut first = true;
    loop {
        if control.stopped() {
            return Ok(());
        }
        control.hangup.store(false, Ordering::Release);
        let direct = control.direct.swap(false, Ordering::AcqRel);
        let wait = !direct && !word.is_empty();
        if !direct && !wait {
            return if first {
                Err("请先设置唤醒词，或直接开始对话".into())
            } else {
                Ok(())
            };
        }
        first = false;
        control.status("正在准备语音");
        let mut wake = if wait {
            Some(Wake::new(word).map_err(|e| format!("本地唤醒失败 · {e}"))?)
        } else {
            None
        };
        if control.stopped() {
            return Ok(());
        }
        let mut s = Session {
            app,
            control,
            audio: Audio::open()?,
            settings: cfg.clone(),
            extended: state["hardware"]["boardV1"] == true,
            speaking: false,
            last_level: Instant::now(),
            pulse: Instant::now(),
        };
        let mut woke = false;
        if let Some(ref mut listener) = wake {
            control.waiting.store(true, Ordering::Release);
            control.status(&format!("等待唤醒 · {word}"));
            while !control.stopped() && !control.direct.swap(false, Ordering::AcqRel) {
                if let Some(frame) = s.audio.read()? {
                    if listener
                        .feed(&frame)
                        .map_err(|e| format!("唤醒模型异常 · {e}"))?
                    {
                        woke = true;
                        break;
                    }
                } else {
                    thread::sleep(Duration::from_millis(5))
                }
            }
            control.waiting.store(false, Ordering::Release);
        }
        drop(wake);
        if control.stopped() {
            return Ok(());
        }
        s.audio.clear_input();
        *control.mood.lock().unwrap() = "neutral".into();
        let result = if seed {
            duplex(
                &mut s,
                woke,
                #[cfg(test)]
                None,
            )
        } else {
            classic::talk(&mut s, woke)
        };
        drop(s);
        if let Err(e) = result {
            if control.stopped() {
                return Ok(());
            }
            if word.is_empty() {
                return Err(e);
            }
            // Never reconnect a live microphone automatically. Require a new
            // local wake-up after any failed call and show the actual cause.
            control.status(&format!("{e} · 即将返回待唤醒"));
            for _ in 0..30 {
                if control.stopped() {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        control.dirty.store(true, Ordering::Release);
        if word.is_empty() {
            return Ok(());
        }
    }
}

// Handshake and TLS cannot block device teardown. Dropping the microphone
// sender closes the in-process peer, even during a pending DNS lookup.
enum Event {
    State(Value),
    Pcm(Vec<u8>),
    End(Result<()>),
}
struct Link {
    input: Receiver<Message>,
    output: SyncSender<Event>,
}
impl protocol::Peer for Link {
    fn incoming(&mut self) -> Result<Option<Message>> {
        match self.input.try_recv() {
            Ok(m) => Ok(Some(m)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(_) => Ok(Some(Message::Close(None))),
        }
    }
    fn emit(&mut self, e: Value) -> Result<()> {
        self.output
            .try_send(Event::State(e))
            .map_err(|_| "语音事件积压".into())
    }
    fn audio(&mut self, bytes: Vec<u8>) -> Result<()> {
        self.output
            .try_send(Event::Pcm(bytes))
            .map_err(|_| "语音播放积压".into())
    }
    fn drain(&mut self) -> Result<()> {
        Ok(())
    }
}
fn packet(frame: &Frame) -> Message {
    Message::binary(
        frame
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect::<Vec<_>>(),
    )
}
fn duplex(
    s: &mut Session,
    woke: bool,
    #[cfg(test)] mock: Option<std::net::SocketAddr>,
) -> Result<()> {
    let (mic, input) = mpsc::sync_channel(10);
    let (output, events) = mpsc::sync_channel(64);
    let app = s.app.clone();
    let ctl = s.control;
    ctl.status("正在连接豆包");
    thread::spawn(move || {
        let mut link = Link { input, output };
        let result = protocol::call(
            &app,
            &mut link,
            #[cfg(test)]
            mock,
        );
        let _ = link.output.send(Event::End(result));
    });
    let mut ready = false;
    let mut complete = false;
    let mut bye = false;
    let mut pending = std::collections::VecDeque::new();
    let mut voiced = 0;
    let mut deadline = Instant::now() + Duration::from_secs(26);
    let mut idle = false;
    while !ctl.ending() {
        for event in events.try_iter().take(32) {
            match event {
                Event::End(r) => return r,
                Event::Pcm(data) => {
                    let pcm = data
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .copied()
                        .map(i16::from_le_bytes)
                        .collect::<Vec<_>>();
                    s.audio.enqueue(&pcm, 24000)?;
                    deadline = Instant::now() + Duration::from_secs(30);
                    idle = false;
                }
                Event::State(e) => match e["type"].as_str().unwrap_or("") {
                    "ready" => {
                        ready = true;
                        idle = true;
                        ctl.status("我在听");
                        deadline = Instant::now() + s.timeout();
                        if woke && voiced < 4 {
                            pending.clear();
                            mic.try_send(Message::text("greet"))
                                .map_err(|_| "唤醒应答失败")?;
                            idle = false;
                            deadline = Instant::now() + Duration::from_secs(25);
                        }
                    }
                    "record" | "ask" | "idle" => {
                        complete = false;
                        bye = false;
                        s.silence();
                        idle = e["type"] == "idle";
                        ctl.status(if e["type"] == "ask" {
                            "正在思考"
                        } else {
                            "我在听"
                        });
                        deadline = Instant::now()
                            + if idle {
                                s.timeout()
                            } else {
                                Duration::from_secs(35)
                            };
                    }
                    "state" => ctl.dirty.store(true, Ordering::Release),
                    "mood" => {
                        *ctl.mood.lock().unwrap() = e["value"].as_str().unwrap_or("neutral").into()
                    }
                    "done" => {
                        complete = true;
                        bye = e["hangup"] == true;
                    }
                    "closed" => return Ok(()),
                    _ => {}
                },
            }
        }
        s.tick()?;
        if complete && !s.audio.playing() {
            if bye {
                thread::sleep(Duration::from_millis(120));
                return Ok(());
            }
            idle = true;
            complete = false;
            ctl.status("我在听");
            deadline = Instant::now() + s.timeout()
        }
        if Instant::now() > deadline && !s.audio.playing() {
            return if idle {
                Ok(())
            } else {
                Err("豆包语音响应超时".into())
            };
        }
        if let Some(frame) = s.audio.read()? {
            if !ready {
                if audio::power(&frame) > 0.012 {
                    voiced += 1
                }
                if pending.len() == 150 {
                    pending.pop_front();
                }
                pending.push_back(frame);
            } else {
                pending.push_back(frame);
                // Recover connection latency by collapsing quiet frames only.
                while pending.len() > 1 && pending.front().is_some_and(|p| audio::power(p) < 0.004)
                {
                    pending.pop_front();
                }
                let next = pending.pop_front().unwrap();
                mic.try_send(packet(&next))
                    .map_err(|_| "上传积压或连接中断")?;
            }
        } else {
            thread::sleep(Duration::from_millis(3))
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::Peer;
    include!("integration.rs");
    #[test]
    fn closed_peer_does_not_start_call() {
        let (tx, input) = mpsc::sync_channel(1);
        let (output, _) = mpsc::sync_channel(1);
        let mut link = Link { input, output };
        assert!(link.incoming().unwrap().is_none());
        drop(tx);
        assert!(matches!(link.incoming(), Ok(Some(Message::Close(_)))));
        assert_eq!(packet(&[0; 320]).len(), 640);
    }
}
