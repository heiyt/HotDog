//! Request routing for WinUI, GTK and Android. All endpoints share one App.
mod session;
use crate::{avatar, settings};
use hotdog::{App, Result};
use serde_json::{json, Value};
use session::Session;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

pub struct Runtime {
    app: Arc<App>,
    voice: Mutex<Session>,
    cancel_enroll: AtomicBool,
}
impl Runtime {
    pub fn new(app: Arc<App>) -> Self {
        Self {
            app,
            voice: Mutex::default(),
            cancel_enroll: AtomicBool::new(false),
        }
    }
    pub fn voice_error(&self) -> Option<String> {
        self.voice.lock().ok()?.error()
    }
    pub fn stop(&self) {
        self.cancel_enroll.store(true, Ordering::Release);
        self.voice.lock().unwrap().stop();
    }
    pub fn shutdown(&self) {
        self.app.quit.store(true, Ordering::Release);
        let _ = self.voice.lock().unwrap().release();
        #[cfg(not(target_os = "android"))]
        if let Some(b) = crate::device::current() {
            b.cancel();
        }
        let _ = self.app.shutdown_actions();
    }
    pub fn call(&self, route: &str, v: &Value) -> Result<Value> {
        let mut result = self.dispatch(route, v)?;
        if result.get("services").is_some() && result.get("voice").is_some() {
            result["header"] = header(&result);
        }
        Ok(result)
    }

    fn dispatch(&self, route: &str, v: &Value) -> Result<Value> {
        if self.app.quit.load(Ordering::Acquire) {
            return Err("服务正在关闭".into());
        }
        match route {
            "speaker-cancel" => {
                self.cancel_enroll.store(true, Ordering::Release);
                Ok(Value::Null)
            }
            "speaker-enroll" => {
                let mut session = self
                    .voice
                    .try_lock()
                    .map_err(|_| "语音设备正忙，请稍后再试")?;
                self.cancel_enroll.store(false, Ordering::Release);
                session.release()?;
                let profile = crate::speaker::enroll(&self.app, &self.cancel_enroll)?;
                Ok(json!({"profile":profile}))
            }
            "start" | "stop" | "hangup" | "status" => self
                .voice
                .lock()
                .map_err(|_| "语音服务异常")?
                .handle(&self.app, route, v["direct"] == true),
            #[cfg(not(target_os = "android"))]
            "decision" => {
                let id = v["id"].as_str().ok_or("确认码无效")?;
                crate::device::current()
                    .ok_or("设备控制不可用")?
                    .decide(id, v["allow"] == true);
                Ok(json!({}))
            }
            "fields" => settings::form(&self.app, None),
            "save" => {
                let result = settings::form(&self.app, Some(v))?;
                self.stop();
                Ok(result)
            }
            "portrait" => {
                let skin = self.app.api("/api/character", &json!({"op":"get"}))?;
                avatar::portrait(&skin)
            }
            "avatar" => {
                let skin = self.app.api("/api/character", &json!({"op":"get"}))?;
                avatar::frame(
                    &skin,
                    v["mood"].as_str().unwrap_or("neutral"),
                    v["open"].as_u64().unwrap_or(0),
                )
            }
            "import" => {
                let skin = if let Some(p) = v["path"].as_str() {
                    avatar::import(std::path::Path::new(p))?
                } else {
                    v["skin"].clone()
                };
                avatar::frame(&skin, "neutral", 0)?;
                avatar::frame(&skin, "icon", 0)?;
                self.app
                    .api("/api/character", &json!({"op":"save","skin":skin}))
            }
            "reset" => self.app.api("/api/character", &json!({"op":"reset"})),
            "chat-new" | "chat-open" | "clear" => {
                // Serialize switching with start. Detached network jobs carry the
                // old chat epoch and cannot commit after this transaction.
                let mut session = self.voice.lock().map_err(|_| "语音服务异常")?;
                if route == "clear" {
                    self.app.check_clear(v)?;
                }
                session.release()?;
                self.app.api(&format!("/api/{route}"), v)
            }
            "cancel" => {
                if self.app.cancel_pending(v)? {
                    Ok(json!({}))
                } else {
                    Err("请求已完成或尚未开始，如仍在等待请再点一次停止".into())
                }
            }
            "state" | "chat" | "chats" | "chat-delete" | "chat-rename" | "remember" | "forget"
            | "memory-edit" | "memory-preview" | "memory-apply" | "memory-sync" | "memory-open"
            | "ping" | "test-chat" | "motion" => self.app.api(&format!("/api/{route}"), v),
            _ => Err("未知操作".into()),
        }
    }
    pub fn exchange(&self, input: &[u8]) -> String {
        let call = || -> Result<Value> {
            if input.len() > 512 * 1024 {
                return Err("请求过大".into());
            }
            let v: Value = serde_json::from_slice(input).map_err(|_| "请求格式无效")?;
            let value = self.call(v["route"].as_str().ok_or("缺少操作")?, &v["data"])?;
            Ok(json!({"data":value}))
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(call))
            .unwrap_or_else(|_| Err("核心处理异常".into()))
            .unwrap_or_else(|e| json!({"error":e}))
            .to_string()
    }
}

