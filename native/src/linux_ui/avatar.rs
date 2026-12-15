//! Decode once on the socket worker. GTK keeps the same two drawing areas and
//! reuses the original layers even while the audio thread changes expression.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use gtk::{
    cairo::{self, Context, ImageSurface, LineCap},
    DrawingArea,
};
use std::f64::consts::{PI, TAU};

const INVALID: &str = "无法读取形象图层，请检查核心版本及形象包";
type Anchor = [f64; 3];
type Draw = cairo::Result<()>;
struct Layer {
    w: i32,
    h: i32,
    pixels: Vec<u8>,
}
impl Layer {
    fn decode(data: &Value) -> Result<Self> {
        let bytes = STANDARD
            .decode(data.as_str().ok_or(INVALID)?)
            .map_err(|_| INVALID)?;
        let image = tiny_skia::Pixmap::decode_png(&bytes).map_err(|_| INVALID)?;
        let (w, h) = (image.width() as i32, image.height() as i32);
        let mut pixels = image.take();
        // tiny-skia and Cairo both use premultiplied alpha. Cairo's ARGB32
        // stores native-endian words instead of a byte-ordered RGBA stream.
        for p in pixels.as_chunks_mut::<4>().0 {
            let argb = u32::from_be_bytes([p[3], p[0], p[1], p[2]]);
            p.copy_from_slice(&argb.to_ne_bytes());
        }
        Ok(Self { w, h, pixels })
    }
    fn surface(self) -> Result<ImageSurface> {
        ImageSurface::create_for_data(
            self.pixels,
            cairo::Format::ARgb32,
            self.w,
            self.h,
            self.w * 4,
        )
        .map_err(|_| INVALID.into())
    }
}
enum Body<T> {
    Dog {
        tail: T,
        base: T,
        head: T,
        left: T,
        right: T,
    },
    Skin(T),
}
struct Portrait<T> {
    body: Body<T>,
    icon: T,
    eyes: Anchor,
    mouth: Anchor,
}
pub(super) struct Frames(Portrait<Layer>);
impl Frames {
    pub(super) fn fetch(dir: &Path) -> Result<Self> {
        let v = request(dir, "portrait", Value::Null)?;
        Self::decode(&v, || request(dir, "avatar", json!({"mood":"icon"})))
    }
    pub(super) fn decode(v: &Value, icon: impl FnOnce() -> Result<Value>) -> Result<Self> {
        let layers = &v["layers"];
        let body = if v["builtin"] == true && layers.is_object() {
            Body::Dog {
                tail: Layer::decode(&layers["tail"])?,
                base: Layer::decode(&layers["base"])?,
                head: Layer::decode(&layers["head"])?,
                left: Layer::decode(&layers["leftEar"])?,
                right: Layer::decode(&layers["rightEar"])?,
            }
        } else {
            Body::Skin(Layer::decode(&v["png"])?)
        };
        // Only pre-1.0 cores returned the icon in a separate response.
        let icon = if v["icon"].is_string() {
            Layer::decode(&v["icon"])?
        } else {
            Layer::decode(&icon()?["png"])?
        };
        let anchor = |k: &str| serde_json::from_value::<Anchor>(v[k].clone()).map_err(|_| INVALID);
        Ok(Self(Portrait {
            body,
            icon,
            eyes: anchor("eyes")?,
            mouth: anchor("mouth")?,
        }))
    }
    fn portrait(self) -> Result<Portrait<ImageSurface>> {
        let Portrait {
            body,
            icon,
            eyes,
            mouth,
        } = self.0;
        let body = match body {
            Body::Dog {
                tail,
                base,
                head,
                left,
                right,
            } => Body::Dog {
                tail: tail.surface()?,
                base: base.surface()?,
                head: head.surface()?,
                left: left.surface()?,
                right: right.surface()?,
            },
            Body::Skin(body) => Body::Skin(body.surface()?),
        };
        Ok(Portrait {
            body,
            icon: icon.surface()?,
            eyes,
            mouth,
        })
    }
}
#[derive(Default)]
struct Scene {
    art: RefCell<Option<Portrait<ImageSurface>>>,
    mood: RefCell<String>,
    target: Cell<f64>,
}
pub(super) struct Avatar {
    scene: Rc<Scene>,
    pub(super) picture: DrawingArea,
    pub(super) logo: DrawingArea,
}
impl Avatar {
    pub(super) fn new() -> Self {
        let scene = Rc::new(Scene::default());
        let picture = canvas(scene.clone(), false);
        let logo = canvas(scene.clone(), true);
        logo.set_size_request(38, 38);
        logo.set_valign(Align::Center);
        Self {
            scene,
            picture,
            logo,
        }
    }
    pub(super) fn load(&self, frames: Frames) -> Result<()> {
        let portrait = frames.portrait()?;
        self.scene.art.replace(Some(portrait));
        self.logo.queue_draw();
        self.picture.queue_draw();
        Ok(())
    }
    pub(super) fn target(&self, mood: &str, level: u64) {
        let next = (level.min(100) as f64 / 100.).sqrt();
        let changed = self.scene.target.replace(next) != next;
        let expression = *self.scene.mood.borrow() != mood;
        if expression {
            mood.clone_into(&mut self.scene.mood.borrow_mut())
        }
        if expression || changed {
            self.picture.queue_draw();
            self.logo.queue_draw();
        }
    }
}
fn canvas(scene: Rc<Scene>, logo: bool) -> DrawingArea {
    let area = DrawingArea::new();
    let last_frame = Cell::new(0);
    let settings = area.settings();
    let start = glib::monotonic_time();
    area.add_tick_callback(move |widget, clock| {
        let now = clock.frame_time();
        if settings.is_gtk_enable_animations()
            && now - last_frame.get() >= if logo { 32_000 } else { 15_000 }
        {
            last_frame.set(now);
            widget.queue_draw();
        }
        glib::ControlFlow::Continue
    });
    let mut last = start;
    let mut pose = Pose::default();
    area.set_draw_func(move |widget, cr, width, height| {
        let art = scene.art.borrow();
        let Some(p) = art.as_ref() else { return };
        let motion = widget.settings().is_gtk_enable_animations();
        let now = glib::monotonic_time();
        let time = if motion {
            (now - start) as f64 * 1e-6
        } else {
            0.
        };
        let dt = (now - last) as f64 * 1e-6;
        last = now;
        let target = scene.target.get();
        let mood = scene.mood.borrow();
        pose.advance(&mood, target, if motion { dt } else { 1. });
        if let Err(e) = p.draw(cr, (width, height), logo, &mood, time, &pose) {
            eprintln!("绘制形象失败 · {e}");
        }
    });
    area
}
#[derive(Default)]
struct Pose {
    jaw: f64,
    tilt: f64,
    cheer: f64,
    lift: f64,
}
impl Pose {
    fn advance(&mut self, mood: &str, target: f64, dt: f64) {
        self.jaw = smooth(self.jaw, target, dt);
        let tilt = match mood {
            "thinking" => -0.085,
            "playful" => 0.066,
            "sad" => -0.045,
            _ => 0.,
        };
        let cheer = if matches!(mood, "happy" | "playful" | "sweet") {
            1.
        } else {
            0.
        };
        let lift = match mood {
            "sleepy" | "sad" => -5.,
            "happy" | "surprised" => 5.,
            _ => 0.,
        };
        let k = 1. - (-11. * dt).exp();
        self.tilt += (tilt - self.tilt) * k;
        self.cheer += (cheer - self.cheer) * k;
        self.lift += (lift - self.lift) * k;
    }
}
fn smooth(from: f64, to: f64, dt: f64) -> f64 {
    let rate = if to > from { 31. } else { 20. };
    let value = to + (from - to) * (-rate * dt.max(0.)).exp();
    if value < 0.015 && to == 0. {
        0.
    } else {
        value
    }
}
fn layer(cr: &Context, image: &ImageSurface, x: f64, y: f64, theta: f64) -> Draw {
    cr.save()?;
    pivot(cr, x, y, theta);
    cr.scale(320. / image.width() as f64, 320. / image.height() as f64);
    cr.set_source_surface(image, 0., 0.)?;
    cr.paint()?;
    cr.restore()
}
fn pivot(cr: &Context, x: f64, y: f64, theta: f64) {
    cr.translate(x, y);
    cr.rotate(theta);
    cr.translate(-x, -y);
}
fn at(cr: &Context, [x, y, s]: Anchor) {
    cr.translate(x, y);
    cr.scale(s, s)
}
fn ellipse(cr: &Context, x: f64, y: f64, w: f64, h: f64) -> Draw {
    cr.save()?;
    cr.translate(x, y);
    cr.scale(w, h);
    cr.arc(0., 0., 1., 0., TAU);
    cr.fill()?;
    cr.restore()
}
fn ink(cr: &Context) {
    cr.set_source_rgb(0.28, 0.145, 0.165)
}
fn pulse(t: f64, start: f64, duration: f64) -> f64 {
    let u = ((t - start) / duration).clamp(0., 1.);
    (u * PI).sin().powi(2)
}
fn blink(t: f64) -> f64 {
    let t = t % 10.9;
    pulse(t, 2.2, 0.23) + pulse(t, 6.15, 0.22) + pulse(t, 6.49, 0.18) + pulse(t, 9.66, 0.23)
}
impl Portrait<ImageSurface> {
    fn draw(
        &self,
        cr: &Context,
        (width, height): (i32, i32),
        logo: bool,
        mood: &str,
        t: f64,
        pose: &Pose,
    ) -> Draw {
        let size = width.min(height);
        if size <= 0 {
            return Ok(());
        }
        cr.save()?;
        let scale = size as f64 / 320.;
        cr.translate((width - size) as f64 / 2., (height - size) as f64 / 2.);
        cr.scale(scale, scale);
        cr.set_line_cap(LineCap::Round);
        let jaw = pose.jaw;
        let breath = (t * 1.93).sin();
        let curious = pulse(t % 13., 3.1, 2.9) - pulse(t % 13., 9.2, 2.5);
        let nod = 0.03 * (1.6 * t).sin() + 0.067 * curious + pose.tilt;
        let lift = 2.5 * breath + pose.cheer * 2.8 * (t * 5.).sin() + jaw * 2. + pose.lift;
        if logo {
            cr.translate(0., -5. * breath - 0.5 * lift);
            layer(cr, &self.icon, 160., 210., nod * 0.74)?;
            return cr.restore();
        }
        let lean = 0.021 * breath;
        match &self.body {
            Body::Dog {
                tail,
                base,
                head,
                left,
                right,
            } => {
                let idle = (0.07 + 0.13 * pulse(t % 7., 0.6, 2.)) * (t * 6.).sin();
                let wag = idle * (1. - pose.cheer) + 0.23 * (t * 10.).sin() * pose.cheer;
                layer(cr, tail, 216., 264., wag)?;
                layer(cr, base, 0., 0., 0.)?;
                cr.translate(0., -lift);
                pivot(cr, 160., 210., nod);
                layer(cr, head, 0., 0., 0.)?;
                let flick = pulse(t % 7.5, 1.5, 0.34) * 0.16;
                layer(cr, left, 86., 82., lean + flick + 0.04 * jaw)?;
                layer(
                    cr,
                    right,
                    234.,
                    82.,
                    -lean - 0.08 * pulse(t % 7.5, 1.73, 0.43) - 0.04 * jaw,
                )?;
            }
            Body::Skin(body) => {
                cr.translate(0., -lift * 0.65);
                cr.translate(160., 285.);
                cr.scale(0.97, 0.97 + breath * 0.007);
                cr.rotate(nod * 0.32);
                cr.translate(-160., -285.);
                layer(cr, body, 0., 0., 0.)?;
            }
        }
        cr.save()?;
        at(cr, self.eyes);
        for side in [-1., 1.] {
            eye(cr, side, mood, t)?
        }
        cr.restore()?;
        cr.save()?;
        at(cr, self.mouth);
        mouth(cr, jaw, mood)?;
        cr.restore()?;
        if matches!(self.body, Body::Skin(_)) {
            cr.translate(0., -25.);
        }
        cue(cr, mood, t)?;
        cr.restore()
    }
}
fn eye(cr: &Context, side: f64, mood: &str, t: f64) -> Draw {
    cr.save()?;
    cr.translate(46. * side, 0.);
    let down = matches!(mood, "sad" | "comfort");
    let brow = if down {
        5.5
    } else if mood == "angry" {
        -6.
    } else {
        0.
    };
    cr.set_source_rgb(0.49, 0.25, 0.18);
    cr.set_line_width(4.4);
    let y = if mood == "surprised" { -36. } else { -30. };
    cr.move_to(-9., y - side * brow);
    cr.curve_to(-4., y - 4., 5., y - 4., 9., y + side * brow);
    cr.stroke()?;
    let gaze = pulse(t % 11., 0.8, 2.) - pulse(t % 11., 6.7, 2.9);
    cr.translate(3.2 * gaze, if mood == "thinking" { -4. } else { 0. });
    let close = blink(t);
    ink(cr);
    if mood == "sleepy" || mood == "happy" || close > 0.85 || (mood == "playful" && side > 0.) {
        let h = if mood == "happy" || mood == "playful" {
            -10.
        } else {
            7.
        };
        cr.set_line_width(5.2);
        cr.move_to(-12., 0.);
        cr.curve_to(-5., h, 5., h, 12., 0.);
        cr.stroke()?;
    } else {
        cr.scale(1., (1. - close).max(0.1));
        if mood == "surprised" {
            ellipse(cr, 0., 0., 18., 21.)?;
            cr.set_source_rgb(1., 1., 1.);
            ellipse(cr, 0., 0., 16., 19.)?;
            cr.scale(0.79, 0.79);
        }
        let shade = cairo::LinearGradient::new(0., -17., 0., 17.);
        shade.add_color_stop_rgb(0., 0.39, 0.22, 0.19);
        shade.add_color_stop_rgb(0.55, 0.17, 0.10, 0.14);
        shade.add_color_stop_rgb(1., 0.43, 0.22, 0.17);
        cr.set_source(&shade)?;
        ellipse(cr, 0., 0., 14., 17.)?;
        cr.set_source_rgb(1., 1., 1.);
        ellipse(cr, -4.5, -6.5, 5., 5.)?;
        ellipse(cr, 5., 3., 2.2, 2.2)?;
        if mood == "sad" {
            cr.set_source_rgb(0.5, 0.81, 1.);
            ellipse(cr, 0., 11., 9., 3.6)?;
        }
    }
    cr.restore()
}
fn mouth(cr: &Context, jaw: f64, mood: &str) -> Draw {
    ink(cr);
    let sad = matches!(mood, "angry" | "sad");
    if jaw > 0.01 {
        let width = if mood == "surprised" {
            9.
        } else {
            15. + jaw * 3.
        };
        let height = 3. + jaw * 24.;
        cr.move_to(-width, -1.);
        cr.curve_to(-width * 0.65, 1., width * 0.65, 1., width, -1.);
        cr.curve_to(width, height * 1.3, -width, height * 1.3, -width, -1.);
        cr.fill()?;
        cr.set_source_rgb(1., 0.50, 0.58);
        ellipse(cr, 0., height * 0.65, width * 0.55, height * 0.2)?;
    } else if sad {
        cr.set_line_width(4.);
        cr.move_to(-13., 6.);
        cr.curve_to(-8., -1., 8., -1., 13., 6.);
        cr.stroke()?;
    } else {
        cr.set_line_width(4.2);
        cr.move_to(-19., -2.);
        cr.curve_to(-13., 5., -6., 5., 0., -2.);
        cr.curve_to(6., 5., 13., 5., 19., -2.);
        cr.stroke()?;
    }
    Ok(())
}
fn cue(cr: &Context, mood: &str, t: f64) -> Draw {
    cr.translate(263., 50. + 3. * (t * 3.).sin());
    match mood {
        "thinking" => {
            cr.set_source_rgb(0.55, 0.44, 0.92);
            for i in 0..3 {
                let r = 4. + 2. * (t * 4. - i as f64).sin();
                ellipse(cr, 14. * (i as f64 - 1.), -5. * i as f64, r, r)?;
            }
        }
        "comfort" | "sweet" => {
            cr.set_source_rgb(0.98, 0.43, 0.56);
            cr.move_to(0., 13.);
            cr.curve_to(-28., -5., -10., -20., 0., -7.);
            cr.curve_to(10., -20., 28., -5., 0., 13.);
            cr.fill()?;
        }
        "happy" | "playful" | "surprised" => {
            cr.set_source_rgb(1., 0.65, 0.17);
            cr.rotate(0.17 * (t * 4.).sin());
            for _ in 0..4 {
                cr.move_to(0., -16.);
                cr.curve_to(2., -3., 3., -2., 16., 0.);
                cr.line_to(0., 0.);
                cr.fill()?;
                cr.rotate(PI / 2.);
            }
        }
        _ => (),
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layered_dog_and_custom_skin_render_without_a_display() {
        use hotdog_runtime::avatar;
        let cat = avatar::import(Path::new("../characters/薄荷猫")).unwrap();
        let mut sheet = ImageSurface::create(cairo::Format::ARgb32, 960, 384).unwrap();
        let cr = Context::new(&sheet).unwrap();
        for (row, skin) in [Value::Null, cat].iter().enumerate() {
            let art = avatar::portrait(skin).unwrap();
            let p = Frames::decode(&art, || avatar::frame(skin, "icon", 0))
                .unwrap()
                .portrait()
                .unwrap();
            for (i, (mood, time, level)) in [
                ("neutral", 0., 0.),
                ("neutral", 2.315, 0.),
                ("thinking", 3.2, 0.),
                ("playful", 5., 0.7),
                ("sad", 8., 0.),
            ]
            .into_iter()
            .enumerate()
            {
                cr.save().unwrap();
                cr.translate((192 * i) as f64, (192 * row) as f64);
                let mut pose = Pose::default();
                pose.advance(mood, level, 1.);
                p.draw(&cr, (192, 192), false, mood, time, &pose).unwrap();
                cr.restore().unwrap();
            }
        }
        drop(cr);
        let mut pixels = sheet.data().unwrap();
        for y in [96, 288] {
            for x in [96, 288, 480, 672, 864] {
                let index = (960 * y + x) * 4;
                assert_eq!(pixels[index + 3], 255);
            }
        }
        if let Some(path) = std::env::var_os("HOTDOG_CONTACT_SHEET") {
            for p in pixels.as_chunks_mut::<4>().0 {
                p.swap(0, 2)
            }
            tiny_skia::PixmapRef::from_bytes(&pixels, 960, 384)
                .unwrap()
                .save_png(path)
                .unwrap();
        }
    }
    #[test]
    fn jaw_is_frame_rate_independent_and_closes_in_silence() {
        let at_30 = smooth(0., 1., 1. / 30.);
        let at_60 = smooth(smooth(0., 1., 1. / 60.), 1., 1. / 60.);
        assert!((at_30 - at_60).abs() < 1e-8);
        assert_eq!(smooth(1., 0., 0.25), 0.);
        for i in 0..1200 {
            assert!((0.0..=1.0).contains(&blink(i as f64 / 60.)))
        }
    }
}
