//! Shared raster assets. Skin coordinates stay independent of the PNG resolution.
use super::{dog_svg, parts, raster, Parts, INVALID};
use hotdog::Result;
use resvg::usvg;
use serde_json::{json, Value};

const BODY: u32 = 768;
const ICON: u32 = 160;

// One 320-unit coordinate space for all three native compositors. Rasterize
// once per skin, never in a frame callback. Imported packs stay single-body.
pub fn portrait(skin: &Value) -> Result<Value> {
    static DEFAULT: std::sync::OnceLock<Result<Value>> = std::sync::OnceLock::new();
    if skin.is_null() {
        return DEFAULT.get_or_init(|| make_portrait(skin)).clone();
    }
    make_portrait(skin)
}
fn make_portrait(skin: &Value) -> Result<Value> {
    let Parts { body, eyes, mouth } = parts(skin)?;
    let icon = if skin.is_null() {
        dog_svg(false)?
    } else {
        skin["icon"].as_str().ok_or(INVALID)?.to_owned()
    };
    let mut out = json!({});
    out["png"] = raster(&body, BODY)?;
    out["icon"] = raster(&icon, ICON)?;
    out["eyes"] = json!(eyes);
    out["mouth"] = json!(mouth);
    out["builtin"] = json!(skin.is_null());
    if skin.is_null() {
        out["layers"] = dog_layers(&body)?;
    }
    Ok(out)
}

// Keep gradients, shared paths and parent transforms (notably the mirrored
// right ear). Only the built-in SVG has these group IDs.
fn dog_layers(body: &str) -> Result<Value> {
    let doc = usvg::roxmltree::Document::parse(body).map_err(|_| INVALID)?;
    let root = doc.root_element();
    let group = |id: &str| {
        root.descendants()
            .find(|n| n.attribute("id") == Some(id))
            .ok_or(INVALID)
    };
    let tail = group("pTail")?;
    let torso = tail.parent_element().ok_or(INVALID)?;
    let head = group("pBreath")?;
    let left = group("pEarLeft")?;
    let right = group("pEarRight")?;
    let mut layers = json!({});
    for (name, keep) in [
        ("tail", tail),
        ("base", torso),
        ("head", head),
        ("leftEar", left),
        ("rightEar", right),
    ] {
        let mut svg = body.to_owned();
        // Remove entire sibling subtrees, in reverse document order so that
        // original byte ranges remain valid.
        let mut remove = Vec::new();
        let mut branch = keep;
        while let Some(parent) = branch.parent_element() {
            remove.extend(
                parent
                    .children()
                    .filter(|n| n.is_element() && *n != branch && !n.has_tag_name("defs")),
            );
            branch = parent;
        }
        if keep == torso {
            remove.push(tail);
        }
        if keep == head {
            remove.extend([left, right]);
        }
        remove.sort_unstable_by_key(|n| std::cmp::Reverse(n.range().start));
        for node in remove {
            svg.replace_range(node.range(), "");
        }
        layers[name] = raster(&svg, BODY)?;
    }
    Ok(layers)
}
