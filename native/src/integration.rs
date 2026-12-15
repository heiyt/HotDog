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
fn streaming_asr_to_chat_and_tts_never_uses_file_endpoint() {
    use crate::classic::doubao::tests::{response, server};
    let dir = Profile::new();
    let app = Arc::new(App::new(&dir.0).unwrap());
    let http = Server::http("127.0.0.1:0").unwrap();
    let url = |k: &str| format!("http://{}/{k}", http.server_addr());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let settings = json!({"engine":"classic","asrProvider":"doubao","pauseMs":500,
                          "waitSeconds":5,"sensitivity":3,"interrupt":true});
    app.api(
        "/api/settings",
        &json!({"name":"热狗","persona":"测试","voice":settings,"services":{
            "doubaoAsr":{"key":"test-only"},
            "asr":{"url":url("forbidden"),"model":"mock"},
            "tts":{"url":url("tts"),"model":"mock","voice":"test"},
            "chat":{"url":url("chat"),"model":"mock"}
        }}),
    )
    .unwrap();
    let worker = thread::spawn(move || {
        let mut ws = server(listener);
        let mut frames = 0;
        loop {
            let bytes = ws.read().unwrap().into_data();
            let seq = i32::from_be_bytes(bytes[4..8].try_into().unwrap());
            frames += 1;
            if seq < 0 {
                assert!(frames > 1);
                assert!(http.try_recv().unwrap().is_none());
                ws.send(Message::binary(response(
                    seq,
                    json!({"result":{"text":"我得去开会了，下次再聊"}}),
                )))
                .unwrap();
                break;
            }
            ws.send(Message::binary(response(
                seq,
                json!({"result":{"text":"临时文字"}}),
            )))
            .unwrap();
        }
        let mut req = http.recv_timeout(Duration::from_secs(4)).unwrap().unwrap();
        assert_eq!(req.url(), "/chat");
        let mut json = String::new();
        req.as_reader().read_to_string(&mut json).unwrap();
        assert!(json.contains("我得去开会了，下次再聊"));
        assert!(!json.contains("临时文字"));
        // A trailing tag may span multiple tokens, including a final lone bracket.
        let mut body = String::new();
        for piece in ["[end]下次见！", "[play", "ful:50", "]"] {
            body.push_str(&format!(
                "data: {}\n\n",
                json!({"choices":[{"delta":{"content":piece}}]})
            ));
        }
        body.push_str("data: [DONE]\n\n");
        req.respond(Response::from_data(body.into_bytes()).with_header(
            tiny_http::Header::from_bytes("Content-Type", "text/event-stream").unwrap(),
        ))
        .unwrap();
        let mut tts = http.recv_timeout(Duration::from_secs(4)).unwrap().unwrap();
        assert_eq!(tts.url(), "/tts");
        let speech: Value = serde_json::from_reader(tts.as_reader()).unwrap();
        assert_eq!(speech["input"], "下次见！");
        tts.respond(Response::from_data(audio::wav(&[450; 3200])))
            .unwrap();
    });
    let ctl = Control::default();
    let (pcm, _) = audio::decode(include_bytes!("../../tests/voice-fixture.wav").to_vec()).unwrap();
    let (mut s, count) = simulated(&app, &ctl, pcm);
    s.settings = settings;
    classic::talk_test(&mut s, addr).unwrap();
    worker.join().unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 4800);
    let state = app.api("/api/state", &Value::Null).unwrap();
    assert_eq!(state["messages"].as_array().unwrap().len(), 2);
    let reply = &state["messages"][1];
    assert_eq!(reply["text"], "下次见！");
    assert_eq!(reply["mood"], "playful");
    assert_eq!(reply["intensity"], 50);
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
                    assert_eq!(
                        serde_json::from_slice::<Value>(&data).unwrap()["input"],
                        "下次见！"
                    );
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

