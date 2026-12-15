//! Character artwork is stored separately, never included in chat or model requests.
use crate::{state::write_atomic, Result};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Read, Write},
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
            // Validate the exact bytes that "get" will read, including JSON escapes.
            let encoded = serde_json::to_vec(skin).map_err(|_| "形象包格式不正确")?;
            if encoded.len() > LIMIT {
                return Err("形象包过大".into());
            }
            write_atomic(&path, |w| w.write_all(&encoded)).map_err(|_| "保存形象包失败")?;
            Ok(json!({"ok":true}))
        }
        _ => Err("未知形象操作".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encoded_size_limit_preserves_the_previous_character() {
        let dir = std::env::temp_dir().join(crate::token());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("state.json");
        let save = |skin: &Value| handle(&path, &json!({"op":"save","skin":skin}));
        // Quotes in the SVG double in size when stored as a JSON string.
        let svg = format!("<svg><title>{}</title></svg>", "\"".repeat(100_000));
        let mut skin = json!({"rig":{"version":1},"body":svg,"icon":"<svg/>"});
        let padding = LIMIT - serde_json::to_vec(&skin).unwrap().len();
        skin["icon"] = json!(" ".repeat(padding) + "<svg/>");
        save(&skin).unwrap();
        let mut larger = skin.clone();
        larger["icon"] = json!(" ".repeat(padding + 1) + "<svg/>");
        assert!(save(&larger).is_err());
        assert_eq!(handle(&path, &json!({"op":"get"})).unwrap(), skin);
        fs::remove_dir_all(dir).unwrap();
    }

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
