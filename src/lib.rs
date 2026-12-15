mod character;
#[cfg(any(windows, target_os = "linux"))]
mod credentials;
mod emotion;
mod memory;
mod providers;
mod speaker_profile;
use emotion::Tone;
mod farewell;
mod robot;
mod seed_state;
#[cfg(any(windows, target_os = "linux"))]
mod startup;
mod state;

pub use robot::EXPRESSIONS;

#[cfg(feature = "asr-diagnostics")]
pub fn check_speech(request: &[u8]) -> Result<Value> {
    let endpoint: state::Endpoint =
        serde_json::from_slice(request).map_err(|_| "请检查测试配置")?;
    providers::test_asr(&endpoint)
}
use serde_json::{json, Value};
pub use state::Vault;
use state::{Data, Services, Store, SERVICE_IDS};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};
pub type Result<T> = std::result::Result<T, String>;

pub fn token() -> String {
    let mut v = [0u8; 16];
    getrandom::getrandom(&mut v).expect("OS randomness");
    v.iter().map(|b| format!("{b:02x}")).collect()
}
struct Pending {
    id: Arc<str>,
    preview: Option<Value>,
}
/// Optional native-only capability. Implementations may request confirmation
/// but must never perform a device operation directly from a model reply.
pub trait DeviceRequests: Send + Sync {
    fn candidate(&self, user: &str) -> bool;
    fn propose(&self, user: &str, intent: Option<&str>) -> String;
}
pub struct App {
    device: Option<Box<dyn DeviceRequests>>,
    store: Mutex<Store>,
    robot: robot::Robot,
    pub quit: AtomicBool,
    active: Mutex<Option<Pending>>,
    chat_epoch: AtomicU64,
    last_voice: Mutex<Option<String>>,
}

fn memory_note(text: &str) -> Option<&str> {
    ["记住：", "记住:", "记住，", "/记住 "]
        .iter()
        .find_map(|s| text.strip_prefix(s))
        .map(str::trim)
}

fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("请填写 {k}"))
}

// Stream deltas append to raw. Only a trailing period needs a second look,
// once its following character is available (e.g. "3." then "14").
fn preview_end(raw: &str, scanned: &mut usize) -> Option<usize> {
    let start = *scanned;
    *scanned = raw.len() - usize::from(raw.ends_with('.'));
    raw.get(start..)?.char_indices().rev().find_map(|(i, ch)| {
        let end = start + i + ch.len_utf8();
        (matches!(ch, '。' | '！' | '？' | '!' | '?')
            || (ch == '.' && raw[end..].starts_with(char::is_whitespace)))
        .then_some(end)
    })
}
impl App {
    pub fn with_device_requests(mut self, device: impl DeviceRequests + 'static) -> Self {
        self.device = Some(Box::new(device));
        self
    }
    /// Capture before spawning a voice job. Validate under the same lock as chat changes.
    pub fn chat_epoch(&self) -> u64 {
        self.chat_epoch.load(Ordering::Acquire)
    }
    fn check_chat(&self, epoch: Option<u64>) -> Result<()> {
        if epoch.is_some_and(|n| self.chat_epoch() != n) {
            return Err("聊天已切换".into());
        }
        Ok(())
    }
    /// Native clients also preflight before stopping voice. The actual clear
    /// repeats this check while holding the store lock. Older clients omit it.
    pub fn check_clear(&self, request: &Value) -> Result<()> {
        if let Some(value) = request.get("chatEpoch") {
            self.check_chat(Some(value.as_u64().ok_or("聊天标识无效")?))?;
        }
        Ok(())
    }
    fn changed_chat(&self) {
        self.chat_epoch.fetch_add(1, Ordering::Release);
        *self.last_voice.lock().unwrap() = None;
    }
    pub fn startup_voice(&self) -> (bool, bool) {
        let store = self.store.lock().unwrap();
        let voice = &store.data.voice;
        (
            voice.start_voice,
            voice.start_voice
                && voice
                    .seed_word
                    .as_ref()
                    .is_some_and(|word| !word.is_empty()),
        )
    }
    pub fn flush_actions(&self) -> Result<()> {
        self.robot.flush()
    }
    pub fn shutdown_actions(&self) -> Result<()> {
        self.robot.command("mouth_stop")?;
        self.flush_actions()
    }
    pub fn new(dir: &Path) -> Result<Self> {
        Self::with_vault(dir, None)
    }
    pub fn with_vault(dir: &Path, vault: Option<Vault>) -> Result<Self> {
        // A GTK window can outlive the daemon. Avoid reusing its previous
        // session numbers after restart and keep them exact in JSON clients.
        let mut seed = [0; 8];
        getrandom::getrandom(&mut seed).map_err(|_| "无法生成聊天标识")?;
        Ok(Self {
            device: None,
            store: Mutex::new(Store::open(dir, vault)?),
            robot: robot::Robot::new(),
            quit: AtomicBool::new(false),
            active: Mutex::new(None),
            chat_epoch: AtomicU64::new(u64::from_le_bytes(seed) >> 16),
            last_voice: Mutex::new(None),
        })
    }
    fn view(&self, d: &Data) -> Value {
        let mut v = json!(d);
        v["voice"].as_object_mut().unwrap().remove("speakerProfile");
        v["speakerEnrolled"] = json!(!d.voice.speaker_profile.is_empty());
        v["chatEpoch"] = json!(self.chat_epoch());
        let p = &d.services;
        v["asrTimeoutSeconds"] = json!(providers::asr_limits(&p.asr));
        v["seedVoices"] = json!(state::SEED_VOICES);
        v["keyed"] = json!({
            "chat": !p.chat.key.is_empty(),
            "asr": !p.asr.key.is_empty(),
            "tts": !p.tts.key.is_empty(),
            "seeduplex": !p.seeduplex.key.is_empty(),
            "doubaoAsr": !p.doubao_asr.key.is_empty()
        });
        v["hardware"] = self.robot.state();
        v
    }
    pub fn is_direct_farewell(&self, text: &str) -> bool {
        farewell::direct(text, &self.store.lock().unwrap().data.name)
    }

