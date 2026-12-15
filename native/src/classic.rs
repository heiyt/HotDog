//! Classic voice keeps capture, recognition and playback on independent clocks.
//! Only this loop owns the live conversation and can enqueue audio.
mod recognition;
mod reply;
mod segment;
mod task;

use crate::{
    audio::{self, Frame},
    vad::Vad,
    voice::Session,
};
use hotdog::Result;
use recognition::Recognition;
use reply::Reply;
use std::{
    thread,
    time::{Duration, Instant},
};

struct Detector {
    vad: Vad,
    floor: f32,
    threshold: f32,
}

impl Detector {
    fn new(s: &Session) -> Result<Self> {
        Ok(Self {
            vad: Vad::new()?,
            floor: 0.001,
            threshold: match s.settings["sensitivity"].as_u64() {
                Some(1) => 0.62,
                Some(3) => 0.26,
                _ => 0.42,
            },
        })
    }
    fn voiced(&mut self, frame: &Frame, playing: bool) -> Result<bool> {
        let score = self.vad.feed(frame)?;
        let rms = audio::power(frame);
        if !playing && score < 0.1 {
            self.floor += 0.025 * (rms.min(0.04) - self.floor);
        }
        let adaptive = (self.threshold + (self.floor - 0.003) * 6.).clamp(0.22, 0.75);
        let gate = if playing {
            adaptive.max(0.65)
        } else {
            adaptive
        };
        Ok(score > gate && rms > 0.0008)
    }
}

pub fn talk(s: &mut Session, woke: bool) -> Result<()> {
    let mut detector = Detector::new(s)?;
    let pause = s.settings["pauseMs"]
        .as_u64()
        .unwrap_or(1300)
        .clamp(500, 3000)
        .div_ceil(20) as usize;
    let interrupt = s.settings["interrupt"] != false;
    let mut input = Recognition::default();
    let mut reply = if woke { Some(Reply::greet(s)?) } else { None };
    let mut correction = None;
    let mut hangup = false;
    let mut idle = Instant::now();
    let mut notice = None;
    let ctl = s.control;

    while !ctl.ending() {
        s.tick()?;
        if let Some(frame) = s.audio.read()? {
            let playing = s.audio.playing();
            let voiced = detector.voiced(&frame, playing)?;
            // A pause while still composing the question is not a barge-in.
            if interrupt || (!playing && reply.is_none()) {
                match input.feed(&frame, voiced, pause) {
                    Ok(true) => {
                        if let Some(turn) = reply.take() {
                            correction = turn.interrupt();
                        }
                        notice = None;
                        hangup = false;
                        s.silence();
                    }
                    Ok(false) => {}
                    Err(error) => {
                        notice = Some(error);
                        input.discard_batch();
                        correction = None;
                    }
                }
            }
        } else {
            thread::sleep(Duration::from_millis(4));
        }
        if ctl.ending() {
            break;
        }

        match input.poll(s.app) {
            Ok(Some(text)) => {
                input = Recognition::default();
                notice = None;
                match Reply::ask(s.app, text, correction.take()) {
                    Ok(turn) => reply = Some(turn),
                    Err(error) => notice = Some(error),
                }
            }
            Ok(None) => {}
            Err(error) => {
                input.discard_batch();
                correction = None;
                notice = Some(error);
            }
        }
        if let Some(turn) = &mut reply {
            match turn.poll(s) {
                Ok(true) => {
                    hangup = turn.hangup;
                    reply = None;
                }
                Ok(false) => {}
                Err(error) => {
                    notice = Some(error);
                    reply = None;
                }
            }
        }

        let playing = s.audio.playing();
        if !playing {
            ctl.status(if let Some(message) = &notice {
                message
            } else if reply.is_some() {
                "正在思考"
            } else if input.busy() && !input.capturing() {
                "正在识别"
            } else {
                "我在听"
            });
        }
        if input.busy() || reply.is_some() || playing {
            idle = Instant::now();
        } else if hangup {
            thread::sleep(Duration::from_millis(120));
            break;
        } else if idle.elapsed() > s.timeout() {
            break;
        }
    }
    Ok(())
}
