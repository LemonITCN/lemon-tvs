//! 网站来源第 1 组。每个网站一个文件：`mod <id>;`，再把 `&<id>::X` 加进 SITES。

use super::Site;

pub static SITES: &[&dyn Site] = &[];
