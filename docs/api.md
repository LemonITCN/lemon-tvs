# 内核接口（三端界面 / 命令行 / MCP 共用）

所有业务逻辑都在 Rust 内核 `core/`。界面只负责原生绘制，统一通过「方法名 + JSON 参数 → JSON 结果」调用内核：

| 调用方 | 方式 |
| --- | --- |
| macOS（Swift） | 静态库 `liblemon_tvs_core.a` + 头文件 `ffi/include/lemon_tvs.h` |
| Windows（C#） | `lemon_tvs_core.dll`，P/Invoke 同一组 C 函数 |
| Linux（GTK4 + Rust） | 直接依赖 `lemon-tvs-core` crate，调用 `core.call(method, &params)` 与 `core.set_event_sink(...)` |
| 命令行 / MCP | `lemon-tvs` 程序（`cli/`），与界面共用同一个数据目录 |

## C 接口（ffi/include/lemon_tvs.h）

```c
typedef void (*ltv_event_cb)(const char *event_json, void *ctx);
char *ltv_init(const char *data_dir);            // NULL = 系统默认目录
char *ltv_call(const char *method, const char *params_json);
void  ltv_free(char *s);
void  ltv_set_event_callback(ltv_event_cb cb, void *ctx);
const char *ltv_version(void);
```

- `ltv_init` / `ltv_call` 返回 `{"ok":true,"result":…}` 或 `{"ok":false,"error":"中文错误信息"}`，用完 `ltv_free`。
- 线程安全。访问网络的方法会阻塞（几秒到几十秒），**界面必须在后台线程调用**，结果切回主线程再更新界面。
- 事件回调在内核工作线程上触发，`event_json` 只在回调期间有效（要先复制）。
- 启动顺序：`ltv_init(NULL)` → `ltv_set_event_callback(...)` → `ltv_call("mcp.autostart", "{}")`。

默认数据目录：macOS `~/Library/Application Support/LemonTVs`，Windows `%APPDATA%\LemonTVs`，Linux `$XDG_DATA_HOME/lemon-tvs`（默认 `~/.local/share/lemon-tvs`）。环境变量 `LEMON_TVS_DATA_DIR` 可覆盖。

## 数据结构

**Resource**（搜索结果 / 资源详情）

```json
{
  "id": "09b1a7fce6c2a3121cec304a83",
  "title": "凡人修仙传 年番4（2026）4K 高码率 S01E01 - E202",
  "note": "消息原文（多行）",
  "url": "https://pan.quark.cn/s/b5578950b8ac",
  "password": "",                       // 提取码，可能为空
  "provider": "quark",                  // 见 app.info 的 providers
  "share_id": "b5578950b8ac",
  "source": "tg:Quark_Movies",          // local / tg:<频道> / site:<网站 id>
  "source_url": "https://t.me/Quark_Movies/1234",
  "discovered_at": "2026-12-05T06:00:00.000Z",
  "updated_at": "2026-12-05T06:00:00.000Z",
  "health_status": "VALID",             // VALID 可用 / INVALID 失效 / LOCKED 需要或提取码不对 / UNKNOWN 未检测或检测不了
  "health_checked_at": null
}
```

**Delivery**（获取链接 / 转存）

```json
{
  "id": "direct-<资源id>" ,             // 直接给原始链接时以 direct- 开头；转存时是 uuid
  "resource_id": "…",
  "status": "READY",                    // RUNNING / READY / FAILED / PENDING（结果不确定，不会自动重试）
  "url": "https://…", "password": "…",
  "message": "原始分享链接",
  "created_at": "…"
}
```

## 方法

