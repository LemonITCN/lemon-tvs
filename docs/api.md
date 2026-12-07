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
                                        // 磁力：VALID 有人做种 / INVALID 无人做种 / UNKNOWN Tracker 都没回答
  "health_checked_at": null,
  "size": "1.75 GB",                    // 资源大小（种子站给的），网盘一般为空
  "seeders": 31, "leechers": 88         // 磁力的做种 / 下载中人数（向公共 Tracker 查的），没查过为 null
}
```

**下载类资源**：provider 为 `magnet`、`ed2k` 的是「下载」分区（app.info 的 providers 里 `kind` 为 `download`，网盘为 `pan`），界面上合成一个「下载」分区，按做种人数排序。
来源：频道和网站里出现的磁力 / ED2K，以及种子站 BT4G、BTDigg、Bitsearch、TorrentKitty、磁力猫（`core/src/sites/dl/`、`sites/b4/clmao.rs`）。
判活：几个公共 UDP Tracker 加上磁力链接里自带的 UDP Tracker 并发 scrape（`core/src/swarm.rs`），同一 hash 取最大值；查过 2 小时后重查。
ED2K 无法检测，照常给出。

**搜索匹配**：关键词里的每个词都要出现在资源标题里，或说明里的 #标签里；只在简介正文里提到的不算。
一条频道消息里列了多部作品（「片名 链接」逐行，或「片名」一行下面跟「夸克：链接」「百度：链接」）时，按作品拆成多条，各自的标题和说明只含自己那段。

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
| `resource.check` | `{id}` | `{id, health_status, seeders, leechers}`（seeders / leechers 只有磁力有） |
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
| `settings.get` | – | `{proxy_mode, proxy_url, result_limit, check_on_open, filter_invalid, strict_filter, update_auto_check, system_proxy, effective_proxy}`。`update_auto_check`（默认开）：启动后与之后每天自动检查一次更新；`filter_invalid`（默认开）：搜索时先检测链接；`strict_filter`（默认开）：网盘只返回检测确认有效的（失效、锁住、检测不了的都不返回）；磁力 / ED2K 不受它影响，只去掉无人做种的磁力 |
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
| `update.status` | – | UpdateInfo（不联网，见下文「自动更新」） |
| `update.check` | – | 联网检查（官网镜像与 GitHub 同时查，几秒），返回 UpdateInfo；失败时 `error` 有原因（方法本身不报错） |
| `update.download` | – | 后台下载并校验本机的安装包，立即返回 UpdateInfo；进度经事件 `update.status` |
| `update.cancel` | – | 取消下载，返回 UpdateInfo |
| `update.install` | – | `{action:"quit", version}`：替换程序已启动，**界面必须立即退出**（它等本进程退出后安装并重新打开）；或 `{action:"manual", version, path, command, message}`：deb / rpm 只下载校验，给出包管理器命令 |
| `update.dismiss` | – | 清除上次更新失败的记录（`last_result`），返回 UpdateInfo |
| `update.autostart` | – | 界面启动时调用一次：8 秒后检查一次，之后每 24 小时一次（`update_auto_check` 关闭时不查），返回 UpdateInfo |

## 事件

```json
{"type":"search.batch","search_id":"…","source":"local","items":[Resource…],"error":null}
{"type":"search.batch","search_id":"…","source":"tg:wpan8","items":[],"error":"连接超时（检查网络或代理设置）"}
{"type":"search.done","search_id":"…","count":124,"elapsed_ms":3400}
{"type":"delivery.update","delivery":{Delivery}}
{"type":"mcp.status","status":{…mcp.status…}}
{"type":"update.status","status":{…UpdateInfo…}}
```

`update.status` 在开始 / 结束检查、下载状态变化时发出，下载进度最多每 300 毫秒一次。

搜索结果默认只含检测确认有效的链接（11 种网盘匿名判活，方法见 docs/research-sources.md；有效的 6 小时内不重测）。开始搜索 12 秒内测完的先交，没测完的继续测、有效的稍后再补一批（同一 source 可能有多个 batch）；`url` 已含提取码参数（百度 / 迅雷 / 123 为 `pwd`，115 为 `password`），界面「复制链接」只复制 `url`。

同一资源可能在多个批次里出现（本地索引 + 频道），界面按 `id` 去重，后到的覆盖先到的；列表按 `updated_at` 倒序。

## 自动更新

**UpdateInfo**（`update.*` 的返回与 `update.status` 事件）

```json
{
  "current": "1.0.20",
  "latest": "1.0.21",                  // 最近一次检查到的最新正式版；没检查过或检查失败为 null
  "available": true,                   // latest 比 current 新
  "notes": "更新说明（纯文本）",
  "published_at": "2026-12-05T06:00:00Z",
  "release_url": "https://github.com/LemonITCN/lemon-tvs/releases/tag/v1.0.21",
  "source": "portal",                  // portal 官网镜像 / github
  "checking": false,
  "checked_at": "2026-12-05T06:00:00.000Z",
  "error": null,                       // 上次检查失败的原因
  "auto_check": true,
  "kind": "app_bundle",                // 安装方式：app_bundle（macOS .app）/ installer（Windows 安装版）/ portable（Windows 免安装）/ tarball（Linux tar.gz）/ deb / rpm；判断不了为 ""
  "action": "restart",                 // restart：下载后「重启并安装」；manual：deb / rpm 下载校验后给出命令
  "asset": "LemonTVs-1.0.21-macos-universal.dmg",
  "size": 12345678,
  "can_install": true,
  "reason": "",                        // 不能在线安装的原因（已是最新版本、开发版、没有写入权限、这个版本没有签名……）
  "download": {"state": "idle", "version": "", "name": "", "done": 0, "total": 0, "error": null},
                                       // state：idle / downloading / ready（已下载并校验）/ failed（error 为原因）
  "last_result": null                  // 上次更新失败时：{ok:false, from, to, at, message}，直到 update.dismiss
}
```

**来源**：同时查官网镜像 `https://product.lemonit.cn/lemon-tvs/releases/current.json` 与 GitHub Releases（`v*` 标签里版本号最大的正式版），取版本号较新的一边；一样新时用官网，官网的文件下载失败时改从 GitHub 下载同一个文件；一边查失败用另一边，官网 404 当作没有。环境变量 `LEMON_TVS_UPDATE_PORTAL=off` 关闭官网、`=<地址>` 换镜像。网络访问走设置里的代理。