// Shared labels describe configured services, not network reachability.
fn header(state: &Value) -> Value {
    let chat = &state["services"]["chat"];
    let model = chat["model"].as_str().unwrap_or("").trim();
    let url = chat["url"].as_str().unwrap_or("");
    let idle = if model.is_empty() || url.is_empty() {
        "待配置"
    } else if url.starts_with("https://api.deepseek.com/") && state["keyed"]["chat"] != true {
        "缺密钥"
    } else {
        "待输入"
    };
    let chat = match model {
        "" => "文字",
        "deepseek-chat" | "deepseek-flash" => "DeepSeek",
        name => name,
    };
    let voice = if state["voice"]["engine"] == "seeduplex" {
        "豆包"
    } else if state["voice"]["asrProvider"] == "doubao" {
        "豆包识别"
    } else {
        "经典语音"
    };
    json!({"chat":chat,"idle":idle,"voice":voice})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_distinguishes_file_stream_and_duplex() {
        let mut state = json!({"voice":{},"services":{"chat":{"model":"deepseek-flash","url":"https://api.deepseek.com/chat/completions"}}});
        assert_eq!(
            header(&state),
            json!({"chat":"DeepSeek","idle":"缺密钥","voice":"经典语音"})
        );
        state["voice"]["asrProvider"] = json!("doubao");
        assert_eq!(header(&state)["voice"], "豆包识别");
        state["voice"]["engine"] = json!("seeduplex");
        assert_eq!(header(&state)["voice"], "豆包");
    }
    #[test]
    fn native_cancel_only_succeeds_during_the_matching_request() {
        use std::{thread, time::Duration};
        use tiny_http::{Response, Server};

        let dir = std::env::temp_dir().join(hotdog::token());
        let rt = Runtime::new(Arc::new(App::new(&dir).unwrap()));
        let provider = Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/chat", provider.server_addr());
        rt.call(
            "save",
            &json!({"services.chat.url":url,"services.chat.model":"mock"}),
        )
        .unwrap();
        let args = json!({"id":"turn","text":"你好"});
        assert!(rt.call("cancel", &args).is_err());
        assert_eq!(rt.app.api("/api/cancel", &args).unwrap(), json!({}));
        thread::scope(|scope| {
            let turn = scope.spawn(|| rt.call("chat", &args));
            let request = provider
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert!(rt.call("cancel", &json!({"id":"other"})).is_err());
            assert_eq!(rt.call("cancel", &args).unwrap(), json!({}));
            assert!(rt.call("cancel", &args).is_err());
            request
                .respond(Response::from_string(
                    r#"{"choices":[{"message":{"content":"迟到的回复"}}]}"#,
                ))
                .unwrap();
            assert_eq!(turn.join().unwrap().unwrap_err(), "已停止回复");
        });
        assert_eq!(
            rt.call("state", &Value::Null).unwrap()["messages"],
            json!([])
        );
        rt.call("chat", &json!({"id":"done","text":"记住：苹果"}))
            .unwrap();
        assert!(rt.call("cancel", &json!({"id":"done"})).is_err());
        drop(rt);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn startup_reports_standby_even_before_audio_is_ready() {
        let dir = std::env::temp_dir().join(hotdog::token());
        let rt = Runtime::new(Arc::new(App::new(&dir).unwrap()));
        // Empty configuration exits before opening hardware. The first response
        // still describes the worker that was just created.
        let start = rt.call("start", &Value::Null).unwrap();
        assert_eq!(start["running"], true);
        assert_eq!(start["active"], false);
        assert_eq!(start["waiting"], true);
        assert_eq!(start["armed"], false);
        assert_eq!(start["level"], 0);
        rt.shutdown();
        drop(rt);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn switching_and_deleting_isolates_voice_jobs_and_memory() {
        let dir = std::env::temp_dir().join(hotdog::token());
        let rt = Runtime::new(Arc::new(App::new(&dir).unwrap()));
        let call = |r| rt.call(r, &json!({})).unwrap();
        rt.call(
            "save",
            &json!({"voice.engine":"seeduplex","services.seeduplex.key":"test-only"}),
        )
        .unwrap();
        rt.call("remember", &json!({"text":"喜欢苹果"})).unwrap();
        let epoch = rt.app.chat_epoch();
        rt.app.seed_turn_for(Some(epoch), "早上好", "你好").unwrap();
        call("chat-new");
        call("chat-new");
        assert_eq!(call("chats").as_array().unwrap().len(), 1);
        assert!(rt
            .app
            .seed_turn_for(Some(epoch), "旧问题", "迟到回复")
            .is_err());
        let late = rt.call(
            "chat",
            &json!({"id":"late","text":"旧问题","chatEpoch":epoch}),
        );
        assert_eq!(late.unwrap_err(), "聊天已切换");
        let first = call("chats")[0].clone();
        assert!(rt.call("chat-delete", &json!({"id":""})).is_err());
        rt.call("chat-open", &first).unwrap();
        assert_eq!(call("state")["messages"].as_array().unwrap().len(), 2);
        call("chat-new");
        let item = call("chats")[0].clone();
        rt.app.seed_turn("新消息", "收到").unwrap();
        rt.call("chat-delete", &item).unwrap();
        assert!(rt.call("chat-delete", &item).is_err());
        assert_eq!(call("state")["messages"][0]["text"], "新消息");
        let epoch = rt.app.chat_epoch();
        call("clear");
        assert!(rt
            .app
            .seed_turn_for(Some(epoch), "不要恢复", "已删除")
            .is_err());
        drop(rt);
        let rt = Runtime::new(Arc::new(App::new(&dir).unwrap()));
        let st = rt.call("state", &Value::Null).unwrap();
        assert_eq!(st["memories"][0], "喜欢苹果");
        assert_eq!(st["messages"], json!([]));
        assert_eq!(rt.call("chats", &Value::Null).unwrap(), json!([]));
        drop(rt);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn old_clear_confirmation_preserves_the_new_chat_and_credentials_stay_private() {
        let dir = std::env::temp_dir().join(hotdog::token());
        let rt = Runtime::new(Arc::new(App::new(&dir).unwrap()));
        let saved = rt
            .call(
                "save",
                &json!({"voice.engine":"seeduplex","services.seeduplex.key":"test-only"}),
            )
            .unwrap();
        let previous = rt.call("state", &Value::Null).unwrap();
        assert_eq!(previous["chatEpoch"], saved["chatEpoch"]);
        let old_confirmation = json!({"chatEpoch":previous["chatEpoch"]});
        let new = rt.call("chat-new", &Value::Null).unwrap();
        assert_ne!(previous["chatEpoch"], new["chatEpoch"]);
        rt.app.seed_turn("新会话", "继续").unwrap();
        assert_eq!(
            rt.call("clear", &old_confirmation).unwrap_err(),
            "聊天已切换"
        );
        let now = rt.call("state", &Value::Null).unwrap();
        assert_eq!(now["messages"][0]["text"], "新会话");
        assert_eq!(now["chatEpoch"], new["chatEpoch"]);
        let cleared = rt
            .call("clear", &json!({"chatEpoch":now["chatEpoch"]}))
            .unwrap();
        assert_eq!(cleared["messages"], json!([]));
        assert_ne!(now["chatEpoch"], cleared["chatEpoch"]);
        for view in [saved, previous, new, now, cleared] {
            assert!(!view.to_string().contains("test-only"));
        }
        drop(rt);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn renamed_chat_survives_open_restart_and_rearchive_without_changing_messages() {
        let dir = std::env::temp_dir().join(hotdog::token());
        let open = || Runtime::new(Arc::new(App::new(&dir).unwrap()));
        let rt = open();
        let original = rt
            .call(
                "chat",
                &json!({"id":"one","text":"记住：喜欢苹果","speak":true}),
            )
            .unwrap();
        rt.call("chat-new", &Value::Null).unwrap();
        let archived = rt.call("chats", &Value::Null).unwrap()[0].clone();
        assert_eq!(archived["title"], "记住：喜欢苹果");
        let epoch = rt.app.chat_epoch();
        let before = rt.call("state", &Value::Null).unwrap();
        let title = "🐾".repeat(48);
        let rename = json!({"id":archived["id"],"title":format!("  {title}　")});
        let state = rt.call("chat-rename", &rename).unwrap();
        assert_eq!(rt.app.chat_epoch(), epoch);
        assert_eq!(state, before);
        let named = rt.call("chats", &Value::Null).unwrap()[0].clone();
        assert_eq!(named["id"], archived["id"]);
        assert_eq!(named["at"], archived["at"]);
        assert_eq!(named["title"], title);
        let current = rt.call("chat-open", &archived).unwrap();
        assert_eq!(current["messages"], original["messages"]);
        assert_eq!(current["chatTitle"], title);
        assert!(rt.call("chat-rename", &rename).is_err());
        drop(rt);

        let rt = open();
        let empty = rt.call("chat-new", &Value::Null).unwrap();
        assert!(empty.get("chatTitle").is_none());
        drop(rt);

        let rt = open();
        let saved = rt.call("chats", &Value::Null).unwrap()[0].clone();
        assert_eq!(saved["title"], title);
        assert_eq!(
            rt.call("chat-open", &saved).unwrap()["messages"],
            original["messages"]
        );
        let cleared = rt.call("clear", &Value::Null).unwrap();
        assert!(cleared.get("chatTitle").is_none());
        assert_eq!(cleared["memories"], original["memories"]);
        rt.call("chat", &json!({"id":"two","text":"记住：喜欢西瓜"}))
            .unwrap();
        rt.call("chat-new", &Value::Null).unwrap();
        assert_eq!(
            rt.call("chats", &Value::Null).unwrap()[0]["title"],
            "记住：喜欢西瓜"
        );
        drop(rt);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn native_flow() {
        let dir = std::env::temp_dir().join(hotdog::token());
        let rt = Runtime::new(Arc::new(App::new(&dir).unwrap()));
        let call = |r| rt.call(r, &json!({})).unwrap();
        assert_eq!(call("status")["running"], false);
        assert!(call("avatar")["png"].as_str().unwrap().starts_with("iVBOR"));
        assert!(rt.exchange(b"invalid").contains("error"));
        let changes =
            json!({"name":"小豆","voice.waitSeconds":"7","services.seeduplex.key":"dummy-only"});
        let saved = rt.call("save", &changes).unwrap();
        assert_eq!(saved["name"], "小豆");
        assert_eq!(saved["voice"]["waitSeconds"], 7);
        assert!(!call("fields").to_string().contains("dummy-only"));
        assert!(rt.call("save", &json!({"voice.waitSeconds":"4"})).is_err());
        assert!(rt.call("import", &json!({"skin":{}})).is_err());
        assert!(rt.call("exit", &Value::Null).is_err());
        rt.call("remember", &json!({"text":"喜欢苹果"})).unwrap();
        call("chat-new");
        drop(rt);
        let app = App::new(&dir).unwrap();
        let st = app.api("/api/state", &Value::Null).unwrap();
        assert_eq!(st["keyed"]["seeduplex"], true);
        assert_eq!(st["memories"][0], "喜欢苹果");
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
