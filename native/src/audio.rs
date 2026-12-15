//! Device callbacks only move samples. Inference, AEC and network I/O run outside them.
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use hotdog::Result;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use symphonia::core::{audio::SampleBuffer, errors::Error, io::MediaSourceStream, probe::Hint};

pub type Frame = [i16; 320];
const RATE: u32 = 16000;
pub fn power(frame: &[i16]) -> f32 {
    (frame.iter().map(|&s| (s as f32).powi(2)).sum::<f32>() / frame.len().max(1) as f32).sqrt()
        / 32768.
}
pub fn wav(pcm: &[i16]) -> Vec<u8> {
    let n = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(n as usize + 44);
    out.extend(b"RIFF");
    out.extend((n + 36).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend(n.to_le_bytes());
    out.extend(pcm.iter().flat_map(|v| v.to_le_bytes()));
    out
}
pub fn decode(bytes: Vec<u8>) -> Result<(Vec<i16>, u32)> {
    let err = |e: Error| format!("语音解码失败 · {e}");
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut format = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            stream,
            &Default::default(),
            &Default::default(),
        )
        .map_err(err)?
        .format;
    let track = format.default_track().ok_or("找不到音频轨道")?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &Default::default())
        .map_err(err)?;
    let mut pcm = vec![];
    let mut rate = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(err(e)),
        };
        if packet.track_id() != id {
            continue;
        }
        let samples = decoder.decode(&packet).map_err(err)?;
        let spec = *samples.spec();
        let ch = spec.channels.count();
        if !(8000..=192000).contains(&spec.rate)
            || ch == 0
            || ch > 8
            || (rate != 0 && rate != spec.rate)
            || samples.capacity() > 1_000_000
        {
            return Err("音频格式异常".into());
        }
        rate = spec.rate;
        let mut buf = SampleBuffer::<i16>::new(samples.capacity() as u64, spec);
        buf.copy_interleaved_ref(samples);
        pcm.extend(
            buf.samples()
                .chunks_exact(ch)
                .map(|s| (s.iter().map(|&v| v as i32).sum::<i32>() / ch as i32) as i16),
        );
        if pcm.len() > rate as usize * 120 {
            return Err("单次语音过长".into());
        }
    }
    if pcm.is_empty() {
        return Err("没有可播放的语音".into());
    }
    Ok((pcm, rate))
}

// Low-pass FIR before fractional decimation. State spans device callbacks.
struct Sink {
    tx: SyncSender<Frame>,
    frame: Frame,
    pos: usize,
    hz: u32,
    phase: u32,
    ring: [f32; 32],
    head: usize,
    taps: [f32; 31],
}
impl Sink {
    fn new(hz: u32, tx: SyncSender<Frame>) -> Self {
        let cutoff = (7000. / hz as f32).min(0.48);
        let taps = std::array::from_fn(|i| {
            let x = (i as f32 - 15.) * std::f32::consts::PI;
            let sinc = if i == 15 {
                2. * cutoff
            } else {
                (x * 2. * cutoff).sin() / x
            };
            sinc * (0.54 - 0.46 * (i as f32 * std::f32::consts::TAU / 30.).cos())
        });
        Self {
            tx,
            frame: [0; 320],
            pos: 0,
            hz,
            phase: 0,
            ring: [0.; 32],
            head: 0,
            taps,
        }
    }
    fn push(&mut self, v: f32) {
        self.ring[self.head] = v;
        self.head = (self.head + 1) & 31;
        self.phase += RATE;
        while self.phase >= self.hz {
            self.phase -= self.hz;
            let x = self
                .taps
                .iter()
                .enumerate()
                .map(|(i, k)| self.ring[(self.head + 31 - i) & 31] * k)
                .sum::<f32>();
            self.frame[self.pos] = (x * 32768.) as i16;
            self.pos += 1;
            if self.pos == 320 {
                let _ = self.tx.try_send(self.frame);
                self.pos = 0;
            }
        }
    }
}

