//! DNS for the fixed Seeduplex host. Keep TLS/SNI on the original host.
use hotdog::Result;
use std::{
    net::{SocketAddr, ToSocketAddrs},
    time::Duration,
};

const HOST: &str = "openspeech.bytedance.com";

fn select(
    normal: Vec<SocketAddr>,
    v4: impl FnOnce() -> Vec<SocketAddr>,
) -> Result<(Vec<SocketAddr>, bool)> {
    if !normal.is_empty() {
        return Ok((normal, false));
    }
    let fallback = v4();
    if fallback.is_empty() {
        Err(format!("DNS 无法解析 {HOST}，请检查联网状态和 DNS 设置"))
    } else {
        Ok((fallback, true))
    }
}

pub(super) fn addresses() -> Result<(Vec<SocketAddr>, bool)> {
    let normal = (HOST, 443)
        .to_socket_addrs()
        .map(Iterator::collect)
        .unwrap_or_default();
    select(normal, ipv4_only)
}

// Some DNS forwarders return NXDOMAIN for AAAA alongside valid A records.
// On musl that can invalidate the combined lookup. Ask the OS for only A
// records, using the existing resolver and never bypassing local DNS policy.
#[cfg(target_os = "linux")]
fn ipv4_only() -> Vec<SocketAddr> {
    use std::{net::Ipv4Addr, ptr};
    let mut out = Vec::new();
    let host = std::ffi::CString::new(HOST).expect("fixed DNS name");
    // SAFETY: zeroed addrinfo supplies null pointers and empty flags. The
    // linked result lives until freeaddrinfo. Only copy validated IPv4
    // sockaddr_in entries, without borrowing any C memory beyond that call.
    unsafe {
        let mut hints: libc::addrinfo = std::mem::zeroed();
        hints.ai_family = libc::AF_INET;
        hints.ai_socktype = libc::SOCK_STREAM;
        let mut first = ptr::null_mut();
        if libc::getaddrinfo(host.as_ptr(), ptr::null(), &hints, &mut first) != 0 || first.is_null()
        {
            return out;
        }
        let mut node = first;
        while let Some(item) = node.as_ref() {
            if item.ai_family == libc::AF_INET
                && !item.ai_addr.is_null()
                && item.ai_addrlen as usize >= std::mem::size_of::<libc::sockaddr_in>()
            {
                let addr = ptr::read_unaligned(item.ai_addr.cast::<libc::sockaddr_in>());
                let ip = Ipv4Addr::from(addr.sin_addr.s_addr.to_ne_bytes());
                out.push(SocketAddr::from((ip, 443)));
            }
            node = item.ai_next;
        }
        libc::freeaddrinfo(first);
    }
    out
}
#[cfg(not(target_os = "linux"))]
fn ipv4_only() -> Vec<SocketAddr> {
    Vec::new()
}

// Called before opening the data directory. No API keys, prompts, or audio.
pub fn check_network() -> Result<()> {
    let (ips, fallback) = addresses()?;
    println!(
        "DNS 正常 · {} · {} 个地址",
        if fallback {
            "IPv4 单独查询"
        } else {
            "常规查询"
        },
        ips.len()
    );
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .resolver(move |addr: &str| {
            if addr == "openspeech.bytedance.com:443" {
                Ok(ips.clone())
            } else {
                Err(std::io::ErrorKind::InvalidInput.into())
            }
        })
        .build();
    match agent.head(&format!("https://{HOST}/")).call() {
        Ok(r) | Err(ureq::Error::Status(_, r)) => {
            println!(
                "HTTPS 连接正常 · 根路径 HTTP {} · 未验证密钥，未发起通话",
                r.status()
            );
            Ok(())
        }
        Err(ureq::Error::Transport(e)) => {
            Err(format!("HTTPS 连接失败，请检查网络与系统时间（{e}）"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_ipv6_and_only_retries_empty_results() {
        let v6 = SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 443));
        let v4 = SocketAddr::from(([192, 0, 2, 1], 443));
        assert_eq!(
            select(vec![v6], || panic!("unexpected IPv4 retry")).unwrap(),
            (vec![v6], false)
        );
        assert_eq!(select(vec![], || vec![v4]).unwrap(), (vec![v4], true));
        assert!(select(vec![], Vec::new).unwrap_err().contains(HOST));
    }
}
