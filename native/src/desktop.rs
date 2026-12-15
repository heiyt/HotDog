use crate::{
    art::Art,
    voice::{self, Control},
};
use eframe::egui::{self, Button, Color32, Context, RichText, TextEdit, Ui, Vec2};
use hotdog::{token, App, Result};
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::{atomic::Ordering, Arc},
    thread::{self, JoinHandle},
    time::Duration,
};

const ACCENT: Color32 = Color32::from_rgb(85, 77, 198);
const INK: Color32 = Color32::from_rgb(37, 39, 66);
const BG: Color32 = Color32::from_rgb(246, 247, 253);
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn field(ui: &mut Ui, v: &mut Value, label: &str, secret: bool) {
    ui.label(label);
    let mut buf = text(v).to_owned();
    if ui
        .add(
            TextEdit::singleline(&mut buf)
                .password(secret)
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        *v = json!(buf.trim_end_matches(['\r', '\n']))
    }
}
fn toggle(ui: &mut Ui, v: &mut Value, label: &str) {
    let mut enabled = v == true;
    if ui.checkbox(&mut enabled, label).changed() {
        *v = json!(enabled)
    }
}
fn primary(ui: &mut Ui, s: &str) -> bool {
    ui.add(
        Button::new(RichText::new(s).color(Color32::WHITE).size(16.))
            .fill(ACCENT)
            .corner_radius(12)
            .min_size(Vec2::new(80., 38.)),
    )
    .clicked()
}
fn section(ui: &mut Ui, title: &str) {
    ui.add_space(12.);
    ui.label(RichText::new(title).size(18.).strong().color(INK));
    ui.add_space(3.);
}
fn fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    let paths = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc",
        "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJKsc-VF.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/wqy-zenhei/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/arphic/uming.ttc",
    ];
    if let Some(data) = std::env::var("HOTDOG_FONT")
        .ok()
        .into_iter()
        .chain(paths.map(String::from))
        .find_map(|p| std::fs::read(p).ok().filter(|b| b.len() > 2048))
    {
        fonts
            .font_data
            .insert("zh".into(), Arc::new(egui::FontData::from_owned(data)));
        for family in fonts.families.values_mut() {
            family.insert(0, "zh".into());
        }
    }
    ctx.set_fonts(fonts);
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.override_text_color = Some(INK);
    style.visuals.selection.bg_fill = Color32::from_rgb(220, 219, 255);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(232, 234, 247);
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(16.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(15.));
    style.spacing.item_spacing = Vec2::new(7., 8.);
    style.spacing.button_padding = Vec2::new(12., 7.);
    style.spacing.interact_size.y = 31.;
    ctx.set_style(style);
}

