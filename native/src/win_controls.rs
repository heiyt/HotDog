use super::{Action, Change};
use hotdog::Result;
use windows::Win32::{
    Devices::Display::*,
    Foundation::POINT,
    Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY},
    Media::Audio::{Endpoints::IAudioEndpointVolume, *},
    System::Com::*,
};

pub fn perform(action: Action) -> Result<String> {
    if let Action::Light(change) = action {
        return brightness(change);
    }
    // Each approved operation gets its own COM apartment on the worker.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let result = volume(action);
        CoUninitialize();
        result.map_err(|e| format!("无法调节 Windows 默认输出 · {e}"))
    }
}
unsafe fn volume(action: Action) -> windows::core::Result<String> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let endpoint: IAudioEndpointVolume = devices
        .GetDefaultAudioEndpoint(eRender, eMultimedia)?
        .Activate(CLSCTX_ALL, None)?;
    match action {
        Action::Mute(mute) => {
            endpoint.SetMute(mute, std::ptr::null())?;
            Ok(if endpoint.GetMute()?.as_bool() {
                "当前已静音"
            } else {
                "当前未静音"
            }
            .into())
        }
        Action::Volume(change) => {
            let current = (endpoint.GetMasterVolumeLevelScalar()? * 100.).round() as i32;
            endpoint.SetMasterVolumeLevelScalar(
                change.target(current, 0) as f32 / 100.,
                std::ptr::null(),
            )?;
            Ok(format!(
                "系统音量 {:.0}%{}",
                endpoint.GetMasterVolumeLevelScalar()? * 100.,
                if endpoint.GetMute()?.as_bool() {
                    " · 仍处于静音"
                } else {
                    ""
                }
            ))
        }
        _ => unreachable!(),
    }
}
fn brightness(change: Change) -> Result<String> {
    const FAIL: &str = "主显示器不支持 DDC/CI 亮度调节，或未开启该功能";
    // Only operate on an unambiguous primary physical monitor.
    unsafe {
        let screen = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(screen, &mut count).map_err(|_| FAIL)?;
        if count != 1 {
            return Err(FAIL.into());
        }
        let mut monitors = [PHYSICAL_MONITOR::default()];
        GetPhysicalMonitorsFromHMONITOR(screen, &mut monitors).map_err(|_| FAIL)?;
        let handle = monitors[0].hPhysicalMonitor;
        let read = || {
            let (mut min, mut cur, mut max) = (0, 0, 0);
            if GetMonitorBrightness(handle, &mut min, &mut cur, &mut max) == 0
                || max <= min
                || !(min..=max).contains(&cur)
            {
                return Err(FAIL.to_string());
            }
            Ok((
                min,
                max,
                ((cur - min) as f64 * 100. / (max - min) as f64).round() as i32,
            ))
        };
        let result = read().and_then(|(min, max, current)| {
            let raw =
                min + ((max - min) as f64 * change.target(current, 5) as f64 / 100.).round() as u32;
            if SetMonitorBrightness(handle, raw) == 0 {
                return Err(FAIL.into());
            }
            let (_, _, actual) = read()?;
            Ok(format!("主屏幕亮度 {actual}%"))
        });
        let _ = DestroyPhysicalMonitors(&monitors);
        result
    }
}