#[derive(Default)]
struct Playback {
    queue: Mutex<VecDeque<i16>>,
    volume: AtomicU32,
    failed: AtomicBool,
    ticks: AtomicU32,
}
fn input<T: SizedSample>(
    dev: &Device,
    c: &StreamConfig,
    tx: SyncSender<Frame>,
    out: Arc<Playback>,
) -> Result<Stream>
where
    f32: FromSample<T>,
{
    let ch = c.channels as usize;
    let mut sink = Sink::new(c.sample_rate.0, tx);
    dev.build_input_stream(
        c,
        move |data: &[T], _| {
            for samples in data.chunks_exact(ch) {
                sink.push(samples.iter().map(|&s| s.to_sample::<f32>()).sum::<f32>() / ch as f32)
            }
        },
        move |_| out.failed.store(true, Ordering::Relaxed),
        None,
    )
    .map_err(|e| format!("录音设备启动失败 · {e}"))
}
fn output<T: SizedSample + FromSample<i16>>(
    dev: &Device,
    c: &StreamConfig,
    tx: SyncSender<Frame>,
    out: Arc<Playback>,
) -> Result<Stream> {
    let ch = c.channels as usize;
    let mut sink = Sink::new(c.sample_rate.0, tx);
    let failed = out.clone();
    dev.build_output_stream(
        c,
        move |data: &mut [T], _| {
            let mut q = out.queue.try_lock().ok();
            let mut peak = 0u16;
            for row in data.chunks_exact_mut(ch) {
                let s = q.as_mut().and_then(|v| v.pop_front()).unwrap_or(0);
                peak = peak.max(s.unsigned_abs());
                row.fill(T::from_sample(s));
                sink.push(s as f32 / 32768.);
            }
            out.volume
                .store((peak as u32 * 100 / 10000).min(100), Ordering::Relaxed);
            out.ticks.fetch_add(1, Ordering::Relaxed);
        },
        move |_| failed.failed.store(true, Ordering::Relaxed),
        None,
    )
    .map_err(|e| format!("扬声器启动失败 · {e}"))
}
fn device(input: bool) -> Result<Device> {
    let host = cpal::default_host();
    let key = if input {
        "HOTDOG_INPUT"
    } else {
        "HOTDOG_OUTPUT"
    };
    if let Ok(name) = std::env::var(key) {
        let all = if input {
            host.input_devices()
        } else {
            host.output_devices()
        }
        .map_err(|e| e.to_string())?;
        return all
            .into_iter()
            .find(|d| d.name().ok().as_ref() == Some(&name))
            .ok_or(format!("{key} 指定的设备不可用"));
    }
    if input {
        host.default_input_device().ok_or("没有默认麦克风".into())
    } else {
        host.default_output_device().ok_or("没有默认扬声器".into())
    }
}
pub fn devices() -> Result<()> {
    let host = cpal::default_host();
    for (name, list) in [
        ("输入", host.input_devices()),
        ("输出", host.output_devices()),
    ] {
        for d in list.map_err(|e| e.to_string())? {
            println!("{name}  {}", d.name().unwrap_or_default())
        }
    }
    Ok(())
}

