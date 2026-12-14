//! Character artwork is stored separately, never included in chat or model requests.
use crate::{state::write_atomic, Result};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

pub const LIMIT: usize = 320 * 1024;

pub fn handle(state: &Path, request: &Value) -> Result<Value> {
    let path = state.with_file_name("character.json");
    match request["op"].as_str() {
        Some("get") => {
            let file = match fs::File::open(path) {
                Ok(f) => f,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Value::Null),
                Err(_) => return Err("无法读取形象包".into()),
            };
            let mut raw = Vec::new();
            file.take((LIMIT + 1) as u64)
                .read_to_end(&mut raw)
                .map_err(|_| "读取形象包失败")?;
            if raw.len() > LIMIT {
                return Err("形象包过大".into());
            }
            serde_json::from_slice(&raw).map_err(|_| "形象包损坏，请恢复默认".into())
        }
        Some("reset") => match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err("无法恢复默认形象".into()),
            _ => Ok(Value::Null),
        },
        Some("save") => {
            let skin = &request["skin"];
            if skin["rig"]["version"] != 1
                || ["body", "icon"].iter().any(|k| {
                    !skin[*k]
                        .as_str()
                        .is_some_and(|s| !s.is_empty() && s.len() <= 128 * 1024)
                })
            {
                return Err("形象包格式不正确".into());
            }
            write_atomic(&path, |w| Ok(serde_json::to_writer(w, skin)?))
                .map_err(|_| "保存形象包失败")?;
            Ok(json!({"ok":true}))
        }
        _ => Err("未知形象操作".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn save_read_invalid_reset() {
        let dir = std::env::temp_dir().join(crate::token());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("state.json");
        let read = || handle(&path, &json!({"op":"get"})).unwrap();
        assert!(read().is_null());
        let good = json!({"rig":{"version":1},"icon":"<svg/>","body":"<svg/>"});
        handle(&path, &json!({"op":"save","skin":good})).unwrap();
        assert!(handle(&path, &json!({"op":"save","skin":{}})).is_err());
        assert_eq!(read(), good);
        handle(&path, &json!({"op":"reset"})).unwrap();
        assert!(read().is_null());
        fs::remove_dir(dir).unwrap();
    }
}
