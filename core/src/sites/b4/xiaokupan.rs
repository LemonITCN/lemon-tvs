//! 网站：小酷盘 https://xiaokupan.com/
//! 参考 PanSou 插件 xiaokupan（MIT）。
//! 搜索方式：TanStack Start 的服务端函数 `GET /_serverFn/<函数标识>?payload=<Seroval JSON>`，
//! 返回 Seroval 序列化的对象树（带 `i` 编号与 `t:4` 引用），取 result.searchResults.merged_by_type
//! 下各网盘类型的数组，每条直接带 url / password / note / datetime。
//! 函数标识随网站发版变化；原插件从入口脚本里找新标识，但网站现在首页已不暴露入口脚本，
//! 所以这里只用固定标识，失效时返回错误提示。

use super::super::{enc, Hit, Site};
use super::{get_with, with_pwd};
use serde_json::{json, Value};
use std::collections::HashMap;

pub struct Xiaokupan;
pub static X: Xiaokupan = Xiaokupan;

const BASE: &str = "https://xiaokupan.com";
const FN_ID: &str = "ffb7ba806a267ced7478dc27716e79ea729a98a801af2ac9c3647bdaca91af78";

impl Site for Xiaokupan {
    fn id(&self) -> &'static str {
        "xiaokupan"
    }
    fn name(&self) -> &'static str {
        "小酷盘"
    }
    fn home(&self) -> &'static str {
        "https://xiaokupan.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let payload = json!({
            "t": {"t": 10, "i": 0, "p": {"k": ["data"], "v": [
                {"t": 10, "i": 1, "p": {"k": ["query"], "v": [{"t": 1, "s": q}]}, "o": 0}
            ]}, "o": 0},
            "f": 63,
            "m": []
        });
        let url = format!("{BASE}/_serverFn/{FN_ID}?payload={}", enc(&payload.to_string()));
        let page = format!("{BASE}/s/{}", enc(q));
        let body = get_with(
            &url,
            &[
                ("Accept", "application/x-tss-framed, application/x-ndjson, application/json".into()),
                ("Origin", BASE.into()),
                ("Referer", page.clone()),
                ("x-tsr-serverFn", "true".into()),
            ],
        )
        .map_err(|e| format!("小酷盘搜索失败：{e}（接口标识可能已随网站更新而失效）"))?;
        let root: Value = serde_json::from_str(&body).map_err(|_| "小酷盘返回的不是 JSON（接口可能已改版）".to_string())?;
        let mut refs = HashMap::new();
        collect(&root, &mut refs);
        let d = Decoder { refs };
        let merged = d.field(&root, "result").and_then(|n| d.field(n, "searchResults")).and_then(|n| d.field(n, "merged_by_type"));
        let Some(merged) = merged else {
            return Err("小酷盘返回的数据里没有搜索结果（接口可能已改版）".into());
        };
        let keys = merged.pointer("/p/k").and_then(|k| k.as_array()).cloned().unwrap_or_default();
        let vals = merged.pointer("/p/v").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let mut out: Vec<Hit> = vec![];
        for (i, _) in keys.iter().enumerate() {
            let Some(arr) = vals.get(i).and_then(|v| d.resolve(v)) else { continue };
            let Some(items) = arr.get("a").and_then(|a| a.as_array()) else { continue };
            for it in items {
                let s = |k: &str| d.field(it, k).and_then(|n| d.string(n)).unwrap_or_default();
                let url = s("url");
                let note = s("note").split_whitespace().collect::<Vec<_>>().join(" ");
                if url.is_empty() || note.is_empty() {
                    continue;
                }
                let mut h = Hit::new(&note, &note, &page, &with_pwd(&url, &s("password")), &[]);
                h.date = s("datetime");
                if h.links.is_empty() || out.iter().any(|o| o.links[0].share_id == h.links[0].share_id) {
                    continue;
                }
                out.push(h);
            }
        }
        Ok(out)
    }
}

/// 收集所有带编号（i）的节点，供引用节点（t=4）查找
fn collect<'a>(v: &'a Value, refs: &mut HashMap<i64, &'a Value>) {
    if let Some(id) = v.get("i").and_then(|i| i.as_i64()) {
        refs.insert(id, v);
    }
    if let Some(vals) = v.pointer("/p/v").and_then(|x| x.as_array()) {
        for c in vals {
            collect(c, refs);
        }
    }
    if let Some(arr) = v.get("a").and_then(|x| x.as_array()) {
        for c in arr {
            collect(c, refs);
        }
    }
    if let Some(t) = v.get("t").filter(|t| t.is_object()) {
        collect(t, refs);
    }
}

struct Decoder<'a> {
    refs: HashMap<i64, &'a Value>,
}

impl<'a> Decoder<'a> {
    fn resolve(&self, mut v: &'a Value) -> Option<&'a Value> {
        for _ in 0..16 {
            if v.get("t").and_then(|t| t.as_i64()) != Some(4) {
                return Some(v);
            }
            let id = v.get("s").and_then(|s| s.as_i64())?;
            v = self.refs.get(&id)?;
        }
        None
    }
    fn field(&self, v: &'a Value, key: &str) -> Option<&'a Value> {
        let v = self.resolve(v)?;
        let keys = v.pointer("/p/k")?.as_array()?;
        let idx = keys.iter().position(|k| k.as_str() == Some(key))?;
        self.resolve(v.pointer("/p/v")?.as_array()?.get(idx)?)
    }
    fn string(&self, v: &'a Value) -> Option<String> {
        let v = self.resolve(v)?;
        if v.get("t").and_then(|t| t.as_i64()) != Some(1) {
            return None;
        }
        v.get("s").and_then(|s| s.as_str()).map(|s| s.trim().to_string())
    }
}
