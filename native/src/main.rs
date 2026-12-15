#![cfg_attr(windows, windows_subsystem = "windows")]
#[path = "../../src/cli.rs"]
mod cli;
use hotdog_runtime::{audio, device, voice, wake};
#[cfg(target_os = "linux")]
mod service;
use hotdog::{App, Result};
use serde_json::{json, Value};
use std::{env, path::PathBuf, process::ExitCode, sync::Arc};

const USAGE: &str = "热狗 8.1.0 · Rust 核心
hotdog-core                Linux 后台服务，图形界面请运行 hotdog-ui
Linux 可用 --status 查询后台、--stop 关麦、--shutdown 退出后台
hotdog-core --voice               本地等待唤醒，告别后继续待机
hotdog-core --talk                直接通话，结束后退出
hotdog-core --cli                 终端文字聊天
hotdog-core --devices             显示音频设备
hotdog-core --pending             查看待确认的音量和亮度请求
hotdog-core --approve 确认码       只批准这一次操作（30 秒有效）
hotdog-core --deny 确认码          拒绝本次操作
hotdog-core --check-seed          检查豆包网络，不发起通话
hotdog-core --set-voice 模式 唤醒词  保存语音设置，模式为 classic 或 seeduplex
hotdog-core --set-asr file|doubao  选择经典模式的普通识别或豆包流式识别
hotdog-core --check-wake 词 文件   用本机 16 kHz WAV 检查唤醒，不联网
可附加 --data-dir 目录。--voice 可附加 --wake 你好热狗 临时指定唤醒词。";

fn check_wake(word: &str, path: &str) -> Result<()> {
    let mut detector = wake::Wake::new(word).map_err(|e| e.to_string())?;
    let (mut pcm, rate) = audio::decode(std::fs::read(path).map_err(|e| e.to_string())?)?;
    if rate != 16000 {
        return Err("请用 16 kHz WAV 文件".into());
    }
    pcm.extend([0; 16000]);
    for (i, part) in pcm.as_chunks::<320>().0.iter().enumerate() {
        if detector.feed(part).map_err(|e| e.to_string())? {
            println!("唤醒成功 · {} ms", (i + 1) * 20);
            return Ok(());
        }
    }
    Err("未检测到唤醒词".into())
}
fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    let mut dir = None;
    let mut mode = String::new();
    let mut word = None;
    let mut engine = None;
    let mut asr = None;
    let mut approval = String::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--data-dir" => dir = Some(PathBuf::from(args.next().ok_or("缺少数据目录")?)),
            "--wake" => word = Some(args.next().ok_or("缺少唤醒词")?),
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            #[cfg(target_os = "linux")]
            "--status" | "--stop" | "--shutdown" if mode.is_empty() => mode = a,
            "--devices" => return audio::devices(),
            "--check-seed" => return voice::resolve::check_network(),
            "--pending" | "--approve" | "--deny" if mode.is_empty() => {
                if a != "--pending" {
                    approval = args.next().ok_or("缺少一次性确认码")?
                }
                mode = a;
            }
            "--check-wake" => {
                return check_wake(
                    &args.next().ok_or("缺少唤醒词")?,
                    &args.next().ok_or("缺少音频文件")?,
                )
            }
            "--cli" | "--voice" | "--talk" | "--login-voice" if mode.is_empty() => mode = a,
            "--set-asr" if mode.is_empty() => {
                mode = a;
                let provider = args.next().ok_or("请选择 file 或 doubao")?;
                if !matches!(provider.as_str(), "file" | "doubao") {
                    return Err("请选择 file 或 doubao".into());
                }
                asr = Some(provider);
            }
            "--set-voice" if mode.is_empty() => {
                mode = a;
                engine = Some(args.next().ok_or("缺少语音模式")?);
                word = Some(args.next().ok_or("缺少唤醒词")?);
            }
            _ => return Err(USAGE.into()),
        }
    }
    #[cfg(windows)]
    let root = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    let path = dir
        .or_else(|| root.map(|r| r.join("热狗")))
        .ok_or("请用 --data-dir 指定数据目录")?;
    if matches!(mode.as_str(), "--pending" | "--approve" | "--deny") {
        return device::reply(&path, &mode, &approval);
    }
    #[cfg(target_os = "linux")]
    if matches!(mode.as_str(), "--status" | "--stop" | "--shutdown") {
        println!(
            "{}",
            service::socket::request(&path, &mode[2..], Value::Null)?
        );
        return Ok(());
    }
    let broker_app = App::new(&path)?;
    let app = Arc::new(broker_app.with_device_requests(device::Broker::new(&path)));
    if let Some(engine) = engine {
        let mut cfg = app.api("/api/state", &Value::Null)?;
        let key = match engine.as_str() {
            "classic" => "wakeWord",
            "seeduplex" => "seedWord",
            _ => return Err("请选择 classic 或 seeduplex".into()),
        };
        let name = word.unwrap();
        wake::Wake::new(&name).map_err(|e| e.to_string())?;
        cfg["voice"][key] = json!(name);
        cfg["voice"]["engine"] = json!(engine);
        app.api("/api/settings", &cfg)?;
        println!("已保存 {engine} · {name}");
        return Ok(());
    }
    if word.is_some() && mode != "--voice" {
        return Err("--wake 仅可与 --voice 一起使用".into());
    }
    if let Some(provider) = asr {
        let mut cfg = app.api("/api/state", &Value::Null)?;
        cfg["voice"]["asrProvider"] = json!(provider);
        app.api("/api/settings", &cfg)?;
        println!("已保存经典模式的语音识别选项 {provider}，当前语音模式未切换");
        return Ok(());
    }
    let result = match mode.as_str() {
        "--cli" => cli::run(&app),
        #[cfg(target_os = "linux")]
        "--voice" if word.is_none() => service::serve(&path, app.clone(), false, true),
        "--voice" | "--talk" => {
            let ctl = Arc::new(voice::Control::new(true, mode == "--talk"));
            let signal = ctl.clone();
            ctrlc::set_handler(move || signal.stop()).map_err(|e| e.to_string())?;
            // Direct mode is a single call and never re-arms the mic.
            let override_word = if mode == "--talk" {
                Some("")
            } else {
                word.as_deref()
            };
            voice::run(&app, &ctl, override_word)
        }
        #[cfg(target_os = "linux")]
        _ => service::serve(&path, app.clone(), mode == "--login-voice", false),
        #[cfg(windows)]
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    };
    app.quit.store(true, std::sync::atomic::Ordering::Release);
    if let Some(broker) = device::current() {
        broker.cancel()
    }
    result.and(app.shutdown_actions())
}
fn main() -> ExitCode {
    #[cfg(windows)]
    unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn AttachConsole(pid: u32) -> i32;
        }
        AttachConsole(u32::MAX);
    }
    if let Err(e) = run() {
        eprintln!("{e}");
        #[cfg(windows)]
        if env::args().len() == 1 || env::args().any(|a| a == "--login-voice") {
            #[link(name = "user32")]
            extern "system" {
                fn MessageBoxW(hwnd: usize, msg: *const u16, title: *const u16, flags: u32) -> i32;
            }
            let msg: Vec<u16> = e.encode_utf16().chain([0]).collect();
            let title: Vec<u16> = "热狗".encode_utf16().chain([0]).collect();
            unsafe {
                MessageBoxW(0, msg.as_ptr(), title.as_ptr(), 16);
            }
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
