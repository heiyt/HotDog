use super::Runtime;
use hotdog::App;
use std::{
    ffi::{c_char, CStr, CString},
    path::Path,
    sync::{Arc, OnceLock},
};
static CORE: OnceLock<hotdog::Result<Runtime>> = OnceLock::new();

// All buffers returned across this ABI are owned by Rust until hotdog_free.
#[no_mangle]
unsafe extern "C" fn hotdog_call(dir: *const c_char, request: *const c_char) -> *mut c_char {
    let out = std::panic::catch_unwind(|| {
        let core = CORE.get_or_init(|| {
            let path = Path::new(CStr::from_ptr(dir).to_str().map_err(|_| "目录编码无效")?);
            let app = App::new(path)?.with_device_requests(crate::device::Broker::new(path));
            Ok(Runtime::new(Arc::new(app)))
        });
        match core {
            Ok(runtime) => runtime.exchange(CStr::from_ptr(request).to_bytes()),
            Err(e) => serde_json::json!({"error":e}).to_string(),
        }
    })
    .unwrap_or_else(|_| r#"{"error":"无法初始化热狗"}"#.into());
    CString::new(out).unwrap().into_raw()
}
#[no_mangle]
unsafe extern "C" fn hotdog_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr));
    }
}
#[no_mangle]
extern "C" fn hotdog_close() {
    let _ = std::panic::catch_unwind(|| {
        if let Some(Ok(rt)) = CORE.get() {
            rt.shutdown()
        }
    });
}
