use base64::{engine::general_purpose::STANDARD, Engine};
use tiny_http::{Response, Server};
struct Profile(std::path::PathBuf);
impl Profile {
    fn new() -> Self {
        Self(std::env::temp_dir().join(hotdog::token()))
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        for name in [
            "state.json",
            ".hotdog.lock",
            "credentials.key",
            ".device-request",
        ] {
            let _ = std::fs::remove_file(self.0.join(name));
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}
fn simulated<'a>(
    app: &'a Arc<App>,
    control: &'a Control,
    pcm: Vec<i16>,
) -> (Session<'a>, Arc<AtomicU32>) {
    let (audio, count) = Audio::simulated(pcm);
    let settings = json!({"waitSeconds":5,"pauseMs":500,"sensitivity":3,"interrupt":true});
    (
        Session {
            app,
            control,
            audio,
            settings,
            extended: false,
            speaking: false,
            last_level: Instant::now(),
            pulse: Instant::now(),
        },
        count,
    )
}
#[test]
fn duplex_greets_streams_and_drains_farewell() {
    let dir = Profile::new();
    let app = Arc::new(App::new(&dir.0).unwrap());
    app.api("/api/settings",&json!({"name":"热狗","persona":"测试","voice":{"engine":"seeduplex"},"services":{"seeduplex":{"key":"mock"}}})).unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let (socket, _) = server.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let mut ws = tungstenite::accept(socket).unwrap();
        let read = |s: &mut tungstenite::WebSocket<std::net::TcpStream>| -> Value {
            serde_json::from_str(s.read().unwrap().to_text().unwrap()).unwrap()
        };
        assert_eq!(read(&mut ws)["type"], "session.create");
        protocol::send(&mut ws, json!({"type":"session.created"})).unwrap();
        assert_eq!(read(&mut ws)["type"], "speech_text_buffer.commit");
        let raw = read(&mut ws);
        assert_eq!(
            STANDARD
                .decode(raw["audio"].as_str().unwrap())
                .unwrap()
                .len(),
            640
        );
        for event in [
            json!({"type":"conversation.item.input_audio_transcription.started"}),
            json!({"type":"conversation.item.input_audio_transcription.completed","transcript":"拜拜"}),
            json!({"type":"response.output_text.done","text":"再见！"}),
            json!({"type":"response.output_audio.delta","delta":STANDARD.encode([5;9600])}),
            json!({"type":"response.output_audio.done"}),
        ] {
            protocol::send(&mut ws, event).unwrap()
        }
        while read(&mut ws)["type"] != "session.close" {}
        protocol::send(&mut ws, json!({"type":"session.closed"})).unwrap();
    });
    let ctl = Control::default();
    let (mut s, count) = simulated(&app, &ctl, vec![]);
    duplex(&mut s, true, Some(addr)).unwrap();
    worker.join().unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 4800);
    assert_eq!(
        app.api("/api/state", &Value::Null).unwrap()["messages"][1]["text"],
        "再见！"
    );
}
#[test]
fn classic_voice_through_local_providers() {
    let dir = Profile::new();
    let app = Arc::new(App::new(&dir.0).unwrap());
    let server = Server::http("127.0.0.1:0").unwrap();
    let url = |k: &str| format!("http://{}/{k}", server.server_addr());
    app.api("/api/settings",&json!({"name":"热狗","persona":"测试","services":{
        "asr":{"url":url("asr"),"model":"mock"},"tts":{"url":url("tts"),"model":"mock","voice":"test"},"chat":{"url":url("chat"),"model":"mock"}
    }})).unwrap();
    let worker = thread::spawn(move || {
        for kind in ["/asr", "/chat", "/tts"] {
            let mut req = server
                .recv_timeout(Duration::from_secs(4))
                .unwrap()
                .unwrap();
            assert_eq!(req.url(), kind);
            let mut data = vec![];
            req.as_reader().read_to_end(&mut data).unwrap();
            let reply = match kind {
                "/asr" => {
                    assert!(data.windows(4).any(|s| s == b"RIFF"));
                    json!({"text":"我得去开会了，下次再聊"})
                        .to_string()
                        .into_bytes()
                }
                "/chat" => json!({"choices":[{"message":{"content":"[happy:60][end]下次见！"}}]})
                    .to_string()
                    .into_bytes(),
                _ => {
                    assert!(String::from_utf8_lossy(&data).contains("下次见"));
                    audio::wav(&[450; 3200])
                }
            };
            req.respond(Response::from_data(reply)).unwrap();
        }
    });
    let ctl = Control::default();
    let (pcm, rate) =
        audio::decode(include_bytes!("../../tests/voice-fixture.wav").to_vec()).unwrap();
    assert_eq!(rate, 16000);
    let (mut s, count) = simulated(&app, &ctl, pcm);
    classic::talk(&mut s, false).unwrap();
    worker.join().unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 4800);
}
#[test]
fn controls_require_the_right_model_intent_and_human_approval() {
    let dir = Profile::new();
    let app = App::new(&dir.0).unwrap();
    let broker = crate::device::Broker::new(&dir.0);
    let app = app.with_device_requests(broker.clone());
    let server = Server::http("127.0.0.1:0").unwrap();
    app.api("/api/settings",&json!({"name":"热狗","persona":"测试","services":{"chat":{"url":format!("http://{}/chat",server.server_addr()),"model":"mock"}}})).unwrap();
    let worker = thread::spawn(move || {
        for intent in ["mute", "brightness_set"] {
            let req = server
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .unwrap();
            req.respond(Response::from_string(
                json!({"choices":[{"message":{"content":intent}}]}).to_string(),
            ))
            .unwrap()
        }
    });
    let ask = || {
        app.api(
            "/api/chat",
            &json!({"text":"亮度调到60%","id":hotdog::token()}),
        )
        .unwrap()
    };
    ask();
    assert!(broker.pending().is_none());
    ask();
    let req = broker.pending().unwrap();
    assert_eq!(req.label, "屏幕亮度调到 60%");
    assert!(crate::device::reply(&dir.0, "--approve", "wrong").is_err());
    crate::device::reply(&dir.0, "--deny", &req.id).unwrap();
    worker.join().unwrap();
    for _ in 0..50 {
        if broker.pending().is_none() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(broker.pending().is_none());
    assert!(crate::device::reply(&dir.0, "--approve", &req.id).is_err());
}
