//! GTK4 desktop client. Core requests run off the UI thread and keep their order.
mod avatar;
#[cfg(test)]
mod gtk_test;
mod pages;
mod settings;

use gtk::{
    gdk, glib,
    prelude::*,
    Align, Box as Panel, Button, Entry, Label,
    Orientation::{Horizontal, Vertical},
    ScrolledWindow,
};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
    sync::mpsc,
    thread,
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;
use crate::socket::{connect, request};
fn ensure(dir: &Path) -> Result<()> {
    if connect(dir).is_ok() {
        return Ok(());
    }
    let path = env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("hotdog-core");
    let mut child = Command::new(path)
        .arg("--data-dir")
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("无法启动 hotdog-core · {e}"))?;
    for _ in 0..120 {
        thread::sleep(Duration::from_millis(50));
        if connect(dir).is_ok() {
            thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(());
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
    }
    Err("热狗核心未就绪，请检查目录权限或是否有旧版占用".into())
}
pub fn run() -> Result<()> {
    let mut dir = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .map(|p| p.join("热狗"));
    let mut args = env::args().skip(1);
    let mut cmd = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--data-dir" => dir = Some(PathBuf::from(args.next().ok_or("缺少目录")?)),
            "--shutdown" | "--status" | "--stop" => cmd = Some(a),
            _ => return Err("hotdog-ui [--data-dir DIR] [--status|--stop|--shutdown]".into()),
        }
    }
    let dir = dir.ok_or("请指定数据目录")?;
    if let Some(a) = cmd {
        println!("{}", request(&dir, &a[2..], Value::Null)?);
        return Ok(());
    }
    gtk::init().map_err(|_| "无法打开图形桌面。无桌面环境请运行 hotdog-core --voice")?;
    ensure(&dir)?;
    let (tx, rx) = worker(dir);
    let ui = window(tx);
    let win = ui.win.clone();
    let lp = glib::MainLoop::new(None, false);
    let quit = lp.clone();
    let weak = Rc::downgrade(&ui);
    win.connect_close_request(move |_| {
        if let Some(u) = weak.upgrade() {
            if u.defer_close() {
                return glib::Propagation::Stop;
            }
        }
        quit.quit();
        glib::Propagation::Proceed
    });
    ui.show(Page::Chat);
    ui.poll();
    ui.send("state", Value::Null);
    ui.send("portrait", Value::Null);
    let mut tick = 0;
    let mut viewport = (0, 0);
    let timer = glib::timeout_add_local(Duration::from_millis(40), move || {
        for event in rx.try_iter() {
            match event {
                Event::Artwork(frames) => {
                    if let Err(error) = frames.and_then(|f| ui.hero.load(f)) {
                        ui.notify(&error)
                    }
                }
                Event::Reply(route, reply) => ui.receive(route, reply),
                Event::Turn(route, id, reply) => ui.turn(route, &id, reply),
            }
        }
        if ui.closing.get() && !ui.busy() {
            ui.win.close();
            return glib::ControlFlow::Continue;
        }
        // The frame clock handles animation. Only poll this quickly for audio
        // levels during calls; no thread creation or per-frame images here.
        tick = (tick + 1) % 100;
        let current = (ui.scroll.width(), ui.scroll.height());
        if current != viewport {
            viewport = current;
            ui.fit();
        }
        let period = if ui.mode.get() != Page::Voice {
            20
        } else if ui.status.borrow()["active"] == true {
            1
        } else {
            5
        };
        if tick % period == 0 {
            ui.poll()
        }
        if ui.notice_ticks.get() > 0 {
            ui.notice_ticks.set(ui.notice_ticks.get() - 1);
            if ui.notice_ticks.get() == 0 {
                ui.notice.set_visible(false)
            }
        }
        glib::ControlFlow::Continue
    });
    win.present();
    lp.run();
    timer.remove();
    Ok(())
}

