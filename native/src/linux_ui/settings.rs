//! Settings keep a single draft across tabs. The core owns validation and presets.
use super::{
    pages::{caption, group},
    *,
};

type Reader = Box<dyn Fn() -> String>;
#[derive(Default)]
struct Draft {
    inputs: Vec<(String, Reader)>,
    clear: Vec<(String, gtk::CheckButton)>,
    chat: Vec<(Entry, String)>,
    speech: Vec<(Entry, String)>,
}
impl Draft {
    fn collect(&self) -> (Value, bool) {
        let mut data = json!({"removeKeys":{}});
        let mut key_changed = false;
        for (id, b) in &self.clear {
            data["removeKeys"][id] = json!(b.is_active());
            key_changed |= b.is_active();
        }
        for (id, get) in &self.inputs {
            let value = get();
            key_changed |= id.ends_with(".key") && !value.trim().is_empty();
            data[id] = json!(value);
        }
        (data, key_changed)
    }
    fn append(&mut self, card: &Panel, f: &Value) {
        let Some(id) = f["id"].as_str() else { return };
        let val = f["value"].as_str().unwrap_or("");
        let title = f["label"].as_str().unwrap_or(id);
        let kind = f["kind"].as_str().unwrap_or("");
        let row = Panel::new(Vertical, 5);
        if kind != "bool" {
            row.append(&caption(title.split(" · ").last().unwrap_or(title)));
        }
        let read: Reader = match kind {
            "bool" => {
                let b = gtk::CheckButton::with_label(title);
                b.set_active(val == "true");
                row.append(&b);
                Box::new(move || b.is_active().to_string())
            }
            "select" => {
                let b = gtk::ComboBoxText::new();
                for opt in f["options"].as_array().into_iter().flatten() {
                    if let Some(title) = opt[1].as_str() {
                        b.append(opt[0].as_str(), title)
                    }
                }
                b.set_active_id(Some(val));
                row.append(&b);
                let initial = val.to_string();
                Box::new(move || {
                    b.active_id()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| initial.clone())
                })
            }
            _ if id == "persona" => {
                let text = gtk::TextView::builder()
                    .wrap_mode(gtk::WrapMode::WordChar)
                    .build();
                let buffer = text.buffer();
                buffer.set_text(val);
                let view = ScrolledWindow::builder()
                    .child(&text)
                    .min_content_height(112)
                    .build();
                view.add_css_class("editor");
                row.append(&view);
                Box::new(move || {
                    buffer
                        .text(&buffer.start_iter(), &buffer.end_iter(), false)
                        .to_string()
                })
            }
            _ => {
                let e = Entry::builder()
                    .width_chars(5)
                    .visibility(kind != "secret")
                    .text(val)
                    .build();
                row.append(&e);
                if let Some(preset) = f["preset"].as_str() {
                    let presets = if id.starts_with("services.chat.") {
                        &mut self.chat
                    } else {
                        &mut self.speech
                    };
                    presets.push((e.clone(), preset.to_string()));
                }
                if kind == "secret" && f["saved"] == true {
                    e.set_placeholder_text(Some("已保存，留空保留"));
                    let remove = gtk::CheckButton::with_label("移除此密钥");
                    let input = e.clone();
                    remove.connect_toggled(move |b| input.set_sensitive(!b.is_active()));
                    row.append(&remove);
                    if let Some(service) = id.split('.').nth(1) {
                        self.clear.push((service.to_string(), remove));
                    }
                }
                Box::new(move || e.text().to_string())
            }
        };
        card.append(&row);
        self.inputs.push((id.to_string(), read));
    }
}
impl Ui {
    fn import_card(self: &Rc<Self>) -> Panel {
        let skin = group("应用内形象");
        let path = Entry::builder()
            .width_chars(4)
            .placeholder_text("形象包所在目录")
            .build();
        skin.append(&path);
        let row = Panel::new(Horizontal, 6);
        self.button(&row, "选择目录", |u| {
            let chooser = gtk::FileChooserNative::new(
                Some("选择形象包目录"),
                Some(&u.win),
                gtk::FileChooserAction::SelectFolder,
                Some("导入"),
                Some("取消"),
            );
            let weak = Rc::downgrade(u);
            glib::spawn_future_local(async move {
                if chooser.run_future().await == gtk::ResponseType::Accept {
                    if let (Some(ui), Some(folder)) =
                        (weak.upgrade(), chooser.file().and_then(|f| f.path()))
                    {
                        if let Some(p) = folder.to_str() {
                            ui.send("import", json!({"path":p}))
                        } else {
                            ui.notify("请使用 UTF-8 路径")
                        }
                    }
                }
                chooser.destroy();
            });
        })
        .add_css_class("soft");
        self.button(&row, "导入", move |u| {
            if path.text().trim().is_empty() {
                u.notify("请填写目录或点「选择目录」");
                return;
            }
            u.send("import", json!({"path":path.text().trim()}))
        });
        self.button(&row, "恢复小狗", |u| {
            u.confirm(
                "恢复默认小狗？",
                "将移除当前导入的形象，原始形象包不受影响。",
                "恢复",
                "reset",
                Value::Null,
            )
        });
        skin.append(&row);
        skin.append(&caption("导入或恢复后立即生效。"));
        skin
    }
    fn preset(self: &Rc<Self>, page: &Panel, title: &str, presets: Vec<(Entry, String)>) {
        if !presets.is_empty() {
            self.button(page, title, move |_| {
                for (e, v) in &presets {
                    e.set_text(v)
                }
            })
            .add_css_class("soft");
        }
    }
    pub(super) fn settings(self: &Rc<Self>, fields: Value) {
        self.clear();
        self.send("ping", Value::Null);
        let Some(nav) = self.toolbar.first_child().and_downcast::<Panel>() else {
            return;
        };
        if let Some(previous) = nav.next_sibling() {
            self.toolbar.remove(&previous)
        }
        while let Some(old) = nav.last_child().and_downcast::<Button>() {
            nav.remove(&old)
        }
        let identity = group("角色资料");
        let voice = group("对话偏好");
        let doubao = group("豆包实时语音");
        let chat = group("文字模型");
        let classic = group("经典语音");
        let asr = group("语音识别   ·   ASR");
        let tts = group("语音合成   ·   TTS");
        let mut draft = Draft::default();
        for f in fields.as_array().into_iter().flatten() {
            let k = f["id"].as_str().unwrap_or("");
            let card = match k {
                "name" | "persona" | "expressive" => &identity,
                "services.seeduplex.key"
                | "voice.seedVoice"
                | "voice.seedWord"
                | "voice.startVoice" => &doubao,
                "voice.wakeWord" | "voice.pauseMs" | "voice.sensitivity" => &classic,
                _ if k.starts_with("services.chat.") => &chat,
                _ if k.starts_with("services.asr.") => &asr,
                _ if k.starts_with("services.tts.") => &tts,
                _ => &voice,
            };
            draft.append(card, f)
        }
        let role = Panel::new(Vertical, 12);
        role.append(&identity);
        role.append(&self.import_card());
        role.append(&caption("关窗后核心继续运行。切回文字可关闭麦克风。"));
        let audio = Panel::new(Vertical, 12);
        audio.append(&voice);
        audio.append(&doubao);
        let model = Panel::new(Vertical, 12);
        self.preset(
            &model,
            "填入 DeepSeek 预设",
            std::mem::take(&mut draft.chat),
        );
        model.append(&chat);
        model.append(&caption("文字聊天和经典语音共用这个模型。"));
        let speech = Panel::new(Vertical, 12);
        self.preset(
            &speech,
            "填入硅基流动语音预设",
            std::mem::take(&mut draft.speech),
        );
        speech.append(&classic);
        speech.append(&asr);
        speech.append(&tts);
        let stack = gtk::Stack::builder()
            .vhomogeneous(false)
            .hhomogeneous(false)
            .build();
        let tabs = panel(Horizontal, 2, "switch");
        tabs.set_halign(Align::Center);
        let mut first = None;
        for (title, page) in [
            ("角色", role),
            ("语音", audio),
            ("模型", model),
            ("经典", speech),
        ] {
            stack.add_named(&page, Some(title));
            let tab = gtk::ToggleButton::with_label(title);
            if first.is_none() {
                tab.set_active(true);
                first = Some(tab.clone())
            } else {
                tab.set_group(first.as_ref())
            }
            let content = stack.clone();
            let adj = self.scroll.vadjustment();
            tab.connect_toggled(move |tab| {
                if tab.is_active() {
                    content.set_visible_child_name(title);
                    adj.set_value(0.);
                }
            });
            tabs.append(&tab)
        }
        self.toolbar.append(&tabs);
        self.body.append(&stack);
        self.button(&nav, "保存设置", move |u| {
            let (mut data, changed) = draft.collect();
            if changed && u.state.borrow()["keyError"] == true {
                data["replaceUnreadableKeys"] = json!(true);
                u.confirm(
                    "替换无法解密的密钥？",
                    "这会替换本机整份密钥记录。未重新填写的旧密钥将丢失。确认继续？",
                    "确认替换",
                    "save",
                    data,
                );
            } else {
                u.send("save", data)
            }
        })
        .add_css_class("primary");
    }
}
