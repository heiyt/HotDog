use eframe::egui::{self, Color32, ColorImage, Context, TextureHandle};
use hotdog::Result;
pub use hotdog_runtime::avatar::import;
use hotdog_runtime::avatar::{anchor, check, DOG, INVALID};
use resvg::{tiny_skia, usvg};
use serde_json::Value;
fn render(text: &str) -> Result<ColorImage> {
    let tree = usvg::Tree::from_str(text, &Default::default()).map_err(|_| INVALID)?;
    let mut pixels = tiny_skia::Pixmap::new(640, 640).unwrap();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(640. / tree.size().width(), 640. / tree.size().height()),
        &mut pixels.as_mut(),
    );
    Ok(ColorImage::from_rgba_premultiplied(
        [640, 640],
        pixels.data(),
    ))
}
pub struct Art {
    pub name: String,
    pub icon: TextureHandle,
    body: TextureHandle,
    eyes: [f32; 3],
    mouth: [f32; 3],
}
impl Art {
    pub fn new(ctx: &Context, skin: &Value) -> Result<Self> {
        let default = skin.is_null();
        let (body, icon, eyes, mouth, name) = if default {
            let base = DOG
                .lines()
                .filter(|l| !l.contains("pCue"))
                .collect::<Vec<_>>()
                .join("\n");
            let body = base
                .replace("id=\"pEyes\"", "id=\"pEyes\" display=\"none\"")
                .replace("id=\"pMouth\"", "id=\"pMouth\" display=\"none\"");
            (body, base, [160., 137., 1.], [160., 177., 1.], "热狗")
        } else {
            let rig = &skin["rig"];
            let name = rig["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty() && s.chars().count() <= 32)
                .ok_or(INVALID)?;
            if rig["version"] != 1 {
                return Err(INVALID.into());
            }
            let b = skin["body"].as_str().ok_or(INVALID)?;
            let i = skin["icon"].as_str().ok_or(INVALID)?;
            check(b)?;
            check(i)?;
            (
                b.into(),
                i.into(),
                anchor(&rig["eyes"])?,
                anchor(&rig["mouth"])?,
                name,
            )
        };
        Ok(Self {
            name: name.into(),
            icon: ctx.load_texture("头像", render(&icon)?, Default::default()),
            body: ctx.load_texture("形象", render(&body)?, Default::default()),
            eyes,
            mouth,
        })
    }
    pub fn draw(&self, ui: &mut egui::Ui, size: f32, mood: &str, level: u32) {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
        let p = ui.painter();
        let time = ui.input(|i| i.time) as f32;
        let rect = rect.translate(egui::vec2(0., (time * 2.).sin() * size * 0.009));
        p.image(
            self.body.id(),
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
        let scale = size / 320.;
        let dark = Color32::from_rgb(69, 36, 42);
        let pt = |[x, y, k]: [f32; 3], dx: f32, dy: f32| {
            rect.min + egui::vec2(x + dx * k, y + dy * k) * scale
        };
        for side in [-1_f32, 1.] {
            let x = 46. * side;
            let r = scale * self.eyes[2];
            let eye = |dx, dy| pt(self.eyes, x + dx, dy);
            if time % 4.7 < 0.13
                || mood == "sleepy"
                || mood == "happy"
                || mood == "playful" && side > 0.
            {
                let h = if mood == "happy" { -6. } else { 4. };
                p.add(egui::Shape::line(
                    vec![
                        eye(-11., 0.),
                        eye(-6., h * 0.8),
                        eye(0., h),
                        eye(6., h * 0.8),
                        eye(11., 0.),
                    ],
                    (5. * r, dark),
                ));
            } else {
                p.circle_filled(
                    eye(0., 0.),
                    if mood == "surprised" { 16. } else { 13. } * r,
                    dark,
                );
                p.circle_filled(eye(-4., -5.), 4.8 * r, Color32::WHITE);
                p.circle_filled(eye(5., 4.), 2. * r, Color32::WHITE);
                let tilt = match mood {
                    "sad" | "comfort" => -8.,
                    "angry" => 8.,
                    _ => 0.,
                };
                p.line_segment(
                    [eye(-side * 9., -25. + tilt), eye(side * 8., -27.)],
                    (3.8 * r, dark),
                );
            }
        }
        let m = |x, y| pt(self.mouth, x, y);
        let r = scale * self.mouth[2];
        if level > 2 || mood == "surprised" {
            let h = 5. + 0.11 * level as f32;
            p.add(egui::Shape::ellipse_filled(
                m(0., h - 1.),
                egui::vec2(16., h) * r,
                dark,
            ));
            p.add(egui::Shape::ellipse_filled(
                m(0., 1.5 * h),
                egui::vec2(8., h * 0.36) * r,
                Color32::from_rgb(255, 140, 148),
            ));
        } else {
            let h = if mood == "sad" { -4. } else { 4. };
            p.add(egui::Shape::line(
                vec![m(-18., -1.), m(-10., h), m(0., 0.), m(10., h), m(18., -1.)],
                (3.8 * r, dark),
            ));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_artwork() {
        let ctx = Context::default();
        Art::new(&ctx, &Value::Null).unwrap();
        let sample = import(std::path::Path::new("../characters/薄荷猫")).unwrap();
        Art::new(&ctx, &sample).unwrap();
        assert!(check("<svg viewBox=\"0 0 320 320\"><image href=\"file:///x\"/></svg>").is_err());
    }
}
