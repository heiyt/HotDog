//! Run manually with a GTK display and --ignored. All requests go to an
//! isolated in-memory queue so the fixture never opens a microphone or network.
use super::*;

fn button(root: &gtk::Widget, title: &str) -> Option<Button> {
    if let Some(b) = root.downcast_ref::<Button>() {
        if b.label().as_deref() == Some(title) {
            return Some(b.clone());
        }
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(b) = button(&c, title) {
            return Some(b);
        }
        child = c.next_sibling();
    }
    None
}
fn answer(response: gtk::ResponseType) {
    gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::MessageDialog>().ok())
        .find(|d| d.is_visible())
        .unwrap()
        .response(response);
}
fn check_key_removal(ui: &Rc<Ui>, rx: &mpsc::Receiver<Job>) {
    let remove = button(ui.body.upcast_ref(), "移除此密钥").unwrap();
    let entry = remove.prev_sibling().and_downcast::<Entry>().unwrap();
    let save = button(ui.toolbar.upcast_ref(), "保存设置").unwrap();
    entry.set_text("temporary-draft");
    for pending in [true, false] {
        remove.emit_clicked();
        assert_eq!(entry.is_sensitive(), !pending);
        assert_eq!(entry.text(), "temporary-draft");
        assert!(rx.try_iter().all(|(route, _)| route != "save"));
        save.emit_clicked();
        if pending {
            answer(gtk::ResponseType::Cancel);
            assert!(rx.try_recv().is_err());
            save.emit_clicked();
            answer(gtk::ResponseType::Accept);
        }
        save.emit_clicked();
        assert!(ui.defer_close());
        let (route, data) = rx.try_recv().unwrap();
        assert_eq!(route, "save");
        assert_eq!(data["removeKeys"]["chat"], pending);
        assert_eq!(
            data["services.chat.key"],
            if pending { "" } else { "temporary-draft" }
        );
        assert!(rx.try_recv().is_err());
        ui.receive("save", Err("仅测试错误恢复".into()));
        assert!(!ui.closing.get());
        assert!(ui.body.is_sensitive());
        assert_eq!(entry.text(), "temporary-draft");
        ui.notice.set_visible(false);
    }
    ui.navigate(Some(Page::Chat));
    answer(gtk::ResponseType::Cancel);
    assert!(ui.defer_close());
    answer(gtk::ResponseType::Cancel);
    assert!(ui.mode.get() == Page::Settings);
    assert_eq!(entry.text(), "temporary-draft");
    entry.set_text("");
    button(ui.body.upcast_ref(), "填入 DeepSeek 预设")
        .unwrap()
        .emit_clicked();
    save.emit_clicked();
    answer(gtk::ResponseType::Cancel);
    assert!(rx.try_recv().is_err());
}
fn check_cancel(ui: &Rc<Ui>, rx: &mpsc::Receiver<Job>) {
    ui.input.set_text("先问一个问题");
    ui.ask();
    let (route, request) = rx.try_recv().unwrap();
    assert_eq!(route, "chat");
    ui.ask();
    assert_eq!(rx.try_recv().unwrap().0, "cancel");
    let id = request["id"].as_str().unwrap();
    ui.turn("cancel", id, Ok(json!({})));
    assert!(ui.input.is_editable());
    assert_eq!(rx.try_recv().unwrap().0, "state");
    ui.input.set_text("换一个问题");
    ui.ask();
    let (_, next) = rx.try_recv().unwrap();
    ui.turn("chat", id, Err("旧请求".into()));
    assert!(!ui.input.is_editable());
    ui.turn("chat", next["id"].as_str().unwrap(), Err("测试失败".into()));
    assert_eq!(ui.input.text(), "换一个问题");
    assert!(ui.input.is_editable());
    ui.input.set_text("");
    assert_eq!(rx.try_recv().unwrap().0, "state");
}
fn check_clear(ui: &Rc<Ui>, rx: &mpsc::Receiver<Job>) {
    ui.receive(
        "state",
        Ok(json!({"messages":[{"role":"user","text":"早上好"}],"chatTitle":"周末","chatEpoch":7})),
    );
    ui.history(&json!([]));
    let clear = button(ui.body.upcast_ref(), "清空当前聊天").unwrap();
    rx.try_iter().for_each(drop);
    clear.emit_clicked();
    answer(gtk::ResponseType::Cancel);
    assert!(rx.try_recv().is_err());
    clear.emit_clicked();
    ui.receive("state", Ok(json!({"chatEpoch":8})));
    answer(gtk::ResponseType::Accept);
    assert_eq!(rx.try_recv().unwrap(), ("clear", json!({"chatEpoch":7})));
    ui.new_chat();
    assert!(rx.try_recv().is_err());
    ui.receive("clear", Err("聊天已切换".into()));
    assert_eq!(rx.try_recv().unwrap().0, "state");
    assert_eq!(rx.try_recv().unwrap().0, "chats");
}
fn check_voice_failure(ui: &Rc<Ui>, rx: &mpsc::Receiver<Job>) {
    rx.try_iter().for_each(drop);
    ui.receive(
        "status",
        Ok(json!({"running":false,"phase":"找不到麦克风"})),
    );
    assert_eq!(ui.headline.text(), "语音暂不可用");
    assert!(ui.call.is_sensitive());
    assert!(!ui.mic.is_sensitive());
    ui.call.emit_clicked();
    assert_eq!(rx.try_recv().unwrap(), ("start", json!({"direct":true})));
    ui.receive(
        "start",
        Ok(json!({"running":true,"waiting":true,"starting":true})),
    );
    assert_eq!(ui.headline.text(), "正在连接");
    ui.receive("status", Err("未连接热狗核心".into()));
    assert!(!ui.call.is_sensitive());
    ui.receive(
        "status",
        Ok(json!({"running":true,"active":true,"phase":"我在听"})),
    );
    ui.call.emit_clicked();
    assert_eq!(rx.try_recv().unwrap().0, "hangup");
    ui.receive("hangup", Ok(json!({"running":true,"active":true})));
    assert_eq!(ui.headline.text(), "正在结束对话");
    assert!(!ui.call.is_sensitive());
    ui.receive(
        "status",
        Ok(json!({"running":true,"armed":true,"waiting":true})),
    );
    assert_eq!(ui.headline.text(), "等待唤醒");
    assert!(ui.call.is_sensitive());
}
fn check_rename(ui: &Rc<Ui>, rx: &mpsc::Receiver<Job>) {
    let rename = button(ui.body.upcast_ref(), "重命名").unwrap();
    for response in [gtk::ResponseType::Cancel, gtk::ResponseType::Accept] {
        rename.emit_clicked();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Dialog>().ok())
            .find(|d| d.is_visible() && d.title().as_deref() == Some("重命名聊天"))
            .unwrap();
        let entry = dialog
            .content_area()
            .last_child()
            .and_downcast::<Entry>()
            .unwrap();
        let save = dialog
            .widget_for_response(gtk::ResponseType::Accept)
            .unwrap();
        for invalid in ["   ", "一\n二", &"重".repeat(49)] {
            entry.set_text(invalid);
            assert!(!save.is_sensitive());
        }
        let title = "好".repeat(48);
        entry.set_text(&format!("  {title}  "));
        assert!(save.is_sensitive());
        assert!(rx.try_iter().all(|(r, _)| r != "chat-rename"));
        dialog.response(response);
        if response == gtk::ResponseType::Accept {
            assert_eq!(
                rx.try_recv().unwrap(),
                ("chat-rename", json!({"id":"example","title":title}))
            );
            ui.receive("chat-rename", Ok(json!({"name":"热狗"})));
            assert_eq!(rx.try_recv().unwrap().0, "chats");
        } else {
            assert!(rx.try_recv().is_err());
        }
    }
}
fn frame(ui: &Ui, name: &str) {
    for _ in 0..3 {
        ui.fit();
        let loop_ = glib::MainLoop::new(None, false);
        let quit = loop_.clone();
        glib::timeout_add_local_once(Duration::from_millis(120), move || quit.quit());
        loop_.run();
    }
    let widget = ui.win.child().unwrap();
    let w = widget.width();
    let h = widget.height();
    let snapshot = gtk::Snapshot::new();
    let paintable = gtk::WidgetPaintable::new(Some(&widget));
    paintable.snapshot(&snapshot, w as f64, h as f64);
    let node = snapshot.to_node().expect("empty GTK frame");
    let image = ui.win.renderer().unwrap().render_texture(&node, None);
    if let Some(dir) = env::var_os("HOTDOG_GTK_PREVIEWS") {
        image
            .save_to_png(Path::new(&dir).join(format!("{name}.png")))
            .unwrap();
    }
    assert!(ui.body.width() <= w, "{name} overflows horizontally");
    assert!(
        w <= if name == "landscape" {
            640
        } else if name.starts_with("small") {
            320
        } else {
            360
        },
        "{name} minimum width is {w}"
    );
}
#[test]
#[ignore = "requires a GTK 4 display (run with --ignored)"]
fn small_screen_navigation_and_standby() {
    gtk::init().unwrap();
    let dir = env::temp_dir().join(hotdog::token());
    let app = hotdog::App::new(&dir).unwrap();
    let rt = hotdog_runtime::Runtime::new(std::sync::Arc::new(app));
    let (tx, rx) = mpsc::channel();
    let ui = window(tx);
    ui.win.set_decorated(false);
    ui.win.set_default_size(360, 640);
    let art = rt.call("portrait", &Value::Null).unwrap();
    ui.hero
        .load(avatar::Frames::decode(&art, || unreachable!()).unwrap())
        .unwrap();
    ui.show(Page::Chat);
    ui.receive("state", rt.call("state", &Value::Null));
    ui.win.present();
    frame(&ui, "home");
    let messages = (0..25)
        .map(|i| json!({"role":if i%2==0{"user"}else{"assistant"},"text":format!("第 {i} 条消息")}))
        .collect::<Vec<_>>();
    ui.receive("state", Ok(json!({"messages":messages})));
    frame(&ui, "messages");
    let adj = ui.scroll.vadjustment();
    assert!(adj.upper() > adj.page_size() && adj.value() + adj.page_size() >= adj.upper() - 1.);
    ui.receive("state", rt.call("state", &Value::Null));
    check_cancel(&ui, &rx);
    ui.show(Page::Voice);
    ui.receive("status",Ok(json!({"running":true,"active":false,"waiting":true,"armed":true,"phase":"等待唤醒 · 你好热狗"})));
    assert_eq!(ui.headline.text(), "等待唤醒");
    frame(&ui, "voice");
    check_voice_failure(&ui, &rx);
    ui.show(Page::Settings);
    assert_eq!(rx.try_recv().unwrap().0, "stop");
    assert!(ui.defer_close());
    ui.receive("stop", Err("测试操作中断".into()));
    assert!(!ui.closing.get());
    ui.notice.set_visible(false);
    let mut fields = rt.call("fields", &Value::Null).unwrap();
    let field = fields
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|f| f["id"] == "services.chat.key")
        .unwrap();
    field["saved"] = json!(true);
    ui.receive("fields", Ok(fields));
    frame(&ui, "settings");
    let tabs = ui.toolbar.last_child().unwrap();
    let mut tab = tabs.first_child().unwrap();
    for title in ["audio", "model", "classic"] {
        tab = tab.next_sibling().unwrap();
        tab.downcast_ref::<gtk::ToggleButton>()
            .unwrap()
            .set_active(true);
        frame(&ui, title);
        if title == "model" {
            check_key_removal(&ui, &rx)
        }
    }
    ui.navigate(Some(Page::Memory));
    answer(gtk::ResponseType::Accept);
    assert!(ui.mode.get() == Page::Memory);
    ui.receive(
        "remember",
        rt.call("remember", &json!({"text":"我喜欢咖啡，不加糖。"})),
    );
    frame(&ui, "memory");
    ui.win.set_default_size(320, 480);
    frame(&ui, "small-memory");
    ui.preview(json!({"current":["应用记忆"],"edited":["文件记忆"]}));
    ui.receive("state", rt.call("state", &Value::Null));
    assert!(button(ui.body.upcast_ref(), "用文件替换应用记忆").is_some());
    button(ui.body.upcast_ref(), "返回应用记忆")
        .unwrap()
        .emit_clicked();
    assert!(button(ui.body.upcast_ref(), "添加").is_some());
    ui.receive("memory-preview", Err("第 2 行与前面的记忆重复".into()));
    button(ui.body.upcast_ref(), "重新编辑文件")
        .unwrap()
        .emit_clicked();
    let (_, resume) = rx.try_iter().find(|(r, _)| *r == "memory-open").unwrap();
    assert_eq!(resume["choice"], "resume");
    ui.show(Page::History);
    ui.history(
        &json!([{"id":"example","title":"和热狗聊聊这个周末的出游计划","at":1765000000000u64}]),
    );
    frame(&ui, "small-history");
    ui.win.set_default_size(360, 640);
    frame(&ui, "history");
    check_rename(&ui, &rx);
    let delete = ui
        .body
        .last_child()
        .unwrap()
        .last_child()
        .unwrap()
        .downcast::<Button>()
        .unwrap();
    for response in [gtk::ResponseType::Cancel, gtk::ResponseType::Accept] {
        delete.emit_clicked();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::MessageDialog>().ok())
            .find(|d| d.is_visible())
            .unwrap();
        assert!(rx.try_iter().all(|(r, _)| r != "chat-delete"));
        dialog.response(response);
        let command = rx.try_iter().find(|(r, _)| *r == "chat-delete");
        if response == gtk::ResponseType::Accept {
            assert_eq!(command.unwrap().1["id"], "example");
            ui.receive("chat-delete", rt.call("state", &Value::Null));
        } else {
            assert!(command.is_none())
        }
    }
    check_clear(&ui, &rx);
    ui.navigate(Some(Page::Chat));
    ui.receive("state", rt.call("state", &Value::Null));
    ui.win.set_default_size(320, 480);
    frame(&ui, "small-chat");
    ui.show(Page::Settings);
    ui.receive("fields", rt.call("fields", &Value::Null));
    frame(&ui, "small-settings");
    button(ui.toolbar.upcast_ref(), "保存设置")
        .unwrap()
        .emit_clicked();
    let (_, draft) = rx.try_iter().find(|(r, _)| *r == "save").unwrap();
    ui.receive("save", rt.call("save", &draft));
    assert!(ui.mode.get() == Page::Chat);
    ui.show(Page::Voice);
    ui.receive(
        "status",
        Ok(json!({"running":true,"armed":true,"waiting":true,"phase":"等待唤醒 · 你好热狗"})),
    );
    frame(&ui, "small-voice");
    ui.win.set_default_size(640, 360);
    ui.receive(
        "status",
        Ok(json!({"running":true,"active":true,"phase":"我在听"})),
    );
    assert_eq!(ui.headline.text(), "对话中");
    frame(&ui, "landscape");
    assert_eq!(ui.body.orientation(), Horizontal);
    rx.try_iter().for_each(drop);
    ui.show(Page::Chat);
    assert_eq!(rx.try_recv().unwrap().0, "stop");
    assert_eq!(rx.try_recv().unwrap().0, "state");
    assert!(ui.defer_close());
    ui.receive("stop", Ok(json!({"running":false})));
    assert!(!ui.defer_close());
    ui.win.close();
    drop(rt);
    std::fs::remove_dir_all(dir).unwrap();
}
