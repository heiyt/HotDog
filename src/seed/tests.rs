use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use hotdog::App;
use std::{fs, process::Command};
use tiny_http::Server;
use tungstenite::client;
use tungstenite::client::IntoClientRequest;

fn ui_request(addr: SocketAddr, host: &str, ticket: &str) -> Request {
    let mut req = format!("ws://{addr}/call").into_client_request().unwrap();
    req.headers_mut()
        .insert("origin", format!("http://{host}").parse().unwrap());
    req.headers_mut()
        .insert("sec-websocket-protocol", ticket.parse().unwrap());
    req
}

#[test]
fn local_auth() {
    for (origin, ticket, valid) in [
        ("127.0.0.1:8080", "token", true),
        ("127.0.0.1:8000", "token", false),
        ("127.0.0.1:8080", "wrong", false),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker =
            thread::spawn(move || accept(listener, addr, "token", "127.0.0.1:8080").is_ok());
        let result = client(
            ui_request(addr, origin, ticket),
            TcpStream::connect(addr).unwrap(),
        );
        assert_eq!(result.is_ok(), valid);
        assert_eq!(worker.join().unwrap(), valid);
    }
}

#[test]
fn one_pending_handshake_and_release_on_failure() {
    let dir = std::env::temp_dir().join(token());
    let web = Arc::new(Web {
        app: App::new(&dir).unwrap(),
        host: "127.0.0.1:8080".into(),
        secret: token(),
        seed: Bridge::default(),
    });
    assert!(begin(&web).is_err());
    assert!(!web.seed.busy());
    web.app
        .api(
            "/api/settings",
            &json!({"name":"热狗","persona":"自然",
        "voice":{"engine":"seeduplex"},"services":{"seeduplex":{"key":"TEST-ONLY"}}}),
        )
        .unwrap();
    for _ in 0..2 {
        let info = begin(&web).unwrap();
        assert!(web.seed.busy());
        assert!(begin(&web).is_err());
        let addr = SocketAddr::from(([127, 0, 0, 1], info["port"].as_u64().unwrap() as u16));
        let socket = TcpStream::connect(addr).unwrap();
        timed(&socket, Duration::from_secs(2)).unwrap();
        assert!(client(ui_request(addr, &web.host, "wrong"), socket).is_err());
        let end = Instant::now() + Duration::from_secs(2);
        while web.seed.busy() && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!web.seed.busy());
    }
    drop(web);
    for file in ["state.json", ".hotdog.lock"] {
        fs::remove_file(dir.join(file)).unwrap()
    }
    #[cfg(target_os = "linux")]
    fs::remove_file(dir.join("credentials.key")).unwrap();
    fs::remove_dir(dir).unwrap();
}

