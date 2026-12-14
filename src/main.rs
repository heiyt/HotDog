#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod cli;
mod seed;
use hotdog::{token, App, Result};
use serde_json::json;
use std::{
    env, fs,
    io::Read,
    path::PathBuf,
    sync::{atomic::Ordering, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Method, Request, Server};
mod web_util;
use web_util::{hdr, open, respond};
struct Web {
    app: App,
    host: String,
    secret: String,
    seed: seed::Bridge,
}
impl Web {
    fn process(self: &Arc<Self>, req: &mut Request) -> Result<(&'static str, Vec<u8>)> {
        if hdr(req, "Host") != self.host {
            return Err("请使用程序打开的本机地址".into());
        }
        let path = req.url().to_owned();
        if req.method() == &Method::Get {
            return match path.as_str() {
                "/" => Ok((
                    "text/html; charset=utf-8",
                    include_str!("../ui/index.html")
                        .replace("@PUPPY@", include_str!("../ui/puppy.svg"))
                        .replace("@TOKEN@", &self.secret)
                        .into_bytes(),
                )),
                "/icon.svg" => Ok(("image/svg+xml", include_bytes!("../ui/icon.svg").to_vec())),
                "/app.js" => Ok((
                    "text/javascript; charset=utf-8",
                    concat!(
                        include_str!("../ui/fft.js"),
                        "\n",
                        include_str!("../ui/desktop.js"),
                        "\n",
                        include_str!("../ui/vad.js"),
                        "\n",
                        include_str!("../ui/turn.js"),
                        "\n",
                        include_str!("../ui/pinyin-pro.js"),
                        "\n",
                        include_str!("../ui/seed-input.js"),
                        "\n",
                        include_str!("../ui/seed.js"),
                        "\n",
                        include_str!("../ui/voice.js"),
                        "\n",
                        include_str!("../ui/puppy.js"),
                        "\n",
                        include_str!("../ui/character.js"),
                        "\n",
                        include_str!("../ui/app.js")
                    )
                    .as_bytes()
                    .to_vec(),
                )),
                "/seed-mic.js" => Ok((
                    "text/javascript",
                    include_bytes!("../ui/seed-mic.js").to_vec(),
                )),
                "/kws.js" => Ok((
                    "text/javascript",
                    concat!(
                        include_str!("../ui/fft.js"),
                        "\n",
                        include_str!("../ui/fbank.js"),
                        "\n",
                        include_str!("../ui/kws.js")
                    )
                    .as_bytes()
                    .to_vec(),
                )),
                "/kws-tokens.txt" => Ok((
                    "text/plain; charset=utf-8",
                    include_bytes!("../audio/kws-tokens.txt").to_vec(),
                )),
                "/kws-encoder.onnx" => Ok((
                    "application/octet-stream",
                    include_bytes!("../audio/kws-encoder.onnx").to_vec(),
                )),
                "/kws-decoder.onnx" => Ok((
                    "application/octet-stream",
                    include_bytes!("../audio/kws-decoder.onnx").to_vec(),
                )),
                "/kws-joiner.onnx" => Ok((
                    "application/octet-stream",
                    include_bytes!("../audio/kws-joiner.onnx").to_vec(),
                )),
                "/vad-worker.js" => Ok((
                    "text/javascript",
                    include_bytes!("../ui/vad-worker.js").to_vec(),
                )),
                "/silero-vad.onnx" => Ok((
                    "application/octet-stream",
                    include_bytes!("../audio/silero-vad.onnx").to_vec(),
                )),
                "/speaker.js" => Ok((
                    "text/javascript",
                    concat!(
                        include_str!("../ui/fft.js"),
                        "\n",
                        include_str!("../ui/fbank.js"),
                        "\n",
                        include_str!("../ui/speaker.js")
                    )
                    .as_bytes()
                    .to_vec(),
                )),
                "/ort.wasm.min.js" => Ok((
                    "text/javascript",
                    include_bytes!("../audio/ort.wasm.min.js").to_vec(),
                )),
                "/ort-wasm.wasm" => Ok((
                    "application/wasm",
                    include_bytes!("../audio/ort-wasm.wasm").to_vec(),
                )),
                "/campplus.onnx" => Ok((
                    "application/octet-stream",
                    include_bytes!("../audio/campplus.onnx").to_vec(),
                )),
                "/rnnoise.js" => Ok((
                    "text/javascript",
                    include_bytes!("../audio/rnnoise.js").to_vec(),
                )),
                "/rnnoise.wasm" => Ok((
                    "application/wasm",
                    include_bytes!("../audio/rnnoise.wasm").to_vec(),
                )),
                "/style.css" => Ok((
                    "text/css; charset=utf-8",
                    include_bytes!("../ui/style.css").to_vec(),
                )),
                _ => Err("找不到资源".into()),
            };
        }
        let origin = hdr(req, "Origin");
        if req.method() != &Method::Post
            || hdr(req, "X-HotDog") != self.secret
            || (!origin.is_empty() && origin != format!("http://{}", self.host))
        {
            return Err("页面已失效，请刷新".into());
        }
        let limit = App::limit(&path);
        if req.body_length().unwrap_or(usize::MAX) > limit {
            return Err("请求太大或没有提供长度".into());
        }
        let mut body = Vec::new();
        req.as_reader()
            .take(limit as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|_| "读取请求失败")?;
        if path == "/api/seed" {
            return Ok((
                "application/json",
                seed::begin(self)?.to_string().into_bytes(),
            ));
        }
        self.app.dispatch(&path, &body)
    }
    fn handle(self: &Arc<Self>, mut r: Request) {
        match self.process(&mut r) {
            Ok((mime, data)) => respond(r, 200, mime, data),
            Err(e) => respond(
                r,
                400,
                "application/json",
                json!({"error":e}).to_string().into_bytes(),
            ),
        }
    }
}

fn data_dir() -> Result<PathBuf> {
    #[cfg(windows)]
    let root = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    migrate_default(root.unwrap_or_else(|| PathBuf::from(".")))
}

// Only relocate the old app's own default folder. Explicit paths stay untouched.
fn migrate_default(root: PathBuf) -> Result<PathBuf> {
    let old = root.join("Xiaowei");
    let new = root.join("热狗");
    if new.try_exists().map_err(|_| "无法检查热狗数据目录")?
        || !old.try_exists().map_err(|_| "无法检查旧数据目录")?
        || old.is_symlink()
        || !old.is_dir()
    {
        return Ok(new);
    }
    let lock = old.join(".xiaowei.lock");
    if !lock.is_file() && !old.join("state.json").is_file() && !old.join("providers.json").is_file()
    {
        return Ok(new);
    }
    if lock.is_file() {
        let f = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock)
            .map_err(|_| "无法打开旧数据目录锁")?;
        f.try_lock()
            .map_err(|_| "请先退出正在使用数据目录的旧版程序，再启动热狗")?;
    }
    fs::rename(&old, &new)
        .map_err(|e| format!("旧数据目录改名失败，请关闭占用该目录的程序再重试。{e}"))?;
    let old_lock = new.join(".xiaowei.lock");
    let new_lock = new.join(".hotdog.lock");
    if old_lock.is_file() && !new_lock.exists() {
        let _ = fs::rename(old_lock, new_lock);
    }
    Ok(new)
}

