use crate::Runtime;
use hotdog::{App, Result};
use jni::{
    objects::{JByteArray, JClass, JObject, JString, JValue},
    sys::jbyteArray,
    JNIEnv,
};
use std::{path::Path, ptr, sync::OnceLock};

static APP: OnceLock<Result<Runtime>> = OnceLock::new();

#[no_mangle]
pub extern "system" fn Java_org_animehead_xiaowei_Bridge_request(
    mut env: JNIEnv,
    _class: JClass,
    context: JObject,
    dir: JString,
    bytes: JByteArray,
) -> jbyteArray {
    let result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<jbyteArray> {
            let app = APP
                .get_or_init(|| {
                    let dir: String = env.get_string(&dir).map_err(|_| "无法读取数据目录")?.into();
                    let vm = env.get_java_vm().map_err(|_| "无法连接 Android 系统")?;
                    let context = env
                        .new_global_ref(context)
                        .map_err(|_| "Android 环境不可用")?;
                    // CPAL needs an application context for AudioManager. The process-wide
                    // context and vault live for the lifetime of this library.
                    unsafe {
                        ndk_context::initialize_android_context(
                            vm.get_java_vm_pointer().cast(),
                            context.as_raw().cast(),
                        );
                    }
                    std::mem::forget(context);
                    let class = env
                        .new_global_ref(&_class)
                        .map_err(|_| "初始化密钥服务失败")?;
                    App::with_vault(
                        Path::new(&dir),
                        Some(Box::new(move |seal, input| {
                            let err = "系统密钥库不可用，未保存更改，请解锁手机后重试";
                            let mut env = vm.attach_current_thread().map_err(|_| err)?;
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
                    .map(|app| Runtime::new(std::sync::Arc::new(app)))
                })
                .as_ref()
                .map_err(Clone::clone)?;
            let bytes = env.convert_byte_array(&bytes).map_err(|_| "无法读取输入")?;
            let reply = app.exchange(&bytes);
            Ok(env
                .byte_array_from_slice(reply.as_bytes())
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