fn event(socket: &mut Local) -> Value {
    serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap()
}
fn synth(socket: &mut Local, id: &str, text: &str, ms: usize, done: bool) {
    let output = |stage: &str| format!("response.output_{stage}");
    let msg = |stage: &str| json!({"type":output(stage),"response_id":id});
    let mut text_event = msg("text.delta");
    text_event["delta"] = json!(text);
    send(socket, text_event).unwrap();
    let mut final_text = msg("text.done");
    final_text["text"] = json!(text);
    send(socket, final_text).unwrap();
    for i in 0..2 {
        send(socket, msg("audio.started")).unwrap();
        let pcm: Vec<u8> = (0..ms * 12)
            .flat_map(|n| (((n as f32 * 0.085).sin() * 6500.) as i16).to_le_bytes())
            .collect();
        let mut audio = msg("audio.delta");
        audio[if i == 0 { "delta" } else { "audio" }] = json!(STANDARD.encode(pcm));
        send(socket, audio).unwrap();
    }
    if done {
        send(socket, msg("audio.done")).unwrap();
        send(socket, json!({"type":"response.done","response_id":id})).unwrap();
    }
}
fn serve(listener: TcpListener) {
    for call in 1..=6 {
        let (socket, _) = listener.accept().unwrap();
        timed(&socket, Duration::from_secs(8)).unwrap();
        let socket = accept_hdr_with_config(
            socket,
            |req: &Request, r: Response| {
                assert_eq!(req.uri().path(), "/api/v3/duplex/realtime/dialogue");
                assert_eq!(req.headers()["x-api-key"], "TEST-ONLY-SEED");
                if call == 3 {
                    return Err(tungstenite::http::Response::builder()
                        .status(401)
                        .body(None)
                        .unwrap());
                }
                Ok(r)
            },
            None,
        );
        if call == 3 {
            assert!(socket.is_err());
            continue;
        }
        let mut socket = socket.unwrap();
        let create = event(&mut socket);
        assert_eq!(create["type"], "session.create");
        assert_eq!(create["session"]["model"], "1.2.6.1");
        let audio = &create["session"]["audio"];
        let voice = if call <= 4 {
            "zh_male_m191_uranus_bigtts"
        } else {
            "zh_female_xiaohe_uranus_bigtts"
        };
        assert_eq!(audio["output"]["voice"], voice);
        assert_eq!(audio["input"]["format"], json!({"type":"pcm","rate":16000}));
        assert_eq!(
            audio["output"]["format"],
            json!({"type":"pcm_s16le","rate":24000})
        );
        if call > 1 {
            assert!(create["session"]["instructions"]
                .as_str()
                .unwrap()
                .contains("我喜欢蓝色"))
        }
        send(
            &mut socket,
            json!({"type":"session.created","session":{"id":"local"}}),
        )
        .unwrap();
        let mut n = 0;
        let start = Instant::now();
        let mut audible = 0;
        let mut greeted = false;
        loop {
            let v = event(&mut socket);
            if v["type"] == "session.close" {
                send(&mut socket, json!({"type":"session.closed"})).unwrap();
                break;
            }
            if call == 5 && v["type"] == "speech_text_buffer.commit" {
                assert!(!greeted);
                assert_eq!(v["text"], "嗯，我在！");
                synth(&mut socket, "hello", "嗯，我在！", 440, true);
                greeted = true;
                continue;
            }
            assert_eq!(v["type"], "input_audio_buffer.append");
            let pcm = STANDARD.decode(v["audio"].as_str().unwrap()).unwrap();
            assert_eq!(pcm.len(), 640);
            if pcm.iter().any(|&v| v != 0) {
                audible += 1
            }
            n += 1;
            if call == 5 {
                let kind =
                    |stage: &str| format!("conversation.item.input_audio_transcription.{stage}");
                if matches!(n, 50 | 83 | 126 | 176) {
                    send(&mut socket, json!({"type":kind("started")})).unwrap()
                }
                if let Some((user, reply)) = match n {
                    57 => Some(("再见！", "拜拜！")),
                    90 => Some(("等一下，不要挂断！", "好的。")),
                    136 => Some(("再见怎么翻译", "再见，英文是 goodbye。")),
                    186 => Some(("那就下次再聊吧", "好，下次再聊。")),
                    _ => None,
                } {
                    send(
                        &mut socket,
                        json!({"type":kind("completed"),"transcript":user}),
                    )
                    .unwrap();
                    synth(&mut socket, &format!("end-{n}"), reply, 280, true)
                }
            }
            if call == 1 {
                let kind =
                    |stage: &str| format!("conversation.item.input_audio_transcription.{stage}");
                match n {
                    18 | 64 | 110 => send(&mut socket, json!({"type":kind("started")})).unwrap(),
                    20 | 67 | 115 => send(
                        &mut socket,
                        json!({"type":kind("delta"),"delta":"临时结果"}),
                    )
                    .unwrap(),
                    23 | 70 | 132 => {
                        let text = match n {
                            23 => "记住我喜欢蓝色。",
                            70 => "讲故事。",
                            _ => "拜拜！",
                        };
                        send(
                            &mut socket,
                            json!({"type":kind("completed"),"transcript":text}),
                        )
                        .unwrap();
                        if n == 23 {
                            synth(&mut socket, "first", "记住了！", 400, true)
                        }
                        if n == 70 {
                            synth(&mut socket, "second", "从前", 2500, false)
                        }
                        if n == 132 {
                            send(
                                &mut socket,
                                json!({"type":"response.output_audio.done","response_id":"second"}),
                            )
                            .unwrap();
                            synth(&mut socket, "third", "下次见！", 700, true)
                        }
                    }
                    _ => (),
                }
            }
            if call == 4 && std::env::var_os("HOTDOG_SEED_LONG").is_some() {
                if n % 125 == 115 {
                    send(
                        &mut socket,
                        json!({"type":"conversation.item.input_audio_transcription.started"}),
                    )
                    .unwrap();
                }
                if n % 125 == 0 {
                    send(&mut socket,json!({"type":"conversation.item.input_audio_transcription.completed","transcript":"还在听吗？"})).unwrap();
                    synth(
                        &mut socket,
                        &format!("long-{n}"),
                        &format!("收到第{}次。", n / 125),
                        240,
                        true,
                    );
                }
                assert!(n < 3550);
            } else {
                assert!(n < 405);
            }
        }
        if call == 5 {
            assert!(greeted && n >= 220);
        }
        if call == 4 && std::env::var_os("HOTDOG_SEED_LONG").is_some() {
            let seconds = start.elapsed().as_secs_f64();
            println!("{n} packets in {seconds:.2}s, {audible} with microphone signal");
            assert!(n >= 3000 && audible > 2000 && (seconds - n as f64 * 0.02).abs() < 0.8)
        }
        if call == 1 || call == 2 {
            assert!(audible > 20);
            assert!(n >= if call == 1 { 154 } else { 216 });
            assert!(start.elapsed().as_millis() >= n * 18);
        }
    }
}

#[test]
#[ignore = "Uses local Edge and Playwright, no external API"]
fn full_duplex_browser() {
    let dir = std::env::temp_dir().join(token());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let serve_mock = thread::spawn(move || serve(listener));
    let http = Arc::new(Server::http("127.0.0.1:0").unwrap());
    let host = http.server_addr().to_string();
    let web = Arc::new(Web {
        app: App::new(&dir).unwrap(),
        host: host.clone(),
        secret: token(),
        seed: Bridge {
            mock: Some(addr),
            ..Default::default()
        },
    });
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let http = http.clone();
            let web = web.clone();
            thread::spawn(move || {
                while !web.app.quit.load(Ordering::Relaxed) {
                    if let Ok(Some(req)) = http.recv_timeout(Duration::from_millis(100)) {
                        web.handle(req)
                    }
                }
            })
        })
        .collect();
    let status = Command::new("node")
        .env("HOTDOG_SEED_TEST", "1")
        .args(["tests/seed.cjs", &format!("http://{host}/")])
        .status()
        .unwrap();
    web.app.quit.store(true, Ordering::Relaxed);
    for w in workers {
        w.join().unwrap()
    }
    drop(web);
    if status.success() {
        serve_mock.join().unwrap()
    }
    if dir.join("state.json").exists() {
        assert!(!fs::read_to_string(dir.join("state.json"))
            .unwrap()
            .contains("TEST-ONLY-SEED"));
        let _ = fs::remove_file(dir.join("state.json"));
    }
    let _ = fs::remove_file(dir.join(".hotdog.lock"));
    #[cfg(target_os = "linux")]
    let _ = fs::remove_file(dir.join("credentials.key"));
    let _ = fs::remove_dir(&dir);
    assert!(status.success())
}
