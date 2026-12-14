#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Separate executable. No App, user data store, microphone or chat server.
mod web_util;
use std::{
    env,
    io::{Read, Write},
    time::Duration,
};
use tiny_http::{Method, Server};
use web_util::{hdr, open, respond};

fn main() {
    let server = Server::http("127.0.0.1:0").expect("无法启动测试服务");
    let host = server.server_addr().to_string();
    let origin = format!("http://{host}");
    let token = hotdog::token();
    if env::args().any(|s| s == "--no-open") {
        println!("{origin}");
        let _ = std::io::stdout().flush();
    } else {
        open(&origin)
    }
    while let Ok(Some(mut req)) = server.recv_timeout(Duration::from_secs(180)) {
        let path = req.url().to_string();
        if hdr(&req, "Host") != host {
            respond(req, 403, "text/plain", vec![]);
            continue;
        }
        if req.method() == &Method::Get {
            match path.as_str() {
                "/" => respond(
                    req,
                    200,
                    "text/html; charset=utf-8",
                    include_str!("../diagnostics/index.html")
                        .replace("@TOKEN@", &token)
                        .into_bytes(),
                ),
                "/test.js" => respond(
                    req,
                    200,
                    "text/javascript; charset=utf-8",
                    include_bytes!("../diagnostics/test.js").to_vec(),
                ),
                "/test.css" => respond(
                    req,
                    200,
                    "text/css",
                    include_bytes!("../diagnostics/test.css").to_vec(),
                ),
                "/puppy.svg" => respond(
                    req,
                    200,
                    "image/svg+xml",
                    include_str!("../ui/puppy.svg")
                        .replace("class=\"pCue ", "opacity=\"0\" class=\"pCue ")
                        .into_bytes(),
                ),
                _ => respond(req, 404, "text/plain", vec![]),
            }
            continue;
        }
        if req.method() != &Method::Post
            || hdr(&req, "X-HotDog") != token
            || hdr(&req, "Origin") != origin
        {
            respond(req, 403, "text/plain", vec![]);
            continue;
        }
        if path == "/exit" {
            respond(req, 200, "text/plain", vec![]);
            break;
        }
        if path != "/check" || req.body_length().unwrap_or(usize::MAX) > 8192 {
            respond(req, 400, "text/plain", vec![]);
            continue;
        }
        let mut body = Vec::new();
        if req.as_reader().take(8193).read_to_end(&mut body).is_err() || body.len() > 8192 {
            respond(req, 400, "text/plain", vec![]);
            continue;
        }
        let (status, value) = match hotdog::check_speech(&body) {
            Ok(v) => (200, v),
            Err(e) => (400, serde_json::json!({"error":e})),
        };
        respond(
            req,
            status,
            "application/json",
            value.to_string().into_bytes(),
        )
    }
}