pub fn run(app: Arc<App>, login: bool) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([620., 760.])
            .with_min_inner_size([320., 360.]),
        ..Default::default()
    };
    eframe::run_native(
        "热狗 7.0",
        options,
        Box::new(move |cc| {
            fonts(&cc.egui_ctx);
            let window = Window::new(app, login, &cc.egui_ctx).map_err(std::io::Error::other)?;
            Ok(Box::new(window))
        }),
    )
    .map_err(|e| format!("图形界面无法启动 · {e}。无桌面请使用 --voice 或 --cli"))
}
type Work = JoinHandle<Result<()>>;
struct Window {
    app: Arc<App>,
    state: Value,
    form: Value,
    tab: usize,
    art: Art,
    skin: String,
    ctl: Arc<Control>,
    voice: Option<Work>,
    chat: Option<Work>,
    id: String,
    notice: String,
    draft: String,
    submitted: String,
    note: String,
    list: Value,
    conflict: Value,
}
impl Window {
    fn new(app: Arc<App>, login: bool, ctx: &Context) -> Result<Self> {
        let state = app.api("/api/state", &Value::Null)?;
        let mut notice = if state["keyError"] == true {
            "无法解密原有密钥，请检查数据目录".into()
        } else {
            String::new()
        };
        let art = app
            .api("/api/character", &json!({"op":"get"}))
            .and_then(|skin| Art::new(ctx, &skin))
            .or_else(|e| {
                notice = e;
                Art::new(ctx, &Value::Null)
            })?;
        let mut w = Self {
            app,
            state,
            form: Value::Null,
            tab: 0,
            art,
            skin: String::new(),
            ctl: Arc::default(),
            voice: None,
            chat: None,
            id: String::new(),
            notice,
            draft: String::new(),
            submitted: String::new(),
            note: String::new(),
            list: Value::Null,
            conflict: Value::Null,
        };
        if login && w.app.startup_voice().0 {
            w.select(1)
        }
        Ok(w)
    }
    fn refresh(&mut self) {
        match self.app.api("/api/state", &Value::Null) {
            Ok(v) => self.state = v,
            Err(e) => self.notice = e,
        }
    }
    fn action(&mut self, path: &str, payload: Value) -> bool {
        match self.app.api(path, &payload) {
            Ok(_) => {
                self.refresh();
                self.notice.clear();
                true
            }
            Err(e) => {
                self.notice = e;
                false
            }
        }
    }
    fn start(&mut self, direct: bool) {
        if self.voice.is_some() || self.chat.is_some() {
            return;
        }
        self.notice.clear();
        self.ctl = Arc::new(Control::new(false, direct));
        let (app, c) = (self.app.clone(), self.ctl.clone());
        self.voice = Some(thread::spawn(move || voice::run(&app, &c, None)))
    }
    fn select(&mut self, tab: usize) {
        if tab == self.tab {
            return;
        }
        if self.voice.is_some() {
            self.ctl.stop()
        }
        if self.tab == 3 {
            self.form = Value::Null
        }
        self.tab = tab;
        self.notice.clear();
        if tab == 1 && !voice::word(&self.state["voice"]).is_empty() {
            self.start(false)
        }
        if tab == 3 {
            self.form = self.state.clone()
        }
        if tab == 4 {
            self.list = self.app.api("/api/chats", &Value::Null).unwrap_or_default()
        }
    }
    fn poll(&mut self, ctx: &Context) {
        if ctx.input(|i| {
            i.viewport().focused == Some(true)
                && i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        }) && self.chat.is_none()
            && self.voice.is_none()
        {
            match self.app.api("/api/memory-sync", &Value::Null) {
                Ok(v) if v["conflict"] == true => {
                    self.notice = "记忆存在冲突，请在记忆页读取文件并确认".into()
                }
                Ok(v) if !v.is_null() => {
                    self.refresh();
                    self.notice = "记忆已从文件更新".into()
                }
                Err(e) => self.notice = e,
                _ => {}
            }
        }
        for voice in [true, false] {
            let worker = if voice {
                &mut self.voice
            } else {
                &mut self.chat
            };
            if worker.as_ref().is_some_and(JoinHandle::is_finished) {
                let result = worker
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or_else(|_| Err("任务异常结束".into()));
                if let Err(e) = result {
                    if !voice && self.draft.is_empty() {
                        self.draft.clone_from(&self.submitted)
                    }
                    if !voice || !self.ctl.stopped() {
                        self.notice = e
                    }
                }
                if !voice {
                    self.submitted.clear()
                }
                self.refresh();
            }
        }
        if self.ctl.dirty.swap(false, Ordering::AcqRel) {
            self.refresh()
        }
        if self.tab == 1 || self.chat.is_some() || self.voice.is_some() {
            ctx.request_repaint_after(Duration::from_millis(if self.tab == 1 { 40 } else { 100 }))
        }
    }
    fn chat(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("历史对话").clicked() {
                self.select(4)
            }
            if ui.button("＋ 新建").clicked() {
                self.action("/api/chat-new", Value::Null);
            }
        });
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .max_height((ui.available_height() - 66.).max(80.))
            .show(ui, |ui| {
                if let Some(list) = self.state["messages"].as_array() {
                    if list.is_empty() && self.submitted.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(32.);
                            ui.image((self.art.icon.id(), Vec2::splat(112.)));
                            ui.heading(format!("和{}聊聊", text(&self.state["name"])));
                            ui.weak("输入消息，或切换到语音对话");
                        });
                    }
                    for m in list {
                        let user = m["role"] == "user";
                        ui.horizontal_top(|ui| {
                            if !user {
                                ui.image((self.art.icon.id(), Vec2::splat(30.)));
                            }
                            ui.with_layout(
                                if user {
                                    egui::Layout::right_to_left(egui::Align::Min)
                                } else {
                                    egui::Layout::left_to_right(egui::Align::Min)
                                },
                                |ui| {
                                    egui::Frame::new()
                                        .fill(if user {
                                            Color32::from_rgb(229, 226, 255)
                                        } else {
                                            Color32::WHITE
                                        })
                                        .inner_margin(12)
                                        .corner_radius(14)
                                        .show(ui, |ui| {
                                            ui.set_max_width(
                                                (ui.available_width() * 0.85).max(90.),
                                            );
                                            ui.add(
                                                egui::Label::new(text(&m["text"]))
                                                    .wrap()
                                                    .selectable(true),
                                            );
                                        });
                                },
                            );
                        });
                    }
                }
                if self.chat.is_some() {
                    ui.label(&self.submitted);
                    ui.spinner();
                }
            });
        ui.horizontal(|ui| {
            let res = ui.add_sized(
                [(ui.available_width() - 92.).max(60.), 40.],
                TextEdit::singleline(&mut self.draft).hint_text("说点什么…"),
            );
            if self.chat.is_some() {
                if ui.button("停止").clicked() {
                    let _ = self.app.api("/api/cancel", &json!({"id":self.id}));
                }
            } else if (primary(ui, "发送")
                || res.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                && !self.draft.trim().is_empty()
            {
                self.notice.clear();
                self.id = token();
                self.submitted = std::mem::take(&mut self.draft);
                let data = json!({"id":self.id,"text":self.submitted});
                let app = self.app.clone();
                self.chat = Some(thread::spawn(move || {
                    app.api("/api/chat", &data).map(|_| ())
                }));
                res.request_focus();
            }
        });
    }
    fn mic(&mut self, ui: &mut Ui) {
        let active = self.voice.is_some();
        let (stage, phase) = self.ctl.progress();
        let waiting = active && stage != voice::Stage::Active;
        ui.vertical_centered(|ui| {
            let h = ui.available_height();
            let size = (h - 145.).min(ui.available_width()).clamp(100., 384.);
            ui.add_space(((h - size - 105.) * 0.44).max(0.));
            let mood = self.ctl.mood.lock().unwrap().clone();
            let level = self.ctl.level.load(Ordering::Relaxed);
            self.art
                .draw(ui, size, if active { &mood } else { "neutral" }, level);
            let label = if active {
                phase
            } else {
                "麦克风已关闭".into()
            };
            ui.label(RichText::new(label).size(20.).strong());
            ui.add_space(8.);
            let label = if !active || waiting {
                "开始对话"
            } else {
                "结束对话"
            };
            if primary(ui, label) {
                if waiting {
                    self.ctl.start()
                } else if active {
                    self.ctl.end_call()
                } else {
                    self.start(true)
                }
            }
            if waiting && ui.button("关闭麦克风").clicked() {
                self.ctl.stop()
            }
            if !active
                && !voice::word(&self.state["voice"]).is_empty()
                && ui.button("等待唤醒").clicked()
            {
                self.start(false)
            }
        });
    }
    fn memory(&mut self, ui: &mut Ui) {
        if ui.button("用系统编辑器打开记忆.txt").clicked() {
            match self.app.api("/api/memory-open", &Value::Null) {
                Ok(v) if v["conflict"] == true => self.notice = "记忆文件有改动，请先预览".into(),
                Ok(_) => self.notice = "编辑保存后返回热狗，或点「读取文件」".into(),
                Err(e) => self.notice = e,
            }
        }
        if ui.button("读取文件").clicked() {
            match self.app.api("/api/memory-preview", &Value::Null) {
                Ok(v) => self.conflict = v,
                Err(e) => self.notice = e,
            }
        }
        if !self.conflict.is_null() {
            ui.label("确认用以下文件内容替换记忆？");
            ui.label(self.conflict["edited"].to_string());
            if ui.button("确认替换").clicked()
                && self.action("/api/memory-apply", self.conflict.clone())
                || ui.button("取消").clicked()
            {
                self.conflict = Value::Null
            }
        }
        section(ui, "长期记忆");
        ui.text_edit_singleline(&mut self.note);
        if ui.button("添加记忆").clicked()
            && self.action("/api/remember", json!({"text":self.note}))
        {
            self.note.clear()
        }
        if let Some(notes) = self.state["memories"].as_array().cloned() {
            for note in notes {
                ui.horizontal_wrapped(|ui| {
                    ui.label(text(&note));
                    if ui.small_button("忘记").clicked() {
                        self.action("/api/forget", json!({"text":note}));
                    }
                });
            }
        }
    }
    fn settings(&mut self, ui: &mut Ui) {
        if primary(ui, "保存设置") {
            let word = voice::word(&self.form["voice"]);
            if let Err(e) = crate::wake::validate(word) {
                self.notice = e
            } else if self.action("/api/settings", self.form.clone()) {
                self.form = self.state.clone();
                self.notice = "已保存，密钥已隐藏".into();
            }
        }
        let f = &mut self.form;
        section(ui, "角色");
        field(ui, &mut f["name"], "名字", false);
        ui.label("角色设定");
        let mut persona = text(&f["persona"]).to_owned();
        if ui
            .add(
                TextEdit::multiline(&mut persona)
                    .desired_width(f32::INFINITY)
                    .desired_rows(3),
            )
            .changed()
        {
            f["persona"] = json!(persona)
        }
        section(ui, "语音对话");
        let v = &mut f["voice"];
        ui.horizontal(|ui| {
            for (key, label) in [("seeduplex", "豆包全双工"), ("classic", "经典模式")] {
                ui.selectable_value(&mut v["engine"], json!(key), label);
            }
        });
        let seed = v["engine"] == "seeduplex";
        field(
            ui,
            &mut v[if seed { "seedWord" } else { "wakeWord" }],
            "本地唤醒词 · 2–8 个汉字，留空手动开始",
            false,
        );
        if seed {
            toggle(ui, &mut v["startVoice"], "登录桌面后启动语音");
            if let Some(voices) = self.state["seedVoices"].as_array() {
                ui.horizontal_wrapped(|ui| {
                    for pair in voices {
                        ui.selectable_value(&mut v["seedVoice"], pair[0].clone(), text(&pair[1]));
                    }
                });
            }
        } else {
            toggle(ui, &mut v["interrupt"], "说话时打断回复")
        }
        for (key, label, a, b) in [
            ("waitSeconds", "等待秒数", 5, 120),
            ("pauseMs", "句末停顿 (ms)", 500, 3000),
            ("sensitivity", "灵敏度", 1, 3),
        ] {
            if seed && key != "waitSeconds" {
                continue;
            }
            let mut val = v[key].as_u64().unwrap_or(a);
            if ui
                .add(egui::Slider::new(&mut val, a..=b).text(label))
                .changed()
            {
                v[key] = json!(val)
            }
        }
        if !seed {
            toggle(ui, &mut f["expressive"], "情绪朗读")
        }
        for (key, label) in [
            ("seeduplex", "豆包 Seeduplex"),
            ("chat", "文字对话"),
            ("asr", "语音识别"),
            ("tts", "语音合成"),
        ] {
            if (seed && matches!(key, "asr" | "tts")) || (!seed && key == "seeduplex") {
                continue;
            }
            section(ui, label);
            let service = &mut f["services"][key];
            if key != "seeduplex" {
                if ui
                    .button(if key == "chat" {
                        "使用 DeepSeek 预设"
                    } else {
                        "使用硅基流动预设"
                    })
                    .clicked()
                {
                    let (url, model) = match key {
                        "chat" => (
                            "https://api.deepseek.com/chat/completions",
                            "deepseek-flash",
                        ),
                        "asr" => (
                            "https://api.siliconflow.cn/v1/audio/transcriptions",
                            "FunAudioLLM/SenseVoiceSmall",
                        ),
                        _ => (
                            "https://api.siliconflow.cn/v1/audio/speech",
                            "FunAudioLLM/CosyVoice2-0.5B",
                        ),
                    };
                    service["url"] = json!(url);
                    service["model"] = json!(model);
                    if key == "tts" {
                        service["voice"] = json!(format!("{model}:diana"))
                    }
                }
                field(ui, &mut service["url"], "接口地址", false);
                field(ui, &mut service["model"], "模型名称", false);
                if key == "tts" {
                    field(ui, &mut service["voice"], "音色", false)
                }
            }
            let saved = self.state["keyed"][key] == true
                && self.state["services"][key]["url"] == service["url"];
            field(
                ui,
                &mut service["key"],
                if saved {
                    "API Key · 已保存，留空保留"
                } else {
                    "API Key"
                },
                true,
            );
            if saved {
                toggle(ui, &mut f["removeKeys"][key], "保存时移除该密钥")
            }
        }
        section(ui, &format!("应用内形象 · {}", self.art.name));
        ui.label("输入形象包文件夹路径，或将文件夹拖到窗口");
        if let Some(path) = ui.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone())) {
            self.skin = path.to_string_lossy().into_owned()
        }
        ui.add(TextEdit::singleline(&mut self.skin).desired_width(f32::INFINITY));
        let import = ui.button("导入形象包").clicked();
        if import || ui.button("恢复默认小狗").clicked() {
            let skin = if import {
                crate::art::import(Path::new(self.skin.trim_matches('"')))
            } else {
                Ok(Value::Null)
            };
            match skin.and_then(|value| {
                let art = Art::new(ui.ctx(), &value)?;
                self.app.api(
                    "/api/character",
                    &json!({"op":if import{"save"}else{"reset"},"skin":value}),
                )?;
                Ok(art)
            }) {
                Ok(art) => {
                    self.art = art;
                    self.notice = "形象已更新".into()
                }
                Err(e) => self.notice = e,
            }
        }
        section(ui, "控制板");
        if ui.button("刷新电流与功率").clicked() {
            self.refresh()
        }
        let h = &self.state["hardware"];
        ui.label(format!("{} · {}", text(&h["mode"]), text(&h["action"])));
        if !h["power"].is_null() {
            ui.label(format!(
                "{} mA   {} mW",
                h["power"]["currentMa"], h["power"]["powerMw"]
            ));
        }
    }
}
impl eframe::App for Window {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        if let Some(broker) = crate::device::current() {
            if let Some(msg) = broker.message() {
                self.notice = msg
            }
            if let Some(request) = broker.pending() {
                egui::Modal::new(egui::Id::new("approve")).show(ctx, |ui| {
                    ui.heading("允许这次操作吗？");
                    ui.label(&request.label);
                    ui.weak("仅本次有效，30 秒内未确认自动取消。");
                    ui.horizontal(|ui| {
                        if ui.button("取消").clicked() {
                            broker.decide(&request.id, false)
                        }
                        if primary(ui, "允许一次") {
                            broker.decide(&request.id, true)
                        }
                    });
                });
            }
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(16))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.image((self.art.icon.id(), Vec2::splat(38.)));
                    ui.label(RichText::new(text(&self.state["name"])).size(20.).strong());
                    ui.weak(if self.state["voice"]["engine"] == "seeduplex" {
                        "Seeduplex"
                    } else {
                        "经典模式"
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    for (i, label) in ["文字", "语音", "记忆", "设置"].iter().enumerate() {
                        if ui
                            .add_enabled(
                                self.chat.is_none(),
                                Button::selectable(self.tab == i, *label),
                            )
                            .clicked()
                        {
                            self.select(i)
                        }
                    }
                });
                ui.separator();
                if !self.notice.is_empty() {
                    ui.colored_label(ACCENT, &self.notice);
                }
                if self.tab != 1 && self.voice.is_some() {
                    ui.spinner();
                    return;
                }
                match self.tab {
                    0 => self.chat(ui),
                    1 => self.mic(ui),
                    _ => {
                        egui::ScrollArea::vertical()
                            .id_salt(self.tab)
                            .show(ui, |ui| match self.tab {
                                2 => self.memory(ui),
                                3 => self.settings(ui),
                                _ => {
                                    section(ui, "历史对话");
                                    if let Some(items) = self.list.as_array().cloned() {
                                        if items.is_empty() {
                                            ui.weak("暂无历史对话");
                                        }
                                        for item in items {
                                            if ui.button(text(&item["title"])).clicked()
                                                && self.action("/api/chat-open", item)
                                            {
                                                self.select(0)
                                            }
                                        }
                                    }
                                }
                            });
                    }
                }
            });
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.ctl.stop();
        self.app.quit.store(true, Ordering::Release);
        if let Some(worker) = self.voice.take() {
            let _ = worker.join();
        }
        if self.chat.is_some() {
            let _ = self.app.api("/api/cancel", &json!({"id":self.id}));
        }
    }
}
