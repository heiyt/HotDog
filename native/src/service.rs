use hotdog::{App, Result};
use hotdog_runtime::Runtime;
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::{atomic::Ordering, Arc},
    thread,
    time::Duration,
};
#[path = "socket.rs"]
pub mod socket;
fn handle(mut s: UnixStream, rt: &Runtime, app: &App) -> io::Result<()> {
    socket::same_user(&s)?;
    s.set_read_timeout(Some(Duration::from_secs(4)))?;
    s.set_write_timeout(Some(Duration::from_secs(4)))?;
    let mut bytes = Vec::new();
    (&mut s).take(512 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes == b"shutdown" {
        app.quit.store(true, Ordering::Release);
        s.write_all(br#"{"data":{}}"#)
    } else {
        s.write_all(rt.exchange(&bytes).as_bytes())
    }
}
pub fn serve(dir: &Path, app: Arc<App>, login: bool, listen: bool) -> Result<()> {
    let file = dir.join("hotdog.sock");
    // The profile lock is already held. Never unlink other file types.
    if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_socket()) {
        fs::remove_file(&file).map_err(|e| e.to_string())?;
    }
    let server = UnixListener::bind(&file).map_err(|e| format!("无法启动本机服务 · {e}"))?;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    server.set_nonblocking(true).map_err(|e| e.to_string())?;
    let rt = Arc::new(Runtime::new(app.clone()));
    let signal = app.clone();
    ctrlc::set_handler(move || signal.quit.store(true, Ordering::Release))
        .map_err(|e| e.to_string())?;
    if listen || (login && app.startup_voice().1) {
        rt.call("start", &serde_json::Value::Null)?;
    }
    let mut tasks = Vec::<thread::JoinHandle<()>>::new();
    let mut check = std::time::Instant::now();
    while !app.quit.load(Ordering::Acquire) {
        if listen && check.elapsed() >= Duration::from_millis(500) {
            check = std::time::Instant::now();
            if let Some(error) = rt.voice_error() {
                eprintln!("语音服务异常 · {error}");
                let _ = fs::remove_file(&file);
                return Err(error);
            }
        }
        tasks.retain(|job| !job.is_finished());
        match server.accept() {
            Ok((stream, _)) if tasks.len() < 12 => {
                let (rt, app) = (rt.clone(), app.clone());
                tasks.push(thread::spawn(move || {
                    let _ = handle(stream, &rt, &app);
                }));
            }
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(12))
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    drop(server);
    let _ = fs::remove_file(file);
    rt.stop();
    for t in tasks {
        let _ = t.join();
    }
    rt.shutdown();
    Ok(())
}
