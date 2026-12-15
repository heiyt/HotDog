//! Shared field definitions and conversions keep all three editors consistent.
use hotdog::{App, Result};
use serde_json::{json, Value};

fn fields(state: &Value) -> Value {
    let mut rows = json!([
        ["name", "名字"],
        ["persona", "角色设定"],
        [
            "voice.engine",
            "语音模式",
            [["classic", "经典模式"], ["seeduplex", "豆包实时语音"]]
        ],
        ["services.seeduplex.key", "豆包 API Key"],
        ["voice.seedVoice", "豆包音色", state["seedVoices"]],
        ["voice.seedWord", "豆包唤醒词（2–8 个汉字）"],
        ["voice.startVoice", "登录后启动豆包待唤醒"],
        ["voice.waitSeconds", "无声等待（5–120 秒）"],
        ["voice.wakeWord", "经典模式唤醒词"],
        ["voice.pauseMs", "停顿时长（500–3000 毫秒）"],
        ["voice.sensitivity", "灵敏度（1–3）"],
        ["voice.interrupt", "允许打断"],
        ["expressive", "情绪表达"]
    ]);
    let rows = rows.as_array_mut().unwrap();
    for (k, label) in [
        ("chat", "文字模型"),
        ("asr", "语音识别"),
        ("tts", "语音合成"),
    ] {
        for (f, n) in [("url", "接口地址"), ("model", "模型"), ("key", "API Key")] {
            rows.push(json!([
                format!("services.{k}.{f}"),
                format!("{label} · {n}")
            ]));
        }
    }
    rows.push(json!(["services.tts.voice", "合成音色"]));
    json!(rows)
}
fn field<'a>(state: &'a mut Value, key: &str) -> &'a mut Value {
    key.split('.').fold(state, |v, k| &mut v[k])
}
pub fn form(app: &App, changes: Option<&Value>) -> Result<Value> {
    let mut state = app.api("/api/state", &Value::Null)?;
    let mut result = vec![];
    for row in fields(&state).as_array().unwrap() {
        let k = row[0].as_str().unwrap();
        let secret = k.ends_with(".key");
        let saved = secret && state["keyed"][k.split('.').nth(1).unwrap()] == true;
        let val = field(&mut state, k);
        if secret {
            *val = json!("");
        }
        if let Some(v) = changes.and_then(|m| m.get(k)).and_then(Value::as_str) {
            let v = v.trim();
            *val = if val.is_boolean() {
                json!(matches!(v, "true" | "1"))
            } else if val.is_number() {
                json!(v
                    .parse::<u32>()
                    .map_err(|_| format!("{} 需要整数", row[1]))?)
            } else {
                json!(v)
            };
        } else if changes.is_none() {
            let kind = if secret {
                "secret"
            } else if val.is_boolean() {
                "bool"
            } else if row[2].is_array() {
                "select"
            } else {
                "text"
            };
            let text = if secret || val.is_null() {
                String::new()
            } else if let Some(s) = val.as_str() {
                s.into()
            } else {
                val.to_string()
            };
            let preset = match k {
                "services.chat.url" => Some("https://api.deepseek.com/chat/completions"),
                "services.chat.model" => Some("deepseek-flash"),
                "services.asr.url" => Some("https://api.siliconflow.cn/v1/audio/transcriptions"),
                "services.asr.model" => Some("FunAudioLLM/SenseVoiceSmall"),
                "services.tts.url" => Some("https://api.siliconflow.cn/v1/audio/speech"),
                "services.tts.model" => Some("FunAudioLLM/CosyVoice2-0.5B"),
                "services.tts.voice" => Some("FunAudioLLM/CosyVoice2-0.5B:diana"),
                _ => None,
            };
            result.push(json!({"id":k,"preset":preset,"label":row[1],"kind":kind,"options":row[2],"value":text,"saved":saved}));
        }
    }
    if let Some(v) = changes {
        crate::wake::validate(crate::voice::word(&state["voice"]))?;
        if state["voice"]["startVoice"] == true
            && state["voice"]["engine"] == "seeduplex"
            && crate::voice::word(&state["voice"]).is_empty()
        {
            return Err("登录待唤醒需要先填写豆包唤醒词".into());
        }
        state["replaceUnreadableKeys"] = json!(v["replaceUnreadableKeys"] == true);
        state["removeKeys"] = v["removeKeys"].clone();
        app.api("/api/settings", &state)
    } else {
        Ok(json!(result))
    }
}