fn window(tx: mpsc::Sender<Job>) -> Rc<Ui> {
    let css = gtk::CssProvider::new();
    css.load_from_data(include_str!("linux.css"));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let win = gtk::Window::builder()
        .title("热狗")
        .default_width(600)
        .default_height(720)
        .build();

    let root = panel(Vertical, 0, "root");
    let header = panel(Horizontal, 4, "header");
    let hero = avatar::Avatar::new();
    header.append(&hero.logo);
    let identity = panel(Horizontal, 8, "identity");
    identity.set_valign(Align::Center);
    identity.set_hexpand(true);
    header.append(&identity);
    let name = label("热狗", "brand");
    name.set_wrap(false);
    name.set_width_chars(1);
    name.set_max_width_chars(12);
    name.set_halign(Align::Start);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    identity.append(&name);
    let badge = label("", "badge");
    badge.set_wrap(false);
    badge.set_width_chars(1);
    badge.set_max_width_chars(21);
    // Preserve the live phase at the end even with a long custom model ID.
    badge.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    badge.set_halign(Align::Start);
    badge.set_valign(Align::Center);
    identity.append(&badge);
    root.append(&header);
    let toolbar = panel(Vertical, 8, "toolbar");
    root.append(&toolbar);
    let scroll = ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let body = panel(Vertical, 12, "body");
    scroll.set_child(Some(&body));
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&scroll));
    let notice = label("", "notice");
    notice.set_valign(Align::End);
    notice.set_halign(Align::Center);
    notice.set_visible(false);
    notice.set_can_target(false);
    overlay.add_overlay(&notice);
    root.append(&overlay);
    let dock = panel(Horizontal, 6, "dock");
    let input = Entry::builder()
        .placeholder_text("说点什么吧…")
        .hexpand(true)
        .width_chars(4)
        .max_length(3000)
        .build();
    dock.append(&input);
    let send_button = Button::with_label("发送");
    send_button.add_css_class("primary");
    dock.append(&send_button);
    root.append(&dock);
    win.set_child(Some(&root));

    let ui = Rc::new(Ui {
        tx,
        win: win.clone(),
        notice,
        body,
        scroll,
        hero,
        identity,
        badge,
        name,
        input,
        dock,
        send_button,
        toolbar,
        mode: Cell::new(Page::Chat),
        state: RefCell::new(Value::Null),
        status: RefCell::new(Value::Null),
        phase: label("", "muted"),
        headline: label("", "title"),
        call: Button::new(),
        mic: Button::with_label("关闭麦克风"),
        request: RefCell::new(None),
        pending_page: Cell::new(None),
        enrollment: RefCell::new(None),
        closing: Cell::new(false),
        unsaved: RefCell::new(None),
        ending: Cell::new(false),
        polling: Cell::new(false),
        standby: Cell::new(false),
        stops: Cell::new(0),
        initial_status: Cell::new(true),
        operation: RefCell::new(None),
        notice_ticks: Cell::new(0),
    });
    ui.button(&header, "历史", |u| u.navigate(Some(Page::History)))
        .set_tooltip_text(Some("历史聊天"));
    ui.button(&header, "＋", |u| u.navigate(None))
        .set_tooltip_text(Some("新建聊天"));
    for (title, page) in [("记忆", Page::Memory), ("设置", Page::Settings)] {
        ui.button(&header, title, move |u| {
            if u.mode.get() != page {
                u.navigate(Some(page))
            }
        });
    }
    let weak = Rc::downgrade(&ui);
    ui.input.connect_activate(move |_| {
        if let Some(u) = weak.upgrade() {
            u.ask()
        }
    });
    let weak = Rc::downgrade(&ui);
    ui.send_button.connect_clicked(move |_| {
        if let Some(u) = weak.upgrade() {
            u.ask()
        }
    });
    let weak = Rc::downgrade(&ui);
    ui.call.connect_clicked(move |_| {
        if let Some(u) = weak.upgrade() {
            let active = u.status.borrow()["active"] == true;
            u.ending.set(active);
            u.standby.set(false);
            u.call.set_sensitive(false);
            u.send(
                if active { "hangup" } else { "start" },
                json!({"direct":true}),
            );
        }
    });
    let weak = Rc::downgrade(&ui);
    ui.mic.connect_clicked(move |_| {
        if let Some(u) = weak.upgrade() {
            u.stop_mic();
        }
    });
    ui.call.add_css_class("primary");
    ui.call.add_css_class("call");
    ui.call.set_halign(Align::Center);
    ui.mic.add_css_class("quiet");
    ui.mic.set_halign(Align::Center);
    ui.phase.set_justify(gtk::Justification::Center);

    ui
}
type Job = (&'static str, Value);
type EnrollmentCallback = Box<dyn FnOnce(Option<String>)>;
enum Event {
    Reply(&'static str, Result<Value>),
    Turn(&'static str, String, Result<Value>),
    Artwork(Result<avatar::Frames>),
}

// Keep start/stop, profile changes and snapshots FIFO. Long model calls need a
// separate lane so cancel, device confirmations and status are always reachable.
fn worker(dir: PathBuf) -> (mpsc::Sender<Job>, mpsc::Receiver<Event>) {
    let (tx, commands) = mpsc::channel::<Job>();
    let (events, rx) = mpsc::channel();
    thread::spawn(move || {
        for (route, data) in commands {
            if matches!(route, "chat" | "cancel") {
                let id = data["id"].as_str().unwrap_or_default().to_owned();
                if route == "cancel" {
                    let _ = events.send(Event::Turn(route, id, request(&dir, route, data)));
                    continue;
                }
                let (reply, dir) = (events.clone(), dir.clone());
                thread::spawn(move || {
                    let _ = reply.send(Event::Turn(route, id, request(&dir, route, data)));
                });
                continue;
            }
            let event = if route == "portrait" {
                Event::Artwork(avatar::Frames::fetch(&dir))
            } else {
                let api = if route == "memory-state" {
                    "state"
                } else {
                    route
                };
                Event::Reply(route, request(&dir, api, data))
            };
            if events.send(event).is_err() {
                break;
            }
        }
    });
    (tx, rx)
}
fn panel(axis: gtk::Orientation, spacing: i32, style: &str) -> Panel {
    let p = Panel::new(axis, spacing);
    p.add_css_class(style);
    p
}
fn label(text: &str, style: &str) -> Label {
    let l = Label::new(Some(text));
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.add_css_class(style);
    l
}
fn empty(panel: &Panel) {
    while let Some(w) = panel.first_child() {
        panel.remove(&w)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Chat,
    Voice,
    History,
    Memory,
    Settings,
}
struct Ui {
    tx: mpsc::Sender<Job>,
    win: gtk::Window,
    body: Panel,
    toolbar: Panel,
    scroll: ScrolledWindow,
    name: Label,
    identity: Panel,
    badge: Label,
    notice: Label,
    hero: avatar::Avatar,
    input: Entry,
    dock: Panel,
    send_button: Button,
    mode: Cell<Page>,
    state: RefCell<Value>,
    status: RefCell<Value>,
    phase: Label,
    headline: Label,
    call: Button,
    mic: Button,
    request: RefCell<Option<(String, String)>>,
    pending_page: Cell<Option<&'static str>>,
    enrollment: RefCell<Option<EnrollmentCallback>>,
    closing: Cell<bool>,
    unsaved: RefCell<Option<Box<dyn Fn() -> bool>>>,
    ending: Cell<bool>,
    polling: Cell<bool>,
    standby: Cell<bool>,
    stops: Cell<u32>,
    initial_status: Cell<bool>,
    operation: RefCell<Option<(String, gtk::MessageDialog)>>,
    notice_ticks: Cell<u32>,
}
impl Ui {
    fn busy(&self) -> bool {
        self.stops.get() > 0 || self.pending_page.get().is_some()
    }
    // Closing an idle window leaves the core running. Never strand an explicit
    // microphone stop or a pending write behind earlier socket requests.
    fn defer_close(self: &Rc<Self>) -> bool {
        if !self.busy() {
            if self.settings_changed() {
                self.confirm_discard(|u| {
                    u.unsaved.take();
                    u.win.close()
                });
                return true;
            }
            return false;
        }
        self.closing.set(true);
        self.notify("正在完成操作，完成后会关闭窗口");
        true
    }
    fn notify(&self, text: &str) {
        self.notice.set_text(text);
        self.notice.set_visible(true);
        self.notice_ticks.set(125);
    }
    fn send(&self, route: &'static str, data: Value) {
        if matches!(
            route,
            "save"
                | "speaker-enroll"
                | "chat-open"
                | "chat-new"
                | "chat-delete"
                | "chat-rename"
                | "clear"
                | "remember"
                | "forget"
                | "memory-edit"
                | "memory-apply"
        ) {
            if self.pending_page.get().is_some() {
                return;
            }
            self.pending_page.set(Some(route));
            if matches!(route, "save" | "speaker-enroll") || self.mode.get() == Page::History {
                self.body.set_sensitive(false)
            }
        }
        if self.tx.send((route, data)).is_err() {
            if route == "speaker-enroll" {
                if let Some(done) = self.enrollment.take() {
                    done(None);
                }
            }
            if route == "stop" {
                self.stops.set(self.stops.get().saturating_sub(1))
            }
            self.closing.set(false);
            self.finish_page(route);
            self.notify("无法连接核心，请重新打开窗口")
        }
    }
    fn finish_page(&self, route: &str) {
        if self.pending_page.get() == Some(route) {
            self.pending_page.set(None);
            self.body.set_sensitive(true);
        }
    }
    fn poll(&self) {
        if !self.polling.replace(true) {
            self.send("status", Value::Null)
        }
    }
    fn button(
        self: &Rc<Self>,
        parent: &Panel,
        text: &str,
        action: impl Fn(&Rc<Self>) + 'static,
    ) -> Button {
        let b = Button::with_label(text);
        let weak = Rc::downgrade(self);
        b.connect_clicked(move |_| {
            if let Some(u) = weak.upgrade() {
                if !u.closing.get() && u.pending_page.get().is_none() {
                    action(&u)
                }
            }
        });
        parent.append(&b);
        b
    }
    fn new_chat(&self) {
        if self.request.borrow().is_some() {
            self.notify("请先等回复完成或点停止");
            return;
        }
        self.send("chat-new", Value::Null)
    }
    fn ask(&self) {
        if self.closing.get() || self.pending_page.get().is_some() {
            return;
        }
        if let Some((id, _)) = self.request.borrow().as_ref() {
            self.send_button.set_sensitive(false);
            self.send("cancel", json!({"id":id}));
            return;
        }
        let text = self.input.text().trim().to_string();
        if text.is_empty() {
            return;
        }
        let id = hotdog::token();
        self.request.replace(Some((id.clone(), text.clone())));
        self.update_badge();
        self.input.set_text("");
        self.input.set_editable(false);
        self.send_button.set_label("停止");
        if self.state.borrow()["messages"]
            .as_array()
            .is_none_or(Vec::is_empty)
        {
            self.clear()
        }
        self.body.add_css_class("messages");
        self.bubble(&text, true);
        self.bubble("正在思考…", false);
        self.scroll_end();
        self.send(
            "chat",
            json!({"text":text,"id":id,"chatEpoch":self.state.borrow()["chatEpoch"]}),
        );
    }
    // A cancelled HTTP call may outlive the next turn. Only the matching ID
    // can release the editor or restore its draft.
    fn turn(self: &Rc<Self>, route: &str, id: &str, result: Result<Value>) {
        if self
            .request
            .borrow()
            .as_ref()
            .is_none_or(|(pending, _)| pending != id)
        {
            return;
        }
        self.send_button.set_sensitive(true);
        if route == "cancel" {
            if let Err(e) = &result {
                self.notify(e);
                return;
            }
        }
        if let Some((_, text)) = self.request.take() {
            if route == "cancel" || result.is_err() {
                self.input.set_text(&text)
            }
        }
        self.input.set_editable(true);
        self.update_badge();
        self.send_button.set_label("发送");
        match result {
            Ok(v) if route == "chat" => self.receive("state", Ok(v)),
            other => {
                self.chat_page();
                if let Err(e) = other {
                    self.notify(&e)
                }
                self.send("state", Value::Null);
            }
        }
    }
    fn bubble(&self, text: &str, user: bool) {
        let b = label(text, if user { "me" } else { "reply" });
        b.set_selectable(true);
        b.set_max_width_chars((self.scroll.width() / 12).clamp(48, 100));
        b.set_halign(if user { Align::End } else { Align::Start });
        self.body.append(&b);
    }
    fn scroll_end(&self) {
        let adj = self.scroll.vadjustment();
        let laid_out = Cell::new(false);
        self.body.add_tick_callback(move |body, _| {
            if !body.has_css_class("messages") {
                return glib::ControlFlow::Break;
            }
            if !laid_out.replace(true) {
                return glib::ControlFlow::Continue;
            }
            adj.set_value(adj.upper());
            glib::ControlFlow::Break
        });
    }
    fn clear(&self) {
        empty(&self.body);
        self.body.set_orientation(Vertical);
        self.hero.picture.set_hexpand(false);
        self.hero.picture.set_width_request(-1);
        self.body.remove_css_class("messages");
        self.body.set_valign(Align::Start);
        self.scroll.vadjustment().set_value(0.);
    }
    fn stop_mic(&self) {
        self.standby.set(false);
        self.ending.set(false);
        self.stops.set(self.stops.get() + 1);
        self.mic.set_sensitive(false);
        self.call.set_sensitive(false);
        self.send("stop", Value::Null)
    }
    fn fit(&self) {
        let (w, h) = (self.scroll.width(), self.scroll.height());
        if h <= 0 {
            return;
        }
        self.identity
            .set_orientation(if w < 540 { Vertical } else { Horizontal });
        self.identity.set_spacing(if w < 540 { 2 } else { 8 });
        if w < 420 {
            self.win.add_css_class("narrow")
        } else {
            self.win.remove_css_class("narrow")
        }
        if h < 360 {
            self.win.add_css_class("compact")
        } else if h > 410 {
            self.win.remove_css_class("compact")
        }
        match self.mode.get() {
            Page::Voice => {
                let wide = w >= 420 && h < 390;
                self.body
                    .set_orientation(if wide { Horizontal } else { Vertical });
                self.hero.picture.set_hexpand(wide);
                self.hero
                    .picture
                    .set_width_request(if wide { w / 3 } else { -1 });
                let size = if wide { h - 32 } else { h - 220 };
                self.hero.picture.set_height_request(size.clamp(112, 300));
            }
            Page::Chat => {
                self.hero
                    .picture
                    .set_height_request((h - 155).clamp(92, 192));
                if self.body.has_css_class("messages") {
                    let mut child = self.body.first_child();
                    while let Some(widget) = child {
                        if let Some(label) = widget.downcast_ref::<Label>() {
                            label.set_max_width_chars((w / 12).clamp(48, 100));
                        }
                        child = widget.next_sibling();
                    }
                }
            }
            _ => (),
        }
    }
    fn update_badge(&self) {
        let state = self.state.borrow();
        let header = &state["header"];
        let status = self.status.borrow();
        let (name, phase) = if state["voice"].is_object() && !header["voice"].is_string() {
            ("旧版核心", "需重启")
        } else if self.mode.get() == Page::Voice {
            let phase = if status["offline"] == true {
                "未连接"
            } else if self.stops.get() > 0 || self.ending.get() {
                "结束中"
            } else {
                status["summary"].as_str().unwrap_or("准备中")
            };
            (header["voice"].as_str().unwrap_or("语音"), phase)
        } else {
            let phase = if self.request.borrow().is_some() {
                "思考中"
            } else {
                header["idle"].as_str().unwrap_or("准备中")
            };
            (header["chat"].as_str().unwrap_or("文字"), phase)
        };
        let color = match phase {
            "待输入" | "聆听中" | "待唤醒" => "#169977",
            "正在说话" => "#6959e5",
            "识别中" | "思考中" | "连接中" | "准备中" => "#df8e2e",
            "异常" | "启动失败" | "未连接" | "需重启" => "#c93653",
            _ => "#908ca5",
        };
        let text = format!("●  {name} · {phase}");
        if self.badge.text() != text {
            self.badge.set_markup(&format!(
                "<span foreground=\"{color}\" size=\"small\">●</span>  {} · {}",
                glib::markup_escape_text(name),
                glib::markup_escape_text(phase)
            ));
            self.badge.set_tooltip_text(Some(&text));
        }
    }
    fn pose(&self) {
        let s = self.status.borrow();
        let closing = self.stops.get() != 0;
        let ending = self.ending.get() && s["active"] == true;
        self.ending.set(ending);
        self.update_badge();
        let active = !closing && !ending && s["active"] == true;
        let starting = !closing && s["starting"] == true;
        let running = s["running"] == true;
        let stopping = closing || (running && !active && s["waiting"] != true);
        let offline = s["offline"] == true;
        let failed = !running && s["phase"].as_str().is_some_and(|t| !t.is_empty());
        let (headline, call) = if offline {
            ("未连接核心", "开始对话")
        } else if ending {
            ("正在结束对话", "结束对话")
        } else if active {
            ("对话中", "结束对话")
        } else if starting {
            ("正在连接", "开始对话")
        } else if stopping {
            ("正在关闭麦克风", "开始对话")
        } else if s["armed"] == true {
            ("等待唤醒", "开始对话")
        } else if running {
            ("正在准备语音", "开始对话")
        } else if failed {
            ("语音暂不可用", "重试对话")
        } else {
            ("语音对话", "开始对话")
        };
        let phase = s["phase"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("点击下方按钮开始对话");
        let hint = phase
            .strip_prefix("等待唤醒 · ")
            .map(|word| format!("说「{word}」唤醒我"));
        let hint = if stopping || ending || headline == phase {
            "…"
        } else {
            hint.as_deref().unwrap_or(phase)
        };
        if self.headline.text() != headline {
            self.headline.set_text(headline)
        }
        if self.call.label().as_deref() != Some(call) {
            self.call.set_label(call);
            if call == "结束对话" {
                self.call.add_css_class("hangup");
            } else {
                self.call.remove_css_class("hangup");
            }
        }
        if self.phase.text() != hint {
            self.phase.set_text(hint)
        }
        self.call
            .set_sensitive(!starting && !stopping && !offline && !ending);
        self.mic.set_sensitive(running && (!stopping || ending));
        self.mic.set_opacity(if running { 1. } else { 0. });
        let mood = match phase {
            _ if !active || phase == "我在听" => "neutral",
            "正在思考" => "thinking",
            _ => s["mood"].as_str().unwrap_or("neutral"),
        };
        self.hero.target(
            mood,
            if active && phase == "正在说话" {
                s["level"].as_u64().unwrap_or_default()
            } else {
                0
            },
        );
    }
    fn await_wake(&self) {
        if !self.standby.get()
            || self.stops.get() != 0
            || self.status.borrow().is_null()
            || self.status.borrow()["offline"] == true
            || self.state.borrow().is_null()
        {
            return;
        }
        let s = self.status.borrow();
        if s["running"] == true {
            if s["active"] == true || s["waiting"] == true {
                self.standby.set(false)
            }
            return;
        }
        self.standby.set(false);
        let st = self.state.borrow();
        let cfg = &st["voice"];
        let word = &cfg[if cfg["engine"] == "seeduplex" {
            "seedWord"
        } else {
            "wakeWord"
        }];
        if word.as_str().is_some_and(|s| !s.trim().is_empty()) {
            self.send("start", Value::Null)
        }
    }
    fn show(self: &Rc<Self>, page: Page) {
        if self.pending_page.get().is_some() {
            return;
        }
        if page != Page::Chat && self.request.borrow().is_some() {
            self.notify("请先等回复完成或点停止");
            return;
        }
        let old = self.mode.replace(page);
        self.update_badge();
        self.unsaved.take();
        self.notice.set_visible(false);
        if old == Page::Voice && page != Page::Voice {
            self.hero.target("neutral", 0);
            self.stop_mic();
        }
        self.clear();
        self.dock.set_visible(page == Page::Chat);
        empty(&self.toolbar);
        match page {
            Page::Chat | Page::Voice => {
                let tabs = panel(Horizontal, 2, "switch");
                tabs.set_halign(Align::Center);
                for (title, p) in [("文字", Page::Chat), ("语音", Page::Voice)] {
                    let b = self.button(&tabs, title, move |u| {
                        if u.mode.get() != p {
                            u.show(p)
                        }
                    });
                    if page == p {
                        b.add_css_class("selected")
                    }
                }
                self.toolbar.append(&tabs);
                if page == Page::Chat {
                    self.chat_page();
                    // A CLI or another window may already have read "dirty".
                    if old != Page::Chat {
                        self.send("state", Value::Null)
                    }
                    return;
                }
                self.body.set_valign(Align::Center);
                self.hero.picture.set_height_request(272);
                self.body.append(&self.hero.picture);
                let controls = panel(Vertical, 9, "controls");
                controls.set_valign(Align::Center);
                controls.set_hexpand(true);
                controls.append(&self.headline);
                controls.append(&self.phase);
                controls.append(&self.call);
                controls.append(&self.mic);
                self.body.append(&controls);
                self.fit();
                self.pose();
                self.standby.set(true);
                self.poll();
            }
            Page::History | Page::Memory | Page::Settings => {
                let nav = panel(Horizontal, 4, "nav");
                self.button(&nav, "‹  返回", |u| u.navigate(Some(Page::Chat)))
                    .add_css_class("quiet");
                let (title, route) = match page {
                    Page::History => ("聊天记录", "chats"),
                    Page::Memory => ("记忆", "memory-sync"),
                    _ => ("设置", "fields"),
                };
                let name = label(title, "heading");
                name.set_hexpand(true);
                name.set_halign(Align::Start);
                nav.append(&name);
                if page == Page::History {
                    self.button(&nav, "新建聊天", |u| u.new_chat())
                        .add_css_class("primary");
                } else if page == Page::Memory {
                    self.button(&nav, "同步文件", |u| u.send("memory-sync", Value::Null))
                        .add_css_class("soft");
                }
                self.toolbar.append(&nav);
                if page == Page::History {
                    self.send("state", Value::Null)
                }
                self.send(route, Value::Null);
            }
        }
    }
    fn chat_page(self: &Rc<Self>) {
        self.clear();
        let st = self.state.borrow();
        let messages = st["messages"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if !messages.is_empty() || self.request.borrow().is_some() {
            self.body.add_css_class("messages");
            for m in messages {
                self.bubble(m["text"].as_str().unwrap_or(""), m["role"] == "user")
            }
            if let Some((_, text)) = self.request.borrow().as_ref() {
                self.bubble(text, true);
                self.bubble("正在思考…", false);
            }
            self.scroll_end();
            return;
        }
        self.body.set_valign(Align::Center);
        self.hero.picture.set_height_request(192);
        self.body.append(&self.hero.picture);
        self.fit();
        let greeting = label(&format!("嗨，我是{}", self.name.text()), "title");
        greeting.set_justify(gtk::Justification::Center);
        self.body.append(&greeting);
        self.body.append(&label("今天想聊点什么？", "muted"));
        let row = Panel::new(Horizontal, 6);
        row.set_halign(Align::Center);
        for prompt in ["讲个笑话", "随便聊聊", "讲个故事"] {
            self.button(&row, prompt, move |u| {
                u.input.set_text(prompt);
                u.input.grab_focus();
            })
            .add_css_class("soft");
        }
        self.body.append(&row);
    }
    fn operation(self: &Rc<Self>, v: &Value) {
        let id = v["pending"]["id"].as_str();
        if self.operation.borrow().as_ref().map(|(id, _)| id.as_str()) == id {
            return;
        }
        if let Some((_, dialog)) = self.operation.take() {
            dialog.close()
        }
        let Some(id) = id else { return };
        let dlg = gtk::MessageDialog::builder()
            .transient_for(&self.win)
            .modal(true)
            .text("允许这次操作？")
            .secondary_text(v["pending"]["label"].as_str().unwrap_or(""))
            .buttons(gtk::ButtonsType::YesNo)
            .build();
        let weak = Rc::downgrade(self);
        let code = id.to_string();
        dlg.set_default_response(gtk::ResponseType::No);
        dlg.connect_response(move |d, r| {
            if let Some(u) = weak.upgrade() {
                u.send(
                    "decision",
                    json!({"id":code,"allow":r==gtk::ResponseType::Yes}),
                )
            }
            d.close();
        });
        self.operation.replace(Some((id.to_string(), dlg.clone())));
        dlg.present();
    }
    fn receive(self: &Rc<Self>, route: &str, result: Result<Value>) {
        if route == "speaker-enroll" {
            if let Some(done) = self.enrollment.take() {
                done(
                    result
                        .as_ref()
                        .ok()
                        .and_then(|v| v["profile"].as_str())
                        .map(str::to_owned),
                );
            }
        }
        if result.is_err() && (route == "stop" || self.pending_page.get() == Some(route)) {
            self.closing.set(false);
        }
        self.finish_page(route);
        if route == "stop" {
            self.stops.set(self.stops.get().saturating_sub(1))
        }
        if route == "status" {
            self.polling.set(false)
        }
        let mut v = match result {
            Ok(v) => v,
            Err(error) => {
                if matches!(route, "start" | "stop" | "hangup" | "status") {
                    self.ending.set(false);
                    if route == "status" {
                        self.initial_status.set(false);
                        self.status.replace(json!({"offline":true,"phase":error}));
                    } else {
                        self.status.replace(json!({"phase":error}));
                        self.poll();
                    }
                    if self.mode.get() == Page::Voice {
                        self.pose()
                    }
                }
                if matches!(route, "memory-sync" | "memory-state" | "memory-preview")
                    && self.mode.get() == Page::Memory
                {
                    self.memory();
                    if route != "memory-state" {
                        let repair = pages::group("记忆文件未同步");
                        repair.append(&pages::caption(&error));
                        self.button(&repair, "重新编辑文件", |u| {
                            u.send("memory-open", json!({"choice":"resume"}))
                        })
                        .add_css_class("soft");
                        self.body.prepend(&repair);
                    }
                }
                if matches!(route, "clear" | "chat-open" | "chat-delete" | "chat-rename")
                    && self.mode.get() == Page::History
                {
                    self.send("state", Value::Null);
                    self.send("chats", Value::Null);
                }
                self.notify(&error);
                return;
            }
        };
        match route {
            "status" | "start" | "stop" | "hangup" => {
                if v["dirty"] == true {
                    self.send("state", Value::Null)
                }
                if let Some(m) = v["notice"].as_str() {
                    self.notify(m)
                }
                self.operation(&v);
                let auto = self.initial_status.replace(false)
                    && v["running"] == true
                    && self.mode.get() == Page::Chat
                    && route == "status";
                self.status.replace(v);
                if auto {
                    self.show(Page::Voice)
                }
                if self.mode.get() == Page::Voice {
                    self.pose();
                    self.await_wake();
                }
            }
            "state" | "memory-state" | "save" | "chat-new" | "chat-open" | "clear"
            | "chat-delete" | "chat-rename" | "remember" | "forget" | "memory-edit"
            | "memory-apply" => {
                if route == "state" && v["voice"].is_object() && !v["header"]["voice"].is_string() {
                    self.notify("仍在连接旧版核心。请先退出旧后台，再打开新版。");
                }
                self.name.set_text(v["name"].as_str().unwrap_or("热狗"));
                if v.get("keyError").is_none() {
                    v["keyError"] = self.state.borrow()["keyError"].clone();
                }
                self.state.replace(v);
                self.update_badge();
                match route {
                    "save" => {
                        self.show(Page::Chat);
                        self.notify("已保存设置");
                    }
                    "chat-new" | "chat-open" => self.show(Page::Chat),
                    "chat-delete" | "chat-rename" | "clear" => {
                        self.notify(match route {
                            "clear" => "已清空当前聊天",
                            "chat-rename" => "已重命名聊天",
                            _ => "已删除历史聊天",
                        });
                        if self.mode.get() == Page::History {
                            self.send("chats", Value::Null)
                        } else if self.mode.get() == Page::Chat {
                            self.chat_page()
                        }
                    }
                    _ => match self.mode.get() {
                        Page::Chat => self.chat_page(),
                        Page::Memory if route != "state" => self.memory(),
                        Page::Voice => self.await_wake(),
                        _ => (),
                    },
                }
            }
            "memory-sync" | "memory-open" if self.mode.get() == Page::Memory => {
                if v["conflict"] == true {
                    self.send("memory-preview", Value::Null)
                } else if route == "memory-sync" {
                    self.send("memory-state", Value::Null)
                } else {
                    self.notify("保存文件后点「同步文件」更新记忆")
                }
            }
            "memory-preview" if self.mode.get() == Page::Memory => self.preview(v),
            "fields" if self.mode.get() == Page::Settings => self.settings(v),
            "chats" if self.mode.get() == Page::History => self.history(&v),
            "import" | "reset" => {
                self.send("portrait", Value::Null);
                self.notify("形象已更新")
            }
            "ping" if self.mode.get() == Page::Settings => {
                if let Some(power) = v["power"].as_object() {
                    self.notify(&format!(
                        "整机电流 {} mA · 功率 {} mW",
                        power["currentMa"], power["powerMw"]
                    ))
                }
            }
            _ => (),
        }
    }
}
