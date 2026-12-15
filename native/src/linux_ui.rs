use base64::{engine::general_purpose::STANDARD, Engine};
use gtk::{
    gdk, glib, prelude::*, Align, Box as Panel, Button, Entry, Label, Orientation::Horizontal,
    Orientation::Vertical, Picture, ScrolledWindow,
};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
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
    let css = gtk::CssProvider::new();
    css.load_from_data(include_str!("linux.css"));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let win = gtk::Window::builder()
        .title("热狗")
        .default_width(660)
        .default_height(730)
        .build();
    let root = Panel::new(Vertical, 6);
    let header = Panel::new(Horizontal, 4);
    header.add_css_class("header");
    let logo = Picture::new();
    logo.set_can_shrink(true);
    logo.set_size_request(34, 34);
    logo.set_valign(Align::Center);
    let name = label("热狗", "brand");
    name.set_wrap(false);
    name.set_hexpand(true);
    name.set_halign(Align::Start);
    name.set_max_width_chars(9);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let frame = Panel::new(Horizontal, 0);
    frame.set_size_request(34, 34);
    frame.append(&logo);
    header.append(&frame);
    header.append(&name);
    root.append(&header);
    let mode = Panel::new(Horizontal, 5);
    mode.set_halign(Align::Center);
    mode.add_css_class("switch");
    root.append(&mode);
    let scroll = ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let body = Panel::new(Vertical, 12);
    body.add_css_class("body");
    scroll.set_child(Some(&body));
    root.append(&scroll);
    let notice = label("", "notice");
    root.append(&notice);
    notice.set_visible(false);
    let dock = Panel::new(Horizontal, 6);
    dock.add_css_class("dock");
    let input = Entry::builder()
        .placeholder_text("说点什么吧…")
        .hexpand(true)
        .max_length(3000)
        .build();
    dock.append(&input);
    root.append(&dock);
    win.set_child(Some(&root));
    let (tx, rx) = mpsc::channel();
    let ui = Rc::new(Ui {
        dir,
        tx,
        win: win.clone(),
        notice,
        body,
        scroll,
        logo,
        name,
        input,
        dock,
        mode: Cell::new("chat"),
        state: RefCell::new(Value::Null),
        status: RefCell::new(Value::Null),
        frames: RefCell::new(HashMap::new()),
        picture: Picture::new(),
        phase: label("", "muted"),
        key: RefCell::new(String::new()),
        call: Button::new(),
        request: RefCell::new(String::new()),
        polling: Cell::new(false),
        pending: RefCell::new(String::new()),
        tries: Cell::new(0),
    });
    for (text, action) in [
        ("＋", "chat-new"),
        ("历史", "chats"),
        ("记忆", "memory"),
        ("设置", "fields"),
    ] {
        ui.button(&header, text, move |u| u.show(action));
    }
    ui.button(&mode, "  文字  ", |u| u.show("chat"));
    ui.button(&mode, "  语音  ", |u| u.show("voice"));
    ui.button(&ui.dock, "发送", |u| u.ask())
        .add_css_class("primary");
    let u = ui.clone();
    ui.input.connect_activate(move |_| u.ask());
    let u = ui.clone();
    ui.call.connect_clicked(move |_| {
        let live = u.status.borrow()["running"] == true && u.status.borrow()["waiting"] != true;
        u.send(
            if live { "hangup" } else { "start" },
            json!({"direct":true}),
        );
    });
    ui.call.add_css_class("primary");
    ui.call.set_halign(Align::Center);
    let lp = glib::MainLoop::new(None, false);
    let quit = lp.clone();
    win.connect_close_request(move |_| {
        quit.quit();
        glib::Propagation::Proceed
    });
    ui.send("state", Value::Null);
    ui.send("icon", Value::Null);
    let mut tick = 0;
    glib::timeout_add_local(Duration::from_millis(140), move || {
        for (route, result) in rx.try_iter() {
            if route == "status" {
                ui.polling.set(false)
            }
            if route == "chat" {
                ui.request.borrow_mut().clear();
                ui.input.set_editable(true);
                ui.send("state", Value::Null)
            }
            match result {
                Ok(data) => ui.receive(route, data),
                Err(e) => {
                    ui.notify(&e);
                    if route == "chat" {
                        ui.input.set_text(&ui.key.borrow())
                    }
                }
            }
        }
        tick = (tick + 1) % 30;
        if (ui.mode.get() == "voice" || tick % 6 == 0) && !ui.polling.replace(true) {
            ui.send("status", Value::Null)
        }
        if ui.tries.get() > 0 {
            ui.tries.set(ui.tries.get() - 1);
            if ui.tries.get() == 0 {
                ui.notice.set_visible(false)
            }
        }
        glib::ControlFlow::Continue
    });
    win.present();
    lp.run();
    Ok(())
}
fn label(text: &str, style: &str) -> Label {
    let l = Label::new(Some(text));
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.add_css_class(style);
    l
}
struct Ui {
    dir: PathBuf,
    tx: mpsc::Sender<(&'static str, Result<Value>)>,
    win: gtk::Window,
    body: Panel,
    scroll: ScrolledWindow,
    name: Label,
    notice: Label,
    logo: Picture,
    input: Entry,
    dock: Panel,
    mode: Cell<&'static str>,
    state: RefCell<Value>,
    status: RefCell<Value>,
    frames: RefCell<HashMap<String, gdk::Texture>>,
    picture: Picture,
    phase: Label,
    key: RefCell<String>,
    call: Button,
    request: RefCell<String>,
    polling: Cell<bool>,
    pending: RefCell<String>,
    tries: Cell<u32>,
}
impl Ui {
    fn notify(&self, text: &str) {
        self.notice.set_text(text);
        self.notice.set_visible(true);
        self.tries.set(46)
    }
    fn send(&self, route: &'static str, data: Value) {
        let (dir, tx) = (self.dir.clone(), self.tx.clone());
        thread::spawn(move || {
            let v = match route {
                "icon" => request(&dir, "avatar", json!({"mood":"icon"})),
                "avatar" => request(&dir, route, data.clone()).map(|mut v| {
                    v["key"] = data["key"].clone();
                    v
                }),
                _ => request(&dir, route, data),
            };
            let _ = tx.send((route, v));
        });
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
                action(&u)
            }
        });
        parent.append(&b);
        b
    }
    fn ask(&self) {
        if !self.request.borrow().is_empty() {
            self.send("cancel", json!({"id":*self.request.borrow()}));
            return;
        }
        let text = self.input.text().trim().to_string();
        if text.is_empty() {
            return;
        }
        let id = hotdog::token();
        self.request.replace(id.clone());
        self.key.replace(text.clone());
        self.input.set_text("");
        self.input.set_editable(false);
        self.bubble(&text, true);
        self.bubble("正在思考… 再点发送可停止", false);
        self.send("chat", json!({"text":text,"id":id}));
    }
    fn bubble(&self, text: &str, user: bool) {
        let b = label(text, if user { "me" } else { "reply" });
        b.set_selectable(true);
        b.set_max_width_chars(48);
        b.set_halign(if user { Align::End } else { Align::Start });
        self.body.append(&b);
        let adj = self.scroll.vadjustment();
        glib::idle_add_local_once(move || adj.set_value(adj.upper()));
    }
    fn clear(&self) {
        while let Some(w) = self.body.first_child() {
            self.body.remove(&w)
        }
        self.body.set_valign(Align::Start);
        self.scroll.vadjustment().set_value(0.);
    }
    fn pose(&self) {
        let s = self.status.borrow();
        let active = self.mode.get() == "voice" && s["running"] == true && s["waiting"] != true;
        let level = if active {
            s["level"].as_u64().unwrap_or(0)
        } else {
            0
        };
        let open = if level > 35 {
            2
        } else if level > 2 {
            1
        } else {
            0
        };
        let mood = if active {
            s["mood"].as_str().unwrap_or("neutral")
        } else {
            "neutral"
        };
        let key = format!("{mood}{open}");
        if let Some(t) = self.frames.borrow().get(&key) {
            self.picture.set_paintable(Some(t))
        } else {
            self.send("avatar", json!({"mood":mood,"open":open,"key":key}))
        }
        self.call.set_label(if active {
            "结束对话"
        } else {
            "开始对话"
        });
        self.phase.set_text(
            s["phase"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("点击开始对话"),
        );
    }
    fn show(self: &Rc<Self>, mode: &'static str) {
        if self.mode.get() == "voice" && mode != "voice" {
            self.send("stop", Value::Null);
        }
        if mode == "chat-new" {
            self.send(mode, Value::Null);
            return;
        }
        if self.mode.replace(mode) == mode && mode == "voice" {
            return;
        }
        self.clear();
        self.dock.set_visible(mode == "chat");
        let st = self.state.borrow();
        match mode {
            "chat" if st["messages"].as_array().is_some_and(|a| !a.is_empty()) => {
                for m in st["messages"].as_array().unwrap() {
                    self.bubble(m["text"].as_str().unwrap_or(""), m["role"] == "user")
                }
            }
            "chat" | "voice" => {
                let voice = mode == "voice";
                self.body.set_valign(Align::Center);
                self.picture
                    .set_height_request(if voice { 222 } else { 176 });
                self.body.append(&self.picture);
                self.pose();
                if voice {
                    self.body.append(&self.phase);
                    self.body.append(&self.call);
                    let cfg = &st["voice"];
                    let word = &cfg[if cfg["engine"] == "seeduplex" {
                        "seedWord"
                    } else {
                        "wakeWord"
                    }];
                    if self.status.borrow()["running"] != true
                        && word.as_str().is_some_and(|s| !s.trim().is_empty())
                    {
                        self.send("start", Value::Null)
                    }
                    self.button(&self.body, "关闭麦克风", |u| {
                        u.send("stop", Value::Null)
                    })
                    .set_halign(Align::Center);
                } else {
                    self.body
                        .append(&label(&format!("嗨，我是{}", self.name.text()), "title"));
                    self.body.append(&label("今天想聊点什么？", "muted"));
                    let row = Panel::new(Horizontal, 6);
                    row.set_halign(Align::Center);
                    for prompt in ["讲个笑话", "随便聊聊", "讲个故事"] {
                        self.button(&row, prompt, move |u| {
                            u.input.set_text(prompt);
                            u.input.grab_focus();
                        });
                    }
                    self.body.append(&row);
                }
            }
            "memory" => self.send("memory-sync", Value::Null),
            _ => self.send(mode, Value::Null),
        }
    }
    fn receive(self: &Rc<Self>, route: &str, v: Value) {
        match route {
            "ping" => {
                if let Some(power) = v["power"].as_object() {
                    self.notify(&format!(
                        "整机电流 {} mA · 功率 {} mW",
                        power["currentMa"], power["powerMw"]
                    ))
                }
            }
            "status" => {
                if v["dirty"] == true {
                    self.send("state", Value::Null)
                }
                if let Some(m) = v["notice"].as_str() {
                    self.notify(m)
                }
                if let Some(id) = v["pending"]["id"].as_str() {
                    if *self.pending.borrow() != id {
                        self.pending.replace(id.into());
                        let dlg = gtk::MessageDialog::builder()
                            .transient_for(&self.win)
                            .modal(true)
                            .text("允许这次操作？")
                            .secondary_text(v["pending"]["label"].as_str().unwrap_or(""))
                            .buttons(gtk::ButtonsType::YesNo)
                            .build();
                        let u = self.clone();
                        let code = id.to_string();
                        dlg.connect_response(move |d, r| {
                            d.close();
                            u.send(
                                "decision",
                                json!({"id":code,"allow":r==gtk::ResponseType::Yes}),
                            )
                        });
                        dlg.present();
                    }
                }
                let init = self.status.borrow().is_null();
                self.status.replace(v);
                if init && self.status.borrow()["running"] == true && self.mode.get() == "chat" {
                    self.show("voice")
                }
                if self.mode.get() == "voice" {
                    self.pose()
                }
            }
            "icon" | "avatar" => {
                let texture = STANDARD
                    .decode(v["png"].as_str().unwrap_or(""))
                    .ok()
                    .and_then(|b| gdk::Texture::from_bytes(&glib::Bytes::from_owned(b)).ok());
                if let Some(t) = texture {
                    if route == "icon" {
                        self.logo.set_paintable(Some(&t))
                    } else {
                        self.picture.set_paintable(Some(&t));
                        self.frames
                            .borrow_mut()
                            .insert(v["key"].as_str().unwrap_or("").into(), t);
                    }
                }
            }
            "state" | "save" | "chat-new" | "chat-open" | "remember" | "forget" | "memory-edit"
            | "memory-apply" => {
                self.name.set_text(v["name"].as_str().unwrap_or("热狗"));
                self.state.replace(v);
                if route == "save" {
                    self.notify("已保存设置")
                }
                if self.mode.get() == "memory" && route != "save" {
                    self.memory()
                } else if route != "state" || self.mode.get() == "chat" {
                    self.show("chat")
                }
            }
            "memory-sync" => {
                if v["conflict"] == true {
                    self.send("memory-preview", Value::Null)
                } else {
                    self.send("state", Value::Null)
                }
            }
            "memory-preview" => {
                self.body
                    .append(&label(&format!("文件内容已改变\n{}", v["edited"]), "muted"));
                self.button(&self.body, "用文件替换记忆", move |u| {
                    u.send("memory-apply", v.clone())
                });
            }
            "memory-open" => self.notify(if v["conflict"] == true {
                "记忆文件有改动，请重新点击记忆核对"
            } else {
                "保存后重新点击记忆同步"
            }),
            "fields" if self.mode.get() == "fields" => self.settings(v),
            "chats" if self.mode.get() == "chats" => {
                self.body.append(&label("历史聊天", "title"));
                for c in v.as_array().unwrap() {
                    let id = c["id"].clone();
                    self.button(
                        &self.body,
                        c["title"].as_str().unwrap_or("聊天"),
                        move |u| u.send("chat-open", json!({"id":id})),
                    );
                }
            }
            "import" | "reset" => {
                self.frames.borrow_mut().clear();
                self.send("icon", Value::Null);
                self.notify("形象已更新")
            }
            _ => (),
        }
    }
    fn memory(self: &Rc<Self>) {
        self.clear();
        self.body.append(&label("记忆", "title"));
        self.button(&self.body, "用系统编辑器打开", |u| {
            u.send("memory-open", Value::Null)
        });
        for note in self.state.borrow()["memories"].as_array().unwrap() {
            let old = note.clone();
            let row = Panel::new(Horizontal, 5);
            let input = Entry::new();
            input.set_hexpand(true);
            input.set_text(note.as_str().unwrap_or(""));
            row.append(&input);
            self.button(&row, "保存", move |u| {
                u.send(
                    "memory-edit",
                    json!({"old":old,"text":input.text().as_str()}),
                )
            });
            let old = note.clone();
            self.button(&row, "删除", move |u| {
                u.send("forget", json!({"text":old}))
            });
            self.body.append(&row);
        }
        let add = Entry::builder().placeholder_text("新的记忆").build();
        self.body.append(&add);
        self.button(&self.body, "添加记忆", move |u| {
            u.send("remember", json!({"text":add.text().as_str()}))
        });
    }
    fn settings(self: &Rc<Self>, fields: Value) {
        self.clear();
        self.body.append(&label("设置", "title"));
        self.send("ping", Value::Null);
        let path = Entry::builder().placeholder_text("形象包所在目录").build();
        self.body.append(&path);
        let row = Panel::new(Horizontal, 5);
        self.button(&row, "导入形象", move |u| {
            u.send("import", json!({"path":path.text().as_str()}))
        });
        self.button(&row, "恢复小狗", |u| u.send("reset", Value::Null));
        self.body.append(&row);
        let presets = Rc::new(RefCell::new(Vec::<(Entry, String, bool)>::new()));
        for (title, chat) in [
            ("填入 DeepSeek 对话预设", true),
            ("填入硅基流动语音预设", false),
        ] {
            let list = presets.clone();
            self.button(&self.body, title, move |_| {
                for (entry, value, is_chat) in list.borrow().iter() {
                    if chat == *is_chat {
                        entry.set_text(value)
                    }
                }
            });
        }
        let mut inputs: Vec<(String, Box<dyn Fn() -> String>)> = vec![];
        let mut remove = vec![];
        for f in fields.as_array().unwrap() {
            let k = f["id"].as_str().unwrap();
            let val = f["value"].as_str().unwrap();
            let title = f["label"].as_str().unwrap();
            let kind = f["kind"].as_str().unwrap();
            if kind != "bool" {
                let l = label(title, "muted");
                l.set_halign(Align::Start);
                self.body.append(&l)
            }
            let read: Box<dyn Fn() -> String> = match kind {
                "bool" => {
                    let b = gtk::CheckButton::with_label(title);
                    b.set_active(val == "true");
                    self.body.append(&b);
                    Box::new(move || b.is_active().to_string())
                }
                "select" => {
                    let b = gtk::ComboBoxText::new();
                    for opt in f["options"].as_array().unwrap() {
                        b.append(opt[0].as_str(), opt[1].as_str().unwrap())
                    }
                    b.set_active_id(Some(val));
                    self.body.append(&b);
                    Box::new(move || b.active_id().unwrap_or_default().to_string())
                }
                _ => {
                    let e = Entry::new();
                    e.set_text(val);
                    e.set_visibility(kind != "secret");
                    if let Some(value) = f["preset"].as_str() {
                        presets.borrow_mut().push((
                            e.clone(),
                            value.to_string(),
                            k.starts_with("services.chat."),
                        ))
                    }
                    self.body.append(&e);
                    if f["saved"] == true {
                        e.set_placeholder_text(Some("已保存，留空保留"));
                        let c = gtk::CheckButton::with_label("移除此密钥");
                        self.body.append(&c);
                        remove.push((k.split('.').nth(1).unwrap().to_string(), c));
                    }
                    Box::new(move || e.text().to_string())
                }
            };
            inputs.push((k.into(), read));
        }
        self.button(&self.body, "保存设置", move |u| {
            let mut data = json!({"removeKeys":{}});
            for (k, c) in &remove {
                data["removeKeys"][k] = json!(c.is_active())
            }
            for (k, get) in &inputs {
                data[k] = json!(get())
            }
            u.send("save", data)
        })
        .add_css_class("primary");
        self.body.append(&label(
            "关闭窗口后核心继续运行。切回文字可关闭麦克风。",
            "muted",
        ));
    }
}
