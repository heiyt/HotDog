use crate::emotion::Tone;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

impl Message {
    // Older profiles may contain unlabelled demo replies. Keep them out of model context.
    pub fn is_local_reply(&self) -> bool {
        self.role == "assistant"
            && (matches!(self.source.as_str(), "离线演示" | "本地记忆")
                || (self.source.is_empty()
                    && (self.text.contains("我现在用本地规则演示对话")
                        || self.text.starts_with("收到啦。当前是离线演示")
                        || self.text.starts_with("我的记忆里有这些内容：")
                        || self.text.starts_with("还没有保存的记忆。试试说")
                        || matches!(
                            self.text.as_str(),
                            "先歇一会儿吧。我在这里陪你。"
                                | "听到这个好消息，我也想笑了！"
                                | "好呀，眨一下眼睛。"
                                | "好，我把它放进记忆里了。"
                        ))))
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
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

// The realtime endpoint is fixed by the transport. Its key never enters
// serialized UI state. The app saves it only inside the encrypted vault.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SeedCredentials {
    #[serde(skip_serializing)]
    pub key: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Services {
    pub chat: Endpoint,
    pub asr: Endpoint,
    pub tts: Endpoint,
    pub seeduplex: SeedCredentials,
}

impl Services {
    pub fn check(&self) -> Result<()> {
        if !self.seeduplex.key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("请检查 Seeduplex 密钥，直接粘贴 API Key，不要加 Bearer".into());
        }
        self.chat.check(false)?;
        self.asr.check(false)?;
        self.tts.check(true)
    }
    pub fn merge_keys(&mut self, old: &Self) {
        self.seeduplex.key = self.seeduplex.key.trim().to_owned();
        if self.seeduplex.key.is_empty() {
            self.seeduplex.key.clone_from(&old.seeduplex.key);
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
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Message {
    #[serde(default = "legacy_intensity")]
    pub intensity: u8,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    pub role: String,
    pub text: String,
    pub mood: String,
    pub at: u64,
}

fn legacy_intensity() -> u8 {
    55
}

pub const SEED_VOICES: &[(&str, &str)] = &[
    ("zh_female_vv_uranus_bigtts", "Vivi · 女声（默认）"),
    ("zh_female_xiaohe_uranus_bigtts", "小何 · 女声"),
    ("zh_male_m191_uranus_bigtts", "云舟 · 男声"),
    ("zh_male_taocheng_uranus_bigtts", "小天 · 男声"),
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct VoiceSettings {
    pub engine: String,
    pub start_voice: bool,
    pub seed_word: Option<String>,
    pub seed_voice: String,
    pub wait_seconds: u16,
    pub pause_ms: u16,
    pub wake_word: String,
    pub interrupt: bool,
    pub sensitivity: u8,
}
impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            engine: "classic".into(),
            start_voice: false,
            seed_word: None,
            seed_voice: SEED_VOICES[0].0.into(),
            wait_seconds: 25,
            pause_ms: 1300,
            wake_word: String::new(),
            interrupt: true,
            sensitivity: 2,
        }
    }
}
impl VoiceSettings {
    pub fn validate(&mut self) -> Result<()> {
        if self.engine != "seeduplex" {
            self.start_voice = false;
        }
        if !SEED_VOICES.iter().any(|(id, _)| *id == self.seed_voice) {
            return Err("请选择有效的豆包音色".into());
        }
        if let Some(word) = &self.seed_word {
            if !word.is_empty() && !(2..=8).contains(&word.chars().count()) {
                return Err("豆包唤醒词需要 2–8 个汉字，或留空使用按钮".into());
            }
        }
        if !matches!(self.engine.as_str(), "classic" | "seeduplex") {
            return Err("请选择有效的语音引擎".into());
        }
        self.wake_word = self.wake_word.trim().to_owned();
        if !(5..=120).contains(&self.wait_seconds)
            || !(500..=3000).contains(&self.pause_ms)
            || !(1..=3).contains(&self.sensitivity)
        {
            return Err("等待时间需为 5–120 秒，句末停顿需为 0.5–3 秒".into());
        }
        if !self.wake_word.is_empty()
            && (self
                .wake_word
                .chars()
                .filter(|c| c.is_alphanumeric())
                .count()
                < 2
                || self.wake_word.chars().count() > 24
                || self.wake_word.chars().any(char::is_control))
        {
            return Err("唤醒词需要至少两个汉字、字母或数字，最长 24 字".into());
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub voice: VoiceSettings,
    pub expressive: bool,
    pub brand_version: u8,
    pub persona: String,
    pub name: String,
    pub services: Services,
    pub memories: Vec<String>,
    #[serde(rename = "chatTitle", skip_serializing_if = "Option::is_none")]
    pub chat_title: Option<String>,
    pub messages: Vec<Message>,
    pub mood: String,
}

impl Default for Data {
    fn default() -> Self {
        Self{name:"热狗".into(),persona:"你是温暖、好奇的桌面机器人。用简洁的中文自然交谈，认真倾听，不编造经历，偶尔开个小玩笑。".into(),
             chat_title:None,messages:vec![],memories:vec![],services:Services::default(),mood:"neutral".into(),expressive:true,brand_version:0,voice:VoiceSettings::default()}
    }
}

impl Data {
    pub fn valid_note(note: &str) -> bool {
        !note.is_empty() && !note.contains('\0') && note.chars().count() <= 240
    }

    pub fn remember(&mut self, note: &str) -> Result<()> {
        let note = note.trim();
        if !Self::valid_note(note) {
            return Err("每条记忆需要 1 到 240 个字".into());
        }
        if self.memories.iter().any(|m| m == note) {
            return Ok(());
        }
        if self.memories.len() >= 80 {
            return Err("记忆已满，请先整理现有记忆".into());
        }
        self.memories.push(note.to_owned());
        Ok(())
    }

    pub fn turn(&mut self, question: String, answer: String, tone: Tone, source: String) {
        // An interruption can leave only a user transcript. Never invent an
        // assistant message to fill that gap.
        if !question.is_empty() {
            self.messages.push(Message {
                role: "user".into(),
                intensity: 0,
                source: String::new(),
                text: question,
                mood: String::new(),
                at: now(),
            });
        }
        if !answer.is_empty() {
            self.messages.push(Message {
                role: "assistant".into(),
                source,
                text: answer,
                mood: tone.mood.clone(),
                intensity: tone.intensity,
                at: now(),
            });
        }
        self.mood = tone.mood;
        if self.messages.len() > 400 {
            let mut cut = self.messages.len() - 400;
            if self.messages[cut - 1].role == "user" && self.messages[cut].role == "assistant" {
                cut += 1;
            }
            self.messages.drain(..cut);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SavedChat {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    messages: Vec<Message>,
}

const TITLE_LIMIT: usize = 48;

// Only the disk envelope contains encrypted material. The UI receives Data.
#[derive(Serialize, Deserialize)]
struct Disk<T> {
    #[serde(flatten)]
    data: T,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sealed_keys: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    chats: Vec<SavedChat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    memory_base: Option<Vec<String>>,
    // Per-service UI overrides. Even an explicitly cleared key overrides a preset.
    #[serde(default)]
    local_services: [bool; 4],
}
pub type Vault = Box<dyn Fn(bool, &[u8]) -> Result<Vec<u8>> + Send + Sync>;

impl Services {
    fn secrets(&self) -> Vec<(&str, &str)> {
        let mut keys = Vec::with_capacity(4);
        for p in [&self.chat, &self.asr, &self.tts] {
            keys.push((p.url.as_str(), p.key.as_str()));
        }
        if !self.seeduplex.key.is_empty() {
            keys.push(("seeduplex:v1", &self.seeduplex.key));
        }
        keys
    }
    fn restore(&mut self, bytes: &[u8]) -> Result<()> {
        let mut values: Vec<(String, String)> =
            serde_json::from_slice(bytes).map_err(|_| "密钥数据无效")?;
        // Existing installations have exactly three endpoint/key pairs.
        if values.len() == 4 && values[3].0 == "seeduplex:v1" {
            self.seeduplex.key = values.pop().unwrap().1;
        }
        if values.len() != 3 {
            return Err("密钥数据无效".into());
        }
        for (ep, (url, key)) in [&mut self.chat, &mut self.asr, &mut self.tts]
            .into_iter()
            .zip(values)
        {
            if ep.url == url && !url.is_empty() {
                ep.key = key
            }
        }
        Ok(())
    }
}

pub struct Store {
    pub data: Data,
    chats: Vec<SavedChat>,
    pub(crate) memory_base: Option<Vec<String>>,
    vault: Option<Vault>,
    sealed_keys: Vec<u8>,
    local_services: [bool; 4],
    legacy_key: bool,
    desktop: bool,
    pub key_error: bool,
    pub path: PathBuf,
    _lock: fs::File,
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = fs::read(path).map_err(|_| format!("读取失败：{}", path.display()))?;
    serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes))
        .map_err(|e| format!("{} 格式错误，请检查第 {} 行", path.display(), e.line()))
}

// Keep the old file intact until serialization, flushing and syncing succeed.
// A unique sibling avoids clobbering an existing temporary file or symlink.
pub(crate) fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<fs::File>) -> io::Result<()>,
) -> io::Result<()> {
    let tmp = path.with_extension(crate::token());
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut out = BufWriter::new(opts.open(&tmp)?);
    let result = (|| {
        write(&mut out)?;
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

impl Store {
    pub fn open(dir: &Path, vault: Option<Vault>) -> Result<Self> {
        fs::create_dir_all(dir).map_err(|_| "无法创建热狗数据目录")?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(".hotdog.lock"))
            .map_err(|_| "无法打开数据目录锁")?;
        lock.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => {
                "数据目录已被占用，请先退出另一个热狗，或用 --data-dir 指定不同目录".to_owned()
            }
            fs::TryLockError::Error(e) => format!("无法锁定数据目录：{e}"),
        })?;
        let path = dir.join("state.json");
        let Disk {
            mut data,
            chats,
            memory_base,
            sealed_keys,
            local_services,
        }: Disk<Data> = if path.try_exists().map_err(|_| "无法检查历史记录")? {
            read_json(&path)?
        } else {
            Disk {
                data: Data::default(),
                chats: vec![],
                memory_base: None,
                sealed_keys: vec![],
                local_services: [false; 4],
            }
        };
        if data.brand_version == 0 {
            if data.name == "小薇" {
                data.name = "热狗".into()
            }
            data.brand_version = 1;
        }
        let desktop = vault.is_none();
        #[cfg(any(windows, target_os = "linux"))]
        let vault = Some(vault.unwrap_or_else(|| crate::credentials::vault(dir)));
        let mut key_error = false;
        if let Some(transform) = &vault {
            if !sealed_keys.is_empty() {
                key_error = transform(false, &sealed_keys)
                    .and_then(|b| data.services.restore(&b))
                    .is_err();
            }
        }
        let cfg = dir.join("providers.json");
        if desktop && cfg.try_exists().map_err(|_| "无法检查 providers.json")? {
            let defaults: Services = read_json(&cfg)?;
            if !local_services[0] {
                data.services.chat = defaults.chat
            }
            if !local_services[1] {
                data.services.asr = defaults.asr
            }
            if !local_services[2] {
                data.services.tts = defaults.tts
            }
            if !local_services[3] {
                data.services.seeduplex = defaults.seeduplex
            }
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        let legacy_key = false;
        #[cfg(any(windows, target_os = "linux"))]
        let mut legacy_key = false;
        #[cfg(any(windows, target_os = "linux"))]
        if desktop
            && !local_services[3]
            && data.voice.start_voice
            && data.voice.engine == "seeduplex"
            && data.services.seeduplex.key.is_empty()
        {
            match crate::credentials::read_key(dir) {
                Ok(Some(k)) => {
                    data.services.seeduplex.key = k;
                    legacy_key = true
                }
                Ok(None) => (),
                Err(_) => key_error = true,
            }
        }
        data.services.check()?;
        data.voice.validate()?;
        Ok(Self {
            data,
            chats,
            memory_base,
            vault,
            sealed_keys,
            local_services,
            legacy_key,
            desktop,
            key_error,
            path,
            _lock: lock,
        })
    }
    pub fn chat_list(&self) -> serde_json::Value {
        let items = self.chats.iter().rev().filter_map(|chat| {
            let last = chat.messages.last()?;
            let title = chat.title.clone().unwrap_or_else(|| {
                let first = chat
                    .messages
                    .iter()
                    .find(|m| m.role == "user")
                    .unwrap_or(last);
                first.text.chars().take(TITLE_LIMIT).collect()
            });
            Some(serde_json::json!({"id":chat.id,"title":title,"at":last.at}))
        });
        serde_json::Value::Array(items.collect())
    }

    fn chat_index(&self, id: &str) -> Result<usize> {
        self.chats
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| "聊天已改变，请重新打开列表".into())
    }

    pub fn rename_chat(&mut self, id: &str, title: &str) -> Result<()> {
        let title = title.trim();
        if title.is_empty()
            || title.chars().nth(TITLE_LIMIT).is_some()
            || title
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err("聊天标题需为单行文字，长度为 1 到 48 个字".into());
        }
        let index = self.chat_index(id)?;
        if self.chats[index].title.as_deref() == Some(title) {
            return Ok(());
        }
        let previous = self.chats[index].title.replace(title.to_owned());
        if let Err(e) = self.save(self.data.clone()) {
            self.chats[index].title = previous;
            return Err(e);
        }
        Ok(())
    }

    // Keep the current chat in messages for old profiles. Save both sides atomically.
    pub fn change_chat(&mut self, id: Option<&str>, delete: bool) -> Result<()> {
        let mut next = self.data.clone();
        let removed = if let Some(id) = id {
            let i = self.chat_index(id)?;
            Some((i, self.chats.remove(i)))
        } else {
            if next.messages.is_empty() {
                return Ok(());
            }
            None
        };
        let archive = !delete && !next.messages.is_empty();
        if archive {
            self.chats.push(SavedChat {
                id: crate::token(),
                title: next.chat_title.take(),
                messages: std::mem::take(&mut next.messages),
            });
        }
        if !delete {
            if let Some((_, chat)) = &removed {
                next.chat_title.clone_from(&chat.title);
                next.messages.clone_from(&chat.messages);
            }
            next.mood = next
                .messages
                .last()
                .filter(|m| m.role == "assistant")
                .map(|m| m.mood.clone())
                .unwrap_or_else(|| "neutral".into());
        }
        if let Err(e) = self.save(next) {
            if archive {
                self.chats.pop();
            }
            if let Some((i, c)) = removed {
                self.chats.insert(i, c);
            }
            return Err(e);
        }
        Ok(())
    }

    pub fn save(&mut self, next: Data) -> Result<()> {
        self.persist(next, [false; 4])
    }
    pub fn persist(&mut self, next: Data, explicit: [bool; 4]) -> Result<()> {
        let old = &self.data.services;
        let new = &next.services;
        let edits = [
            old.chat != new.chat,
            old.asr != new.asr,
            old.tts != new.tts,
            self.legacy_key || old.seeduplex.key != new.seeduplex.key,
        ];
        let local_services =
            std::array::from_fn(|i| self.local_services[i] || edits[i] || explicit[i]);
        let mut sealed_keys = self.sealed_keys.clone();
        let changed = local_services != self.local_services
            || (edits.contains(&true) && new.secrets() != old.secrets());
        // A temporarily inaccessible vault must survive normal profile edits.
        if changed && self.key_error && !self.sealed_keys.is_empty() && !explicit.contains(&true) {
            return Err(
                "无法解密原有密钥，已保留原文件。请先恢复密钥访问权限并重启，或重新填写密钥".into(),
            );
        }
        if let Some(transform) = &self.vault {
            if changed {
                let mut secrets = next.services.secrets();
                // Never copy untouched providers.json credentials into the vault.
                // Android's pre-existing vault may predate the override flags.
                for (i, (_, key)) in secrets.iter_mut().enumerate() {
                    if self.desktop && !local_services[i] {
                        *key = ""
                    }
                }
                sealed_keys = if secrets.iter().all(|(_, k)| k.is_empty()) {
                    vec![]
                } else {
                    transform(
                        true,
                        &serde_json::to_vec(&secrets).map_err(|_| "无法保存密钥")?,
                    )?
                };
            }
        }
        let disk = Disk {
            data: &next,
            chats: std::mem::take(&mut self.chats),
            memory_base: self.memory_base.clone(),
            sealed_keys,
            local_services,
        };
        let result = write_atomic(&self.path, |out| Ok(serde_json::to_writer(out, &disk)?));
        self.chats = disk.chats;
        result.map_err(|_| "保存失败，请检查磁盘空间和目录权限")?;
        self.sealed_keys = disk.sealed_keys;
        self.local_services = local_services;
        #[cfg(any(windows, target_os = "linux"))]
        if self.legacy_key {
            let _ = fs::remove_file(self.path.with_file_name(crate::credentials::KEY));
            self.legacy_key = false;
        }
        self.data = next;
        if changed {
            self.key_error = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_rename_validates_legacy_titles_and_rolls_back_failed_writes() {
        let dir = std::env::temp_dir().join(crate::token());
        fs::create_dir(&dir).unwrap();
        let file = dir.join("state.json");
        let legacy = serde_json::json!({"chats":[{"id":"archived","messages":[
            {"role":"user","text":"旧消息","mood":"","at":42}
        ]}]});
        fs::write(&file, legacy.to_string()).unwrap();
        let mut store = Store::open(&dir, None).unwrap();
        assert_eq!(store.chat_list()[0]["title"], "旧消息");
        for title in [
            "",
            " \n　",
            "a\nb",
            "a\rb",
            "a\u{2028}b",
            "a\u{2029}b",
            "a\0b",
            &"猫".repeat(49),
        ] {
            assert!(store.rename_chat("archived", title).is_err());
        }
        assert!(store.rename_chat("missing", "新名字").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), legacy.to_string());
        store.rename_chat("archived", " 甲 ").unwrap();
        let saved = store.chat_list();
        assert_eq!(saved[0]["title"], "甲");
        store.path = dir.join("missing").join("state.json");
        assert!(store.rename_chat("archived", "乙").is_err());
        assert_eq!(store.chat_list(), saved);
        drop(store);
        let store = Store::open(&dir, None).unwrap();
        assert_eq!(store.chat_list(), saved);
        assert_eq!(store.chats[0].messages[0].text, "旧消息");
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn provider_file_accepts_utf8_bom_without_persisting_the_key() {
        let dir = std::env::temp_dir().join(crate::token());
        fs::create_dir(&dir).unwrap();
        let file = dir.join("providers.json");
        fs::write(&file, "\u{feff}{\"seeduplex\":{\"key\":\"test-only\"}}").unwrap();
        let mut store = Store::open(&dir, None).unwrap();
        assert_eq!(store.data.services.seeduplex.key, "test-only");
        store.save(store.data.clone()).unwrap();
        assert!(!fs::read_to_string(&store.path)
            .unwrap()
            .contains("test-only"));
        drop(store);
        for name in ["state.json", "providers.json", ".hotdog.lock"] {
            fs::remove_file(dir.join(name)).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn failed_atomic_write_keeps_old_contents_and_removes_partial_file() {
        let dir = std::env::temp_dir().join(crate::token());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("state.json");
        write_atomic(&path, |w| w.write_all(b"original")).unwrap();
        let error = write_atomic(&path, |w| {
            w.write_all(&[0; 16384])?;
            Err(io::Error::other("simulated failure"))
        });
        assert!(error.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        write_atomic(&path, |w| w.write_all(b"updated")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"updated");
        fs::remove_file(&path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn vault_roundtrip_and_endpoint_binding() {
        let dir = std::env::temp_dir().join(crate::token());
        let open = || {
            Store::open(
                &dir,
                Some(Box::new(|_, bytes| {
                    Ok(bytes.iter().map(|b| b ^ 91).collect())
                })),
            )
            .unwrap()
        };
        let mut st = open();
        let mut next = st.data.clone();
        next.services.chat.url = "https://example.com/v1/chat/completions".into();
        next.services.chat.model = "mock".into();
        next.services.chat.key = "MOCK-MODEL-KEY".into();
        st.save(next).unwrap();
        let path = st.path.clone();
        drop(st);
        assert_eq!(open().data.services.chat.key, "MOCK-MODEL-KEY");
        let disk = fs::read_to_string(&path).unwrap();
        assert!(!disk.contains("MOCK-MODEL-KEY"));
        fs::write(&path, disk.replace("example.com", "other.example")).unwrap();
        assert!(open().data.services.chat.key.is_empty());
        fs::remove_file(path).unwrap();
        fs::remove_file(dir.join(".hotdog.lock")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn migrate_seed_vault() {
        let mut services = Services::default();
        services.chat.url = "https://example.com".into();
        services
            .restore(br#"[["https://example.com","prior"],["",""],["",""]]"#)
            .unwrap();
        assert_eq!(services.chat.key, "prior");
        services.seeduplex.key = "dummy-audio-key".into();
        let mut restored: Services =
            serde_json::from_str(&serde_json::to_string(&services).unwrap()).unwrap();
        assert!(restored.seeduplex.key.is_empty());
        restored
            .restore(&serde_json::to_vec(&services.secrets()).unwrap())
            .unwrap();
        assert_eq!(restored.chat.key, "prior");
        assert_eq!(restored.seeduplex.key, "dummy-audio-key");
        restored.seeduplex.key.clear();
        assert_eq!(restored.secrets().len(), 3);
    }
    #[test]
    fn private_key() {
        let mut p = Services::default();
        p.chat.url = "https://example.com/v1/chat/completions".into();
        p.chat.key = "secret-test".into();
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("secret-test"));
        let mut new: Services = serde_json::from_str(&json).unwrap();
        new.merge_keys(&p);
        assert_eq!(new.chat.key, p.chat.key);
        new.chat.key.clear();
        new.chat.url = "https://other.com/chat".into();
        new.merge_keys(&p);
        assert!(new.chat.key.is_empty());
    }
    #[test]
    fn no_plaintext_cloud() {
        let e = Endpoint {
            url: "http://example.com/chat".into(),
            model: "model".into(),
            ..Default::default()
        };
        assert!(e.check(false).is_err());
    }
    #[test]
    fn remember_once() {
        let mut d = Data::default();
        assert!(d.remember("文字\0").is_err());
        d.remember("  喜欢咖啡 ").unwrap();
        d.remember("喜欢咖啡").unwrap();
        assert_eq!(d.memories.len(), 1);
    }
}
