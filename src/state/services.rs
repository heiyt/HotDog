//! Provider configuration, including the order of existing encrypted key slots.
use super::{AsrProvider, VoiceSettings};
use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

// Persisted indices are append-only. Old profiles have four override flags.
pub(crate) const SERVICE_IDS: [&str; 5] = ["chat", "asr", "tts", "seeduplex", "doubaoAsr"];
pub(crate) type ServiceFlags = [bool; SERVICE_IDS.len()];
const SEED_SLOT: &str = "seeduplex:v1";
const DOUBAO_ASR_SLOT: &str = "doubaoAsr:v1";

// Profiles with no new override remain readable by the previous release.
pub(super) fn write_flags<S: serde::Serializer>(
    flags: &ServiceFlags,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    let len = if flags[4] { flags.len() } else { 4 };
    flags[..len].serialize(serializer)
}

pub(super) fn read_flags<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<ServiceFlags, D::Error> {
    let mut flags = Vec::<bool>::deserialize(d)?;
    if flags.len() == 4 {
        flags.push(false);
    }
    flags
        .try_into()
        .map_err(|_| serde::de::Error::custom("服务配置标记无效"))
}

#[derive(Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Endpoint {
    pub url: String,
    pub model: String,
    pub voice: String,
    #[serde(skip_serializing)]
    pub key: String,
}

impl Endpoint {
    pub fn check(&self, speech: bool) -> Result<()> {
        if self.url.is_empty() {
            return Ok(());
        }
        let parsed = url::Url::parse(&self.url).map_err(|_| "请输入完整接口地址")?;
        let local = matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if !(parsed.scheme() == "https" || (parsed.scheme() == "http" && local))
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err("接口仅支持 HTTPS 或本机 HTTP，地址里不要放密钥或查询参数".into());
        }
        if self.model.trim().is_empty() || (speech && self.voice.trim().is_empty()) {
            return Err("请填写模型名称，语音合成还需要音色名称".into());
        }
        if self.key.chars().any(|c| c.is_control()) {
            return Err("密钥不能包含控制字符".into());
        }
        Ok(())
    }
}

// Fixed endpoints never share a key implicitly, even for the same vendor.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct DoubaoCredentials {
    #[serde(skip_serializing)]
    pub key: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Services {
    pub chat: Endpoint,
    pub asr: Endpoint,
    pub tts: Endpoint,
    pub seeduplex: DoubaoCredentials,
    pub doubao_asr: DoubaoCredentials,
}

