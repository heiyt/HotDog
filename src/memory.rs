//! Only plain memory entries ever leave the store for an external editor.
use crate::{
    state::{write_atomic, Data, Store},
    Result,
};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

const FILE: &str = "记忆.txt";
const LIMIT: u64 = 128 * 1024;

fn encode(notes: &[String]) -> String {
    notes
        .iter()
        .map(|n| {
            n.replace('\\', "\\\\")
                .replace('\r', "\\r")
                .replace('\n', "\\n")
                + "\n"
        })
        .collect()
}
fn decode(text: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let mut chars = line.chars().peekable();
        let mut note = String::new();
        while let Some(c) = chars.next() {
            if c == '\\' {
                let decoded = match chars.peek() {
                    Some('n') => Some('\n'),
                    Some('r') => Some('\r'),
                    Some('\\') => Some('\\'),
                    _ => None,
                };
                if let Some(x) = decoded {
                    chars.next();
                    note.push(x);
                    continue;
                }
            }
            note.push(c)
        }
        let s = note.trim();
        if s.is_empty() {
            continue;
        }
        if !Data::valid_note(s) {
            return Err(format!("第 {} 行无效，每条限 240 个字", i + 1));
        }
        if out.iter().any(|v| v == s) {
            return Err(format!("第 {} 行与前面的记忆重复", i + 1));
        }
        out.push(s.to_owned());
        if out.len() > 80 {
            return Err("最多保存 80 条记忆，请先整理文件".into());
        }
    }
    Ok(out)
}
fn read(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "请先打开记忆文件")?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err("记忆文件需为 128 KB 以内的普通文本文件".into());
    }
    let mut s = String::new();
    fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_string(&mut s))
        .map_err(|_| "请将记忆文件保存为 UTF-8 纯文本")?;
    if s.len() > LIMIT as usize {
        return Err("记忆文件过大".into());
    }
    Ok(s)
}
fn write(path: &Path, notes: &[String]) -> Result<()> {
    write_atomic(path, |out| out.write_all(encode(notes).as_bytes()))
        .map_err(|_| "无法更新记忆文件，请检查目录权限并关闭占用文件的编辑器".to_string())
}

pub fn save_synced(store: &mut Store, next: Data) -> Result<()> {
    let old = store.memory_base.replace(next.memories.clone());
    if let Err(e) = store.save(next) {
        store.memory_base = old;
        return Err(e);
    }
    Ok(())
}

pub fn sync(store: &mut Store) -> Result<Value> {
    let Some(base) = &store.memory_base else {
        return Ok(Value::Null);
    };
    let path = store.path.with_file_name(FILE);
    if !path.try_exists().map_err(|_| "无法访问记忆文件")? {
        return Ok(Value::Null);
    }
    let edited = decode(&read(&path)?)?;
    if &edited == base {
        return Ok(Value::Null);
    }
    if edited != store.data.memories && (edited.is_empty() || base != &store.data.memories) {
        return Ok(json!({"conflict":true}));
    }
    let mut next = store.data.clone();
    next.memories = edited;
    save_synced(store, next)?;
    Ok(json!({"memories":store.data.memories}))
}

