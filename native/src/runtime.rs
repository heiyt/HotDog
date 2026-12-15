use crate::{
    avatar, settings,
    voice::{self, Control},
};
use hotdog::{App, Result};
use serde_json::{json, Value};
use std::{
    sync::{atomic::Ordering, Arc, Mutex},
    thread::{self, JoinHandle},
};

struct Task {
    ctl: Arc<Control>,
    worker: JoinHandle<Result<()>>,
}
#[derive(Default)]
struct Session {
    task: Option<Task>,
    error: String,
    dirty: bool,
}
impl Session {
    fn reap(&mut self) {
        if self.task.as_ref().is_some_and(|t| t.worker.is_finished()) {
            let t = self.task.take().unwrap();
            self.dirty = true;
            self.error = match t.worker.join() {
                Ok(Ok(())) => String::new(),
                Ok(Err(e)) => e,
                Err(_) => "语音线程异常停止".into(),
            };
        }
    }
}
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
        let mut s = self.voice.lock().ok()?;
        s.reap();
        (!s.error.is_empty()).then(|| s.error.clone())
    }
    pub fn stop(&self) {
        if let Some(t) = &self.voice.lock().unwrap().task {
            t.ctl.stop()
        }
    }
    pub fn shutdown(&self) {
        self.app.quit.store(true, Ordering::Release);
        if let Some(t) = self.voice.lock().unwrap().task.take() {
            t.ctl.stop();
            let _ = t.worker.join();
        }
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
            "start" | "stop" | "hangup" | "status" => {
                let mut session = self.voice.lock().map_err(|_| "语音服务异常")?;
                session.reap();
                if route == "start" {
                    let direct = v["direct"] == true;
                    if let Some(t) = &session.task {
                        if t.ctl.stopped() {
                            return Err("正在释放麦克风，请稍后再试".into());
                        }
                        if direct && t.ctl.waiting.load(Ordering::Acquire) {
                            t.ctl.start()
                        }
                    } else {
                        let ctl = Arc::new(Control::new(false, direct));
                        ctl.status("正在准备语音");
                        let (app, control) = (self.app.clone(), ctl.clone());
                        let worker = thread::Builder::new()
                            .name("hotdog-voice".into())
                            .spawn(move || voice::run(&app, &control, None))
                            .map_err(|e| e.to_string())?;
                        session.task = Some(Task { ctl, worker });
                        session.error.clear();
                    }
                }
                let mut out = json!({"running":false,"waiting":false,"phase":session.error,"dirty":session.dirty,"level":0,"mood":"neutral"});
                session.dirty = false;
                if let Some(t) = &session.task {
                    let c = &t.ctl;
                    if route == "stop" {
                        c.stop()
                    } else if route == "hangup" {
                        c.end_call()
                    }
                    out["running"] = json!(true);
                    out["waiting"] = json!(c.waiting.load(Ordering::Acquire));
                    out["phase"] = json!(*c.phase.lock().unwrap());
                    out["mood"] = json!(*c.mood.lock().unwrap());
                    out["level"] = json!(c.level.load(Ordering::Relaxed));
                    if c.dirty.swap(false, Ordering::AcqRel) {
                        out["dirty"] = json!(true);
                    }
                }
                #[cfg(not(target_os = "android"))]
                if let Some(b) = crate::device::current() {
                    if let Some(req) = b.pending() {
                        out["pending"] = json!({"id":req.id,"label":req.label})
                    }
                    if let Some(msg) = b.message() {
                        out["notice"] = json!(msg)
                    }
                }
                Ok(out)
            }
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
            "state" | "chat" | "cancel" | "chats" | "chat-new" | "chat-open" | "chat-delete"
            | "remember" | "forget" | "memory-edit" | "memory-preview" | "memory-apply"
            | "memory-sync" | "memory-open" | "ping" | "test-chat" | "motion" => {
                self.app.api(&format!("/api/{route}"), v)
            }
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
