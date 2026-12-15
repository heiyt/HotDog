//! Classic ASR -> chat -> TTS. Keep capturing while provider requests are in flight.
use crate::{
    audio::{self, Frame},
    vad::Vad,
    voice::Session,
};
use hotdog::{token, App, Result};
use serde_json::{json, Value};
use std::{
    sync::{
        mpsc::{self, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Segment {
    samples: Vec<i16>,
    hot: usize,
    quiet: usize,
    speaking: bool,
}
enum Change {
    Start,
    End(Vec<i16>),
    None,
}
impl Segment {
    fn update(&mut self, frame: &Frame, active: bool, pause: usize) -> Change {
        self.samples.extend(frame);
        if active {
            self.hot += 1;
            self.quiet = 0
        } else {
            self.hot = 0;
            self.quiet += 1
        }
        if !self.speaking {
            if self.samples.len() > 16 * 320 {
                self.samples.drain(..320);
            }
            if self.hot >= 3 {
                self.speaking = true;
                return Change::Start;
            }
        } else if self.quiet >= pause || self.samples.len() >= 30 * 16000 {
            self.samples.truncate(
                self.samples
                    .len()
                    .saturating_sub(self.quiet.saturating_sub(6) * 320),
            );
            let pcm = std::mem::take(&mut self.samples);
            *self = Self::default();
            return Change::End(pcm);
        }
        Change::None
    }
}
enum Stage {
    Heard(String),
    Reply(Value),
    Audio(Vec<i16>, u32),
}
type Report = (String, Result<Stage>);
fn job(
    tx: &Sender<Report>,
    id: &str,
    app: &Arc<App>,
    f: impl FnOnce(&App) -> Result<Stage> + Send + 'static,
) {
    let (tx, id, app) = (tx.clone(), id.to_owned(), app.clone());
    thread::spawn(move || {
        let _ = tx.send((id, f(&app)));
    });
}
fn speak(tx: &Sender<Report>, id: &str, app: &Arc<App>, line: Value) {
    job(tx, id, app, move |app| {
        let (_, bytes) = app.dispatch("/api/tts", line.to_string().as_bytes())?;
        let (pcm, rate) = audio::decode(bytes)?;
        Ok(Stage::Audio(pcm, rate))
    })
}
struct Pending {
    app: Arc<App>,
    id: String,
}
impl Pending {
    fn cancel(&mut self) {
        if !self.id.is_empty() {
            let _ = self.app.api("/api/cancel", &json!({"id":self.id}));
            self.id.clear()
        }
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel()
    }
}

pub fn talk(s: &mut Session, woke: bool) -> Result<()> {
    let mut vad = Vad::new()?;
    let ctl = s.control;
    let pause = (s.settings["pauseMs"].as_u64().unwrap_or(1300) / 20).clamp(25, 150) as usize;
    let threshold: f32 = match s.settings["sensitivity"].as_u64() {
        Some(1) => 0.62,
        Some(3) => 0.26,
        _ => 0.42,
    };
    let allow = s.settings["interrupt"] != false;
    let mut seg = Segment::default();
    let mut floor = 0.001_f32;
    let (tx, rx) = mpsc::channel();
    let mut request = Pending {
        app: s.app.clone(),
        id: String::new(),
    };
    let mut bye = false;
    let mut was_playing = false;
    let mut idle = Instant::now();
    let mut previous = String::new();
    let mut previous_id = String::new();
    let mut active_jobs = 0;
    let mut submitted: Vec<i16> = vec![];
    let mut prefix = String::new();
    let mut previewing = false;
    let mut waiting_reply = false;
    let mut last_preview = Instant::now();
    let mut remainder = None;
    if woke {
        request.id = token();
        speak(
            &tx,
            &request.id,
            s.app,
            json!({"text":"嗯，我在！","mood":"happy"}),
        );
        active_jobs += 1;
    }
    ctl.status("我在听");
    while !ctl.ending() {
        s.tick()?;
        if let Some(frame) = s.audio.read()? {
            let playing = s.audio.playing();
            let score = vad.feed(&frame)?;
            let rms = audio::power(&frame);
            if !playing && score < 0.1 {
                floor += 0.025 * (rms.min(0.04) - floor);
            }
            let adaptive = (threshold + (floor - 0.003) * 6.).clamp(0.22, 0.75);
            let voiced = score
                > if playing {
                    adaptive.max(0.65)
                } else {
                    adaptive
                }
                && rms > 0.0008;
            let change = if !allow && (playing || !request.id.is_empty()) {
                seg = Segment::default();
                Change::None
            } else {
                seg.update(&frame, voiced, pause)
            };
            match change {
                Change::Start => {
                    // During ASR, preserve the earlier audio; during generation
                    // remember its recognized text. Never replay cancelled TTS.
                    if !submitted.is_empty() {
                        let mut earlier = std::mem::take(&mut submitted);
                        earlier.append(&mut seg.samples);
                        seg.samples = earlier;
                    }
                    request.cancel();
                    prefix.clear();
                    previewing = false;
                    waiting_reply = false;
                    remainder = None;
                    bye = false;
                    s.silence();
                    was_playing = false;
                    ctl.status("我在听");
                }
                Change::End(pcm) => {
                    if active_jobs >= 5 {
                        return Err("语音服务仍在处理之前的请求，请稍后重试".into());
                    }
                    request.id = token();
                    ctl.status("正在识别");
                    let body = audio::wav(&pcm);
                    submitted = pcm;
                    job(&tx, &request.id, s.app, move |app| {
                        let (_, result) = app.dispatch("/api/asr", &body)?;
                        let text: Value =
                            serde_json::from_slice(&result).map_err(|e| e.to_string())?;
                        Ok(Stage::Heard(
                            text["text"].as_str().ok_or("识别结果为空")?.to_owned(),
                        ))
                    });
                    active_jobs += 1;
                }
                Change::None => {}
            }
        } else {
            thread::sleep(Duration::from_millis(4))
        }
        if waiting_reply && prefix.is_empty() && last_preview.elapsed() >= Duration::from_millis(80)
        {
            last_preview = Instant::now();
            let v = s.app.api("/api/progress", &json!({"id":request.id}))?;
            if let Some(text) = v["preview"]["text"].as_str().filter(|v| !v.is_empty()) {
                prefix = text.into();
                previewing = true;
                *ctl.mood.lock().unwrap() =
                    v["preview"]["mood"].as_str().unwrap_or("neutral").into();
                speak(&tx, &request.id, s.app, v["preview"].clone());
                active_jobs += 1;
            }
        }
        for (id, result) in rx.try_iter() {
            active_jobs -= 1;
            if id != request.id {
                continue;
            }
            match result {
                Err(e) => {
                    ctl.status(&e);
                    request.cancel();
                    idle = Instant::now();
                    waiting_reply = false;
                    previewing = false;
                    remainder = None;
                    prefix.clear();
                    submitted.clear();
                    previous.clear();
                    previous_id.clear();
                }
                Ok(Stage::Heard(text)) => {
                    submitted.clear();
                    ctl.status("正在思考");
                    let text = if previous.is_empty() {
                        text
                    } else {
                        format!("{previous}，{text}")
                    };
                    let payload = json!({"id":id,"text":text,"voice":true,"stream":true,"speak":true,"replace":previous_id,"chatEpoch":s.app.chat_epoch()});
                    previous = text;
                    previous_id = id.clone();
                    waiting_reply = true;
                    job(&tx, &id, s.app, move |app| {
                        Ok(Stage::Reply(app.api("/api/chat", &payload)?))
                    });
                    active_jobs += 1;
                }
                Ok(Stage::Reply(state)) => {
                    waiting_reply = false;
                    ctl.dirty.store(true, std::sync::atomic::Ordering::Release);
                    bye = state["hangup"] == true;
                    let mut line = state["messages"]
                        .as_array()
                        .and_then(|m| m.last())
                        .ok_or("没有回复")?
                        .clone();
                    *ctl.mood.lock().unwrap() = line["mood"].as_str().unwrap_or("neutral").into();
                    let text = line["text"].as_str().unwrap_or("");
                    let rest = text
                        .strip_prefix(&prefix)
                        .unwrap_or(text)
                        .trim()
                        .to_string();
                    prefix.clear();
                    if !rest.is_empty() {
                        line["text"] = json!(rest);
                        if previewing {
                            remainder = Some(line)
                        } else {
                            speak(&tx, &id, s.app, line);
                            active_jobs += 1
                        }
                    } else if !previewing {
                        request.id.clear();
                    }
                }
                Ok(Stage::Audio(pcm, rate)) => {
                    s.audio.enqueue(&pcm, rate)?;
                    previous.clear();
                    previous_id.clear();
                    previewing = false;
                    if let Some(line) = remainder.take() {
                        speak(&tx, &id, s.app, line);
                        active_jobs += 1
                    } else if !waiting_reply {
                        request.id.clear()
                    }
                }
            }
        }
        let playing = s.audio.playing();
        if !playing && was_playing && request.id.is_empty() {
            ctl.status("我在听")
        }
        was_playing = playing;
        if seg.speaking || !request.id.is_empty() || playing {
            idle = Instant::now()
        } else if bye {
            thread::sleep(Duration::from_millis(120));
            break;
        } else if idle.elapsed() > s.timeout() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_phrase_and_noise_tail() {
        let mut s = Segment::default();
        for _ in 0..1000 {
            assert!(matches!(s.update(&[1; 320], false, 25), Change::None))
        }
        for _ in 0..2 {
            s.update(&[20; 320], true, 25);
        }
        assert!(matches!(s.update(&[20; 320], true, 25), Change::Start));
        for _ in 0..24 {
            s.update(&[4; 320], false, 25);
        }
        let Change::End(v) = s.update(&[4; 320], false, 25) else {
            panic!()
        };
        assert_eq!(v.len(), 22 * 320);
        assert!(!s.speaking)
    }
}