pub struct Audio {
    _streams: Vec<Stream>,
    rx: Receiver<Frame>,
    out: Arc<Playback>,
    rate: u32,
    ticks: u32,
    seen: Instant,
    last: Instant,
}
fn processor() -> sonora::AudioProcessing {
    sonora::AudioProcessing::builder()
        .config(sonora::Config {
            echo_canceller: Some(Default::default()),
            noise_suppression: Some(Default::default()),
            ..Default::default()
        })
        .capture_config(sonora::StreamConfig::new(RATE, 1))
        .render_config(sonora::StreamConfig::new(RATE, 1))
        .build()
}
fn clean(apm: &mut sonora::AudioProcessing, mut mic: Frame, reference: &Frame) -> Result<Frame> {
    for (r, m) in reference
        .as_chunks::<160>()
        .0
        .iter()
        .zip(mic.as_chunks_mut::<160>().0)
    {
        let mut tmp = [0; 160];
        apm.process_render_i16(r, &mut tmp)
            .map_err(|e| e.to_string())?;
        apm.process_capture_i16(m, &mut tmp)
            .map_err(|e| e.to_string())?;
        m.copy_from_slice(&tmp);
    }
    Ok(mic)
}
impl Audio {
    pub fn open() -> Result<Self> {
        Self::open_filtered(crate::speaker::Speaker::from_env()?)
    }
    pub(crate) fn open_filtered(mut speaker_gate: Option<crate::speaker::Speaker>) -> Result<Self> {
        let mic = device(true)?;
        let speaker = device(false)?;
        let a = mic
            .default_input_config()
            .map_err(|e| format!("无法打开麦克风 · {e}"))?;
        let b = speaker
            .default_output_config()
            .map_err(|e| format!("无法打开扬声器 · {e}"))?;
        let out = Arc::new(Playback::default());
        let (mt, mr) = sync_channel(32);
        let (rt, rr) = sync_channel(32);
        macro_rules! build {
            ($fun:ident,$dev:ident,$cfg:ident,$tx:ident,$($fmt:ident:$ty:ty),*) => {
                match $cfg.sample_format(){
                    $(SampleFormat::$fmt=>$fun::<$ty>(&$dev,&$cfg.config(),$tx,out.clone())?,)*
                    _=>return Err(format!("不支持的音频设备格式 {:?}",$cfg.sample_format()))
                }
            }
        }
        let play = build!(output,speaker,b,rt,F32:f32,I16:i16,U16:u16,I32:i32,F64:f64);
        let record = build!(input,mic,a,mt,F32:f32,I16:i16,U16:u16,I32:i32,F64:f64);
        for s in [&play, &record] {
            s.play().map_err(|e| e.to_string())?
        }
        let (tx, rx) = sync_channel(50);
        std::thread::spawn(move || {
            let mut apm = processor();
            while let Ok(m) = mr.recv() {
                let reference = rr.try_recv().unwrap_or([0; 320]);
                let Ok(mut frame) = clean(&mut apm, m, &reference) else {
                    break;
                };
                if let Some(gate) = &mut speaker_gate {
                    match gate.filter(frame) {
                        Ok(filtered) => frame = filtered,
                        Err(e) => {
                            eprintln!("声纹验证失败 · {e}");
                            break;
                        }
                    }
                }
                if matches!(
                    tx.try_send(frame),
                    Err(std::sync::mpsc::TrySendError::Disconnected(_))
                ) {
                    break;
                }
            }
        });
        Ok(Self {
            _streams: vec![record, play],
            rx,
            out,
            rate: b.sample_rate().0,
            ticks: 0,
            seen: Instant::now(),
            last: Instant::now(),
        })
    }
    #[cfg(test)]
    pub fn simulated(pcm: Vec<i16>) -> (Self, Arc<AtomicU32>) {
        let (tx, rx) = sync_channel(4);
        let out = Arc::new(Playback::default());
        let played = Arc::new(AtomicU32::new(0));
        let speaker = out.clone();
        let count = played.clone();
        std::thread::spawn(move || {
            let frames = pcm.as_chunks::<320>().0;
            for i in 0..3000 {
                if tx.send(frames.get(i).copied().unwrap_or([0; 320])).is_err() {
                    break;
                }
                let mut q = speaker.queue.lock().unwrap();
                let n = q.len().min(480);
                q.drain(..n);
                drop(q);
                count.fetch_add(n as u32, Ordering::Relaxed);
                speaker.ticks.fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        (
            Self {
                _streams: vec![],
                rx,
                out,
                rate: 24000,
                ticks: 0,
                seen: Instant::now(),
                last: Instant::now(),
            },
            played,
        )
    }
    pub fn read(&mut self) -> Result<Option<Frame>> {
        let ticks = self.out.ticks.load(Ordering::Relaxed);
        if ticks != self.ticks {
            self.seen = Instant::now();
            self.ticks = ticks;
        }
        if self.out.failed.load(Ordering::Relaxed) || self.seen.elapsed().as_secs() > 2 {
            return Err("音频设备已断开".into());
        }
        match self.rx.try_recv() {
            Ok(f) => {
                self.last = Instant::now();
                Ok(Some(f))
            }
            Err(std::sync::mpsc::TryRecvError::Empty)
                if self.last.elapsed() < Duration::from_secs(3) =>
            {
                Ok(None)
            }
            _ => Err("麦克风输入中断".into()),
        }
    }
    pub fn clear_input(&mut self) {
        while self.rx.try_recv().is_ok() {}
        self.last = Instant::now();
    }
    pub fn stop(&self) {
        self.out.queue.lock().unwrap().clear();
        self.out.volume.store(0, Ordering::Relaxed);
    }
    pub fn playing(&self) -> bool {
        !self.out.queue.lock().unwrap().is_empty()
    }
    pub fn level(&self) -> u32 {
        self.out.volume.load(Ordering::Relaxed)
    }
    pub fn enqueue(&self, pcm: &[i16], rate: u32) -> Result<()> {
        let hz = self.rate as usize;
        let n = pcm.len() * hz / rate as usize;
        let data = (0..n)
            .map(|i| {
                let x = i * rate as usize;
                let j = x / hz;
                let a = pcm[j] as f32;
                let b = *pcm.get(j + 1).unwrap_or(&pcm[j]) as f32;
                (a + (b - a) * ((x % hz) as f32 / hz as f32)) as i16
            })
            .collect::<Vec<_>>();
        let mut q = self.out.queue.lock().unwrap();
        if q.len() + n > hz * 120 {
            return Err("播放队列积压".into());
        }
        q.extend(data);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wave_roundtrip() {
        let src: Vec<i16> = (-3200..3200).collect();
        assert_eq!(decode(wav(&src)).unwrap(), (src, 16000));
        assert!(decode(vec![1, 2, 3]).is_err());
    }
    #[test]
    fn device_clock() {
        for hz in [44100, 48000, 16000, 96000] {
            let (tx, rx) = sync_channel(51);
            let mut sink = Sink::new(hz, tx);
            for _ in 0..hz {
                sink.push(0.1)
            }
            assert_eq!(rx.try_iter().count(), 50);
        }
        let mut apm = processor();
        for _ in 0..50 {
            assert_eq!(clean(&mut apm, [0; 320], &[0; 320]).unwrap(), [0; 320]);
        }
    }
}
