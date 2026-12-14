//! Android WebView bindings.
mod mobile;
#[path = "../../src/seed/protocol.rs"]
mod protocol;
use hotdog::{App, Result};
use jni::{
    objects::{JByteArray, JClass, JString, JValue},
    sys::jbyteArray,
    JNIEnv,
};
use std::{path::Path, ptr, sync::OnceLock};

static APP: OnceLock<Result<App>> = OnceLock::new();

// This library also builds on desktop hosts for tests and static analysis.
// Keep the Android resolver with this bridge, independent of the build host.
#[cfg(not(test))]
fn addresses() -> Result<Vec<std::net::SocketAddr>> {
    use std::net::ToSocketAddrs;
    ("openspeech.bytedance.com", 443)
        .to_socket_addrs()
        .map(Iterator::collect)
        .map_err(|_| "无法解析豆包语音地址，请检查网络".into())
}

#[no_mangle]
pub extern "system" fn Java_org_animehead_xiaowei_MainActivity_request(
    mut env: JNIEnv,
    _class: JClass,
    dir: JString,
    route: JString,
    bytes: JByteArray,
) -> jbyteArray {
    let result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<jbyteArray> {
            let route: String = env.get_string(&route).map_err(|_| "无法读取操作")?.into();
            let app = APP
                .get_or_init(|| {
                    let dir: String = env.get_string(&dir).map_err(|_| "无法读取数据目录")?.into();
                    let vm = env.get_java_vm().map_err(|_| "无法连接 Android 系统")?;
                    let class = env
                        .new_global_ref(&_class)
                        .map_err(|_| "初始化密钥服务失败")?;
                    App::with_vault(
                        Path::new(&dir),
                        Some(Box::new(move |seal, input| {
                            let err = "系统密钥库不可用，未保存更改，请解锁手机后重试";
                            let mut env = vm.get_env().map_err(|_| err)?;
                            let bytes = env.byte_array_from_slice(input).map_err(|_| err)?;
                            let out = env.call_static_method(
                                &class,
                                "protectKeys",
                                "(Z[B)[B",
                                &[JValue::Bool(seal as u8), JValue::Object(&bytes)],
                            );
                            if env.exception_check().unwrap_or(false) {
                                let _ = env.exception_clear();
                                return Err(err.into());
                            }
                            let out = out.and_then(|val| val.l()).map_err(|_| err)?;
                            if out.is_null() {
                                return Err(err.into());
                            }
                            env.convert_byte_array(JByteArray::from(out))
                                .map_err(|_| err.into())
                        })),
                    )
                })
                .as_ref()
                .map_err(Clone::clone)?;
            let bytes = env.convert_byte_array(&bytes).map_err(|_| "无法读取输入")?;
            let reply = if route == "native-seed" {
                mobile::exchange(app, &bytes)?
            } else {
                app.dispatch(&format!("/api/{route}"), &bytes)?.1
            };
            Ok(env
                .byte_array_from_slice(&reply)
                .map_err(|_| "回复内容太大")?
                .into_raw())
        }))
        .unwrap_or_else(|_| Err("服务异常，请重新打开热狗".into()));
    match result {
        Ok(out) => out,
        Err(msg) => {
            let _ = env.throw_new("java/lang/IllegalStateException", msg);
            ptr::null_mut()
        }
    }
}
