//! Lists and destructive actions. No row index survives a round trip to the core.
use super::*;

fn snippet(text: &str) -> String {
    let mut chars = text.chars().map(|c| if c.is_control() { ' ' } else { c });
    let mut out: String = chars.by_ref().take(40).collect();
    if chars.next().is_some() {
        out.push('…')
    }
    out
}

fn title_break(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}
fn valid_title(text: &str) -> bool {
    let title = text.trim();
    !title.is_empty() && !title.contains(title_break) && title.chars().count() <= 48
}

fn stamp(at: &Value) -> String {
    at.as_i64()
        .and_then(|ms| glib::DateTime::from_unix_local(ms / 1000).ok())
        .and_then(|d| d.format("%Y-%m-%d   %H:%M").ok())
        .unwrap_or_default()
        .to_string()
}

pub(super) fn caption(text: &str) -> Label {
    let l = label(text, "caption");
    l.set_xalign(0.);
    l
}
pub(super) fn group(title: &str) -> Panel {
    let card = panel(Vertical, 10, "card");
    let h = label(title, "section");
    h.set_xalign(0.);
    card.append(&h);
    card
}
impl Ui {
    pub(super) fn confirm(
        self: &Rc<Self>,
        title: &str,
        description: &str,
        action: &str,
        route: &'static str,
        data: Value,
    ) {
        let dialog = gtk::MessageDialog::builder()
            .transient_for(&self.win)
            .modal(true)
            .text(title)
            .secondary_text(description)
            .build();
        dialog.add_button("取消", gtk::ResponseType::Cancel);
        dialog
            .add_button(action, gtk::ResponseType::Accept)
            .add_css_class("danger");
        dialog.set_default_response(gtk::ResponseType::Cancel);
        let weak = Rc::downgrade(self);
        dialog.connect_response(move |d, r| {
            if r == gtk::ResponseType::Accept {
                if let Some(u) = weak.upgrade() {
                    u.send(route, data.clone())
                }
            }
            d.close();
        });
        dialog.present()
    }
    pub(super) fn history(self: &Rc<Self>, list: &Value) {
        self.clear();
        let st = self.state.borrow();
        let messages = st["messages"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let current = group("当前聊天");
        if messages.is_empty() {
            current.append(&caption("还没有消息。关闭窗口后会保留当前聊天。"));
        } else {
            let first = messages
                .iter()
                .find(|m| m["role"] == "user")
                .unwrap_or(&messages[0]);
            let title = st["chatTitle"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| snippet(first["text"].as_str().unwrap_or("聊天")));
            // Bind confirmation to the conversation this card was built for.
            let snapshot = st["chatEpoch"]
                .as_u64()
                .map(|epoch| json!({"chatEpoch":epoch}))
                .unwrap_or_default();
            current.append(&caption(&title));
            let row = Panel::new(Horizontal, 6);
            self.button(&row, "继续聊天", |u| u.show(Page::Chat))
                .add_css_class("soft");
            self.button(&row, "清空当前聊天", move |u| {
                u.confirm(
                    "清空当前聊天？",
                    &format!("「{title}」的全部消息将永久删除，保留历史聊天和记忆。"),
                    "清空",
                    "clear",
                    snapshot.clone(),
                )
            })
            .add_css_class("danger");
            current.append(&row);
        }
        self.body.append(&current);
        let items = list.as_array().map(Vec::as_slice).unwrap_or_default();
        self.body
            .append(&caption(&format!("历史聊天   {}", items.len())));
        if items.is_empty() {
            self.body
                .append(&label("新建聊天后，原来的对话会保存在这里。", "muted"));
        }
        for item in items {
            let Some(id) = item["id"].as_str() else {
                continue;
            };
            // A generated title may still contain line breaks from the original
            // message. Preserve all 48 characters when editing an archived title.
            let title = item["title"]
                .as_str()
                .unwrap_or("聊天")
                .replace(title_break, " ");
            let row = panel(Horizontal, 6, "card");
            let open = json!({"id":id});
            let del = open.clone();
            let button = self.button(&row, "", move |u| u.send("chat-open", open.clone()));
            button.add_css_class("record");
            button.set_hexpand(true);
            let lines = Panel::new(Vertical, 5);
            let l = label(&title, "section");
            l.set_xalign(0.);
            lines.append(&l);
            lines.append(&caption(&stamp(&item["at"])));
            button.set_child(Some(&lines));
            let id = id.to_string();
            let original = title.clone();
            let rename = self.button(&row, "重命名", move |u| u.rename_chat(&id, &original));
            rename.set_valign(Align::Center);
            rename.add_css_class("soft");
            let b = self.button(&row, "删除", move |u| {
                u.confirm(
                    "删除这段聊天？",
                    &format!("「{title}」将永久删除，记忆会保留。"),
                    "删除",
                    "chat-delete",
                    del.clone(),
                )
            });
            b.set_valign(Align::Center);
            b.add_css_class("danger");
            self.body.append(&row);
        }
    }
    fn rename_chat(self: &Rc<Self>, id: &str, original: &str) {
        let dialog = gtk::Dialog::builder()
            .transient_for(&self.win)
            .title("重命名聊天")
            .modal(true)
            .default_width(300)
            .build();
        dialog.add_button("取消", gtk::ResponseType::Cancel);
        let save = dialog.add_button("保存", gtk::ResponseType::Accept);
        save.add_css_class("primary");
        dialog.set_default_response(gtk::ResponseType::Accept);
        let content = dialog.content_area();
        content.add_css_class("rename");
        content.append(&caption("聊天标题 · 1–48 字，请用单行文字"));
        let entry = Entry::builder()
            .text(original)
            .activates_default(true)
            .build();
        save.set_sensitive(valid_title(original));
        entry.connect_changed(move |e| save.set_sensitive(valid_title(&e.text())));
        content.append(&entry);
        let id = id.to_string();
        let weak = Rc::downgrade(self);
        dialog.connect_response(move |d, r| {
            if r == gtk::ResponseType::Accept {
                let value = entry.text();
                if !valid_title(&value) {
                    return;
                }
                if let Some(ui) = weak.upgrade() {
                    ui.send("chat-rename", json!({"id":id,"title":value.trim()}))
                }
            }
            d.close();
        });
        dialog.present();
    }
    pub(super) fn memory(self: &Rc<Self>) {
        self.clear();
        let st = self.state.borrow();
        let notes = st["memories"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let editor = group("添加记忆");
        let row = Panel::new(Horizontal, 6);
        let add = Entry::builder()
            .width_chars(4)
            .hexpand(true)
            .placeholder_text("例如，我喜欢黑咖啡")
            .build();
        row.append(&add);
        let b = self.button(&row, "添加", move |u| {
            u.send("remember", json!({"text":add.text().as_str()}))
        });
        b.add_css_class("primary");
        editor.append(&row);
        self.button(&editor, "用系统编辑器打开记忆.txt", |u| {
            u.send("memory-open", Value::Null)
        })
        .add_css_class("soft");
        editor.append(&caption(
            "一行一条，每条最多 240 字。文件保存后点「同步文件」。",
        ));
        self.body.append(&editor);
        self.body
            .append(&caption(&format!("已保存   {} / 80", notes.len())));
        for note in notes.iter().filter_map(Value::as_str) {
            let card = panel(Vertical, 8, "card");
            let text = label(note, "note");
            text.set_xalign(0.);
            text.set_selectable(true);
            card.append(&text);
            let actions = Panel::new(Horizontal, 6);
            let old = note.to_string();
            self.button(&actions, "编辑", move |u| u.edit_note(&old))
                .add_css_class("soft");
            let old = note.to_string();
            self.button(&actions, "删除", move |u| {
                u.confirm(
                    "删除这条记忆？",
                    &snippet(&old),
                    "删除",
                    "forget",
                    json!({"text":old}),
                )
            })
            .add_css_class("danger");
            card.append(&actions);
            self.body.append(&card)
        }
    }
    fn edit_note(self: &Rc<Self>, old: &str) {
        let dialog = gtk::Dialog::builder()
            .transient_for(&self.win)
            .title("编辑记忆")
            .modal(true)
            .default_width(300)
            .build();
        dialog.add_button("取消", gtk::ResponseType::Cancel);
        let save = dialog.add_button("保存", gtk::ResponseType::Accept);
        save.add_css_class("primary");
        let input = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .build();
        input.buffer().set_text(old);
        input.buffer().connect_changed(move |buffer| {
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
            save.set_sensitive(!text.trim().is_empty() && text.trim().chars().nth(240).is_none());
        });
        let view = ScrolledWindow::builder()
            .child(&input)
            .min_content_height(120)
            .build();
        view.add_css_class("editor");
        dialog.content_area().append(&view);
        dialog.content_area().append(&caption("每条记忆 1–240 字"));
        let old = old.to_string();
        let weak = Rc::downgrade(self);
        dialog.connect_response(move |d, r| {
            if r == gtk::ResponseType::Accept {
                let value = input.buffer().text(
                    &input.buffer().start_iter(),
                    &input.buffer().end_iter(),
                    false,
                );
                if let Some(u) = weak.upgrade() {
                    u.send("memory-edit", json!({"old":old,"text":value.as_str()}))
                }
            }
            d.close();
        });
        dialog.present()
    }
    pub(super) fn preview(self: &Rc<Self>, data: Value) {
        self.clear();
        let actions = group("文件和应用里的记忆不一致");
        actions.append(&caption(
            "请先核对下方两份内容。继续编辑文件不会覆盖应用里的记忆。",
        ));
        self.button(&actions, "继续编辑文件", |u| {
            u.send("memory-open", json!({"choice":"resume"}))
        })
        .add_css_class("soft");
        self.button(&actions, "返回应用记忆", |u| u.memory());
        self.body.append(&actions);
        for (title, key) in [("文件内容", "edited"), ("应用记忆", "current")] {
            let card = group(title);
            let entries = data[key].as_array().map(Vec::as_slice).unwrap_or_default();
            if entries.is_empty() {
                card.append(&caption("空"))
            }
            for line in entries.iter().filter_map(Value::as_str) {
                card.append(&caption(line))
            }
            self.body.append(&card);
        }
        self.button(&self.body, "用文件替换应用记忆", move |u| {
            u.confirm(
                "替换全部记忆？",
                "将用文件内容覆盖应用里的记忆，操作不可撤销。",
                "替换",
                "memory-apply",
                data.clone(),
            )
        })
        .add_css_class("danger");
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_preserves_unicode_and_limits_long_lines() {
        assert_eq!(snippet("喜欢\n咖啡"), "喜欢 咖啡");
        assert_eq!(snippet(&"好".repeat(41)), format!("{}…", "好".repeat(40)));
    }
}
