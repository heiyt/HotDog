mod portrait;
use hotdog::Result;
pub use portrait::portrait;
use resvg::{tiny_skia, usvg};
use serde_json::{json, Value};
use std::path::Path;
pub const DOG: &str = include_str!("../../ui/puppy.svg");
pub const INVALID: &str = "形象包无效，请检查 character.json、body.svg 和 icon.svg";
pub fn anchor(v: &Value) -> Result<[f32; 3]> {
    let a = v.as_array().filter(|x| x.len() == 3).ok_or(INVALID)?;
    let mut result = [0.; 3];
    for (i, target) in result.iter_mut().enumerate() {
        *target = a[i].as_f64().ok_or(INVALID)? as f32;
        if !(if i < 2 { 0.0..=320.0 } else { 0.25..=2.0 }).contains(target) {
            return Err(INVALID.into());
        }
    }
    Ok(result)
}
pub fn check(text: &str) -> Result<()> {
    if text.len() > 131072 || text.contains("<!") || text.contains("<?") {
        return Err(INVALID.into());
    }
    let doc = usvg::roxmltree::Document::parse(text).map_err(|_| INVALID)?;
    if doc.root_element().attribute("viewBox") != Some("0 0 320 320") {
        return Err(INVALID.into());
    }
    for (i, n) in doc.descendants().filter(|n| n.is_element()).enumerate() {
        if i >= 1000
            || !matches!(
                n.tag_name().name(),
                "svg"
                    | "defs"
                    | "g"
                    | "path"
                    | "circle"
                    | "ellipse"
                    | "rect"
                    | "line"
                    | "polygon"
                    | "polyline"
                    | "linearGradient"
                    | "radialGradient"
                    | "stop"
                    | "title"
                    | "desc"
            )
        {
            return Err(INVALID.into());
        }
        for a in n.attributes() {
            if matches!(a.name(), "href" | "src" | "style")
                || a.name().starts_with("on")
                || (a.value().contains("url(") && !a.value().starts_with("url(#"))
            {
                return Err(INVALID.into());
            }
        }
    }
    Ok(())
}
pub fn import(dir: &Path) -> Result<Value> {
    let read = |name: &str| -> Result<String> {
        let path = dir.join(name);
        let m = path
            .symlink_metadata()
            .map_err(|_| format!("找不到 {name}"))?;
        if !m.is_file() || m.len() > 131072 {
            return Err(INVALID.into());
        }
        std::fs::read_to_string(path).map_err(|_| INVALID.into())
    };
    let rig: Value = serde_json::from_str(&read("character.json")?).map_err(|_| INVALID)?;
    Ok(json!({"rig":rig,"body":read("body.svg")?,"icon":read("icon.svg")?}))
}

use base64::{engine::general_purpose::STANDARD, Engine};
struct Parts {
    body: String,
    eyes: [f32; 3],
    mouth: [f32; 3],
}
// Strip expression nodes by XML identity, independent of SVG formatting.
// The icon keeps the original neutral face. The body never bakes in eyes or lips.
fn dog_svg(body: bool) -> Result<String> {
    let doc = usvg::roxmltree::Document::parse(DOG).map_err(|_| INVALID)?;
    let mut svg = DOG.to_string();
    for node in doc
        .descendants()
        .filter(|n| n.is_element())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let cue = node
            .attribute("class")
            .is_some_and(|c| c.split_whitespace().any(|v| v == "pCue"));
        if cue || (body && matches!(node.attribute("id"), Some("pEyes" | "pMouth"))) {
            svg.replace_range(node.range(), "");
        }
    }
    Ok(svg)
}
fn parts(skin: &Value) -> Result<Parts> {
    let (body, eyes, mouth) = if skin.is_null() {
        (dog_svg(true)?, [160., 137., 1.], [160., 177., 1.])
    } else {
        let b = skin["body"].as_str().ok_or(INVALID)?;
        check(b)?;
        let icon = skin["icon"].as_str().ok_or(INVALID)?;
        check(icon)?;
        let rig = &skin["rig"];
        if rig["version"] != 1
            || rig["name"]
                .as_str()
                .is_none_or(|n| n.is_empty() || n.chars().count() > 32)
        {
            return Err(INVALID.into());
        }
        (b.to_string(), anchor(&rig["eyes"])?, anchor(&rig["mouth"])?)
    };
    Ok(Parts { body, eyes, mouth })
}

