//! Run manually with a GTK display and --ignored. All requests go to an
//! isolated in-memory queue so the fixture never opens a microphone or network.
use super::*;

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
        w <= if name == "landscape" { 640 } else { 360 },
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
    ui.show(Page::Voice);
    ui.receive("status",Ok(json!({"running":true,"active":false,"waiting":true,"armed":true,"phase":"等待唤醒 · 你好热狗"})));
    assert_eq!(ui.headline.text(), "等待唤醒");
    frame(&ui, "voice");
    ui.show(Page::Settings);
    ui.receive("fields", rt.call("fields", &Value::Null));
    frame(&ui, "settings");
    let tabs = ui.toolbar.last_child().unwrap();
    let mut tab = tabs.first_child().unwrap();
    for title in ["audio", "model", "classic"] {
        tab = tab.next_sibling().unwrap();
        tab.downcast_ref::<gtk::ToggleButton>()
            .unwrap()
            .set_active(true);
        frame(&ui, title);
    }
    ui.show(Page::Memory);
    ui.receive(
        "remember",
        rt.call("remember", &json!({"text":"我喜欢咖啡，不加糖。"})),
    );
    frame(&ui, "memory");
    ui.show(Page::History);
    ui.history(
        &json!([{"id":"example","title":"和热狗聊聊这个周末的出游计划","at":1765000000000u64}]),
    );
    frame(&ui, "history");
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
        } else {
            assert!(command.is_none())
        }
    }
    ui.receive("stop", Ok(json!({"running":false})));
    ui.win.set_default_size(640, 360);
    ui.show(Page::Voice);
    ui.receive(
        "status",
        Ok(json!({"running":true,"active":true,"phase":"我在听"})),
    );
    assert_eq!(ui.headline.text(), "对话中");
    frame(&ui, "landscape");
    assert_eq!(ui.body.orientation(), Horizontal);
    ui.win.close();
    drop(rt);
    std::fs::remove_dir_all(dir).unwrap();
}
