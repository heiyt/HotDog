use super::{Action, Change};
use alsa::mixer::{Mixer, SelemChannelId, SelemId};
use hotdog::Result;
use std::fs;
pub fn perform(action: Action) -> Result<String> {
    if let Action::Light(change) = action {
        return brightness(change);
    }
    let mixer =
        Mixer::new("default", false).map_err(|e| format!("无法打开默认 ALSA 混音器 · {e}"))?;
    let err = |e: alsa::Error| e.to_string();
    for name in ["Master", "Speaker", "PCM", "Headphone"] {
        let Some(control) = mixer.find_selem(&SelemId::new(name, 0)) else {
            continue;
        };
        let ch = SelemChannelId::FrontLeft;
        if !control.has_playback_channel(ch) {
            continue;
        }
        match action {
            Action::Mute(mute) if control.has_playback_switch() => {
                control
                    .set_playback_switch_all(i32::from(!mute))
                    .map_err(err)?;
                return Ok(if control.get_playback_switch(ch).map_err(err)? == 0 {
                    "当前已静音"
                } else {
                    "当前未静音"
                }
                .into());
            }
            Action::Volume(change) if control.has_playback_volume() => {
                let (min, max) = control.get_playback_volume_range();
                if max <= min {
                    continue;
                }
                let read = || {
                    control
                        .get_playback_volume(ch)
                        .map(|v| ((v - min) * 100 / (max - min)) as i32)
                        .map_err(err)
                };
                let target = change.target(read()?, 0);
                control
                    .set_playback_volume_all(min + (max - min) * target as i64 / 100)
                    .map_err(err)?;
                return Ok(format!("{name} 音量 {}%", read()?));
            }
            _ => {}
        }
    }
    Err("默认声卡没有可用的播放混音控件".into())
}
fn brightness(change: Change) -> Result<String> {
    let mut screens = fs::read_dir("/sys/class/backlight")
        .map_err(|_| "没有背光设备")?
        .flatten();
    let path = screens.next().ok_or("未发现可调背光")?.path();
    if screens.next().is_some() {
        return Err("发现多个背光设备，未调整".into());
    }
    let read = |name: &str| {
        fs::read_to_string(path.join(name))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .ok_or("无法读取屏幕背光")
    };
    let max = read("max_brightness")? as u64;
    if max == 0 {
        return Err("屏幕背光范围无效".into());
    }
    let value = || read("brightness").map(|v| ((v as u64 * 100 + max / 2) / max) as i32);
    let raw = ((max * change.target(value()?, 5) as u64 + 50) / 100).max(1);
    fs::write(path.join("brightness"), raw.to_string())
        .map_err(|_| "当前用户无法写入背光设备，请检查该设备权限")?;
    Ok(format!("屏幕亮度 {}%", value()?))
}
