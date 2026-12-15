//! Only typed operations may cross this boundary. There is no shell tool.
//! An approval identifies one in-memory request. Files are never a source of
//! operation names or parameters for the executor.
use hotdog::{token, DeviceRequests, Result};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};
#[cfg(windows)]
#[path = "win_controls.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "linux_controls.rs"]
mod platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    Step(i32),
    Set(i32),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Volume(Change),
    Light(Change),
    Mute(bool),
}
impl Action {
    fn code(self) -> &'static str {
        match self {
            Self::Volume(Change::Set(_)) => "volume_set",
            Self::Light(Change::Set(_)) => "brightness_set",
            Self::Volume(Change::Step(v)) => {
                if v > 0 {
                    "volume_up"
                } else {
                    "volume_down"
                }
            }
            Self::Light(Change::Step(v)) => {
                if v > 0 {
                    "brightness_up"
                } else {
                    "brightness_down"
                }
            }
            Self::Mute(true) => "mute",
            Self::Mute(false) => "unmute",
        }
    }
    fn label(self) -> String {
        let (name, delta) = match self {
            Self::Mute(m) => {
                return if m {
                    "系统静音"
                } else {
                    "解除系统静音"
                }
                .into()
            }
            Self::Volume(d) => ("系统音量", d),
            Self::Light(d) => ("屏幕亮度", d),
        };
        match delta {
            Change::Set(x) => format!("{name}调到 {x}%"),
            Change::Step(x) => format!("{name}调整 {x:+} 个百分点"),
        }
    }
}
impl Change {
    fn target(self, now: i32, min: i32) -> i32 {
        match self {
            Self::Set(x) => x,
            Self::Step(x) => now + x,
        }
        .clamp(min, 100)
    }
}
fn percent(raw: &str) -> Option<i32> {
    let raw = raw
        .trim_end_matches(['%', '％'])
        .trim_start_matches("百分之");
    if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
        return raw.parse::<i32>().ok().filter(|v| *v <= 100);
    }
    if raw == "一百" || raw == "百" {
        return Some(100);
    }
    let digit = |v: &str| {
        ["零", "一", "二", "三", "四", "五", "六", "七", "八", "九"]
            .iter()
            .position(|s| *s == v)
            .map(|v| v as i32)
    };
    if let Some((a, b)) = raw.split_once('十') {
        Some(
            (if a.is_empty() { 1 } else { digit(a)? }) * 10
                + if b.is_empty() { 0 } else { digit(b)? },
        )
    } else {
        digit(raw)
    }
}
fn parse(text: &str) -> Option<Action> {
    if text.len() > 160 {
        return None;
    }
    let clean = text
        .trim()
        .trim_end_matches(['。', '！', '!', '.'])
        .replace(' ', "");
    let mut t = clean.as_str();
    for pre in [
        "麻烦", "请", "你", "帮我", "给我", "把", "系统", "电脑", "的",
    ] {
        t = t.strip_prefix(pre).unwrap_or(t)
    }
    t = t.trim_end_matches(['吧', '哦', '呀']);
    match t {
        "静音" | "打开静音" | "关闭声音" | "关掉声音" | "声音关掉" => {
            return Some(Action::Mute(true))
        }
        "取消静音" | "解除静音" | "恢复声音" | "打开声音" | "关闭静音" => {
            return Some(Action::Mute(false))
        }
        _ => {}
    }
    for (noun, light) in [
        ("屏幕亮度", true),
        ("屏幕", true),
        ("亮度", true),
        ("声音", false),
        ("音量", false),
    ] {
        let Some(rest) = t.strip_prefix(noun).or_else(|| t.strip_suffix(noun)) else {
            continue;
        };
        let rest = rest.strip_prefix("再").unwrap_or(rest);
        let action = if light { Action::Light } else { Action::Volume };
        for pre in [
            "调整到",
            "调到",
            "调至",
            "设为",
            "设置为",
            "设置成",
            "调成",
            "降低到",
            "提高到",
        ] {
            if let Some(raw) = rest.strip_prefix(pre) {
                let n = percent(raw)?;
                return (n >= if light { 5 } else { 0 }).then_some(action(Change::Set(n)));
            }
        }
        let rest = rest
            .trim_end_matches("一点点")
            .trim_end_matches("一点")
            .trim_end_matches('点');
        let sign = match rest {
            "调大" | "增大" | "大" | "调高" | "提高" | "高" | "增加" | "调亮" | "亮" | "太小了"
            | "太暗了" => 1,
            "调小" | "减小" | "小" | "调低" | "降低" | "低" | "减小音量" | "调暗" | "暗"
            | "太大了" | "太亮了" => -1,
            _ => continue,
        };
        return Some(action(Change::Step(sign * 10)));
    }
    None
}
#[derive(Clone)]
pub struct Request {
    pub id: String,
    pub label: String,
    action: Action,
    start: Instant,
}
#[derive(Default)]
struct State {
    pending: Option<Request>,
    notice: Option<String>,
    busy: bool,
}
#[derive(Clone)]
pub struct Broker {
    dir: PathBuf,
    state: Arc<Mutex<State>>,
}
static INSTANCE: OnceLock<Broker> = OnceLock::new();
pub fn current() -> Option<&'static Broker> {
    INSTANCE.get()
}
const FILE: &str = ".device-request";
const TTL: Duration = Duration::from_secs(30);
fn create(path: &Path, s: &str) -> Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
        .and_then(|mut f| f.write_all(s.as_bytes()))
        .map_err(|_| "无法写入确认请求".into())
}
fn accept(request: &Request, id: &str, allow: bool, elapsed: Duration) -> bool {
    allow && request.id == id && elapsed < TTL
}
impl Broker {
    pub fn new(dir: &Path) -> Self {
        let result = Self {
            dir: dir.to_owned(),
            state: Arc::default(),
        };
        let _ = fs::remove_file(dir.join(FILE));
        let _ = INSTANCE.set(result.clone());
        result
    }
    pub fn pending(&self) -> Option<Request> {
        self.state.lock().unwrap().pending.clone()
    }
    pub fn message(&self) -> Option<String> {
        self.state.lock().unwrap().notice.take()
    }
    pub fn decide(&self, id: &str, allow: bool) {
        let mut state = self.state.lock().unwrap();
        if !state.pending.as_ref().is_some_and(|r| r.id == id) {
            return;
        }
        let req = state.pending.take().unwrap();
        let ok = accept(&req, id, allow, req.start.elapsed());
        state.busy = true;
        let _ = fs::remove_file(self.dir.join(FILE));
        let inner = self.state.clone();
        thread::spawn(move || {
            let result = if ok {
                platform::perform(req.action).unwrap_or_else(|e| format!("未完成 · {e}"))
            } else {
                "已取消设备操作".into()
            };
            eprintln!("{result}");
            let mut state = inner.lock().unwrap();
            state.notice = Some(result);
            state.busy = false;
        });
    }
    pub fn cancel(&self) {
        if let Some(req) = self.pending() {
            self.decide(&req.id, false)
        }
    }
}
impl DeviceRequests for Broker {
    fn candidate(&self, user: &str) -> bool {
        parse(user).is_some()
    }
    fn propose(&self, user: &str, intent: Option<&str>) -> String {
        let Some(action) = parse(user) else {
            return "没有识别出明确的设备操作。".into();
        };
        if intent.is_some_and(|i| i.trim() != action.code()) {
            return "操作意图不一致，未调整设备。".into();
        }
        let mut state = self.state.lock().unwrap();
        if state.busy || state.pending.is_some() {
            return "请先处理上一条设备操作。".into();
        }
        let label = action.label();
        let id = token()[..12].to_string();
        let req = Request {
            id: id.clone(),
            label: label.clone(),
            action,
            start: Instant::now(),
        };
        if create(&self.dir.join(FILE), &format!("{id}\n{label}")).is_err() {
            return "无法创建确认请求，未调整设备。".into();
        }
        eprintln!("请在 30 秒内确认「{label}」 · --approve {id} 或 --deny {id}");
        state.pending = Some(req);
        drop(state);
        let broker = self.clone();
        thread::spawn(move || {
            let path = broker.dir.join(format!(".decision-{id}"));
            while let Some(r) = broker.pending().filter(|p| p.id == id) {
                if r.start.elapsed() >= TTL {
                    broker.decide(&id, false);
                    break;
                }
                if let Ok(v) = fs::read_to_string(&path) {
                    if matches!(v.as_str(), "yes" | "no") {
                        broker.decide(&id, v == "yes");
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(150));
            }
            let _ = fs::remove_file(path);
        });
        format!("请在设备上确认是否将{label}。")
    }
}
pub fn reply(dir: &Path, mode: &str, id: &str) -> Result<()> {
    let f = dir.join(FILE);
    let age = fs::metadata(&f)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok());
    if !age.is_some_and(|t| t < TTL) {
        return Err("没有有效的确认请求".into());
    }
    let body = fs::read_to_string(f).map_err(|_| "没有待处理的请求")?;
    let (key, label) = body.split_once('\n').ok_or("请求无效")?;
    if key.len() != 12 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("确认码无效".into());
    }
    if mode == "--pending" {
        println!(
            "{}  ·  --approve {key} 或 --deny {key}",
            label.replace(char::is_control, " ")
        );
        return Ok(());
    }
    if key != id {
        return Err("请求已过期或确认码不匹配".into());
    }
    create(
        &dir.join(format!(".decision-{key}")),
        if mode == "--approve" { "yes" } else { "no" },
    )?;
    println!("确认选择已提交，结果见运行中的热狗或服务日志");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limited_vocabulary() {
        assert_eq!(
            parse("请帮我把屏幕亮度调到百分之六十。"),
            Some(Action::Light(Change::Set(60)))
        );
        assert_eq!(parse("调小声音"), Some(Action::Volume(Change::Step(-10))));
        assert_eq!(parse("声音大一点"), Some(Action::Volume(Change::Step(10))));
        assert_eq!(parse("取消静音"), Some(Action::Mute(false)));
        assert_eq!(parse("静音"), Some(Action::Mute(true)));
        for x in [
            "不要静音",
            "打开声音然后关机",
            "音量调到101%",
            "记住：静音",
            "他说“静音”",
            "亮度调到0",
            "怎么调大声音",
            "shutdown",
            "音量调到-5",
        ] {
            assert_eq!(parse(x), None)
        }
        assert_eq!(Change::Step(10).target(99, 0), 100);
        assert_eq!(Change::Step(-10).target(7, 5), 5);
    }
    #[test]
    fn confirmation_is_scoped_and_expires() {
        let r = Request {
            id: "123".into(),
            label: String::new(),
            action: Action::Mute(true),
            start: Instant::now(),
        };
        assert!(!accept(&r, "wrong", true, Duration::ZERO));
        assert!(!accept(&r, "123", false, Duration::ZERO));
        assert!(!accept(&r, "123", true, TTL));
        assert!(accept(&r, "123", true, Duration::ZERO));
    }
}
