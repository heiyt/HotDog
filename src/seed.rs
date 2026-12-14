//! Desktop loopback gateway. The provider protocol is shared with Android.
mod protocol;
mod resolve;
use super::Web;
use hotdog::{token, Result};
use protocol::{call, config, poll, send, timed, written, Peer, NETWORK};
pub use resolve::check_network;
use serde_json::{json, Value};
use std::{
    io::ErrorKind,
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use tungstenite::{
    accept_hdr_with_config,
    handshake::server::{Request, Response},
    http::HeaderValue,
    Message, WebSocket,
};
#[cfg(test)]
mod tests;
type Local = WebSocket<TcpStream>;
#[cfg(not(test))]
fn addresses() -> Result<Vec<SocketAddr>> {
    resolve::addresses().map(|(ips, _)| ips)
}
impl Peer for Local {
    fn incoming(&mut self) -> Result<Option<Message>> {
        poll(self)
    }
    fn emit(&mut self, event: Value) -> Result<()> {
        send(self, event)
    }
    fn audio(&mut self, pcm: Vec<u8>) -> Result<()> {
        written(self.send(Message::Binary(pcm.into())))
    }
    fn drain(&mut self) -> Result<()> {
        written(self.flush())
    }
}
#[derive(Default)]
pub struct Bridge {
    active: AtomicBool,
    #[cfg(test)]
    mock: Option<SocketAddr>,
}
impl Bridge {
    pub fn busy(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}

// One lease covers both the local handshake and the remote call. Dropping
// the closure (including a failed spawn) releases the slot on every exit.
struct CallSlot(Arc<Web>);
impl Drop for CallSlot {
    fn drop(&mut self) {
        self.0.seed.active.store(false, Ordering::Release);
    }
}

pub fn begin(web: &Arc<Web>) -> Result<Value> {
    if web.seed.active.swap(true, Ordering::AcqRel) {
        return Err("已有通话正在进行，请先挂断".into());
    }
    let slot = CallSlot(Arc::clone(web));
    web.app.seed_config()?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| "无法启动本机语音服务")?;
    let address = listener.local_addr().map_err(|_| "无法读取本机语音端口")?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "无法启动本机语音服务")?;
    let ticket = token();
    let result = json!({"port":address.port(),"ticket":ticket});
    thread::Builder::new()
        .name("seeduplex".into())
        .spawn(move || {
            let web = &slot.0;
            let Ok(mut local) = accept(listener, address, &ticket, &web.host) else {
                return;
            };
            let run = call(
                &web.app,
                &mut local,
                #[cfg(test)]
                web.seed.mock,
            );
            drop(slot);
            if let Err(e) = run {
                let _ = send(&mut local, json!({"type":"error","message":e}));
            }
            let _ = local.close(None);
        })
        .map_err(|_| "无法启动本机语音服务")?;
    Ok(result)
}

fn accept(listener: TcpListener, address: SocketAddr, ticket: &str, host: &str) -> Result<Local> {
    let start = Instant::now();
    let socket = loop {
        if start.elapsed() > Duration::from_secs(5) {
            return Err("本机语音连接已过期".into());
        }
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(5)),
            _ => return Err(NETWORK.into()),
        }
    };
    drop(listener);
    timed(&socket, Duration::from_secs(2))?;
    let check = |req: &Request, mut response: Response| {
        let header = |name: &str| {
            req.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
        };
        if req.uri().path_and_query().map(|v| v.as_str()) != Some("/call")
            || header("host") != address.to_string()
            || header("origin") != format!("http://{host}")
            || header("sec-websocket-protocol") != ticket
        {
            return Err(tungstenite::http::Response::builder()
                .status(403)
                .body(None)
                .unwrap());
        }
        response.headers_mut().insert(
            "sec-websocket-protocol",
            HeaderValue::from_str(ticket).unwrap(),
        );
        Ok(response)
    };
    let local = accept_hdr_with_config(socket, check, Some(config(1024)))
        .map_err(|_| "本机语音验证失败")?;
    local.get_ref().set_nonblocking(true).map_err(|_| NETWORK)?;
    Ok(local)
}
