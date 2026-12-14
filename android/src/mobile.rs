//! One bounded in-process duplex channel per foreground WebView call.
//! No local ports, provider URLs or keys are exposed through the bridge.
use super::protocol::{self, Peer};
use base64::{engine::general_purpose::STANDARD, Engine};
use hotdog::{App, Result};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{sync_channel, Receiver, SyncSender, TryRecvError},
    Arc, Mutex,
};
use tungstenite::Message;

struct Phone {
    id: String,
    input: SyncSender<Message>,
    output: Receiver<Value>,
    ended: Arc<AtomicBool>,
}
impl Drop for Phone {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Release)
    }
}
struct Stream {
    input: Receiver<Message>,
    output: SyncSender<Value>,
    ended: Arc<AtomicBool>,
}
impl Peer for Stream {
    fn incoming(&mut self) -> Result<Option<Message>> {
        if self.ended.load(Ordering::Acquire) {
            return Ok(Some(Message::Close(None)));
        }
        match self.input.try_recv() {
            Ok(msg) => Ok(Some(msg)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Ok(Some(Message::Close(None))),
        }
    }
    fn emit(&mut self, event: Value) -> Result<()> {
        self.output
            .try_send(event)
            .map_err(|_| "手机播放积压，请重新开始".into())
    }
    fn audio(&mut self, pcm: Vec<u8>) -> Result<()> {
        self.emit(Value::String(STANDARD.encode(pcm)))
    }
    fn drain(&mut self) -> Result<()> {
        Ok(())
    }
}
static PHONE: Mutex<Option<Phone>> = Mutex::new(None);
fn channel(id: &str) -> (Phone, Stream) {
    let (tx, input) = sync_channel(25);
    let (output, rx) = sync_channel(64);
    let ended = Arc::new(AtomicBool::new(false));
    (
        Phone {
            id: id.into(),
            input: tx,
            output: rx,
            ended: ended.clone(),
        },
        Stream {
            input,
            output,
            ended,
        },
    )
}
impl Phone {
    fn exchange(&mut self, cmd: &str) -> Result<Vec<u8>> {
        let message = match cmd {
            "" => None,
            "greet" => Some(Message::text("greet")),
            _ => {
                let data = STANDARD.decode(cmd).map_err(|_| "无效录音")?;
                if data.len() != 640 {
                    return Err("无效录音长度".into());
                }
                Some(Message::Binary(data.into()))
            }
        };
        let mut events = Vec::new();
        for _ in 0..16 {
            match self.output.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Disconnected) if events.is_empty() => {
                    return Err("通话连接已关闭".into())
                }
                Err(_) => break,
            }
        }
        if let Some(msg) = message {
            match self.input.try_send(msg) {
                Err(std::sync::mpsc::TrySendError::Full(_)) => {
                    return Err("手机收音积压，请重新开始".into())
                }
                Err(_) if events.is_empty() => {
                    events.push(json!({"type":"error","message":"通话连接已关闭"}))
                }
                _ => {}
            }
        }
        serde_json::to_vec(&events).map_err(|_| "语音传输异常".into())
    }
}
pub fn exchange(app: &'static App, bytes: &[u8]) -> Result<Vec<u8>> {
    let (id, cmd) = std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.split_once(':'))
        .ok_or("无效的语音会话")?;
    if id.is_empty() || id.len() > 64 || cmd.len() > 856 {
        return Err("无效的语音请求".into());
    }
    let mut phone = PHONE.lock().map_err(|_| "语音服务异常")?;
    if cmd == "close" {
        if phone.as_ref().is_some_and(|p| p.id == id) {
            *phone = None
        }
        return Ok(vec![]);
    }
    if cmd == "start" {
        if phone.is_some() {
            return Err("已有通话正在进行".into());
        }
        let (client, mut stream) = channel(id);
        std::thread::Builder::new()
            .name("seeduplex".into())
            .spawn(move || {
                let run = protocol::call(
                    app,
                    &mut stream,
                    #[cfg(test)]
                    None,
                );
                if let Err(e) = run {
                    let _ = stream.emit(json!({"type":"error","message":e}));
                }
            })
            .map_err(|_| "启动语音服务失败")?;
        *phone = Some(client);
        return Ok(b"[]".to_vec());
    }
    let client = phone.as_mut().filter(|p| p.id == id).ok_or("通话已结束")?;
    client.exchange(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread, time::Duration};
    #[test]
    fn cancel_discards_queued_mic() {
        let (mut client, mut stream) = channel("call");
        assert!(client.exchange("AQI=").is_err());
        client.exchange(&STANDARD.encode([4; 640])).unwrap();
        drop(client);
        assert!(matches!(
            stream.incoming().unwrap(),
            Some(Message::Close(_))
        ));
        assert!(stream.audio(vec![0; 24]).is_err());
    }
    #[test]
    fn phone_call_with_local_provider() {
        let dir = std::env::temp_dir().join(hotdog::token());
        let app = App::new(&dir).unwrap();
        let config = json!({"name":"热狗","persona":"温柔一点",
           "voice":{"engine":"seeduplex","seedVoice":"zh_male_taocheng_uranus_bigtts"},
           "services":{"seeduplex":{"key":"TEST-ONLY"}}});
        app.dispatch("/api/settings", &serde_json::to_vec(&config).unwrap())
            .unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let (mut client, mut stream) = channel("call");
        let worker = thread::spawn(move || protocol::call(&app, &mut stream, Some(addr)));
        let (socket, _) = server.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let mut ws = tungstenite::accept(socket).unwrap();
        let read = |ws: &mut tungstenite::WebSocket<_>| -> Value {
            serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap()
        };
        let create = read(&mut ws);
        assert_eq!(create["type"], "session.create");
        assert_eq!(
            create["session"]["audio"]["output"]["voice"],
            "zh_male_taocheng_uranus_bigtts"
        );
        protocol::send(&mut ws, json!({"type":"session.created"})).unwrap();
        let mut got = vec![];
        let wait = |client: &mut Phone, kind: &str, got: &mut Vec<Value>| {
            for _ in 0..150 {
                got.extend(
                    serde_json::from_slice::<Vec<Value>>(&client.exchange("").unwrap()).unwrap(),
                );
                if got
                    .iter()
                    .any(|v| v["type"] == kind && (kind != "done" || v["hangup"] == true))
                {
                    return;
                }
                thread::sleep(Duration::from_millis(8));
            }
            panic!("no {kind}")
        };
        wait(&mut client, "ready", &mut got);
        client.exchange("greet").unwrap();
        let mic = STANDARD.encode([7; 640]);
        client.exchange(&mic).unwrap();
        assert_eq!(read(&mut ws)["text"], "嗯，我在！");
        assert_eq!(read(&mut ws)["audio"], mic);
        for event in [
            json!({"type":"response.output_audio.done"}),
            json!({"type":"conversation.item.input_audio_transcription.started"}),
            json!({"type":"conversation.item.input_audio_transcription.completed","transcript":"热狗再见"}),
            json!({"type":"response.output_text.delta","delta":"再见！"}),
            json!({"type":"response.output_audio.delta","delta":"AQI="}),
            json!({"type":"response.output_audio.done"}),
        ] {
            protocol::send(&mut ws, event).unwrap()
        }
        wait(&mut client, "done", &mut got);
        assert!(got.iter().any(|v| v["type"] == "state"));
        assert!(got.iter().any(|v| v == "AQI="));
        assert!(got.iter().any(|v| v["hangup"] == true));
        assert!(!serde_json::to_string(&got).unwrap().contains("TEST-ONLY"));
        drop(client);
        while read(&mut ws)["type"] != "session.close" {}
        protocol::send(&mut ws, json!({"type":"session.closed"})).unwrap();
        worker.join().unwrap().unwrap();
        for name in ["state.json", ".hotdog.lock"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
        #[cfg(target_os = "linux")]
        std::fs::remove_file(dir.join("credentials.key")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