pub fn frame(skin: &Value, mood: &str, open: u64) -> Result<Value> {
    if skin.is_null() && matches!(mood, "neutral" | "icon" | "") && open == 0 {
        return png(&dog_svg(false)?);
    }
    let Parts {
        mut body,
        eyes,
        mouth,
    } = parts(skin)?;
    if mood == "icon" && !skin.is_null() {
        return png(skin["icon"].as_str().ok_or(INVALID)?);
    }
    body.truncate(body.rfind("</svg>").ok_or(INVALID)?);
    let group = |[x, y, r]: [f32; 3]| {
        format!(
            "<g transform='translate({x} {y}) scale({r})' stroke-linecap='round' fill='#44252c'>"
        )
    };
    body.push_str(&group(eyes));
    for x in [-46_i32, 46] {
        body.push_str(&format!("<g transform='translate({x} 0)'>"));
        if matches!(mood, "blink" | "happy" | "sleepy") || (mood == "playful" && x > 0) {
            let h = if mood == "happy" { -14 } else { 10 };
            body.push_str(&format!(
                "<path d='M-11 0 Q0 {h} 11 0' stroke='#44252c' stroke-width='5' fill='none'/>"
            ));
        } else {
            let h = match mood {
                "sad" | "comfort" => -8,
                "angry" => 8,
                _ => 0,
            } * x.signum();
            body.push_str(&format!("<circle r='13'/><circle cx='-4' cy='-5' r='5' fill='white'/><circle cx='5' cy='4' r='2' fill='white'/><path d='M-9 {}L9 {}' stroke='#44252c' stroke-width='4'/>",-25+h,-25-h));
        }
        body.push_str("</g>");
    }
    body.push_str("</g>");
    body.push_str(&group(mouth));
    if open > 0 || mood == "surprised" {
        let h = 6 + 5 * open.min(2);
        body.push_str(&format!(
            "<ellipse cy='{h}' rx='15' ry='{h}'/><ellipse cy='{}' rx='8' ry='4' fill='#ff8995'/>",
            h * 2 - 5
        ));
    } else {
        body.push_str("<path d='M-19 -2Q-10 9 0 -2Q10 9 19 -2' stroke='#522829' fill='none' stroke-width='4'/>");
    }
    body.push_str("</g></svg>");
    png(&body)
}
fn png(text: &str) -> Result<Value> {
    let mut out = json!({});
    out["png"] = raster(text, 480)?;
    Ok(out)
}

fn raster(text: &str, side: u32) -> Result<Value> {
    // Some SVG editors export a rectangular page around a square viewBox.
    // Let the rig's viewBox define the viewport, otherwise the picture gets
    // letterboxed while the eye and mouth coordinates still span 320 units.
    let doc = usvg::roxmltree::Document::parse(text).map_err(|_| INVALID)?;
    let mut source = std::borrow::Cow::Borrowed(text);
    for attr in doc.root_element().attributes().rev() {
        if matches!(attr.name(), "width" | "height") {
            source.to_mut().replace_range(attr.range(), "");
        }
    }
    let tree = usvg::Tree::from_str(&source, &Default::default()).map_err(|_| INVALID)?;
    let mut pixels = tiny_skia::Pixmap::new(side, side).ok_or(INVALID)?;
    let scale = side as f32;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale / tree.size().width(), scale / tree.size().height()),
        &mut pixels.as_mut(),
    );
    Ok(Value::String(
        STANDARD.encode(pixels.encode_png().map_err(|_| INVALID)?),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn static_portrait_preserves_anchors() {
        let dog = portrait(&Value::Null).unwrap();
        assert_eq!(dog["builtin"], true);
        let bitmap = |data: &Value| {
            tiny_skia::Pixmap::decode_png(&STANDARD.decode(data.as_str().unwrap()).unwrap())
                .unwrap()
        };
        let full = bitmap(&dog["png"]);
        assert_eq!(bitmap(&dog["icon"]).width(), 160);
        let mut image = tiny_skia::Pixmap::new(full.width(), full.height()).unwrap();
        for name in ["tail", "base", "head", "leftEar", "rightEar"] {
            let layer = bitmap(&dog["layers"][name]);
            assert!(
                layer.pixels().iter().any(|p| p.alpha() > 128),
                "empty {name}"
            );
            image.draw_pixmap(
                0,
                0,
                layer.as_ref(),
                &Default::default(),
                Default::default(),
                None,
            );
        }
        let mismatches = full
            .pixels()
            .iter()
            .zip(image.pixels())
            .filter(|(a, b)| a.alpha().abs_diff(b.alpha()) > 5)
            .count();
        assert!(mismatches < 32, "{mismatches} missing pixels");
        assert_eq!(dog["eyes"], json!([160., 137., 1.]));
        assert_eq!(dog["mouth"], json!([160., 177., 1.]));
        assert!(dog["png"] != frame(&Value::Null, "neutral", 0).unwrap()["png"]);
        let mut cat = import(Path::new("../characters/薄荷猫")).unwrap();
        let p = portrait(&cat).unwrap();
        assert_eq!(p["builtin"], false);
        assert!(p.get("layers").is_none());
        assert_eq!(p["eyes"][1], 146.);
        assert_eq!(p["mouth"][1], 181.);
        let source =
            cat["body"]
                .as_str()
                .unwrap()
                .replacen("<svg ", "<svg width='640' height='360' ", 1);
        cat["body"] = json!(source);
        let wide = portrait(&cat).unwrap();
        assert!(wide["png"] == p["png"]);
        cat["rig"]["mouth"] = json!([160, 321, 1]);
        assert!(portrait(&cat).is_err());
    }
    #[test]
    fn render_skins_and_phonemes() {
        let skin = import(Path::new("../characters/薄荷猫")).unwrap();
        for s in [&Value::Null, &skin] {
            let neutral = frame(s, "neutral", 0).unwrap();
            for (mood, open) in [("blink", 0), ("happy", 0), ("surprised", 2), ("neutral", 1)] {
                let image = frame(s, mood, open).unwrap();
                assert_ne!(image["png"].as_str().unwrap().len(), 0);
                assert!(image != neutral);
            }
        }
        assert!(check("<svg viewBox=\"0 0 320 320\"><image href=\"file:///x\"/></svg>").is_err());
    }
}