**校验**：每个 Release 带 `SHA256SUMS`（`sha256sum` 格式）与 `SHA256SUMS.sig`（Ed25519 对 `SHA256SUMS` 原始字节的签名，64 字节的 base64，一行）。先下这两个文件，用编进内核的公钥 `tr42h0RyGmBkNn4GiMQbd83w+p9Uizolvh2pK9BpH14=` 验签，再下载安装包，边下边算 SHA-256，必须与清单一致。验签失败、清单里没有这个包、哈希不符都拒绝安装（不会换另一边再试）；没有签名的版本不能在线更新。下载在 `<数据目录>/update/`。

**安装**：程序是单进程，`update.install` 把命令行程序 `lemon-tvs` 拷到 `<数据目录>/update/helper-*/` 当替换程序独立启动（`lemon-tvs update-helper …`），界面随即退出；替换程序等界面退出后再核对一次安装包，然后：

| 安装方式 | 做法 |
| --- | --- |
| macOS `.app` | 挂载 DMG（不出现在访达），拷出 LemonTVs.app 到同一目录下的临时目录，要求签名完整且满足当前 .app 的签名要求（同一张证书），新版本命令行能运行且版本号对，再与当前 .app 原子交换，`open` 重新打开 |
| Windows 安装版 | 静默运行新安装包（`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS`，按当前用户安装的加 `/CURRENTUSER`），再打开 LemonTVs.exe |
| Windows 免安装版 | 解压到程序目录旁边的临时目录，检查后整个目录换掉，再打开 |
| Linux tar.gz | 解压到安装目录里的临时目录，检查后替换安装目录里的 LemonTVs 与 lemon-tvs，再打开 |
| deb / rpm | 不自动安装：`update.install` 返回 `sudo apt install …` / `sudo dnf install …` 等命令 |

不接受降级与同版本。任何一步失败都保留原程序，原因写进 `<数据目录>/logs/update.log` 与 `<数据目录>/update/last.json`，下次启动时由 `last_result` 带回，界面显示到用户关闭为止。

## MCP

- stdio：AI 客户端配置 `{"command": "<stdio_command>", "args": ["mcp"]}`。
- HTTP：界面里打开后监听 `http://127.0.0.1:<端口>/mcp`（默认 17321），请求头 `Authorization: Bearer <令牌>`；只接受本机 Host / Origin。
- 工具（26 个，含 list_sites、set_site_enabled、check_update）：search_resources、get_resource、get_link、get_delivery、list_deliveries、check_link、parse_share_links、list_channels、add_channel、remove_channel、set_channel_enabled、test_channel、reset_channels、get_settings、update_settings、list_drives、configure_drive、test_drive、search_history、clear_search_history、index_stats、clear_index、app_info、check_update（只检查，不下载安装）。