#[test]
fn classic_slow_asr_keeps_both_phrases_once() {
    let dir = Profile::new();
    let app = Arc::new(App::new(&dir.0).unwrap());
    let server = Server::http("127.0.0.1:0").unwrap();
    let url = |k: &str| format!("http://{}/{k}", server.server_addr());
    app.api(
        "/api/settings",
        &json!({"name":"热狗","persona":"测试","services":{
            "asr":{"url":url("asr"),"model":"mock"},
            "tts":{"url":url("tts"),"model":"mock","voice":"test"},
            "chat":{"url":url("chat"),"model":"mock"}
        }}),
    )
    .unwrap();

    // Inverting the second phrase preserves its energy while making both
    // uploads identifiable, independently of VAD padding and multipart headers.
    let (mut pcm, rate) =
        audio::decode(include_bytes!("../../tests/voice-fixture.wav").to_vec()).unwrap();
    assert_eq!(rate, 16000);
    let second: Vec<_> = pcm.iter().map(|s| s.saturating_neg()).collect();
    let markers = [&pcm, &second].map(|clip| {
        clip.windows(32)
            .find(|w| w[0].unsigned_abs() > 10000)
            .unwrap()
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect::<Vec<_>>()
    });
    pcm.extend([0; 320 * 25]);
    pcm.extend(second);

    let worker = thread::spawn(move || {
        for (step, path) in ["/asr", "/asr", "/chat", "/tts"].into_iter().enumerate() {
            let mut req = server
                .recv_timeout(Duration::from_secs(4))
                .unwrap()
                .expect("missing provider request");
            assert_eq!(req.url(), path);
            let mut body = vec![];
            req.as_reader().read_to_end(&mut body).unwrap();
            let reply = match step {
                0 | 1 => {
                    let hits = markers
                        .each_ref()
                        .map(|m| body.windows(m.len()).filter(|w| *w == m.as_slice()).count());
                    assert_eq!(hits, if step == 0 { [1, 0] } else { [0, 1] });
                    if step == 0 {
                        // The simulated mic sends 20 ms frames every 2 ms.
                        // Keep ASR #1 pending across the second ~90 frames.
                        assert!(
                            server
                                .recv_timeout(Duration::from_secs(1))
                                .unwrap()
                                .is_none(),
                            "started another request before the first ASR finished"
                        );
                    }
                    let text = ["我得去开会了", "下次再聊"][step];
                    json!({"text":text}).to_string().into_bytes()
                }
                2 => {
                    let input: Value = serde_json::from_slice(&body).unwrap();
                    let messages = input["messages"].as_array().unwrap();
                    assert_eq!(messages.len(), 2);
                    assert_eq!(messages[1]["role"], "user");
                    assert_eq!(messages[1]["content"], "我得去开会了，下次再聊");
                    json!({"choices":[{"message":{"content":"[happy:60][end]下次见！"}}]})
                        .to_string()
                        .into_bytes()
                }
                _ => {
                    assert!(String::from_utf8_lossy(&body).contains("下次见"));
                    audio::wav(&[450; 3200])
                }
            };
            req.respond(Response::from_data(reply)).unwrap();
        }
        server
    });
    let ctl = Control::default();
    let (mut s, count) = simulated(&app, &ctl, pcm);
    let result = classic::talk(&mut s, false);
    let server = worker.join().unwrap();
    result.unwrap();
    assert!(server.try_recv().unwrap().is_none());
    assert_eq!(count.load(Ordering::Relaxed), 4800);
    let state = app.api("/api/state", &Value::Null).unwrap();
    assert_eq!(state["messages"].as_array().unwrap().len(), 2);
    assert_eq!(state["messages"][0]["text"], "我得去开会了，下次再聊");
    assert_eq!(state["messages"][1]["text"], "下次见！");
}

#[test]
fn classic_preview_tts_failure_preserves_streamed_reply() {
    use std::io::Write;

    let dir = Profile::new();
    let app = Arc::new(App::new(&dir.0).unwrap());
    let server = Server::http("127.0.0.1:0").unwrap();
    let url = |k: &str| format!("http://{}/{k}", server.server_addr());
    app.api(
        "/api/settings",
        &json!({"name":"热狗","persona":"测试","services":{
            "asr":{"url":url("asr"),"model":"mock"},
            "tts":{"url":url("tts"),"model":"mock","voice":"test"},
            "chat":{"url":url("chat"),"model":"mock"}
        }}),
    )
    .unwrap();
    let ctl = Arc::new(Control::default());
    let control = ctl.clone();
    let voice = app.clone();
    let (pcm, _) = audio::decode(include_bytes!("../../tests/voice-fixture.wav").to_vec()).unwrap();
    let (done, finished) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let (mut s, count) = simulated(&voice, &control, pcm);
        let result = classic::talk(&mut s, false);
        let _ = done.send((result, count.load(Ordering::Relaxed)));
    });

    let receive = |path: &str| {
        let mut req = server
            .recv_timeout(Duration::from_secs(4))
            .unwrap()
            .expect("missing provider request");
        assert_eq!(req.url(), path);
        let mut body = vec![];
        req.as_reader().read_to_end(&mut body).unwrap();
        (req, body)
    };
    let (asr, _) = receive("/asr");
    asr.respond(Response::from_string(
        json!({"text":"讲个故事"}).to_string(),
    ))
    .unwrap();
    let (chat, body) = receive("/chat");
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["stream"],
        true
    );
    let event = |text: &str| {
        format!(
            "data: {}\n\n",
            json!({"choices":[{"delta":{"content":text}}]})
        )
    };
    let first = event("[happy:60]小狗出门了。");
    let rest = event("它遇见了小猫。") + "data: [DONE]\n\n";
    let mut stream = chat.into_writer();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{first}",
        first.len() + rest.len()
    )
    .unwrap();
    stream.flush().unwrap();

    // The first TTS request proves the preview reached the audio worker.
    // Keep the stream open through the failure and reject any retries.
    let (tts, body) = receive("/tts");
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["input"],
        "小狗出门了。"
    );
    tts.respond(Response::empty(503)).unwrap();
    let no_request = |wait| {
        if let Some(req) = server.recv_timeout(wait).unwrap() {
            panic!("unexpected provider request {}", req.url());
        }
    };
    no_request(Duration::from_millis(180));
    stream.write_all(rest.as_bytes()).unwrap();
    stream.flush().unwrap();
    drop(stream);

    let deadline = Instant::now() + Duration::from_secs(3);
    while !ctl.dirty.load(Ordering::Acquire) || !ctl.progress().1.contains("503") {
        assert!(
            Instant::now() < deadline,
            "missing complete reply or TTS error"
        );
        no_request(Duration::from_millis(10));
    }
    assert!(matches!(finished.try_recv(), Err(TryRecvError::Empty)));
    ctl.stop();
    let (result, played) = finished.recv_timeout(Duration::from_secs(2)).unwrap();
    worker.join().unwrap();
    result.unwrap();
    assert_eq!(played, 0);
    no_request(Duration::from_millis(100));
    let state = app.api("/api/state", &Value::Null).unwrap();
    assert_eq!(state["messages"].as_array().unwrap().len(), 2);
    assert_eq!(state["messages"][0]["text"], "讲个故事");
    assert_eq!(state["messages"][1]["text"], "小狗出门了。它遇见了小猫。");
}
