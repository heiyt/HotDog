use std::{
    io,
    os::{fd::AsRawFd, unix::net::UnixStream},
};
// Both endpoints check credentials, including when XDG_DATA_HOME is shared.
pub fn same_user(stream: &UnixStream) -> io::Result<()> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut n = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    unsafe {
        if libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            std::ptr::addr_of_mut!(cred).cast(),
            &mut n,
        ) != 0
        {
            return Err(io::Error::last_os_error());
        }
        if cred.uid != libc::geteuid() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::Shutdown,
    path::Path,
    time::Duration,
};
type Result<T> = std::result::Result<T, String>;
pub fn connect(dir: &Path) -> Result<UnixStream> {
    let stream = UnixStream::connect(dir.join("hotdog.sock"))
        .map_err(|e| format!("未连接热狗核心 · {e}"))?;
    same_user(&stream).map_err(|e| e.to_string())?;
    Ok(stream)
}
pub fn request(dir: &Path, route: &str, data: Value) -> Result<Value> {
    let mut s = connect(dir)?;
    let body = if route == "shutdown" {
        "shutdown".to_string()
    } else {
        json!({"route":route,"data":data}).to_string()
    };
    let exchange = || -> std::io::Result<String> {
        s.set_write_timeout(Some(Duration::from_secs(4)))?;
        s.set_read_timeout(Some(Duration::from_secs(
            if matches!(route, "chat" | "speaker-enroll") {
                120
            } else {
                10
            },
        )))?;
        s.write_all(body.as_bytes())?;
        s.shutdown(Shutdown::Write)?;
        let mut response = String::new();
        // Up to 400 turns of UTF-8 plus JSON escaping. Grow only as bytes arrive.
        const LIMIT: u64 = 16 * 1024 * 1024;
        if s.take(LIMIT + 1).read_to_string(&mut response)? as u64 > LIMIT {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "核心响应超过 16 MiB",
            ));
        }
        Ok(response)
    };
    let mut v: Value = serde_json::from_str(&exchange().map_err(|e| e.to_string())?)
        .map_err(|_| "核心响应无效")?;
    if let Some(e) = v["error"].as_str() {
        return Err(e.into());
    }
    Ok(v["data"].take())
}