fn run() -> Result<()> {
    let mut dir = None;
    let mut port = 17833u16;
    let mut terminal = false;
    let mut login = false;
    let mut browser = true;
    let mut args = env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--login-voice" => login = true,
            "--check-seed" => return seed::check_network(),
            "--cli" => terminal = true,
            "--no-open" => browser = false,
            "--data-dir" => dir = Some(PathBuf::from(args.next().ok_or("请提供目录")?)),
            "--port" => {
                port = args
                    .next()
                    .and_then(|x| x.parse().ok())
                    .filter(|x| *x > 0)
                    .ok_or("无效端口")?
            }
            _ => {
                return Err(
                    "热狗 [--cli | --no-open | --check-seed] [--port 17833] [--data-dir PATH]"
                        .into(),
                )
            }
        }
    }
    let dir = match dir {
        Some(dir) => dir,
        None => data_dir()?,
    };
    if terminal {
        return cli::run(&App::new(&dir)?);
    }
    let host = format!("127.0.0.1:{port}");
    let url = format!("http://{host}/");
    let server = match Server::http(&host) {
        Ok(s) => Arc::new(s),
        Err(_)
            if browser
                && !login
                && ureq::get(&url)
                    .timeout(Duration::from_secs(1))
                    .call()
                    .ok()
                    .and_then(|r| r.into_string().ok())
                    .is_some_and(|body| body.contains("hotdog-token")) =>
        {
            open(&url);
            return Ok(());
        }
        Err(_) if login => return Ok(()),
        Err(_) => return Err(format!("端口 {port} 已被占用，请使用 --port 更换端口")),
    };
    let app = Arc::new(Web {
        app: App::new(&dir)?,
        host,
        secret: token(),
        seed: seed::Bridge::default(),
    });
    let last = Arc::new(Mutex::new(Instant::now()));
    let (enabled, _auto_mic) = app.app.startup_voice();
    if login && !enabled {
        return Ok(());
    }
    for _ in 0..6 {
        let (http, app, last) = (server.clone(), app.clone(), last.clone());
        thread::spawn(move || {
            while let Ok(req) = http.recv() {
                *last.lock().unwrap() = Instant::now();
                app.handle(req);
            }
        });
    }
    println!("热狗  {url}  数据目录 {}", dir.display());
    if browser {
        #[cfg(target_os = "linux")]
        if web_util::phosh(&url, _auto_mic, &dir) {
            return app.app.shutdown_actions();
        }
        open(&url)
    }
    while !app.app.quit.load(Ordering::SeqCst) {
        if browser && !app.seed.busy() && last.lock().unwrap().elapsed() > Duration::from_secs(180)
        {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }
    thread::sleep(Duration::from_millis(300));
    app.app.shutdown_actions()
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        #[cfg(windows)]
        {
            #[link(name = "user32")]
            extern "system" {
                fn MessageBoxW(w: usize, text: *const u16, title: *const u16, flags: u32) -> i32;
            }
            if !env::args().any(|s| s == "--no-open" || s == "--cli") {
                let msg: Vec<_> = error.encode_utf16().chain(Some(0)).collect();
                let title: Vec<_> = "热狗".encode_utf16().chain(Some(0)).collect();
                unsafe {
                    MessageBoxW(0, msg.as_ptr(), title.as_ptr(), 16);
                }
            }
        }
        std::process::exit(1);
    }
}
