//! 内核桥：后台线程调用 `Core::call`，结果回主线程；内核事件转发到主线程的监听者。

use gtk::glib;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

type Listener = Rc<dyn Fn(&Value)>;

thread_local! {
    static LISTENERS: RefCell<Vec<(u32, Listener)>> = const { RefCell::new(Vec::new()) };
    static NEXT: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

pub fn init() -> Result<(), String> {
    lemon_tvs_core::init(None).map(|_| ())
}

fn core() -> &'static lemon_tvs_core::Core {
    lemon_tvs_core::get().expect("内核未初始化")
}

/// 同步调用（只用于不访问网络、立即返回的方法，例如 app.info）
pub fn call_now(method: &str, params: Value) -> Result<Value, String> {
    core().call(method, &params)
}

/// 后台线程调用，结果在主线程交给 `done`
pub fn call(method: &str, params: Value, done: impl FnOnce(Result<Value, String>) + 'static) {
    let (tx, rx) = async_channel::bounded::<Result<Value, String>>(1);
    let m = method.to_string();
    std::thread::Builder::new()
        .name(format!("call {m}"))
        .spawn(move || {
            let r = core().call(&m, &params);
            let _ = tx.send_blocking(r);
        })
        .expect("无法创建线程");
    glib::spawn_future_local(async move {
        let r = rx.recv().await.unwrap_or_else(|_| Err("内核调用中断".into()));
        done(r);
    });
}

/// 注册内核事件监听（主线程），返回编号
pub fn listen(f: impl Fn(&Value) + 'static) -> u32 {
    let id = NEXT.with(|n| {
        let v = n.get();
        n.set(v + 1);
        v
    });
    LISTENERS.with(|l| l.borrow_mut().push((id, Rc::new(f))));
    id
}

/// 事件回调在内核工作线程上触发：复制一份经通道送回主线程再分发
pub fn start_events() {
    let (tx, rx) = async_channel::unbounded::<Value>();
    core().set_event_sink(Some(Box::new(move |ev: &Value| {
        let _ = tx.try_send(ev.clone());
    })));
    glib::spawn_future_local(async move {
        while let Ok(ev) = rx.recv().await {
            let ls: Vec<Listener> = LISTENERS.with(|l| l.borrow().iter().map(|(_, f)| f.clone()).collect());
            for f in ls {
                f(&ev);
            }
        }
    });
}