    /// The caller sets the flag before cancelling the pending ID. A voice
    /// worker scheduled after that cancellation must never register a turn.
    pub fn voice_chat(&self, request: &Value, cancelled: &AtomicBool) -> Result<Value> {
        self.ask(request, Some(cancelled))
    }
    fn ask(&self, v: &Value, cancelled: Option<&AtomicBool>) -> Result<Value> {
        let stopped = || cancelled.is_some_and(|flag| flag.load(Ordering::Acquire));
        let text = field(v, "text")?;
        if text.chars().count() > 3000 {
            return Err("消息不能超过 3000 字".into());
        }
        let id = field(v, "id")?;
        let voice = v["voice"] == true;
        let stream = voice && v["stream"] == true;
        let replace = v["replace"]
            .as_str()
            .filter(|s| stream && !s.is_empty() && *s != id);
        // A client may cancel and retry with the same public ID. Only this
        // allocation can publish previews or commit the matching snapshot.
        let request = Arc::<str>::from(id);
        let mut snapshot = {
            let mut active = self.active.lock().unwrap();
            if stopped() {
                return Err("已停止回复".into());
            }
            self.check_chat(v["chatEpoch"].as_u64())?;
            if active
                .as_ref()
                .is_some_and(|p| Some(p.id.as_ref()) != replace)
            {
                return Err("上一条消息仍在处理中".into());
            }
            *active = Some(Pending {
                id: request.clone(),
                preview: None,
            });
            self.store.lock().unwrap().data.clone()
        };
        // A reply may already be saved while its first TTS request is pending.
        // Replace only that exact turn, atomically with the successful correction.
        let n = snapshot.messages.len();
        let correcting = replace.is_some()
            && replace == self.last_voice.lock().unwrap().as_deref()
            && n >= 2
            && text
                .strip_prefix(&snapshot.messages[n - 2].text)
                .is_some_and(|tail| tail.starts_with('，'));
        if correcting {
            snapshot.messages.truncate(n - 2);
        }
        let note = memory_note(text);
        let goodbye = voice && note.is_none() && farewell::direct(text, &snapshot.name);
        let device = self
            .device
            .as_ref()
            .filter(|d| !goodbye && note.is_none() && d.candidate(text));
        let response = if device.is_some() {
            if snapshot.services.chat.url.is_empty() {
                Ok((String::new(), Tone::new("neutral", 0)))
            } else {
                providers::device_intent(&snapshot.services.chat, text)
            }
        } else if goodbye {
            Ok(("好，下次见！".into(), Tone::new("happy", 40)))
        } else if note.is_some() {
            Ok((
                "好，我把它放进记忆里了。".to_owned(),
                Tone::new("happy", 40),
            ))
        } else {
            let mut scanned = 0;
            let mut progress = |raw: &str| {
                let mut active = self.active.lock().unwrap();
                let p = active
                    .as_mut()
                    .filter(|p| Arc::ptr_eq(&p.id, &request) && !stopped())
                    .ok_or("已停止回复")?;
                let Some(end) = preview_end(raw, &mut scanned) else {
                    return Ok(());
                };
                if !emotion::has_prefix(raw) {
                    return Ok(());
                }
                if let Ok((text, tone)) = emotion::unpack(&raw[..end]) {
                    if !text.starts_with("[end]") {
                        let tone = tone.transition(Tone::previous(&snapshot));
                        p.preview =
                            Some(json!({"text":text,"mood":tone.mood,"intensity":tone.intensity}));
                    }
                }
                Ok(())
            };
            providers::reply(
                &snapshot,
                text,
                voice,
                if stream { Some(&mut progress) } else { None },
            )
        };
        let mut act = self.active.lock().unwrap();
        if !act.as_ref().is_some_and(|p| Arc::ptr_eq(&p.id, &request)) {
            return Err("已停止回复".into());
        }
        *act = None;
        if stopped() {
            return Err("已停止回复".into());
        }
        let (mut reply, tone) = response?;
        if let Some(device) = device {
            let intent = (!snapshot.services.chat.url.is_empty()).then_some(reply.as_str());
            reply = device.propose(text, intent);
        }
        let mut hangup = goodbye;
        if voice {
            if let Some(rest) = reply.strip_prefix("[end]") {
                hangup = note.is_none() && farewell::allowed(text);
                reply = if rest.trim().is_empty() {
                    if hangup {
                        "再见！".into()
                    } else {
                        "我在听。".into()
                    }
                } else {
                    rest.trim().into()
                };
            }
        }
        let tone = tone.transition(Tone::previous(&snapshot));
        let face = tone.face().to_owned();
        if let Some(s) = note {
            snapshot.remember(s)?
        }
        let source = if device.is_some() {
            "设备操作".into()
        } else if goodbye {
            "本地告别".into()
        } else if note.is_some() {
            "本地记忆".into()
        } else {
            format!("API · {}", snapshot.services.chat.model)
        };
        // Writers of the current chat check active first. Archive titles live
        // outside this snapshot, so a concurrent rename survives the commit.
        snapshot.turn(text.to_string(), reply, tone, source);
        let mut store = self.store.lock().unwrap();
        store.save(snapshot)?;
        *self.last_voice.lock().unwrap() =
            (stream && note.is_none() && !hangup).then(|| id.to_owned());
        if v["speak"] != true {
            let _ = self.robot.command(&face);
        }
        let mut result = self.view(&store.data);
        result["hangup"] = json!(hangup);
        Ok(result)
    }
    /// Native clients keep waiting for the original reply when cancellation
    /// arrives before the chat request, or after its response was committed.
    pub fn cancel_pending(&self, request: &Value) -> Result<bool> {
        let id = field(request, "id")?;
        let mut active = self.active.lock().unwrap();
        if active.as_ref().map(|p| p.id.as_ref()) != Some(id) {
            return Ok(false);
        }
        *active = None;
        Ok(true)
    }
    pub fn api(&self, path: &str, v: &Value) -> Result<Value> {
        match path {
            "/api/chat" => return self.ask(v, None),
            "/api/progress" => {
                let id = field(v, "id")?;
                let a = self.active.lock().unwrap();
                return Ok(
                    json!({"preview":a.as_ref().filter(|p|p.id.as_ref()==id).and_then(|p|p.preview.as_ref())}),
                );
            }
            "/api/cancel" => {
                // The original Web API treats retries as a success.
                self.cancel_pending(v)?;
                return Ok(json!({}));
            }
            "/api/character" => return character::handle(&self.store.lock().unwrap().path, v),
            "/api/motion" => {
                let action = field(v, "action")?;
                if action == "mouth" {
                    self.robot
                        .level(v["level"].as_u64().ok_or("缺少嘴巴开合度")?)?;
                    return Ok(self.robot.state());
                }
                if let ("mouth_start", Some(label)) = (action, v["mood"].as_str()) {
                    self.robot.speak(Tone::new(label, 55).face())?;
                } else {
                    self.robot.command(action)?;
                }
                return Ok(self.robot.state());
            }
            "/api/ping" => return Ok(self.robot.state()),
            "/api/exit" => {
                self.quit.store(true, Ordering::SeqCst);
                return Ok(json!({}));
            }
            "/api/chats" => return Ok(self.store.lock().unwrap().chat_list()),
            "/api/state" | "/api/chat-rename" => {
                let mut store = self.store.lock().unwrap();
                if path == "/api/chat-rename" {
                    store.rename_chat(field(v, "id")?, v["title"].as_str().unwrap_or(""))?;
                }
                let mut v = self.view(&store.data);
                v["keyError"] = json!(store.key_error);
                return Ok(v);
            }
            "/api/test-chat" => {
                let mut p: Services =
                    serde_json::from_value(v["services"].clone()).map_err(|_| "请检查接口配置")?;
                p.merge_keys(&self.store.lock().unwrap().data.services);
                if p.chat.url.is_empty() {
                    return Err("请填写对话接口地址".into());
                }
                p.chat.check(false)?;
                // No persona, saved notes or conversation history are sent for a test.
                let reply = providers::test_chat(&p.chat)?;
                return Ok(json!({"reply":reply}));
            }
            _ => {}
        }
        let active = self.active.lock().unwrap();
        if active.is_some() {
            return Err("请先等回复完成或点停止".into());
        }
        let mut st = self.store.lock().unwrap();
        if matches!(
            path,
            "/api/chat-new" | "/api/chat-open" | "/api/chat-delete"
        ) {
            let id = if path == "/api/chat-new" {
                None
            } else {
                Some(field(v, "id")?)
            };
            st.change_chat(id, path == "/api/chat-delete")?;
            if path != "/api/chat-delete" {
                self.changed_chat();
            }
            return Ok(self.view(&st.data));
        }
        if path == "/api/memory-sync" {
            return memory::sync(&mut st);
        }
        if matches!(path, "/api/memory-open" | "/api/memory-preview") {
            return memory::file_action(&mut st, path, v);
        }
        let mut next = st.data.clone();
        match path {
            "/api/settings" => {
                if let Some(conf) = v.get("voice") {
                    next.voice = next.voice.updated(conf)?;
                    if !next.voice.speaker_profile.is_empty()
                        && (next.voice.speaker_profile != st.data.voice.speaker_profile
                            || (next.voice.speaker_filter && !st.data.voice.speaker_filter))
                    {
                        st.open_speaker_profile(&next.voice.speaker_profile)?;
                    }
                }
                next.name = field(v, "name")?.to_owned();
                next.persona = field(v, "persona")?.to_owned();
                if next.name.chars().count() > 24 || next.persona.chars().count() > 1500 {
                    return Err("名字或角色设定太长".into());
                }
                next.services = next.services.updated(v, &next.voice)?;
                if let Some(enabled) = v["expressive"].as_bool() {
                    next.expressive = enabled
                }
            }
            "/api/memory-apply" => {
                memory::apply(&st, &mut next, v)?;
                memory::save_synced(&mut st, next)?;
                return Ok(self.view(&st.data));
            }
            "/api/memory-edit" => memory::edit(&mut next, field(v, "old")?, field(v, "text")?)?,
            "/api/remember" => next.remember(field(v, "text")?)?,
            "/api/forget" => {
                let note = field(v, "text")?;
                next.memories.retain(|s| s != note);
            }
            "/api/clear" => {
                self.check_clear(v)?;
                next.chat_title = None;
                next.messages.clear();
                next.mood = "neutral".into();
            }
            _ => return Err("未知操作".into()),
        }
        if path == "/api/settings" {
            let explicit = SERVICE_IDS.map(|id| {
                v["removeKeys"][id] == true
                    || v["services"][id]["key"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty())
            });
            if st.key_error && explicit.contains(&true) && v["replaceUnreadableKeys"] != true {
                return Err("原有密钥无法解密，未覆盖。请重新打开热狗后确认是否替换".into());
            }
            #[cfg(any(windows, target_os = "linux"))]
            if next.voice.start_voice || st.data.voice.start_voice {
                startup::save(&mut st, next, explicit)?;
                return Ok(self.view(&st.data));
            }
            st.persist(next, explicit)?;
        } else {
            st.save(next)?;
            if path == "/api/clear" {
                self.changed_chat();
            }
        }
        Ok(self.view(&st.data))
    }

