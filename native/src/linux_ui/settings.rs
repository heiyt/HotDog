//! Settings keep a single draft across tabs. The core owns validation and presets.
use super::{
    pages::{caption, group},
    *,
};

type Reader = Box<dyn Fn() -> String>;
#[derive(Default)]
struct Draft {
    inputs: Vec<(String, Reader)>,
    clear: Vec<(String, gtk::ToggleButton)>,
    chat: Vec<(Entry, String)>,
    asr: Vec<(Entry, String)>,
    tts: Vec<(Entry, String)>,
    asr_provider: Option<gtk::ComboBoxText>,
    engine: Option<gtk::ComboBoxText>,
    profile: Rc<RefCell<Option<String>>>,
}
impl Draft {
    // Compare all draft fields when checking for edits, even on a hidden panel.
    fn collect(&self) -> Value {
        let mut data = json!({"removeKeys":{}});
        for (id, b) in &self.clear {
            data["removeKeys"][id] = json!(b.is_active());
        }
        for (id, get) in &self.inputs {
            data[id] = json!(get());
        }
        if let Some(profile) = self.profile.borrow().as_ref() {
            data["speakerProfile"] = json!(profile);
        }
        data
    }
    fn submission(&self) -> (Value, bool) {
        let mut data = self.collect();
        let inactive = if data["voice.asrProvider"] == "doubao" {
            "asr"
        } else {
            "doubaoAsr"
        };
        let removals = data["removeKeys"].as_object_mut().unwrap();
        removals.remove(inactive);
        let removing = removals.values().any(|v| v == true);
        let prefix = format!("services.{inactive}.");
        let fields = data.as_object_mut().unwrap();
        fields.retain(|k, _| !k.starts_with(&prefix));
        let key_changed = removing
            || fields.iter().any(|(k, v)| {
                k.ends_with(".key") && v.as_str().is_some_and(|s| !s.trim().is_empty())
            });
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
                if id == "voice.asrProvider" {
                    self.asr_provider = Some(b.clone());
                } else if id == "voice.engine" {
                    self.engine = Some(b.clone());
                }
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
                    } else if id.starts_with("services.asr.") {
                        &mut self.asr
                    } else {
                        &mut self.tts
                    };
                    presets.push((e.clone(), preset.to_string()));
                }
                if kind == "secret" && f["saved"] == true {
                    e.set_placeholder_text(Some("已保存，留空保留"));
                    let remove = gtk::ToggleButton::with_label("移除密钥");
                    remove.add_css_class("danger");
                    remove.set_halign(Align::Start);
                    let hint = caption("保存设置后才会移除此密钥。");
                    hint.set_visible(false);
                    row.append(&remove);
                    row.append(&hint);
                    let input = e.clone();
                    remove.connect_toggled(move |b| {
                        let pending = b.is_active();
                        input.set_sensitive(!pending);
                        b.set_label(if pending {
                            "撤销移除"
                        } else {
                            "移除密钥"
                        });
                        hint.set_visible(pending);
                    });
                    if let Some(service) = id.split('.').nth(1) {
                        self.clear.push((service.to_string(), remove));
                    }
                }
                // Keep the draft locally so undo restores it, but never submit
                // a replacement secret together with a removal request.
                Box::new(move || {
                    if e.is_sensitive() {
                        e.text().to_string()
                    } else {
                        String::new()
                    }
                })
            }
        };
        card.append(&row);
        self.inputs.push((id.to_string(), read));
    }
}
impl Ui {
    // Leaving settings should not silently discard edits or removal requests.
    pub(super) fn navigate(self: &Rc<Self>, page: Option<Page>) {
        let go = move |ui: &Rc<Ui>| match page {
            Some(p) => ui.show(p),
            None => ui.new_chat(),
        };
        if !self.settings_changed() {
            go(self);
            return;
        }
        self.confirm_discard(go)
    }
    pub(super) fn settings_changed(&self) -> bool {
        self.unsaved
            .borrow()
            .as_ref()
            .is_some_and(|changed| changed())
    }
    pub(super) fn confirm_discard(self: &Rc<Self>, go: impl Fn(&Rc<Ui>) + 'static) {
        let dialog = gtk::MessageDialog::builder()
            .transient_for(&self.win)
            .modal(true)
            .text("放弃尚未保存的设置？")
            .secondary_text("本次修改和密钥移除操作都不会生效。")
            .build();
        dialog.add_button("继续编辑", gtk::ResponseType::Cancel);
        dialog
            .add_button("放弃修改", gtk::ResponseType::Accept)
            .add_css_class("danger");
        dialog.set_default_response(gtk::ResponseType::Cancel);
        let weak = Rc::downgrade(self);
        dialog.connect_response(move |d, r| {
            if r == gtk::ResponseType::Accept {
                if let Some(u) = weak.upgrade() {
                    go(&u)
                }
            }
            d.close();
        });
        dialog.present()
    }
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
        self.button(&row, "导入形象", move |u| {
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
            let btn = self.button(page, title, move |_| {
                for (e, v) in &presets {
                    e.set_text(v)
                }
            });
            btn.add_css_class("soft");
            page.reorder_child_after(&btn, page.first_child().as_ref());
        }
    }
    fn recognition_options(
        self: &Rc<Self>,
        draft: &mut Draft,
        asr: &Panel,
        file: Panel,
        stream: Panel,
    ) {
        file.prepend(&caption("停顿后上传录音片段，支持 OpenAI 兼容接口。"));
        self.preset(
            &file,
            "填入硅基流动识别预设",
            std::mem::take(&mut draft.asr),
        );
        stream.prepend(&caption(
            "豆包只负责实时转写。请填写流式语音识别 2.0（小时版）的 API Key。",
        ));
        asr.append(&file);
        stream.set_visible(false);
        asr.append(&stream);
        if let Some(provider) = &draft.asr_provider {
            asr.append(&caption(
                "只保存当前识别方式的修改，另一组配置和密钥保持不变。",
            ));
            let refresh = move |b: &gtk::ComboBoxText| {
                let streaming = b.active_id().as_deref() == Some("doubao");
                file.set_visible(!streaming);
                stream.set_visible(streaming);
            };
            refresh(provider);
            provider.connect_changed(refresh);
        }
    }
    fn speaker_card(self: &Rc<Self>, page: &Panel, draft: &mut Draft, f: &Value) {
        let card = group("声纹筛选");
        page.append(&card);
        let enrolled = f["enrolled"] == true;
        let toggle = gtk::CheckButton::with_label("启用声纹筛选");
        toggle.set_active(enrolled && f["value"] == "true");
        toggle.set_sensitive(enrolled);
        card.append(&toggle);
        let status = caption(if enrolled {
            "已录入，可随时暂停筛选。"
        } else {
            "还没有声纹，先录入一段自己的声音。"
        });
        card.append(&status);
        card.append(&caption(
            "请在安静处连续说话 4 秒。仅在本机加密保存声纹特征，不保存录音。",
        ));
        let clear = {
            let (profile, toggle, status) = (draft.profile.clone(), toggle.clone(), status.clone());
            let clear = Button::with_label("删除声纹");
            clear.connect_clicked(move |b| {
                profile.replace(Some(String::new()));
                toggle.set_active(false);
                toggle.set_sensitive(false);
                status.set_text("待删除，取消设置可保留原声纹。");
                b.set_visible(false);
            });
            clear.add_css_class("danger");
            clear.set_visible(enrolled);
            clear
        };
        draft.inputs.push((
            "voice.speakerFilter".into(),
            Box::new({
                let toggle = toggle.clone();
                move || toggle.is_active().to_string()
            }),
        ));
        let profile = draft.profile.clone();
        let show_clear = clear.clone();
        self.button(&card, "录入声纹 · 4 秒", move |u| {
            let (profile, toggle, status, clear) = (
                profile.clone(),
                toggle.clone(),
                status.clone(),
                show_clear.clone(),
            );
            let before = status.text();
            status.set_text("正在录入，请连续说话…");
            u.enrollment.replace(Some(Box::new(move |result| {
                if let Some(blob) = result {
                    profile.replace(Some(blob));
                    toggle.set_sensitive(true);
                    toggle.set_active(true);
                    clear.set_visible(true);
                    status.set_text("已录入，保存设置后生效。");
                } else {
                    status.set_text(&before);
                }
            })));
            u.send("speaker-enroll", Value::Null);
        })
        .add_css_class("soft");
        card.append(&clear);
        card.append(&caption(
            "经典和豆包模式均可用。筛选会增加少许延迟，也可能漏听短句。",
        ));
        if f["external"] == true {
            card.append(&caption(
                "已指定 HOTDOG_SPEAKER_WAV，关闭应用内筛选后仍会使用外部样本。",
            ));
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
        let identity = group("角色信息");
        let voice = group("对话方式");
        let doubao = group("豆包实时语音");
        let chat = group("文字模型");
        let classic = group("唤醒与收音");
        let speaker = Panel::new(Vertical, 12);
        let asr = group("语音识别");
        let file_asr = Panel::new(Vertical, 10);
        let stream_asr = Panel::new(Vertical, 10);
        let tts = group("语音合成");
        let mut draft = Draft::default();
        for f in fields.as_array().into_iter().flatten() {
            let k = f["id"].as_str().unwrap_or("");
            let card = match k {
                "voice.speakerFilter" => {
                    self.speaker_card(&speaker, &mut draft, f);
                    continue;
                }
                "name" | "persona" | "expressive" => &identity,
                "services.seeduplex.key"
                | "voice.seedVoice"
                | "voice.seedWord"
                | "voice.startVoice" => &doubao,
                "voice.wakeWord" | "voice.pauseMs" | "voice.sensitivity" | "voice.interrupt" => {
                    &classic
                }
                "voice.asrProvider" => &asr,
                "services.doubaoAsr.key" => &stream_asr,
                _ if k.starts_with("services.chat.") => &chat,
                _ if k.starts_with("services.asr.") => &file_asr,
                _ if k.starts_with("services.tts.") => &tts,
                _ => &voice,
            };
            draft.append(card, f)
        }
        let role = Panel::new(Vertical, 12);
        role.append(&self.import_card());
        role.append(&identity);
        role.append(&caption("关窗后核心继续运行。切回文字可关闭麦克风。"));
        let audio = Panel::new(Vertical, 12);
        audio.append(&voice);
        doubao.insert_child_after(
            &caption("豆包负责识别、对话和合成。切回经典模式可单独配置识别和合成。"),
            doubao.first_child().as_ref(),
        );
        audio.append(&doubao);
        let speech = Panel::new(Vertical, 12);
        self.recognition_options(&mut draft, &asr, file_asr, stream_asr);
        self.preset(&tts, "填入硅基流动合成预设", std::mem::take(&mut draft.tts));
        speech.append(&asr);
        speech.append(&tts);
        speech.append(&classic);
        audio.append(&speech);
        if let Some(engine) = &draft.engine {
            let refresh = move |b: &gtk::ComboBoxText| {
                let duplex = b.active_id().as_deref() == Some("seeduplex");
                doubao.set_visible(duplex);
                speech.set_visible(!duplex);
            };
            refresh(engine);
            engine.connect_changed(refresh);
        }
        self.preset(&chat, "填入 DeepSeek 预设", std::mem::take(&mut draft.chat));
        chat.insert_child_after(
            &caption("文字聊天和经典语音共用这个模型。"),
            chat.first_child().as_ref(),
        );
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
            ("文字", chat),
            ("声纹", speaker),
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
        let draft = Rc::new(draft);
        let comparison = draft.clone();
        let initial = draft.collect();
        let original = initial.clone();
        self.unsaved
            .replace(Some(Box::new(move || comparison.collect() != initial)));
        self.button(&nav, "保存设置", move |u| {
            let (mut data, changed) = draft.submission();
            // A blank key only keeps a saved secret if the endpoint is unchanged.
            let lost = draft
                .clear
                .iter()
                .filter_map(|(service, _)| {
                    let url = format!("services.{service}.url");
                    let key = format!("services.{service}.key");
                    // The inactive provider's draft was not submitted.
                    let submitted = data.get(&key)?;
                    let new_url = data[&url].as_str().unwrap_or_default().trim();
                    let old_url = original[&url].as_str().unwrap_or_default();
                    let blank = submitted.as_str().is_none_or(|s| s.trim().is_empty());
                    if data["removeKeys"][service] != true && (new_url == old_url || !blank) {
                        return None;
                    }
                    Some(match service.as_str() {
                        "chat" => "文字模型",
                        "asr" => "普通语音识别",
                        "doubaoAsr" => "豆包流式识别",
                        "tts" => "语音合成",
                        "seeduplex" => "豆包实时语音",
                        _ => service,
                    })
                })
                .collect::<Vec<&str>>()
                .join("、");
            if changed && u.state.borrow()["keyError"] == true {
                data["replaceUnreadableKeys"] = json!(true);
                u.confirm(
                    "替换无法解密的密钥？",
                    "这会替换本机整份密钥记录。未重新填写的旧密钥将丢失。确认继续？",
                    "确认替换",
                    "save",
                    data,
                );
            } else if !lost.is_empty() {
                u.confirm(
                    "移除已保存的密钥？",
                    &format!("保存后将移除{lost}的密钥。下次使用时需要重新填写。"),
                    "移除并保存",
                    "save",
                    data,
                )
            } else {
                u.send("save", data)
            }
        })
        .add_css_class("primary");
    }
}
