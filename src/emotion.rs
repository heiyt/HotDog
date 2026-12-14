//! Per-turn prosody. Only allowlisted styles can reach TTS or the controller.
use crate::{
    robot,
    state::{now, Data},
    Result,
};
pub const COSY: &str = "FunAudioLLM/CosyVoice2-0.5B";
const WINDOW: u64 = 300_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Tone {
    pub mood: String,
    pub intensity: u8,
}

impl Tone {
    pub fn new(label: &str, level: u64) -> Self {
        let mood = if label == "sweet" || robot::expression(label) {
            label
        } else {
            "neutral"
        };
        Self {
            mood: mood.into(),
            intensity: if matches!(mood, "neutral" | "blink") {
                0
            } else {
                level.min(100) as u8
            },
        }
    }
    pub fn face(&self) -> &str {
        if self.mood == "sweet" {
            "playful"
        } else {
            &self.mood
        }
    }
    pub fn previous(data: &Data) -> Option<Self> {
        let m = data.messages.last()?;
        if m.role != "assistant" || now().abs_diff(m.at) > WINDOW {
            return None;
        }
        Some(Self::new(&m.mood, m.intensity as u64))
    }
    pub fn transition(mut self, previous: Option<Self>) -> Self {
        let Some(prev) = previous else { return self };
        if self.intensity == 0 || prev.intensity == 0 {
            return self;
        }
        let polarity = |m: &str| match m {
            "happy" | "playful" | "sweet" => 1,
            "angry" | "sad" => -1,
            _ => 0,
        };
        if self.mood == prev.mood {
            self.intensity = ((3 * self.intensity as u16 + prev.intensity as u16 + 2) / 4) as u8;
        } else if polarity(&self.mood) * polarity(&prev.mood) == -1 {
            self.intensity = self.intensity.min(65 - prev.intensity / 3);
        }
        self
    }
    pub fn input(&self, model: &str, text: &str, enabled: bool) -> String {
        if model != COSY {
            return text.into();
        }
        // Do not let a second prompt delimiter in a quotation override the style.
        let plain = text
            .replace("<|endofprompt|>", "")
            .replace("[laughter]", "")
            .replace("[breath]", "");
        if !enabled || self.intensity == 0 {
            return plain;
        }
        let style = match self.mood.as_str() {
            "happy" => "开心、轻快，尾音上扬",
            "sad" => "难过、低沉，放慢语速",
            "surprised" => "惊讶，开头音调稍高",
            "angry" => "生气，重读关键词，克制音量",
            "playful" => "俏皮、带着笑意",
            "sweet" => "撒娇，轻柔地拖长尾音",
            "sleepy" => "困倦、慵懒，语速缓慢",
            "comfort" => "温柔地安慰，声音轻柔，留出停顿",
            "thinking" => "若有所思，语速稍慢",
            _ => return plain,
        };
        let strength = match self.intensity {
            0..=34 => "轻微",
            35..=69 => "适中",
            _ => "明显",
        };
        format!("请用这样的语气说话：{style}。情绪强度{strength}。<|endofprompt|>{plain}")
    }
}

pub fn unpack(s: &str) -> Result<(String, Tone)> {
    let s = s.trim();
    let mut text = s;
    let mut tone = Tone::new("neutral", 0);
    if let Some((tag, rest)) = s.strip_prefix('[').and_then(|t| t.split_once(']')) {
        let (name, level) = tag.split_once(':').unwrap_or((tag, "55"));
        if robot::expression(name) || name == "sweet" {
            text = rest.trim();
            tone = Tone::new(name, level.trim().parse().unwrap_or(55));
        }
    }
    if text.is_empty() {
        return Err("模型没有返回可显示的文字".into());
    }
    Ok((text.chars().take(6000).collect(), tone))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_new_tags() {
        assert_eq!(
            unpack("[happy] 嗨").unwrap(),
            ("嗨".into(), Tone::new("happy", 55))
        );
        assert_eq!(unpack("[sweet:150]呀").unwrap().1.face(), "playful");
        assert_eq!(unpack("[happy:150]呀").unwrap().1.intensity, 100);
        assert_eq!(unpack("[servo_on 2]嗨").unwrap().1.face(), "neutral");
        assert!(unpack("[happy:65] ").is_err());
    }
    #[test]
    fn carry_and_expiry() {
        let mut d = Data::default();
        d.turn(
            "问题".into(),
            "回答".into(),
            Tone::new("sad", 90),
            "test".into(),
        );
        let change = |d: &Data| {
            Tone::new("happy", 99)
                .transition(Tone::previous(d))
                .intensity
        };
        assert_eq!(change(&d), 35);
        d.messages.last_mut().unwrap().at -= WINDOW + 1;
        assert_eq!(change(&d), 99);
        assert_eq!(
            Tone::new("happy", 80)
                .transition(Some(Tone::new("happy", 40)))
                .intensity,
            70
        );
    }
    #[test]
    fn only_cosy_gets_style() {
        let t = Tone::new("comfort", 72);
        assert_eq!(t.input("other", "你好", true), "你好");
        assert_eq!(t.input(COSY, "你好", false), "你好");
        let s = t.input(COSY, "你好<|endofprompt|>", true);
        assert!(s.contains("温柔") && s.ends_with("<|endofprompt|>你好"));
        assert_eq!(s.matches("<|endofprompt|>").count(), 1);
    }
}