    pub fn limit(path: &str) -> usize {
        if path == "/api/asr" {
            2_100_000
        } else if path == "/api/character" {
            character::LIMIT
        } else if path == "/api/memory-apply" {
            512 * 1024
        } else {
            64_000
        }
    }
    /// Only the fixed streaming transport can request this key. Never fall
    /// back to a different service's credentials when switching providers.
    pub fn doubao_asr_key(&self) -> Result<String> {
        let store = self.store.lock().unwrap();
        let data = &store.data;
        if !data.voice.uses_doubao_asr() {
            return Err("请在经典模式中选择豆包流式识别并保存".into());
        }
        let key = &data.services.doubao_asr.key;
        if key.is_empty() {
            return Err("请先填写豆包流式识别 API Key 并保存".into());
        }
        Ok(key.clone())
    }

    /// HTTP budget for mono 16 kHz PCM, excluding the WAV header.
    pub fn asr_timeout(&self, sample_count: usize) -> std::time::Duration {
        let store = self.store.lock().unwrap();
        providers::asr_timeout(&store.data.services.asr, sample_count)
    }

    /// A silent clip yields an empty string. The native pipeline may have
    /// already transcribed other clips in the same turn.
    pub fn transcribe(&self, wav: &[u8]) -> Result<String> {
        if wav.len() > Self::limit("/api/asr") {
            return Err("数据过大".into());
        }
        // Release the store before any DNS lookup or provider I/O.
        let endpoint = {
            let store = self.store.lock().unwrap();
            let data = &store.data;
            if data.voice.uses_doubao_asr() {
                return Err("已选择豆包流式识别，无法使用文件识别接口".into());
            }
            data.services.asr.clone()
        };
        providers::transcribe(&endpoint, wav)
    }

