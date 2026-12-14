// Standalone initramfs smoke test, exclusively for a disposable QEMU Linux guest.
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    os::fd::{AsRawFd, FromRawFd},
    process::Command,
    thread::sleep,
    time::Duration,
};
extern "C" {
    fn mount(src: *const u8, dst: *const u8, typ: *const u8, flags: usize, data: *const u8) -> i32;
    fn ioctl(fd: i32, req: usize, ...) -> i32;
    fn reboot(action: i32) -> i32;
    fn posix_openpt(flags: i32) -> i32;
    fn unlockpt(fd: i32) -> i32;
    fn ptsname(fd: i32) -> *const std::ffi::c_char;
}
fn page(route: &str, body: &str, key: &str) -> String {
    let mut s = TcpStream::connect("127.0.0.1:17833").unwrap();
    let method = if route == "/" { "GET" } else { "POST" };
    write!(s,"{method} {route} HTTP/1.1\r\nHost: 127.0.0.1:17833\r\nX-HotDog: {key}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert!(out.contains("200 OK"), "{}", out);
    out
}
fn check(bin: &str) {
    println!("CHECK: {bin}");
    let (mut serial, slave) = unsafe {
        let fd = posix_openpt(2 | 0x100 | 0x800 | 0x80000);
        assert!(fd >= 0);
        assert_eq!(unlockpt(fd), 0);
        let path = ptsname(fd);
        assert!(!path.is_null());
        (
            fs::File::from_raw_fd(fd),
            std::ffi::CStr::from_ptr(path).to_str().unwrap().to_owned(),
        )
    };
    let mut app = Command::new(bin)
        .env("HOTDOG_SERIAL", slave)
        .args(["--no-open", "--data-dir", &format!("{bin}-data")])
        .spawn()
        .unwrap();
    for _ in 0..100 {
        if TcpStream::connect("127.0.0.1:17833").is_ok() {
            break;
        }
        sleep(Duration::from_millis(60));
    }
    let html = page("/", "", "");
    let key = html
        .split("name=\"hotdog-token\" content=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let answer = page("/api/chat", r#"{"id":"1","text":"记住：蓝色"}"#, key);
    assert!(answer.contains("蓝色"));
    let answer = page("/api/chat", r#"{"id":"2","text":"你记得什么？"}"#, key);
    assert!(answer.contains("我的记忆里有这些内容"));
    page(
        "/api/motion",
        r#"{"action":"mouth_start","mood":"sweet"}"#,
        key,
    );
    page("/api/motion", r#"{"action":"mouth_stop"}"#, key);
    let mut bytes = Vec::new();
    for _ in 0..100 {
        let mut buf = [0u8; 128];
        if let Ok(n) = serial.read(&mut buf) {
            bytes.extend_from_slice(&buf[..n])
        }
        if bytes.ends_with(b"mouth_stop\n") {
            break;
        }
        sleep(Duration::from_millis(20));
    }
    assert_eq!(bytes, b"happy\nhappy\nplayful\nmouth_start\nmouth_stop\n");
    println!("PASS: {bin} serial PTY expression and mouth frames");
    page("/api/exit", "{}", key);
    assert!(app.wait().unwrap().success());
    println!("PASS: {bin} linux http + chat + memory + exit");
    let mut cli = Command::new(bin)
        .args(["--cli", "--data-dir", &format!("{bin}-data")])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    cli.stdin.take().unwrap().write_all("/memory\n/remember 绿色\n/forget 0\n/forget 1\n你记得什么？\n/history\n/status\n/face blink\n/clear\n/clear yes\n/history\n/memory\n/quit\n".as_bytes()).unwrap();
    let result = cli.wait_with_output().unwrap();
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(
        result.status.success()
            && text.starts_with("1. 蓝色")
            && text.contains("编号无效")
            && text.contains("我的记忆里有这些内容")
            && text.contains("表情已排队：blink")
            && text.contains("确认清空")
            && text.ends_with("没有聊天记录。\n1. 绿色\n"),
        "{text}"
    );
    println!("PASS: {bin} CLI + shared data + history + expressions + delete + exit");
}
fn main() {
    assert_eq!(std::process::id(), 1);
    for (source, target) in [
        ("proc\0", "/proc\0"),
        ("devtmpfs\0", "/dev\0"),
        ("sysfs\0", "/sys\0"),
    ] {
        unsafe {
            mount(
                source.as_ptr(),
                target.as_ptr(),
                source.as_ptr(),
                0,
                std::ptr::null(),
            );
        }
    }
    fs::create_dir_all("/dev/pts").unwrap();
    unsafe {
        assert_eq!(
            mount(
                b"devpts\0".as_ptr(),
                b"/dev/pts\0".as_ptr(),
                b"devpts\0".as_ptr(),
                0,
                std::ptr::null()
            ),
            0
        );
    }
    let s = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    let mut buf = [0u8; 40];
    buf[0] = b'l';
    buf[1] = b'o';
    buf[16] = 1;
    assert_eq!(unsafe { ioctl(s.as_raw_fd(), 0x8914, buf.as_mut_ptr()) }, 0);
    check("/热狗/热狗");
    if fs::metadata("/armv7").is_ok() {
        check("/armv7/热狗")
    }
    println!("VM TEST COMPLETE");
    unsafe {
        reboot(0x1234567);
    }
}
