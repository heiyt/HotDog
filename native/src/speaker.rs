//! Optional local speaker matching. Never send the reference clip to a provider.
use crate::{
    audio::{self, Frame},
    wake::Filterbank,
};
use hotdog::Result;
use rten::Model;
use rten_tensor::Tensor;
use std::{collections::VecDeque, path::Path};

pub struct Speaker {
    model: Model,
    bank: Filterbank,
    reference: Vec<f32>,
    history: VecDeque<Frame>,
    allowed: VecDeque<Frame>,
}
impl Speaker {
    pub fn configured() -> Result<Option<Self>> {
        let Some(file) = std::env::var_os("HOTDOG_SPEAKER_WAV") else {
            return Ok(None);
        };
        let model = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("campplus.onnx");
        if !model.is_file() {
            return Err("已开启声纹筛选，请先将可选的 campplus.onnx 放到程序旁边".into());
        }
        if !std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= 2_000_000) {
            return Err("声纹样本文件不可读或过大".into());
        }
        let (pcm, hz) = audio::decode(std::fs::read(file).map_err(|e| e.to_string())?)?;
        if hz != 16000 || !(32000..=128000).contains(&pcm.len()) || audio::power(&pcm) < 0.003 {
            return Err("请提供 2–8 秒、16 kHz 的清晰人声样本".into());
        }
        Self::new(&model, pcm).map(Some)
    }
    pub fn new(model: &Path, clip: Vec<i16>) -> Result<Self> {
        let model = Model::load_file(model).map_err(|e| format!("无法加载声纹模型 · {e}"))?;
        let mut speaker = Self {
            model,
            bank: Filterbank::new(),
            reference: vec![],
            history: VecDeque::from(vec![[0; 320]; 15]),
            allowed: VecDeque::new(),
        };
        speaker.reference = speaker.embed(&clip)?;
        Ok(speaker)
    }
    fn embed(&self, samples: &[i16]) -> Result<Vec<f32>> {
        // CAM pools 100 time steps after stride 2. Repeat shorter speech
        // windows to avoid skewing the statistics with artificial silence.
        let padded = samples
            .iter()
            .copied()
            .cycle()
            .take(samples.len().max(32240))
            .collect::<Vec<_>>();
        let mut data = self.bank.features(&padded);
        let n = data.len() / 80;
        if n < 38 {
            return Err("用于声纹比对的语音太短".into());
        }
        let mut mean = [0.; 80];
        for (i, v) in data.iter().enumerate() {
            mean[i % 80] += v / n as f32
        }
        for (i, v) in data.iter_mut().enumerate() {
            *v -= mean[i % 80]
        }
        let out = self
            .model
            .run_one(Tensor::from_data(&[1, n, 80], data).into(), None)
            .map_err(|e| e.to_string())?;
        let mut v = out.into_tensor::<f32>().ok_or("声纹计算失败")?.into_data();
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if v.len() != 192 || !norm.is_finite() || norm < 0.00001 {
            return Err("声纹特征无效".into());
        }
        for y in &mut v {
            *y /= norm
        }
        Ok(v)
    }
    fn matches(&self, pcm: &[i16]) -> Result<bool> {
        if audio::power(pcm) < 0.001 {
            return Ok(false);
        }
        let vector = self.embed(pcm)?;
        Ok(vector
            .iter()
            .zip(&self.reference)
            .map(|(a, b)| a * b)
            .sum::<f32>()
            >= 0.36)
    }
    // 400 ms classified in a one-second context. All frames have equal
    // delay. Unknown blocks stay silent, including during startup.
    pub fn filter(&mut self, frame: Frame) -> Result<Frame> {
        self.history.push_back(frame);
        if self.history.len() == 50 {
            let samples: Vec<_> = self.history.iter().flatten().copied().collect();
            let ok = self.matches(&samples)?;
            self.allowed.extend(
                self.history
                    .range(15..35)
                    .map(|x| if ok { *x } else { [0; 320] }),
            );
            self.history.drain(..20);
        }
        Ok(self.allowed.pop_front().unwrap_or([0; 320]))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare() {
        let (mut clip, _) =
            audio::decode(include_bytes!("../../tests/voice-fixture.wav").to_vec()).unwrap();
        clip.truncate(16000);
        let mut s = Speaker::new(Path::new("../audio/campplus.onnx"), clip.clone()).unwrap();
        assert!(s.matches(&clip).unwrap());
        assert!(!s.matches(&[0; 16000]).unwrap());
        let mut out = vec![];
        for f in clip.as_chunks::<320>().0 {
            out.push(s.filter(*f).unwrap())
        }
        for _ in 0..34 {
            out.push(s.filter([0; 320]).unwrap())
        }
        assert!(out[..34].iter().flatten().all(|x| *x == 0));
        assert!(out[34..].iter().flatten().any(|x| *x != 0));
        assert!(s.allowed.len() < 20);
    }
}