    pub fn dispatch(&self, path: &str, body: &[u8]) -> Result<(&'static str, Vec<u8>)> {
        let value = if path == "/api/asr" {
            let text = self.transcribe(body)?;
            if text.is_empty() {
                return Err("没有识别到语音，请再说一次".into());
            }
            json!({"text":text})
        } else {
            if body.len() > Self::limit(path) {
                return Err("数据过大".into());
            }
            let v: Value = serde_json::from_slice(body).map_err(|_| "请求格式错误")?;
            if path == "/api/tts" {
                let (p, enabled) = {
                    let st = self.store.lock().unwrap();
                    if v["preview"].is_object() {
                        let mut input: Services =
                            serde_json::from_value(json!({"tts":v["preview"]}))
                                .map_err(|_| "请检查合成设置")?;
                        input.merge_keys(&st.data.services);
                        input.tts.check(true)?;
                        (input.tts, v["expressive"].as_bool().unwrap_or(true))
                    } else {
                        (st.data.services.tts.clone(), st.data.expressive)
                    }
                };
                let tone = Tone::new(
                    v["mood"].as_str().unwrap_or("neutral"),
                    v["intensity"].as_u64().unwrap_or(55),
                );
                let text = field(&v, "text")?;
                if text.chars().count() > 6000 {
                    return Err("朗读文字过长".into());
                }
                return Ok(("audio/mpeg", providers::speak(&p, text, &tone, enabled)?));
            }
            self.api(path, &v)?
        };
        Ok((
            "application/json; charset=utf-8",
            value.to_string().into_bytes(),
        ))
    }
}

