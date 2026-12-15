//! Text-only REPL. Works on a serial console or over SSH with no display server.
use hotdog::{token, App, Result, EXPRESSIONS};
use serde_json::{json, Value};
use std::io::{self, BufRead, IsTerminal, Write};

const HELP: &str = "直接输入文字与我聊天。输入「记住：我喜欢蓝色」可以保存记忆。
/memory       列出记忆        /remember 内容    添加记忆
/forget 编号  删除一条记忆    /history          最近 10 轮
/new          新建聊天        /chats            历史聊天\n/open 编号    打开历史聊天\n/clear yes    清空当前聊天    /status           模型和控制板
/power        整机电流和功率
/face 动作    模拟或发出表情  /quit             退出";

fn clean(text: &str) -> String {
    // Model output and saved notes must never be interpreted as terminal control sequences.
    text.chars()
        .filter(|&c| !c.is_control() || c == '\n')
        .collect()
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn execute(app: &App, line: &str) -> Result<String> {
    let (cmd, arg) = line
        .split_once(char::is_whitespace)
        .map(|(a, b)| (a, b.trim()))
        .unwrap_or((line, ""));
    let state = || app.api("/api/state", &json!({}));
    Ok(match cmd {
        "/help" => format!("{HELP}\n动作：{}", EXPRESSIONS.join(" ")),
        "/power" => {
            let hw = app.api("/api/ping", &json!({}))?;
            let power = &hw["power"];
            if hw["boardV1"] != true {
                "未启用控制板 v1 读数".into()
            } else if power.is_null() {
                "暂无有效读数".into()
            } else {
                format!(
                    "整机电流 {} mA · 功率 {} mW",
                    power["currentMa"], power["powerMw"]
                )
            }
        }
        "/status" => {
            let v = state()?;
            let chat = &v["services"]["chat"];
            let model = if string(&chat["url"]).is_empty() {
                "未配置对话模型"
            } else {
                string(&chat["model"])
            };
            let hw = &v["hardware"];
            format!(
                "{} · {} · 控制板：{} · 最近动作：{}{}",
                string(&v["name"]),
                model,
                string(&hw["mode"]),
                string(&hw["action"]),
                if hw["ok"] == false {
                    "（发送失败）"
                } else {
                    ""
                }
            )
        }
        "/memory" => {
            let v = state()?;
            let notes = v["memories"].as_array().unwrap();
            if notes.is_empty() {
                "还没有记忆。".into()
            } else {
                notes
                    .iter()
                    .enumerate()
                    .map(|(i, s)| format!("{}. {}", i + 1, string(s)))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        "/remember" => {
            app.api("/api/remember", &json!({"text":arg}))?;
            "已记住。".into()
        }
        "/forget" => {
            let v = state()?;
            let note = arg
                .parse::<usize>()
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| v["memories"].get(i))
                .ok_or("编号无效，请先用 /memory 查看")?;
            app.api("/api/forget", &json!({"text":note}))?;
            "已删除这条记忆，聊天记录仍保留。".into()
        }
        "/new" => {
            app.api("/api/chat-new", &json!({}))?;
            "当前是空白聊天。".into()
        }
        "/chats" | "/open" => {
            let list = app.api("/api/chats", &json!({}))?;
            let chats = list.as_array().unwrap();
            if cmd == "/open" {
                let chat = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| i.checked_sub(1))
                    .and_then(|i| chats.get(i))
                    .ok_or("请先用 /chats 查看编号")?;
                app.api("/api/chat-open", &json!({"id":chat["id"]}))?;
                format!("已打开 {}", clean(string(&chat["title"])))
            } else if chats.is_empty() {
                "暂无其他聊天。".into()
            } else {
                chats
                    .iter()
                    .enumerate()
                    .map(|(i, c)| format!("{}. {}", i + 1, clean(string(&c["title"]))))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        "/history" => {
            let v = state()?;
            let hist = v["messages"].as_array().unwrap();
            if hist.is_empty() {
                "没有聊天记录。".into()
            } else {
                hist[hist.len().saturating_sub(20)..]
                    .iter()
                    .map(|m| {
                        format!(
                            "{}：{}",
                            if m["role"] == "user" {
                                "你"
                            } else {
                                string(&v["name"])
                            },
                            string(&m["text"])
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        "/clear" if arg == "yes" => {
            app.api("/api/clear", &json!({}))?;
            "聊天记录已清空，记忆已保留。".into()
        }
        "/clear" => "确认清空当前聊天请输入 /clear yes".into(),
        "/face" if EXPRESSIONS.contains(&arg) => {
            let hw = app.api("/api/motion", &json!({"action":arg}))?;
            format!("{} · 表情已排队：{}", string(&hw["mode"]), arg)
        }
        "/face" => format!("可用动作：{}", EXPRESSIONS.join(" ")),
        "/记住" => return chat(app, line),
        other if other.starts_with('/') => return Err("未知命令，输入 /help 查看帮助".into()),
        _ => return chat(app, line),
    })
}
fn chat(app: &App, line: &str) -> Result<String> {
    let v = app.api("/api/chat", &json!({"id":token(),"text":line}))?;
    let reply = v["messages"]
        .as_array()
        .and_then(|h| h.last())
        .ok_or("没有收到回复")?;
    Ok(format!(
        "{}：{}",
        string(&v["name"]),
        string(&reply["text"])
    ))
}

pub fn run(app: &App) -> Result<()> {
    let input = io::stdin();
    let interactive = input.is_terminal();
    let mut out = io::stdout().lock();
    let mut lines = input.lock().lines();
    let write_err = |e: io::Error| e.to_string();
    if interactive {
        writeln!(
            out,
            "{}\n输入 /help 查看命令，/quit 退出。",
            clean(&execute(app, "/status")?)
        )
        .map_err(write_err)?;
    }
    loop {
        if interactive {
            write!(out, "你：").map_err(write_err)?;
            out.flush().map_err(write_err)?;
        }
        let Some(line) = lines.next() else { break };
        let line = line.map_err(write_err)?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if matches!(line, "/quit" | "/exit") {
            break;
        }
        let reply = execute(app, line).unwrap_or_else(|e| format!("提示：{e}"));
        writeln!(out, "{}", clean(&reply)).map_err(write_err)?;
        out.flush().map_err(write_err)?;
    }
    app.flush_actions()
}

#[test]
fn strip_terminal_codes() {
    assert_eq!(clean("\x1b[31m红色\x07\n\u{9b}"), "[31m红色\n");
}