| 方法 | 参数 | 结果 |
| --- | --- | --- |
| `app.info` | – | `{name, name_en, version, data_dir, providers:[{id,name,full_name,color}], mcp_http}` |
| `search.start` | `{query, providers?:[id]}` | `{search_id}`；结果通过事件 `search.batch` / `search.done` 陆续返回 |
| `search.cancel` | `{search_id}` | `{ok}`（取消后不再有该搜索的事件） |
| `search` | `{query, providers?, limit?}` | 阻塞式：`{query,total,items:[Resource],sources:[{source,count,error}]}` |
| `resource.get` | `{id}` | Resource |
| `resource.check` | `{id}` | `{id, health_status}` |
| `link.get` | `{id, wait?, timeout?}` | Delivery。该网盘配置并启用了自己的账号时开始转存（`RUNNING`），完成后发 `delivery.update` 事件；否则立即 `READY` 并给原始链接 |
| `delivery.get` | `{id}` | Delivery |
| `delivery.list` | `{limit?}` | `[Delivery]` |
| `link.parse` | `{text}` | `{links:[{provider,provider_name,url,password,share_id}]}` |
| `qr.encode` | `{text}` | `{size, rows:["0101…", …]}`，`1` 为深色模块；界面自己画（四周留 4 格白边） |
| `channels.list` | – | `[{id,name,enabled,last_synced,last_error,resource_count}]` |
| `channels.add` | `{id, name?}` | 频道列表。`id` 接受 `QuarkFree` / `@QuarkFree` / `https://t.me/QuarkFree` |
| `channels.remove` | `{id}` | 频道列表 |
| `channels.set_enabled` | `{id, enabled}` | 频道列表 |
| `channels.test` | `{id}` | `{ok:true,resources}` 或 `{ok:false,error}` |
| `channels.reset` | – | 恢复默认频道后的列表 |
| `settings.get` | – | `{proxy_mode, proxy_url, result_limit, check_on_open, filter_invalid, strict_filter, system_proxy, effective_proxy}`。`filter_invalid`（默认开）：搜索时先检测链接；`strict_filter`（默认开）：只返回检测确认有效的（失效、锁住、检测不了的磁力 / ED2K 都不返回） |
| `settings.set` | 上面任意可写字段 | 新设置。`proxy_mode`：`system` 跟随系统 / `none` 不用代理 / `custom` 用 `proxy_url` |
| `drives.list` | – | `[{provider,name,enabled,configured,active,folder,folder_hint,fields:[{key,set}]}]`（凭据本身永不返回） |
| `drives.set` | `{provider, enabled?, folder?, cookie?, client_id?, device_id?, refresh_token?}` | drives.list。字段不传 = 不改；传空字符串 = 清除 |
| `drives.test` | `{provider}` | `{ok, account}`，失败走 error |
| `sites.list` | – | `[{id,name,home,enabled}]` 网站来源 |
| `sites.set_enabled` | `{id, enabled}` | sites.list |
| `history.list` | `{limit?}` | `[{keyword,count,last_searched}]` |
| `history.clear` | `{keyword?}` | `{ok}` |
| `index.stats` | – | `{total, by_provider:[{provider,count}]}` |
| `index.clear` | – | `{removed}` |
| `mcp.status` | – | `{enabled,running,port,url,token,stdio_command}` |
| `mcp.start` | `{port?}` | mcp.status（会记住，下次启动 `mcp.autostart` 自动打开） |
| `mcp.stop` | – | mcp.status |
| `mcp.reset_token` | – | mcp.status |
| `mcp.autostart` | – | mcp.status |

## 事件

```json
{"type":"search.batch","search_id":"…","source":"local","items":[Resource…],"error":null}
{"type":"search.batch","search_id":"…","source":"tg:wpan8","items":[],"error":"连接超时（检查网络或代理设置）"}
{"type":"search.done","search_id":"…","count":124,"elapsed_ms":3400}
{"type":"delivery.update","delivery":{Delivery}}
{"type":"mcp.status","status":{…mcp.status…}}
```

搜索结果默认只含检测确认有效的链接（11 种网盘匿名判活，方法见 docs/research-sources.md；有效的 6 小时内不重测）。开始搜索 12 秒内测完的先交，没测完的继续测、有效的稍后再补一批（同一 source 可能有多个 batch）；`url` 已含提取码参数（百度 / 迅雷 / 123 为 `pwd`，115 为 `password`），界面「复制链接」只复制 `url`。

同一资源可能在多个批次里出现（本地索引 + 频道），界面按 `id` 去重，后到的覆盖先到的；列表按 `updated_at` 倒序。

## MCP

- stdio：AI 客户端配置 `{"command": "<stdio_command>", "args": ["mcp"]}`。
- HTTP：界面里打开后监听 `http://127.0.0.1:<端口>/mcp`（默认 17321），请求头 `Authorization: Bearer <令牌>`；只接受本机 Host / Origin。
- 工具（25 个，含 list_sites、set_site_enabled）：search_resources、get_resource、get_link、get_delivery、list_deliveries、check_link、parse_share_links、list_channels、add_channel、remove_channel、set_channel_enabled、test_channel、reset_channels、get_settings、update_settings、list_drives、configure_drive、test_drive、search_history、clear_search_history、index_stats、clear_index、app_info。
