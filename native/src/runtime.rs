//! Request routing for WinUI, GTK and Android. All endpoints share one App.
mod session;
use crate::{avatar, settings};
use hotdog::{App, Result};
use serde_json::{json, Value};
use session::Session;
use std::sync::{atomic::Ordering, Arc, Mutex};

pub struct Runtime {
    app: Arc<App>,
    voice: Mutex<Session>,
}
impl Runtime {
    pub fn new(app: Arc<App>) -> Self {
        Self {
            app,
            voice: Mutex::default(),
        }
    }
    pub fn voice_error(&self) -> Option<String> {
        self.voice.lock().ok()?.error()
    }
    pub fn stop(&self) {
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
        if self.app.quit.load(Ordering::Acquire) {
            return Err("服务正在关闭".into());
        }
        match route {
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
                session.release()?;
                self.app.api(&format!("/api/{route}"), v)
            }
            "state" | "chat" | "cancel" | "chats" | "chat-delete" | "remember" | "forget"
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

#[cfg(test)]
mod tests {
    use super::*;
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
