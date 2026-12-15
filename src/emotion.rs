//! Per-turn prosody. Only allowlisted styles can reach TTS or the controller.
use crate::{
    robot,
    state::{now, Data},
    Result,
};
use std::borrow::Cow;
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

fn tag(raw: &str) -> Option<Tone> {
    let (name, level) = raw.split_once([':', '：']).unwrap_or((raw, "55"));
    let name = name.trim().to_ascii_lowercase();
    if name != "sweet" && !robot::expression(&name) {
        return None;
    }
    let level = level.trim();
    if !level.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(Tone::new(&name, level.parse().unwrap_or(55)))
}

const BRACKETS: [(char, char); 3] = [('[', ']'), ('【', '】'), ('［', '］')];
fn leading(text: &str) -> Option<(&str, Tone)> {
    let (open, close) = BRACKETS.into_iter().find(|&(c, _)| text.starts_with(c))?;
    let (raw, rest) = text.strip_prefix(open)?.split_once(close)?;
    Some((rest.trim_start(), tag(raw)?))
}

fn trailing(text: &str) -> Option<(&str, Tone)> {
    let (open, close) = BRACKETS.into_iter().find(|&(_, c)| text.ends_with(c))?;
    let (rest, raw) = text.strip_suffix(close)?.rsplit_once(open)?;
    Some((rest.trim_end(), tag(raw)?))
}

// The first prefix wins if the model repeats a tag at both ends. Preserve
// quoted examples in the middle of the answer and unrelated square brackets.
pub(crate) fn split_tags(s: &str) -> (Cow<'_, str>, Option<Tone>) {
    let mut text = s.trim();
    let mut tone = None;
    while let Some((rest, found)) = leading(text) {
        tone.get_or_insert(found);
        text = rest;
    }
    while let Some((rest, found)) = trailing(text) {
        tone.get_or_insert(found);
        text = rest.trim_end();
    }
    // A model can insert the tag just before the final punctuation.
    let body = text.trim_end_matches(['。', '？', '！', '…', '.', '?', '!']);
    if body.len() < text.len() {
        let mut plain = body.trim_end();
        while let Some((rest, found)) = trailing(plain) {
            tone.get_or_insert(found);
            plain = rest;
        }
        if plain != body.trim_end() {
            return (Cow::Owned(format!("{plain}{}", &text[body.len()..])), tone);
        }
    }
    (Cow::Borrowed(text), tone)
}

// Without a prefix, the voice style may arrive only in the last SSE chunk.
pub(crate) fn has_prefix(s: &str) -> bool {
    leading(s.trim_start()).is_some()
}

pub fn unpack(s: &str) -> Result<(String, Tone)> {
    let (text, tone) = split_tags(s);
    if text.is_empty() {
        return Err("模型没有返回可显示的文字".into());
    }
    Ok((
        if text.len() <= 6000 {
            text.into_owned()
        } else {
            text.chars().take(6000).collect()
        },
        tone.unwrap_or_else(|| Tone::new("neutral", 0)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_at_either_edge_are_metadata() {
        for raw in [
            "[playful:50]考考我？",
            "考考我？[playful:50]",
            "考考我【playful：50】？",
            "［playful:50］考考我？",
            " 考考我？\n [Playful： 50] ",
            "[playful:50] 考考我？ [sad:80][happy]",
        ] {
            let (text, tone) = unpack(raw).unwrap();
            assert_eq!(text, "考考我？");
            assert_eq!(tone, Tone::new("playful", 50));
            assert!(!tone.input(COSY, &text, true).contains('['));
        }
        assert!(!has_prefix("第一句。第二句。[happy:35]"));
        assert!(has_prefix(" [sad]第一句。"));
        assert_eq!(unpack("[end]再见！[happy:30]").unwrap().0, "[end]再见！");
        for text in [
            "看[1]",
            "说明 [happy:50] 的含义",
            "数组[0]",
            "未知[custom:35]",
            "普通文字[playful:abc]",
        ] {
            assert_eq!(unpack(text).unwrap().0, text);
        }
        assert!(unpack("[happy:70] [playful:20]").is_err());
    }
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
