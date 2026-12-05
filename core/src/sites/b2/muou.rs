//! 网站：木偶影视（https://666.666291.xyz，苹果 CMS 模板；原 www.muoua.top、333.333291.xyz 已连不上）
//! 参考 PanSou 插件 muou（MIT）。
//! 搜索方式：GET /index.php/vod/search/wd/<词>.html 取 `.module-search-item`，
//! 再进详情页（最多 12 个）从 `#download-list` 的 data-clipboard-text / 超链接里取网盘地址。

use super::super::{Hit, Site};

pub struct Muou;
pub static X: Muou = Muou;

const BASE: &str = "https://666.666291.xyz";

impl Site for Muou {
    fn id(&self) -> &'static str {
        "muou"
    }
    fn name(&self) -> &'static str {
        "木偶影视"
    }
    fn home(&self) -> &'static str {
        "https://666.666291.xyz/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        super::maccms_search(BASE, q).map_err(|e| format!("木偶影视搜索失败：{e}"))
    }
}