pub fn file_action(store: &mut Store, route: &str, v: &Value) -> Result<Value> {
    let path = store.path.with_file_name(FILE);
    let notes = &store.data.memories;
    if route == "/api/memory-preview" {
        return Ok(json!({"current":notes,"edited":decode(&read(&path)?)?}));
    }
    if !path.try_exists().map_err(|_| "无法访问记忆文件")? {
        write(&path, notes)?
    } else {
        let old = read(&path)?;
        let file = decode(&old);
        if file.as_ref() != Ok(notes) {
            if v["choice"] == "refresh"
                || file
                    .as_ref()
                    .is_ok_and(|f| Some(f) == store.memory_base.as_ref())
            {
                write(&path, notes)?
            } else if v["choice"] != "resume" {
                return Ok(json!({"conflict":true}));
            }
        }
    }
    if v["choice"] != "resume" && store.memory_base.as_ref() != Some(notes) {
        save_synced(store, store.data.clone())?;
    }
    #[cfg(not(target_os = "android"))]
    {
        #[cfg(windows)]
        let program = std::env::var_os("SystemRoot")
            .map(std::path::PathBuf::from)
            .ok_or("找不到记事本")?
            .join("System32/notepad.exe");
        #[cfg(not(windows))]
        let program = "xdg-open";
        let mut child = std::process::Command::new(program)
            .arg(&path)
            .spawn()
            .map_err(|_| {
                format!(
                    "无法启动系统编辑器，可在热狗中直接编辑。文件位于 {}",
                    path.display()
                )
            })?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(json!({"path":path}))
}
pub fn apply(store: &Store, next: &mut Data, v: &Value) -> Result<()> {
    let notes = decode(&read(&store.path.with_file_name(FILE))?)?;
    if v["current"] != json!(next.memories) || v["edited"] != json!(notes) {
        return Err("文件或记忆已改变，请重新预览".into());
    }
    next.memories = notes;
    Ok(())
}
pub fn edit(data: &mut Data, old: &str, new: &str) -> Result<()> {
    let text = new.trim();
    if !Data::valid_note(text) {
        return Err("每条记忆需要 1 到 240 个字".into());
    }
    if old != text && data.memories.iter().any(|s| s == text) {
        return Err("这条记忆已经存在".into());
    }
    let item = data
        .memories
        .iter_mut()
        .find(|s| s.as_str() == old)
        .ok_or("记忆已更改，请重新打开")?;
    *item = text.into();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_file_syncs_across_restart_without_losing_conflicts() {
        let dir = std::env::temp_dir().join(crate::token());
        let mut st = Store::open(&dir, None).unwrap();
        let next = st.data.clone();
        save_synced(&mut st, next).unwrap();
        drop(st);
        let mut st = Store::open(&dir, None).unwrap();
        let path = dir.join(FILE);
        fs::write(&path, "第一条\r\n第二条").unwrap();
        assert_eq!(
            sync(&mut st).unwrap()["memories"],
            json!(["第一条", "第二条"])
        );
        fs::write(&path, "").unwrap();
        assert_eq!(sync(&mut st).unwrap()["conflict"], true);
        fs::write(&path, "重复\n重复").unwrap();
        assert!(sync(&mut st).is_err());
        st.data.remember("本地新增").unwrap();
        fs::write(&path, "外部修改").unwrap();
        assert_eq!(sync(&mut st).unwrap()["conflict"], true);
        assert_eq!(st.data.memories.len(), 3);
        drop(st);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn file_round_trip_and_conflict() {
        let dir = std::env::temp_dir().join(crate::token());
        let mut st = Store::open(&dir, None).unwrap();
        let path = dir.join(FILE);
        st.data.remember("这是多行\n记忆").unwrap();
        st.data.remember(r"C:\notes").unwrap();
        st.data.persona = "私人角色设置".into();
        write(&path, &st.data.memories).unwrap();
        assert_eq!(decode(&read(&path).unwrap()).unwrap(), st.data.memories);
        assert!(!read(&path).unwrap().contains("私人角色设置"));
        fs::write(&path, "\u{feff}新内容\r\n另一条\n").unwrap();
        let preview = file_action(&mut st, "/api/memory-preview", &json!({})).unwrap();
        let mut next = st.data.clone();
        fs::write(&path, "外部再次修改\n").unwrap();
        assert!(apply(&st, &mut next, &preview).is_err());
        assert_eq!(next.memories, st.data.memories);
        fs::write(&path, "新内容\n另一条\n").unwrap();
        apply(&st, &mut next, &preview).unwrap();
        assert_eq!(next.memories, ["新内容", "另一条"]);
        assert!(edit(&mut next, "新内容", "另一条").is_err());
        assert!(edit(&mut next, "新内容", "非法\0").is_err());
        edit(&mut next, "新内容", "已修正").unwrap();
        st.save(next).unwrap();
        let mut changed = st.data.clone();
        assert!(apply(&st, &mut changed, &preview).is_err());
        assert!(decode("重复\n重复").is_err());
        assert!(decode(&"好".repeat(241)).is_err());
        drop(st);
        assert_eq!(Store::open(&dir, None).unwrap().data.memories[0], "已修正");
        for name in [FILE, "state.json", ".hotdog.lock"] {
            fs::remove_file(dir.join(name)).unwrap()
        }
        fs::remove_dir(dir).unwrap();
    }
}
