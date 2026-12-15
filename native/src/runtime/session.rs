//! The only owner of the native voice worker. Called under Runtime's voice
//! mutex, including when shutting down or changing the active conversation.
use crate::voice::{self, Control, Stage};
use hotdog::{App, Result};
use serde_json::{json, Value};
use std::{
    sync::{atomic::Ordering, Arc},
    thread::{self, JoinHandle},
};

struct Task {
    ctl: Arc<Control>,
    worker: JoinHandle<Result<()>>,
}

// Keep compact labels consistent on small displays. Detailed errors remain
// in phase, where there is room to show them without truncation.
fn summary(stage: Stage, phase: &str) -> &'static str {
    match stage {
        Stage::Waiting => "待唤醒",
        Stage::Preparing if phase.ends_with("即将返回待唤醒") => "异常",
        Stage::Preparing | Stage::Requested => "准备中",
        Stage::Active => match phase {
            "我在听" => "聆听中",
            "正在识别" => "识别中",
            "正在说话" => "正在说话",
            "正在思考" => "思考中",
            "正在连接豆包" => "连接中",
            _ => "异常",
        },
    }
}
#[derive(Default)]
pub(super) struct Session {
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

    pub(super) fn error(&mut self) -> Option<String> {
        self.reap();
        (!self.error.is_empty()).then(|| self.error.clone())
    }
    pub(super) fn stop(&self) {
        if let Some(t) = &self.task {
            t.ctl.stop()
        }
    }
    pub(super) fn release(&mut self) -> Result<()> {
        if let Some(t) = self.task.take() {
            t.ctl.stop();
            // The session was explicitly stopped. Any previous device error
            // belongs to that session, but a panic must still be reported.
            let _ = t.worker.join().map_err(|_| "语音线程异常停止")?;
        }
        self.error.clear();
        self.dirty = true;
        Ok(())
    }
    fn start(&mut self, app: &Arc<App>, direct: bool) -> Result<()> {
        if let Some(t) = &self.task {
            if t.ctl.stopped() {
                return Err("正在释放麦克风，请稍后再试".into());
            }
            if direct {
                t.ctl.start();
            }
            return Ok(());
        }
        let ctl = Arc::new(Control::new(false, direct));
        let (app, control) = (app.clone(), ctl.clone());
        let worker = thread::Builder::new()
            .name("hotdog-voice".into())
            .spawn(move || voice::run(&app, &control, None))
            .map_err(|e| e.to_string())?;
        self.task = Some(Task { ctl, worker });
        self.error.clear();
        Ok(())
    }
    pub(super) fn handle(&mut self, app: &Arc<App>, route: &str, direct: bool) -> Result<Value> {
        if app.quit.load(Ordering::Acquire) {
            return Err("服务正在关闭".into());
        }
        self.reap();
        match route {
            "start" => self.start(app, direct)?,
            "stop" => self.stop(),
            "hangup" => {
                if let Some(t) = &self.task {
                    t.ctl.end_call()
                }
            }
            _ => {}
        }
        let out = self.status();
        #[cfg(not(target_os = "android"))]
        let out = Self::with_device_events(out);
        Ok(out)
    }

    #[cfg(not(target_os = "android"))]
    fn with_device_events(mut out: Value) -> Value {
        if let Some(b) = crate::device::current() {
            if let Some(req) = b.pending() {
                out["pending"] = json!({"id":req.id,"label":req.label})
            }
            if let Some(msg) = b.message() {
                out["notice"] = json!(msg)
            }
        }

        out
    }
    fn status(&mut self) -> Value {
        let dirty = std::mem::take(&mut self.dirty);
        let Some(task) = &self.task else {
            return json!({"running":false,"active":false,"starting":false,"armed":false,
                "waiting":false,"phase":self.error,"dirty":dirty,"level":0,"mood":"neutral",
                "summary":if self.error.is_empty() {"待开始"} else {"启动失败"}});
        };
        let c = &task.ctl;
        let (stage, phase) = c.progress();
        let live = !c.stopped();
        let changed = c.dirty.swap(false, Ordering::AcqRel);
        json!({
            "running":true,
            "active":live && stage==Stage::Active,
            "starting":live && stage==Stage::Requested,
            "waiting":live && stage!=Stage::Active,
            "armed":live && stage==Stage::Waiting,
            "phase":phase,
            "summary":if live {summary(stage,&phase)} else {"结束中"},
            "dirty":dirty||changed,
            "mood":*c.mood.lock().unwrap(),
            "level":c.level.load(Ordering::Relaxed)
        })
    }
}

#[test]
fn compact_status_tracks_the_live_session() {
    assert_eq!(summary(Stage::Waiting, "等待唤醒"), "待唤醒");
    assert_eq!(summary(Stage::Requested, ""), "准备中");
    for (phase, short) in [
        ("我在听", "聆听中"),
        ("正在识别", "识别中"),
        ("正在思考", "思考中"),
        ("正在说话", "正在说话"),
        ("正在连接豆包", "连接中"),
        ("识别超时", "异常"),
    ] {
        assert_eq!(summary(Stage::Active, phase), short);
    }
}
