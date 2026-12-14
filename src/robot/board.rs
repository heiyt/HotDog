//! Optional v1 transport. All port access is serialized by Robot's single worker.
use super::Link;
use std::{
    io::{self, Read},
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) struct Reading {
    pub ma: u32,
    pub mw: u32,
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn parse(bytes: &[u8]) -> io::Result<Reading> {
    let line = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let mut words = line.trim_end_matches('\r').split(' ');
    if words.next() != Some("power") {
        return Err(invalid());
    }
    let mut num = || {
        words
            .next()
            .filter(|s| s.bytes().all(|c| c.is_ascii_digit()))
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or_else(invalid)
    };
    let reading = Reading {
        ma: num()?,
        mw: num()?,
    };
    if words.next().is_some() {
        return Err(invalid());
    }
    Ok(reading)
}

fn read_power(mut input: impl Read) -> io::Result<Reading> {
    let start = Instant::now();
    let mut buf = [0; 48];
    for i in 0..buf.len() {
        if start.elapsed() > Duration::from_millis(120) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        input.read_exact(&mut buf[i..=i])?;
        if buf[i] == b'\n' {
            return parse(&buf[..i]);
        }
    }
    Err(invalid())
}

#[cfg(target_os = "linux")]
pub(super) fn bridge(exe: &str, cmd: &str) -> io::Result<Option<Reading>> {
    use std::{
        os::{fd::OwnedFd, unix::net::UnixStream},
        process::{Command, Stdio},
    };
    let mut command = Command::new(exe);
    command.arg(cmd).stdin(Stdio::null()).stderr(Stdio::null());
    // A bounded, nonblocking reply even if a descendant holds stdout open.
    let reader = if cmd == "power?" {
        let (a, b) = UnixStream::pair()?;
        a.set_nonblocking(true)?;
        command.stdout(Stdio::from(OwnedFd::from(b)));
        Some(a)
    } else {
        command.stdout(Stdio::null());
        None
    };
    let mut child = command.spawn()?;
    let start = Instant::now();
    let limit = Duration::from_millis(if reader.is_some() { 150 } else { 800 });
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return reader.map(read_power).transpose(),
            Ok(Some(_)) => return Err(io::Error::other("bridge error")),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(5)),
            status => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(status
                    .err()
                    .unwrap_or_else(|| io::ErrorKind::TimedOut.into()));
            }
        }
    }
}

impl Link {
    pub(super) fn power(&mut self) -> io::Result<Reading> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Bridge(exe) => bridge(exe, "power?")?.ok_or_else(invalid),
            Self::Serial(_, _) => {
                // Never reopen an active port just for a missing sample.
                self.send("power?")?;
                let Self::Serial(_, Some(p)) = self else {
                    return Err(invalid());
                };
                p.set_timeout(Duration::from_millis(80))?;
                let result = read_power(&mut *p);
                p.set_timeout(Duration::from_millis(250))?;
                result
            }
            Self::Preview => Err(io::ErrorKind::NotConnected.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_power_frames_only() {
        assert_eq!(
            read_power(&b"power 1230 6170\r\n"[..]).unwrap(),
            Reading { ma: 1230, mw: 6170 }
        );
        for v in [
            "power -1 0\n",
            "power 1 2",
            "power 3 0 5\n",
            "power 4294967296 1\n",
            "power 0 NaN\n",
            "ack\n",
            "power 1 \n",
            &"0".repeat(100),
        ] {
            assert!(read_power(v.as_bytes()).is_err(), "{v}");
        }
    }
}
