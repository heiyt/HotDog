use super::*;
use serde_json::{json, Value};
use std::{net::TcpListener, sync::mpsc};
use tungstenite::handshake::server::{Request, Response};

pub(crate) fn response(seq: i32, body: Value) -> Vec<u8> {
    let body = body.to_string();
    let mut data = vec![0x11, if seq < 0 { 0x93 } else { 0x91 }, 0x10, 0];
    data.extend(seq.to_be_bytes());
    data.extend((body.len() as u32).to_be_bytes());
    data.extend(body.as_bytes());
    data
}

#[test]
fn incomplete_headers_bad_lengths_and_server_errors_are_safe() {
    let mut text = packet::Transcript::default();
    let mut data = response(-2, json!({"result":{"text":"完成"}}));
    for n in 0..data.len() {
        assert!(text.accept(&data[..n]).is_err());
    }
    data.push(0);
    assert!(text.accept(&data).is_err());
    let mut error = vec![0x11, 0xf0, 0x10, 0];
    error.extend(55000031_u32.to_be_bytes());
    error.extend(6_u32.to_be_bytes());
    error.extend(b"secret");
    let message = text.accept(&error).unwrap_err();
    assert!(message.contains("55000031"));
    assert!(!message.contains("secret"));
    assert!(text
        .accept(&response(
            -2,
            json!({"code":"45000001","result":{"text":"不要执行"}})
        ))
        .is_err());
    assert!(text.text.is_empty());
}

#[test]
fn validation_never_sends_test_credentials_off_device() {
    let (_, rx) = mpsc::channel();
    let flag = AtomicBool::new(false);
    assert!(recognize("a\r\nb", rx, &flag)
        .unwrap_err()
        .contains("API Key"));
    let (_, rx) = mpsc::channel();
    let outside = std::net::SocketAddr::from(([192, 0, 2, 1], 44));
    assert!(recognize_test(outside, "test-only", rx, &flag)
        .unwrap_err()
        .contains("本机"));
}

#[test]
fn only_commit_stable_text_and_honor_explicit_revisions() {
    let mut t = packet::Transcript::default();
    let stable = json!({"result":{"text":"第一句。","utterances":[{"definite":true}]}});
    assert!(!t.accept(&response(1, stable.clone())).unwrap());
    assert!(t.accept(&response(-2, json!({}))).unwrap());
    assert_eq!(t.text, "第一句。");
    let mut t = packet::Transcript::default();
    assert!(!t.accept(&response(1, stable)).unwrap());
    assert!(!t
        .accept(&response(2, json!({"result":{"text":"第一句。继续"}})))
        .unwrap());
    assert!(t.accept(&response(-3, json!({}))).unwrap());
    assert!(t.text.is_empty());
    let mut t = packet::Transcript::default();
    let body = json!({"result":[{"text":"第一句。第二句。"}]}).to_string();
    let mut no_sequence = vec![0x11, 0x92, 0x10, 0];
    no_sequence.extend((body.len() as u32).to_be_bytes());
    no_sequence.extend(body.as_bytes());
    assert!(t.accept(&no_sequence).unwrap());
    assert_eq!(t.text, "第一句。第二句。");
}

pub(crate) fn server(listener: TcpListener) -> WebSocket<TcpStream> {
    let (socket, _) = listener.accept().unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut ws = tungstenite::accept_hdr(socket, |request: &Request, reply: Response| {
        assert_eq!(request.uri().path(), "/api/v3/sauc/bigmodel_async");
        assert_eq!(request.headers()["X-Api-Key"], "test-only");
        assert_eq!(
            request.headers()["X-Api-Resource-Id"],
            "volc.seedasr.sauc.duration"
        );
        assert_eq!(request.headers()["X-Api-Request-Id"].len(), 36);
        assert!(!request.headers().contains_key("X-Api-Sequence"));
        assert!(!request.headers().contains_key("X-Api-Connect-Id"));
        Ok(reply)
    })
    .unwrap();
    let init = ws.read().unwrap().into_data();
    assert_eq!(&init[..8], &[0x11, 0x11, 0x10, 0, 0, 0, 0, 1]);
    let body: Value = serde_json::from_slice(&init[12..]).unwrap();
    assert_eq!(body["request"]["result_type"], "full");
    assert_eq!(body["audio"]["format"], "pcm");
    ws.send(Message::binary(response(1, json!({})))).unwrap();
    ws
}

#[test]
fn sends_before_finish_and_delivers_every_sample_once() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    let pcm: Vec<_> = (0..(2 * CHUNK)).map(|v| v as i16 - 3000).collect();
    tx.send(Input::Audio(pcm[..CHUNK].to_vec())).unwrap();
    let worker = thread::spawn(move || {
        let mut ws = server(listener);
        let mut received = Vec::new();
        for expected in [2, 3, -4] {
            let bytes = ws.read().unwrap().into_data();
            assert_eq!(bytes[1], if expected < 0 { 0x23 } else { 0x21 });
            assert_eq!(
                i32::from_be_bytes(bytes[4..8].try_into().unwrap()),
                expected
            );
            assert_eq!(
                u32::from_be_bytes(bytes[8..12].try_into().unwrap()) as usize,
                bytes.len() - 12
            );
            assert!(bytes.len() > 12);
            received.extend_from_slice(&bytes[12..]);
            if expected == 2 {
                ws.send(Message::binary(response(
                    2,
                    json!({"result":{"text":"你号"}}),
                )))
                .unwrap();
                tx.send(Input::Audio(pcm[CHUNK..].to_vec())).unwrap();
                tx.send(Input::Finish).unwrap();
            }
        }
        assert_eq!(
            received,
            pcm.into_iter()
                .flat_map(i16::to_le_bytes)
                .collect::<Vec<_>>()
        );
        ws.send(Message::binary(response(
            -4,
            json!({"result":{"text":"你好！"}}),
        )))
        .unwrap();
    });
    let text = recognize_test(addr, "test-only", rx, &AtomicBool::new(false)).unwrap();
    assert_eq!(text, "你好！");
    worker.join().unwrap();
}

#[test]
fn hangup_does_not_wait_for_a_final_hypothesis() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let flag = std::sync::Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    tx.send(Input::Audio(vec![4; 320])).unwrap();
    tx.send(Input::Finish).unwrap();
    let stop = flag.clone();
    let worker = thread::spawn(move || {
        let mut ws = server(listener);
        let bytes = ws.read().unwrap().into_data();
        assert_eq!(bytes[1], 0x23);
        assert_eq!(bytes.len(), 12 + 640);
        stop.store(true, Ordering::Release);
        assert!(ws.read().is_err());
    });
    assert_eq!(
        recognize_test(addr, "test-only", rx, &flag).unwrap_err(),
        CANCELLED
    );
    worker.join().unwrap();
}

#[test]
fn no_text_committed_if_the_connection_drops_before_the_terminal_packet() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    tx.send(Input::Audio(vec![4; 640])).unwrap();
    tx.send(Input::Finish).unwrap();
    let worker = thread::spawn(move || {
        let mut ws = server(listener);
        assert_eq!(ws.read().unwrap().into_data()[1], 0x23);
        let unfinished = json!({"result":{"text":"未完成","utterances":[{"definite":true}]}});
        ws.send(Message::binary(response(2, unfinished))).unwrap();
        ws.close(None).unwrap();
    });
    assert_eq!(
        recognize_test(addr, "test-only", rx, &AtomicBool::new(false)).unwrap_err(),
        NETWORK
    );
    worker.join().unwrap();
}
