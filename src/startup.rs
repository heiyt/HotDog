//! Per-user login registration. No secrets in command lines or desktop entries.
#[cfg(target_os = "linux")]
use crate::state::write_atomic;
use crate::{
    state::{Data, ServiceFlags, Store},
    Result,
};
use std::{env, io, path::Path};
#[cfg(target_os = "linux")]
use std::{fs, io::Write};

#[cfg(target_os = "linux")]
fn replace(path: &Path, bytes: Option<&[u8]>) -> io::Result<()> {
    let Some(bytes) = bytes else {
        return match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        };
    };
    write_atomic(path, |out| out.write_all(bytes))
}
pub fn save(store: &mut Store, next: Data, explicit: ServiceFlags) -> Result<()> {
    let enabled = next.voice.start_voice;
    let dir = store.path.parent().ok_or("数据目录无效")?.to_owned();
    if enabled && next.services.seeduplex.key.is_empty() {
        return Err("请先填写豆包语音密钥，或关闭自动启动".into());
    }
    let apply = register(enabled, &dir).map_err(|e| format!("无法更新登录启动项：{e}"));
    let registered = apply.is_ok();
    let result = apply.and_then(|_| store.persist(next, explicit));
    if result.is_err() && registered && enabled != store.data.voice.start_voice {
        let _ = register(store.data.voice.start_voice, &dir);
    }
    result
}

#[cfg(target_os = "linux")]
fn desktop_arg(path: &Path) -> io::Result<String> {
    let s = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    if s.chars().any(char::is_control) || s.contains(['"', '\x60', '$']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let s = s.replace('\\', "\\\\\\\\").replace('%', "%%");
    Ok(format!("\"{s}\""))
}
#[cfg(target_os = "linux")]
fn register(enable: bool, dir: &Path) -> io::Result<()> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|p| Path::new(&p).join(".config")))
        .ok_or(io::ErrorKind::NotFound)?;
    let path = config.join("autostart/local.hotdog.voice.desktop");
    if !enable {
        return replace(&path, None);
    }
    fs::create_dir_all(path.parent().unwrap())?;
    let exe = desktop_arg(&env::current_exe()?)?;
    let profile = desktop_arg(&std::path::absolute(dir)?)?;
    let entry=format!("[Desktop Entry]\nType=Application\nName=热狗语音\nExec={exe} --login-voice --data-dir {profile}\nTerminal=false\nStartupNotify=false\n");
    replace(&path, Some(entry.as_bytes()))
}

#[cfg(windows)]
fn register(enable: bool, dir: &Path) -> io::Result<()> {
    use windows_sys::Win32::{Foundation::ERROR_FILE_NOT_FOUND, System::Registry::*};
    let subkey = windows_sys::w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = windows_sys::w!("HotDogVoice");
    // Only the current user's Run value. Never execute a shell command.
    let ret = if enable {
        let cmd = format!(
            "\"{}\" --login-voice --data-dir \"{}\"\0",
            env::current_exe()?.display(),
            std::path::absolute(dir)?.display()
        );
        let buf: Vec<u16> = cmd.encode_utf16().collect();
        if buf.len() > 260 {
            return Err(io::Error::other("请将热狗移至较短路径"));
        }
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                subkey,
                name,
                REG_SZ,
                buf.as_ptr().cast(),
                (buf.len() * 2) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, subkey, name) }
    };
    if ret == 0 || (!enable && ret == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(ret as i32))
    }
}