#[test]
fn clear_accepts_a_confirmation_only_once_even_across_concurrent_clients() {
    let dir = std::env::temp_dir().join(token());
    let app = App::new(&dir).unwrap();
    let state = app.api("/api/state", &Value::Null).unwrap();
    let epoch = state["chatEpoch"].as_u64().unwrap();
    for invalid in [Value::Null, json!(-1), json!(1.5), json!(epoch.to_string())] {
        let invalid_request = json!({"chatEpoch":invalid});
        assert!(app.api("/api/clear", &invalid_request).is_err());
    }
    let confirm = json!({"chatEpoch":epoch});
    let clear = || app.api("/api/clear", &confirm);
    std::thread::scope(|scope| {
        let worker = scope.spawn(clear);
        let local = clear();
        let remote = worker.join().unwrap();
        assert_ne!(local.is_ok(), remote.is_ok());
        assert_eq!(local.and(remote).unwrap_err(), "聊天已切换");
    });
    assert_eq!(app.chat_epoch(), epoch + 1);
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stream_preview_handles_split_periods_and_multibyte_text() {
    let mut scanned = 0;
    let mut raw = String::new();
    for (piece, expected) in [
        ("约 3.", None),
        ("14。好", Some("约 3.14。")),
        ("的.", None),
        ("", None),
        (" Next", Some("约 3.14。好的.")),
        ("!", Some("约 3.14。好的. Next!")),
        (" 再补充", None),
    ] {
        raw.push_str(piece);
        assert_eq!(
            preview_end(&raw, &mut scanned).map(|end| &raw[..end]),
            expected
        );
    }
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn cancelled_voice_job_cannot_register_or_commit_a_turn() {
    use std::{fs, thread, time::Duration};
    use tiny_http::{Response, Server};

    let dir = std::env::temp_dir().join(token());
    let app = App::new(&dir).unwrap();
    let cancelled = AtomicBool::new(true);
    let note = json!({"id":"voice","text":"记住：不要写入","voice":true,"speak":true});
    assert_eq!(app.voice_chat(&note, &cancelled).unwrap_err(), "已停止回复");
    assert!(app.active.lock().unwrap().is_none());
    assert!(app.store.lock().unwrap().data.memories.is_empty());

    let provider = Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/chat", provider.server_addr());
    app.api(
        "/api/settings",
        &json!({"name":"热狗","persona":"测试","services":{"chat":{"url":url,"model":"mock"}}}),
    )
    .unwrap();
    let late_cancel = AtomicBool::new(false);
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            app.voice_chat(
                &json!({"id":"new","text":"测试","voice":true,"stream":true,"speak":true}),
                &late_cancel,
            )
        });
        let req = provider
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        // The cancellation flag can arrive before cancel_pending takes the lock.
        late_cancel.store(true, Ordering::Release);
        req.respond(Response::from_string(
            r#"{"choices":[{"message":{"content":"这条回复应当被丢弃"}}]}"#,
        ))
        .unwrap();
        assert_eq!(worker.join().unwrap().unwrap_err(), "已停止回复");
    });
    assert!(app.active.lock().unwrap().is_none());
    assert!(app.store.lock().unwrap().data.messages.is_empty());
    drop(app);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn native_and_web_asr_share_limits_and_keep_the_store_available() {
    use std::{fs, thread, time::Duration};
    use tiny_http::{Response, Server};

    let dir = std::env::temp_dir().join(token());
    let app = App::new(&dir).unwrap();
    let oversized = vec![0; App::limit("/api/asr") + 1];
    assert_eq!(app.transcribe(&oversized).unwrap_err(), "数据过大");
    assert_eq!(
        app.dispatch("/api/asr", &oversized).unwrap_err(),
        "数据过大"
    );
    let provider = Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/asr", provider.server_addr());
    app.api(
        "/api/settings",
        &json!({"name":"热狗","persona":"测试","services":{"asr":{"url":url,"model":"mock"}}}),
    )
    .unwrap();
    assert_eq!(app.asr_timeout(192_000), Duration::from_secs(13));
    assert_eq!(app.asr_timeout(192_001), Duration::from_secs(24));
    let wav = include_bytes!("../tests/voice-fixture.wav");
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            assert_eq!(app.transcribe(wav).unwrap(), "你好");
            let (mime, bytes) = app.dispatch("/api/asr", wav).unwrap();
            assert_eq!(mime, "application/json; charset=utf-8");
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap(),
                json!({"text":"你好"})
            );
            assert_eq!(app.transcribe(wav).unwrap(), "");
            assert_eq!(
                app.dispatch("/api/asr", wav).unwrap_err(),
                "没有识别到语音，请再说一次"
            );
        });
        for answer in ["你好", "你好", "", ""] {
            let mut req = provider
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            let mut body = vec![];
            req.as_reader().read_to_end(&mut body).unwrap();
            assert!(body.windows(wav.len()).any(|part| part == wav));
            assert!(app.store.try_lock().is_ok());
            req.respond(Response::from_string(
                json!({"text":format!(" {answer} ")}).to_string(),
            ))
            .unwrap();
        }
        worker.join().unwrap();
    });
    drop(app);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn archive_rename_during_voice_reply_survives_the_pending_commit() {
    use std::{fs, thread, time::Duration};
    use tiny_http::{Response, Server};
    let dir = std::env::temp_dir().join(token());
    let app = App::new(&dir).unwrap();
    let provider = Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/chat", provider.server_addr());
    app.api(
        "/api/settings",
        &json!({
            "name":"热狗", "persona":"测试","services":{"chat":{"url":url,"model":"mock"}}
        }),
    )
    .unwrap();
    app.api(
        "/api/chat",
        &json!({"id":"old","text":"记住：苹果","speak":true}),
    )
    .unwrap();
    app.api("/api/chat-new", &Value::Null).unwrap();
    let history = || app.api("/api/chats", &Value::Null).unwrap();
    thread::scope(|scope| {
        let voice = scope.spawn(|| {
            app.api(
                "/api/chat",
                &json!({
                    "id":"voice","text":"当前问题","voice":true,"stream":true,"speak":true
                }),
            )
        });
        let request = provider
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        let item = &history()[0];
        app.api(
            "/api/chat-rename",
            &json!({"id":item["id"],"title":"上次通话"}),
        )
        .unwrap();
        request
            .respond(Response::from_string(
                r#"{"choices":[{"message":{"content":"收到"}}]}"#,
            ))
            .unwrap();
        let state = voice.join().unwrap().unwrap();
        assert_eq!(state["messages"][0]["text"], "当前问题");
        assert_eq!(state["messages"][1]["text"], "收到");
        assert_eq!(history()[0]["title"], "上次通话");
    });
    drop(app);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn cancelled_reply_cannot_commit_after_same_id_retry() {
    use std::{fs, thread, time::Duration};
    use tiny_http::{Response, Server};
    let dir = std::env::temp_dir().join(token());
    let app = App::new(&dir).unwrap();
    let provider = Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/chat", provider.server_addr());
    app.api(
        "/api/settings",
        &json!({
            "name":"热狗", "persona":"测试",
            "services":{"chat":{"url":url,"model":"mock"}}
        }),
    )
    .unwrap();
    let ask = |text: &str| app.api("/api/chat", &json!({"id":"retry","text":text,"speak":true}));
    let receive = || {
        provider
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap()
    };
    let response = || Response::from_string(r#"{"choices":[{"message":{"content":"已收到"}}]}"#);
    thread::scope(|scope| {
        let cancelled = scope.spawn(|| ask("旧问题"));
        let first = receive();
        app.api("/api/cancel", &json!({"id":"retry"})).unwrap();
        let retry = scope.spawn(|| ask("新问题"));
        let second = receive();
        first.respond(response()).unwrap();
        let stale_result = cancelled.join().unwrap();
        second.respond(response()).unwrap();
        assert_eq!(stale_result.unwrap_err(), "已停止回复");
        let state = retry.join().unwrap().unwrap();
        assert_eq!(state["messages"].as_array().unwrap().len(), 2);
        assert_eq!(state["messages"][0]["text"], "新问题");
    });
    drop(app);
    for name in ["state.json", ".hotdog.lock"] {
        fs::remove_file(dir.join(name)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}
