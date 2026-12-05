//! 网站：多多影视（https://tv.yydsys.top/，苹果 CMS 模板）
//! 参考 PanSou 插件 duoduo（MIT）。
//! 搜索方式：GET /index.php/vod/search/wd/<词>.html 取 `.module-search-item`，
//! 再进详情页（最多 12 个）从 `#download-list` 的 data-clipboard-text / 超链接里取网盘地址。

use super::super::{Hit, Site};

pub struct Duoduo;
pub static X: Duoduo = Duoduo;

const BASE: &str = "https://tv.yydsys.top";

impl Site for Duoduo {
    fn id(&self) -> &'static str {
        "duoduo"
    }
    fn name(&self) -> &'static str {
        "多多影视"
    }
    fn home(&self) -> &'static str {
        "https://tv.yydsys.top/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        super::maccms_search(BASE, q).map_err(|e| format!("多多影视搜索失败：{e}"))
    }
}