impl Services {
    pub(super) fn check(&self, voice: &VoiceSettings) -> Result<()> {
        for (name, service) in [
            ("Seeduplex", &self.seeduplex),
            ("豆包流式识别", &self.doubao_asr),
        ] {
            if !service.key.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(format!("请检查{name}密钥，直接粘贴 API Key，不要加 Bearer"));
            }
        }
        self.chat.check(false)?;
        if voice.asr_provider == AsrProvider::File {
            self.asr.check(false)?;
        }
        self.tts.check(true)
    }

    pub fn merge_keys(&mut self, old: &Self) {
        for (new, prev) in [
            (&mut self.seeduplex, &old.seeduplex),
            (&mut self.doubao_asr, &old.doubao_asr),
        ] {
            new.key = new.key.trim().to_owned();
            if new.key.is_empty() {
                new.key.clone_from(&prev.key);
            }
        }
        for (new, prev) in [
            (&mut self.chat, &old.chat),
            (&mut self.asr, &old.asr),
            (&mut self.tts, &old.tts),
        ] {
            new.url = new.url.trim().to_string();
            if new.url == prev.url && new.key.is_empty() {
                new.key = prev.key.clone()
            }
            if new.url.is_empty() {
                new.key.clear()
            }
        }
    }

    pub(crate) fn updated(&self, request: &Value, voice: &VoiceSettings) -> Result<Self> {
        let input = &request["services"];
        let mut next: Self = serde_json::from_value(input.clone()).map_err(|_| "请检查接口配置")?;
        // Older editors omit services they do not support. Omission should
        // never discard an inactive provider or copy its key to a new URL.
        for (id, new, old) in [
            ("chat", &mut next.chat, &self.chat),
            ("asr", &mut next.asr, &self.asr),
            ("tts", &mut next.tts, &self.tts),
        ] {
            if input.get(id).is_none() {
                new.clone_from(old);
            }
        }
        if next.chat.url.trim().is_empty()
            && (!next.chat.key.is_empty() || !next.chat.model.is_empty())
        {
            return Err("对话接口地址为空，请选择 DeepSeek 预设，或清空这一组设置".into());
        }
        for (name, endpoint) in [("语音识别", &next.asr), ("语音合成", &next.tts)] {
            if endpoint.url.trim().is_empty() && !endpoint.key.trim().is_empty() {
                return Err(format!("请先填写{name}接口地址，再保存密钥"));
            }
        }
        next.merge_keys(self);
        let keys = [
            &mut next.chat.key,
            &mut next.asr.key,
            &mut next.tts.key,
            &mut next.seeduplex.key,
            &mut next.doubao_asr.key,
        ];
        for (id, key) in SERVICE_IDS.into_iter().zip(keys) {
            if request["removeKeys"][id] == true {
                key.clear();
            }
        }
        if voice.asr_provider != AsrProvider::File && next.asr != self.asr {
            // Even an inactive provider must not store a new URL containing a secret.
            next.asr.check(false)?;
        }
        next.check(voice)?;
        Ok(next)
    }

    pub(super) fn secrets(&self) -> Vec<(&str, &str)> {
        let mut keys = Vec::with_capacity(SERVICE_IDS.len());
        for p in [&self.chat, &self.asr, &self.tts] {
            keys.push((p.url.as_str(), p.key.as_str()));
        }
        // Keep the fourth slot even for a standalone streaming ASR key.
        // Desktop preset filtering uses the same indices as SERVICE_IDS.
        if !self.seeduplex.key.is_empty() || !self.doubao_asr.key.is_empty() {
            keys.push((SEED_SLOT, &self.seeduplex.key));
        }
        if !self.doubao_asr.key.is_empty() {
            keys.push((DOUBAO_ASR_SLOT, &self.doubao_asr.key));
        }
        keys
    }

    pub(super) fn restore(&mut self, bytes: &[u8]) -> Result<()> {
        let values: Vec<(String, String)> =
            serde_json::from_slice(bytes).map_err(|_| "密钥数据无效")?;
        // Check the whole envelope first. A missing slot is valid for old
        // profiles, but an unfamiliar label must not restore a different key.
        if !(3..=SERVICE_IDS.len()).contains(&values.len())
            || values.get(3).is_some_and(|v| v.0 != SEED_SLOT)
            || values.get(4).is_some_and(|v| v.0 != DOUBAO_ASR_SLOT)
        {
            return Err("密钥数据无效".into());
        }
        let mut values = values.into_iter();
        for (ep, (url, key)) in [&mut self.chat, &mut self.asr, &mut self.tts]
            .into_iter()
            .zip(&mut values)
        {
            if ep.url == url && !url.is_empty() {
                ep.key = key;
            }
        }
        for (fixed, (_, key)) in [&mut self.seeduplex, &mut self.doubao_asr]
            .into_iter()
            .zip(values)
        {
            fixed.key = key;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::App;
    use serde_json::json;
    use std::fs;

    #[test]
    fn asr_switch_preserves_both_providers_and_blocks_wrong_transport() {
        let dir = std::env::temp_dir().join(crate::token());
        let open = || {
            App::with_vault(
                &dir,
                Some(Box::new(|_, data| {
                    Ok(data.iter().map(|b| b ^ 91).collect())
                })),
            )
            .unwrap()
        };
        let app = open();
        let old = json!({
            "name":"热狗", "persona":"简洁", "voice":{"engine":"classic"},
            "services":{
                "asr":{"url":"https://example.org/v1/audio/transcriptions","model":"test","key":"test-file"},
                "seeduplex":{"key":"test-duplex"}
            }
        });
        let saved = app.api("/api/settings", &old).unwrap();
        assert_eq!(saved["voice"]["asrProvider"], "file");
        assert!(app.doubao_asr_key().is_err());
        drop(app);
        let path = dir.join("state.json");
        let legacy: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(legacy["local_services"], json!([false, true, false, true]));

        let app = open();
        let mut update = json!({
            "name":"热狗", "persona":"简洁", "voice":{"asrProvider":"doubao"}, "services":{}
        });
        app.api("/api/settings", &update).unwrap();
        assert!(app.doubao_asr_key().is_err()); // Never reuse Seeduplex.
        assert!(app.transcribe(&[]).unwrap_err().contains("豆包流式识别"));
        update["services"]["doubaoAsr"] = json!({"key":"  test-stream  "});
        let state = app.api("/api/settings", &update).unwrap();
        assert_eq!(app.doubao_asr_key().unwrap(), "test-stream");
        assert_eq!(state["keyed"]["asr"], true);
        assert_eq!(state["keyed"]["doubaoAsr"], true);
        assert!(!state.to_string().contains("test-"));
        assert!(!fs::read_to_string(&path).unwrap().contains("test-"));
        drop(app);

        let app = open();
        assert_eq!(app.doubao_asr_key().unwrap(), "test-stream");
        update["services"] = json!({});
        update["voice"] = json!({"pauseMs":950});
        let state = app.api("/api/settings", &update).unwrap();
        assert_eq!(state["voice"]["asrProvider"], "doubao");
        update["voice"] = json!({"asrProvider":"unknown"});
        assert!(app.api("/api/settings", &update).is_err());
        update["voice"] = json!({"engine":"seeduplex"});
        app.api("/api/settings", &update).unwrap();
        assert!(app.doubao_asr_key().is_err());
        assert_eq!(app.seed_config().unwrap().0, "test-duplex");
        update["voice"] = json!({"asrProvider":"file"});
        let state = app.api("/api/settings", &update).unwrap();
        assert_eq!(state["voice"]["engine"], "seeduplex");
        assert_eq!(state["voice"]["pauseMs"], 950);
        update["voice"] = json!({"engine":"classic"});
        app.api("/api/settings", &update).unwrap();
        assert!(app.doubao_asr_key().is_err());
        let services = app.store.lock().unwrap().data.services.clone();
        assert_eq!(services.asr.key, "test-file");
        assert_eq!(services.doubao_asr.key, "test-stream");
        assert_eq!(services.seeduplex.key, "test-duplex");
        drop(app);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn asr_corrupt_or_mislabelled_vault_does_not_partially_restore() {
        let mut settings = Services::default();
        let invalid = json!([
            ["", ""],
            ["", ""],
            ["", ""],
            [SEED_SLOT, "test-seed"],
            ["unknown", "test-stream"]
        ]);
        assert!(settings.restore(invalid.to_string().as_bytes()).is_err());
        assert!(settings.seeduplex.key.is_empty());
        assert!(settings.doubao_asr.key.is_empty());
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn asr_desktop_override_and_removal_survive_provider_defaults() {
        let dir = std::env::temp_dir().join(crate::token());
        fs::create_dir(&dir).unwrap();
        let defaults = json!({"doubaoAsr":{"key":"test-preset"}});
        fs::write(dir.join("providers.json"), defaults.to_string()).unwrap();
        let app = App::new(&dir).unwrap();
        let mut update = json!({
            "name":"热狗", "persona":"简洁", "voice":{"asrProvider":"doubao"},
            "services":{"seeduplex":{"key":"test-duplex"}}
        });
        app.api("/api/settings", &update).unwrap();
        assert_eq!(app.doubao_asr_key().unwrap(), "test-preset");
        // A key supplied only by providers.json must not change the saved
        // credential format or get copied into the encrypted UI settings.
        let path = dir.join("state.json");
        let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["local_services"], json!([false, false, false, true]));
        let bytes: Vec<u8> = serde_json::from_value(saved["sealed_keys"].clone()).unwrap();
        let decoded = crate::credentials::vault(&dir)(false, &bytes).unwrap();
        let keys: Vec<(String, String)> = serde_json::from_slice(&decoded).unwrap();
        assert_eq!(keys.len(), 4);
        assert_eq!(keys[3].1, "test-duplex");
        update["services"]["doubaoAsr"] = json!({"key":"Bearer invalid"});
        assert!(app.api("/api/settings", &update).is_err());
        assert_eq!(app.doubao_asr_key().unwrap(), "test-preset");
        update["services"]["doubaoAsr"] = json!({"key":"test-local"});
        app.api("/api/settings", &update).unwrap();
        drop(app);

        let app = App::new(&dir).unwrap();
        assert_eq!(app.doubao_asr_key().unwrap(), "test-local");
        update["services"] = json!({});
        update["removeKeys"] = json!({"doubaoAsr":true});
        let state = app.api("/api/settings", &update).unwrap();
        assert_eq!(state["keyed"]["doubaoAsr"], false);
        drop(app);
        assert!(App::new(&dir).unwrap().doubao_asr_key().is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
