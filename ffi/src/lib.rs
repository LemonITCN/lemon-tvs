//! C 接口：见 include/lemon_tvs.h 与 docs/api.md。

use serde_json::{json, Value};
use std::ffi::{c_char, c_void, CStr, CString};

fn out(v: Value) -> *mut c_char {
    CString::new(v.to_string()).unwrap_or_else(|_| CString::new("{\"ok\":false,\"error\":\"nul\"}").unwrap()).into_raw()
}

fn wrap(r: Result<Value, String>) -> *mut c_char {
    match r {
        Ok(v) => out(json!({"ok": true, "result": v})),
        Err(e) => out(json!({"ok": false, "error": e})),
    }
}

unsafe fn text(p: *const c_char) -> Option<String> {
    if p.is_null() {
        None
    } else {
        Some(CStr::from_ptr(p).to_string_lossy().into_owned())
    }
}

/// # Safety
/// `data_dir` 为 NULL 或以 NUL 结尾的 UTF-8 字符串
#[no_mangle]
pub unsafe extern "C" fn ltv_init(data_dir: *const c_char) -> *mut c_char {
    let dir = text(data_dir).filter(|s| !s.is_empty()).map(std::path::PathBuf::from);
    wrap(lemon_tvs_core::init(dir.as_deref()).and_then(|c| c.call("app.info", &json!({}))))
}

/// # Safety
/// 参数为 NULL 或以 NUL 结尾的 UTF-8 字符串
#[no_mangle]
pub unsafe extern "C" fn ltv_call(method: *const c_char, params: *const c_char) -> *mut c_char {
    let Some(core) = lemon_tvs_core::get() else { return wrap(Err("内核还没有初始化".into())) };
    let method = text(method).unwrap_or_default();
    let params: Value = match text(params) {
        None => json!({}),
        Some(s) if s.trim().is_empty() => json!({}),
        Some(s) => match serde_json::from_str(&s) {
            Ok(v) => v,
            Err(e) => return wrap(Err(format!("参数不是合法 JSON：{e}"))),
        },
    };
    wrap(core.call(&method, &params))
}

/// # Safety
/// `s` 必须是本库返回的字符串，或 NULL
#[no_mangle]
pub unsafe extern "C" fn ltv_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

type Callback = extern "C" fn(*const c_char, *mut c_void);

/// # Safety
/// `ctx` 由调用方保证在回调期间有效
#[no_mangle]
pub unsafe extern "C" fn ltv_set_event_callback(cb: Option<Callback>, ctx: *mut c_void) {
    let Some(core) = lemon_tvs_core::get() else { return };
    match cb {
        None => core.set_event_sink(None),
        Some(f) => {
            let ctx = ctx as usize;
            core.set_event_sink(Some(Box::new(move |ev: &Value| {
                if let Ok(s) = CString::new(ev.to_string()) {
                    f(s.as_ptr(), ctx as *mut c_void);
                }
            })));
        }
    }
}

#[no_mangle]
pub extern "C" fn ltv_version() -> *const c_char {
    static V: std::sync::OnceLock<CString> = std::sync::OnceLock::new();
    V.get_or_init(|| CString::new(lemon_tvs_core::VERSION).unwrap()).as_ptr()
}
