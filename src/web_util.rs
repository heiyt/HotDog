use std::process::Command;
#[cfg(target_os = "linux")]
pub fn phosh(url: &str, auto_mic: bool, dir: &std::path::Path) -> bool {
    // Don't start arbitrary scripts from the installation directory.
    let phosh = ["XDG_CURRENT_DESKTOP", "DESKTOP_SESSION"].iter().any(|k| {
        std::env::var(k)
            .unwrap_or_default()
            .to_lowercase()
            .contains("phosh")
    }) || std::env::current_exe().is_ok_and(|p| p.with_file_name("phosh.py").is_file())
        || std::fs::read_to_string("/proc/device-tree/model").is_ok_and(|s| {
            let model = s.to_ascii_lowercase();
            model.contains("tspi") || model.contains("taishan")
        });
    if !phosh {
        return false;
    }
    Command::new("/usr/bin/python3")
        .args([
            "-I",
            "-B",
            "-c",
            include_str!("../ui/phosh.py"),
            url,
            if auto_mic { "login" } else { "manual" },
        ])
        .arg(dir.join("mic-allowed"))
        .status()
        .is_ok_and(|status| status.success())
}
#[cfg(windows)]
use std::{env, path::PathBuf};
use tiny_http::{Header, Request, Response};
pub fn hdr(req: &Request, k: &'static str) -> String {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(k))
        .map(|h| h.value.to_string())
        .unwrap_or_default()
}
pub fn respond(req: Request, status: u16, mime: &str, bytes: Vec<u8>) {
    let mut res = Response::from_data(bytes).with_status_code(status);
    for(k,v)in [("Content-Type",mime),("Cache-Control","no-store"),("X-Content-Type-Options","nosniff"),
        ("Content-Security-Policy","default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; media-src 'self' blob:; style-src 'self' 'unsafe-inline'; connect-src 'self' ws://127.0.0.1:*"),("Referrer-Policy","no-referrer")]{
        res.add_header(Header::from_bytes(k,v).unwrap());
    }
    let _ = req.respond(res);
}

pub fn open(url: &str) {
    #[cfg(windows)]
    {
        for var in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
            if let Some(root) = env::var_os(var) {
                let edge = PathBuf::from(root).join("Microsoft/Edge/Application/msedge.exe");
                if edge.exists()
                    && Command::new(edge)
                        .arg(format!("--app={url}"))
                        .spawn()
                        .is_ok()
                {
                    return;
                }
            }
        }
        let _ = Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}
