# 资源来源与链接有效性调研（2026-12-05）

目的：解决「搜出来的大部分链接已失效」。两条线：

1. 尽可能多地找到资源来源；
2. 每种网盘找一个可靠的**匿名只读**判活方法，把失效链接筛干净。

所有实测都在本机完成（直连各网盘与 t.me），只发匿名只读请求：不登录、不提交表单、不转存。参考仓库克隆在
`/private/tmp/claude-501/-Users-liuri--claude-spares-spare-kr5qNi/bc287efd-f0e9-4c89-a689-cf086b39a20b/scratchpad/research/`（下文简称 `research/`）。
实测脚本在同目录上一级：`scratchpad/probe_all.py`（11 种网盘的完整判活实现，Python）、`scratchpad/probe_q.py`（带发帖日期的抽样），原始结果在 `scratchpad/survey/`。

## 摘要

- **现在大量失效的主要原因是「旧帖」**。频道最新约 20 条帖子里的链接只有 15% 失效；而 `t.me/s/<频道>?q=` 搜出来的帖子大多是旧帖，失效率是 **38%**，一年以上的旧帖是 **40%**，123 盘的旧帖高达 71%。
- 现在的 `checker.rs` 有 4 处会漏掉失效链接：
  - 阿里：失效时返回的错误码是 `NotFound.ShareLink`，不以 `ShareLink.` 开头，现在被当成「未知」放行；
  - 夸克 / UC：只调了 token 接口。token 正常但文件已删光（detail 列表为空）的情况会被判成有效，这类链接占已失效夸克链接的 23%～30%；
  - 迅雷：匿名请求被拒，现在全部是「未知」；
  - 天翼、123、115、移动、PikPak、光鸭：现在只看 404，几乎都判成「未知」。
- **这 11 种网盘都已找到匿名判活办法，并全部实测通过**：
  - 迅雷 / PikPak：匿名拿 captcha token。签名算法是公开的，token 有效 300 秒，可以复用；
  - 天翼：`getShareInfoByCodeV2` 免签名，加 `Accept: application/json` 就返回 JSON；
  - 123：新的 `/b/api/share/get`。注意 `www.123pan.com` 域名下的老接口已经 404，PanSou 和 PanCheck 用的正是这个老接口；
  - 115：`115cdn.com/webapi/share/snap`；
  - 移动云盘：AES 加密的 `getOutLinkInfoV6`；
  - 光鸭：`get_share_access_token` 加 `get_share_page_files_list`。
- 阿里有明显限流（`TooManyRequests`）。百度在提取码验证通过后，列表接口返回 `errno -21` 也表示失效。
- 频道清单：PanSou 的 111 个频道和 pansou-edge 的 143 个频道合并后共 172 个，其中 **30 个已经打不开或没有消息**，约 36 个最近只发广告、没有网盘链接，约 45 个超过两个月没更新。我们内置的 108 个频道里有 29 个属于这几类，可以下掉或降权。

---

## 一、相关开源项目清单

星数和更新日期是 2026-12-05 用 `gh api` 取的。「许可」列为 `-` 表示仓库没有声明许可证，只能看思路，不能搬代码。

| 仓库 | 星 | 最近推送 | 许可 | 类型 | 对我们有用的点 |
|---|---:|---|---|---|---|
| [fish2018/pansou](https://github.com/fish2018/pansou) | 15474 | 2026-10-12 | MIT | 搜索+**检测** | `service/check_service.go`（1588 行）**带了完整的链接检测**，覆盖 9 盘：迅雷 captcha、天翼、115、移动 AES、百度 verify+list、夸克 token+detail。状态分五档：ok / bad / locked / unsupported / uncertain，按状态分级 TTL（`ttlForState` L1133）。另外 `service/liveness.go` 记录各频道、各插件有没有产出；`service/tg_reachability.go` 在后台探测 t.me 是否可达，不可达就跳过 TG 阶段。**可以直接照搬（MIT）** |
| [Lampon/PanCheck](https://github.com/Lampon/PanCheck) | 234 | 2026-06-25 | - | 检测 | `internal/checker/*_checker.go` 覆盖 9 盘，PanSou 的检测基本和它同源；支持定时任务、Redis 缓存失效链接。无许可证，只能参考 |
| [dszz453/pansou-edge](https://github.com/dszz453/pansou-edge) | 13 | 2026-11-26 | - | 搜索+检测 | Cloudflare Workers 版。`src/checker.ts` 的注释里写了大量**实测错误码语义**：115 的 4100033 / 4100010 / 990002 / 4100012 / 4100008；123 的 5103 一个码两种含义。内置 143 个频道（`src/defaults.ts`） |
| [z7786/wenxi](https://github.com/z7786/wenxi) | 2616 | 2026-12-05 | AGPL-3.0 | 网盘解析客户端 | `lib/data/resource_link_probe.dart` 覆盖 10 盘（多了光鸭、联通沃盘）：123 用 `yun.123pan.cn/b/api/share/get`，光鸭用 `/userres/v1/` 接口，天翼加了 `checkAccessCode`。AGPL，只看思路 |
| [webhtv/webhtv](https://github.com/webhtv/webhtv) | 1993 | 2026-12-05 | GPL-3.0 | TV 客户端 | `app/.../service/DriveCheckService.java` 是 PanSou 检测逻辑的 Java 移植 |
| [fishforks/NetDiskLinkValidator](https://github.com/fishforks/NetDiskLinkValidator) | 22 | 2025-03-18 | - | 检测 | 单个 Python 文件，带一组有效 / 无效样例链接，可以当测试用例的思路来源 |
| [smloli/panCheckUrl](https://github.com/smloli/panCheckUrl) | 96 | 2026-06-11 | - | 检测 | Go 写的，只覆盖阿里、夸克、百度，较老 |
| [Silent1566/PansouAndPanCheck](https://github.com/Silent1566/PansouAndPanCheck) | 58 | 2026-09-27 | - | 代理 | 把 PanSou 搜索和 PanCheck 检测串成一个服务（先搜再筛），和我们要做的事一样 |
| [dudt/netdisk-checker-rebuild](https://github.com/dudt/netdisk-checker-rebuild) | 1 | 2026-10-27 | - | 油猴 | 网页上标注链接状态，参考价值低 |
| [WhiteSevs/TamperMonkeyScript](https://github.com/WhiteSevs/TamperMonkeyScript) | 569 | 2026-11-27 | GPL-3.0 | 油猴 | 「网盘链接识别」脚本里有每个网盘的 `checkLinkValidity.ts`，可以对照错误码 |
| [OpenListTeam/OpenList](https://github.com/OpenListTeam/OpenList) | 26004 | 2026-12-05 | AGPL-3.0 | 网盘挂载 | `drivers/pikpak_share/util.go`：PikPak 的 client_id、签名盐、captcha 流程；`drivers/123_share/util.go`：123 分享接口和签名 |
| [guhua0521/guhua-xinyue-search](https://github.com/guhua0521/guhua-xinyue-search) | 13 | 2026-08-18 | MIT | 搜索站 | `extend/netdisk/pan/GuangyaPan.php` L288-345：光鸭分享匿名接口 |
| [675061370/xinyue-search](https://github.com/675061370/xinyue-search) | 637 | 2025-12-10 | MIT | 搜索站+转存 | 多网盘转存后重新分享（`extend/netdisk/pan/*.php`） |
| [jiangrui1994/CloudSaver](https://github.com/jiangrui1994/CloudSaver) | 9499 | 2026-11-21 | MIT | 搜索+转存 | 抓 `t.me/s` 搜索，转存夸克 / 115。**没有链接检测**；新版频道配置不开源 |
| [wu529778790/panhub.shenzjd.com](https://github.com/wu529778790/panhub.shenzjd.com) | 1879 | 2026-12-03 | PolyForm 非商用 | 搜索前端 | 只开源了前端，后端闭源。有两点有价值：① `src/utils/driverPriority.ts` 里公开了线上 49290 次探活的**分盘坏链率**（天翼 79%、移动 71%、阿里 70%、迅雷 58%、UC 54%、115 53%、夸克 19%），并把这几家低活盘排到最后；② `useLinkCheck.ts`：先返回结果，再异步探活、补角标，限流（429）时 60 秒后重试 |
| [kidoneself/ikantvs](https://github.com/kidoneself/ikantvs) | 1 | 2026-08-25 | MIT | 影视站 | 见第三节第 4 小节：用户点击时临时转存、按需检测、只有明确失效才下架、多来源插件 |
| [laoma528/awesome-zhuiju-free](https://github.com/laoma528/awesome-zhuiju-free) | 17495 | 2026-12-05 | CC-BY-4.0 | 导航 | 「网盘资源搜索」一节列了 PanSou（pansou.de）、追剧吧、谷哥搜、KK 网盘搜，每天检测这些站点能否访问（`scripts/check-availability.mjs`） |
| [scenlinx/pan-resources](https://github.com/scenlinx/pan-resources) | 24 | 2026-12-05 | - | 资源整理 | 把 TG 频道的资源每天整理成 markdown（9 个分类、约 5000 条），可以作为一个静态来源 |
| [MuRongYun8/MediaHelp](https://github.com/MuRongYun8/MediaHelp) | 769 | 2025-12-17 | MIT | 订阅转存 | 搜索、订阅、定时转存的整套流程 |
| [ctwj/urldb](https://github.com/ctwj/urldb) | 502 | 2026-10-29 | GPL-3.0 | 资源库 | 多网盘自动转存后重新分享的资源数据库 |
| [ucmao/pan-relay](https://github.com/ucmao/pan-relay) | 146 | 2026-12-03 | MIT | 转存 | 把外部资源转存成自己的分享（推广收益模式），`src/clients/xunlei_client.py` 可以参考 |
| [Cp0204/quark-auto-save](https://github.com/Cp0204/quark-auto-save) | 3148 | 2026-07-09 | AGPL-3.0 | 转存 | 夸克分享接口用法 |
| [1307super/cloud189-auto-save](https://github.com/1307super/cloud189-auto-save) | 627 | 2025-09-03 | MIT | 转存 | 天翼分享接口（`src/services/cloud189.js`） |
| [jiayuxuan123/YunGet](https://github.com/jiayuxuan123/YunGet) | 531 | 2026-12-04 | AGPL-3.0 | 解析下载 | 各网盘分享解析（Go） |
| [power721/alist-tvbox](https://github.com/power721/alist-tvbox) | 3199 | 2026-12-05 | - | TVBox | 光鸭盘相关实现 |
| [fish2018/pansou-web](https://github.com/fish2018/pansou-web) | 377 | 2026-10-08 | - | 前端 | PanSou 官方前端 |
| [psylch/quark-download-skill](https://github.com/psylch/quark-download-skill) | 12 | 2026-02-21 | MIT | Agent skill | 调 PanSou 搜索和检测接口，再用本地夸克客户端转存 |

**结论**：检测这件事已经有人做得很成熟，代表是 PanSou 的 `check_service.go`（MIT，可以照搬）。但它和 PanCheck、webhtv 有一个共同 bug：123 盘仍在用已经 404 的 `www.123pan.com/api/share/info`。另外 PanSou 不检测 PikPak 和光鸭，这两家的实现取自 OpenList / xinyue 二开 / wenxi，第二节已实测确认可用。

---

## 二、各网盘匿名判活方法

### 0. 统一状态模型（建议）

| 状态 | 含义 | 我们怎么处理 |
|---|---|---|
| `VALID` | 分享存在且能列出文件 | 展示 |
| `INVALID` | 明确的失效码：取消、删除、过期、违规、文件为空 | 过滤掉，并记入本地黑名单 |
| `LOCKED` | 分享存在，但需要提取码，或提取码不对 | 展示，并标「需提取码 / 提取码可能有误」 |
| `UNKNOWN` | 网络错误、限流、验证码、未知码 | 展示，稍后重测，**绝不当失效处理** |

TTL 可以参考 PanSou 的 `ttlForState`（`service/check_service.go` L1133）：有效 24 小时，失效 6 小时，需提取码 12 小时，未知 30 分钟。我们现在的设置是有效 6 小时、未知 1 小时、失效永不复查，也合理。

### 1. 迅雷云盘（实测可用）

现在被拒的原因：不带 `x-device-id` 时返回 `invalid_argument`（`device_id is empty`）；带了但没有 token 时返回 `{"error":"captcha_invalid","error_code":9}`。

**第一步：匿名拿 captcha token。** `POST https://xluser-ssl.xunlei.com/v1/shield/captcha/init`

```json
{"action":"get:/drive/v1/share","captcha_token":"","client_id":"ZUBzD9J_XPXfn7f7",
 "device_id":"<32位hex>",
 "meta":{"timestamp":"<毫秒>","captcha_sign":"1.<sign>","client_version":"1.10.0.2633","package_name":"com.xunlei.browser"},
 "redirect_uri":"xlaccsdk01://xunlei.com/callback?state=harbor"}
```

- 请求头：`x-device-id`、`x-client-id`、`x-client-version`。
- 签名：`s = client_id + client_version + package_name + device_id + timestamp`，然后依次对 `s + salt` 取 md5 的十六进制串，再赋回 `s`。盐共 9 个，依次是：

  ```
  uWRwO7gPfdPB/0NfPtfQO+71
  F93x+qPluYy6jdgNpq+lwdH1ap6WOM+nfz8/V
  0HbpxvpXFsBK5CoTKam
  dQhzbhzFRcawnsZqRETT9AuPAJ+wTQso82mRv
  SAH98AmLZLRa6DB2u68sGhyiDh15guJpXhBzI
  unqfo7Z64Rie9RNHMOB
  7yxUdFADp3DOBvXdz0DPuKNVT35wqa5z0DEyEvf
  RBG
  ThTWPG5eC0UBqlbQ+04nZAptqGCdpv9o55A
  ```

  `captcha_sign` 取 `"1." + s`。
- 来源：PanSou `service/check_service.go` L1044-1087（`fetchXunleiCaptchaToken`）和 L1302-1323（`buildXunleiCaptchaSignature`）。
- 返回：`{"captcha_token":"ck0.xxx","expires_in":300}`。如果返回里带 `url`，表示要人工验证，这时记为未知。

**第二步：查分享。** `GET https://api-pan.xunlei.com/drive/v1/share?share_id=<id>&pass_code=<pw>&limit=1`

- 请求头：`x-client-id: ZUBzD9J_XPXfn7f7`、`x-device-id`（必须和第一步一致）、`x-captcha-token`。
- 按 `share_status` 判定：

| share_status | 实测含义 | 判定 |
|---|---|---|
| `OK` | 有效（带 `title`、`file_num`、`files`） | VALID |
| `DELETED` | 「分享已删除」 | INVALID |
| `NOT_FOUND` | 分享不存在（改错 id 时实测） | INVALID |
| `SENSITIVE_RESOURCE` | 违规 | INVALID |
| `EXPIRED`（wenxi 还列了 `CANCELLED`） | 过期 / 取消 | INVALID |
| `PASS_CODE_EMPTY` | 没传提取码 | LOCKED |
| `PASS_CODE_ERROR` | 提取码错误 | LOCKED |

**实测**：

- 同一个 token 连续查 12 次都正常，按 `expires_in` 缓存约 270 秒即可；`device_id` 随机生成也能用。
- 频道新帖 103 条：有效 79，失效 24（DELETED 15、SENSITIVE 9）。
- 搜索结果旧帖 44 条：失效率 32%。
- 发现迅雷频道有大量「标题被拆字混淆」的分享，如 `X【笑!@扌罙!#太!&平!@钅真】`，是为了躲审核，接口照样返回 OK。

### 2. PikPak（实测可用，和迅雷同一套机制）

- captcha init：`POST https://user.mypikpak.net/v1/shield/captcha/init`。
  - `action` 填 `GET:/drive/v1/share`，`meta` 里带 `client_version`、`package_name`、`user_id: ""`、`timestamp`、`captcha_sign`。
  - Web 端参数：`client_id=YUMx5nI8ZU8Ap8pm`，`client_version=2.0.0`，`package_name=mypikpak.com`。
  - 签名盐共 15 个，见 OpenList `drivers/pikpak_share/util.go` L31-47（`WebAlgorithms`），签名流程在 L287-296。
- 查分享：`GET https://api-drive.mypikpak.net/drive/v1/share?share_id=<id>&pass_code=<pw>&limit=1`，请求头 `x-client-id`、`x-device-id`、`x-captcha-token`。
- **实测**，取值和迅雷一致：

| share_status | 实测返回 |
|---|---|
| `OK` | 有效 |
| `DELETED` | 「Files Deleted」 |
| `NOT_FOUND` | 「Share Not Found」 |
| `SENSITIVE_RESOURCE` | 「Copyrighted or harmful content, no longer valid.」 |

  14 条样本（来自 `PikPakShareChannel`、`pikpak_share` 频道）里，有效 13，失效 1。
- 注意：内置频道 `PikPak_Share_Channel` 发的链接被截断成 `mypikpak.com/s/VO`，主要内容其实是磁力，完全没法用。应换成 `PikPakShareChannel`（无下划线那个）。

### 3. 天翼云盘（实测可用，最简单）

**第一步：查分享信息。** `GET https://cloud.189.cn/api/open/share/getShareInfoByCodeV2.action?shareCode=<code>`

- **必须带 `Accept: application/json;charset=UTF-8`**，否则返回 XML（PanSou 因此三种格式都解析）。不用登录，也不用签名；`Sign-Type: 1` 可带可不带。
- 有提取码时，`shareCode` 直接传 `<code>（访问码：xxxx）`（PanSou L321 的写法），返回里会多出 `shareId` 和 `accessCode`。
- 返回实测：

| 返回 | 含义 | 判定 |
|---|---|---|
| `res_code:0` + `fileName` / `fileId` / `isFolder` / `needAccessCode` / `reviewStatus` / `expireType` | 分享存在（没传码时没有 `shareId`） | VALID；`needAccessCode=1` 而没有码时为 LOCKED |
| `res_code:"ErrorAccessCode"` | 码错 | LOCKED |
| `res_code:"ShareInfoNotFound"` / `"ShareNotFound"` / `"FileNotFound"` / `"ShareAuditNotPass"` / `"ShareExpiredError"` / `"FolderNotFound"` | 失效（码表见 PanSou L1343-1380） | INVALID |

**第二步（可选）：校验提取码。** `GET .../checkAccessCode.action?shareCode=&accessCode=`

- 码对时返回 `{"res_code":0,"shareId":...}`。
- **码错时也返回 `res_code:0`，只是带 `"success":false`**，不能只看 `res_code`。

**第三步（可选）：确认文件还在。** `GET .../listShareDir.action?shareId=&fileId=&isFolder=true&shareMode=&accessCode=&pageNum=1&pageSize=5`

- 匿名可用，看 `fileListAO.count`。

**实测**：

- 内置频道 `yunpan189` 的 9 条全部失效（`ShareAuditNotPass` 5、`ShareNotFound` 2、`FileNotFound` 1）。
- `tianyifc` 有 40 条带码链接，35 条有效（自 2026-02 起停更）。
- 搜索结果旧帖里有效 6、失效 2。
- panhub 线上统计天翼坏链率 79%。天翼这类「审核不通过」特别多。

### 4. 123 云盘（实测可用，注意域名）

**PanSou、PanCheck、webhtv 用的 `https://www.123pan.com/api/share/info` 已经 404**，那个域名现在只返回前端 HTML。可用的接口：

**查文件列表（推荐）：** `GET https://www.123865.com/b/api/share/get`

- 参数：`limit=1&next=0&orderBy=file_id&orderDirection=desc&parentFileId=0&Page=1&shareKey=<key>&SharePwd=<pw>`。
- 请求头：`platform: web`、`app-version: 3`。
- `www.123684.com`、`www.123912.com`、`yun.123pan.com` 这几个域名也都能用。不需要 OpenList 里那个 `signPath` 签名参数。
- **`orderBy` 必须带**，否则返回 `{"code":400,"message":"请输入OrderBy"}`。

**查分享信息：** `GET https://www.123865.com/b/api/share/info?shareKey=<key>`（`/api/share/info` 在 123865 域名下也行）

- 返回 `ShareName`、`HasPwd`、`Expiration`、`Expired`。

返回码实测：

| 返回 | 判定 |
|---|---|
| `code:0` 且 `data.Expired=false`、`InfoList` 非空 | VALID |
| `code:0` 但 `Expired=true` 或列表为空 | INVALID |
| `code:5103, message:"提取码错误"`（没传码时也是这个） | LOCKED |
| `code:5103, message:"此分享不存在"` | INVALID |
| `code:5104 分享已过期`；`share/info` 返回 `code:5107 分享页面不存在` | INVALID |

**同一个 5103 有两种含义，必须看 `message`**。pansou-edge `src/checker.ts` L364-415 有同样的结论。

**实测**：

- 频道新帖 42 条：有效 37，失效 4。
- **搜索结果旧帖：有效 5，失效 12，失效率 71%**，是各网盘里最高的。
- 另有 8 条提取码错误，原因是码写在正文别处、我们没抓到。

### 5. 115 网盘（实测可用）

`GET https://115cdn.com/webapi/share/snap?share_code=<code>&receive_code=<pw>&offset=0&limit=1&cid=`

- `webapi.115.com/share/snap` 也行；但 `115.com/webapi/...` 现在返回 HTML。请求头带 `Referer: https://115cdn.com/` 即可。
- 判定：

| 返回 | 判定 |
|---|---|
| `state:true` 且 `data.shareinfo.share_state=1`、没有 `forbid_reason` | VALID |
| `state:true` 且 `share_state=7`、`forbid_reason:"链接已过期"`（**errno 是 0，但其实已失效**） | INVALID |
| `errno 4100010` 分享已取消 / `4100033` 涉嫌违规 / `990002` 参数错误（不存在） | INVALID |
| `errno 4100012` 请输入访问码 / `4100008` 访问码错误 | LOCKED |

- 115 基本都带 `?password=`，没有码时直接按 LOCKED 处理（PanSou 也这样）。
- **实测**：频道新帖 44 条，有效 36，失效 8（分享已取消 6，已过期 2）；搜索结果旧帖失效率 24%。
- 来源：PanSou L800-886，pansou-edge `checker.ts` L442-460。

### 6. 移动云盘 / 和彩云（实测可用）

`POST https://share-kd-njs.yun.139.com/yun-share/richlifeApp/devapp/IOutLink/getOutLinkInfoV6`

- 请求头：`content-type: application/json`、`hcy-cool-flag: 1`、`x-deviceinfo: ||3|12.27.0|chrome|131.0.0.0|<32hex>||windows 10|1536X695|zh-CN|||`。
- 明文：

  ```json
  {"getOutLinkInfoReq":{"account":"","linkID":"<id>","passwd":"<pw>","caSrt":1,"coSrt":1,"srtDr":0,"bNum":1,"pCaID":"root","eNum":1},"commonAccountInfo":{"account":"","accountType":1}}
  ```
- 加密方式：AES-128-CBC，key 为 `PVGDwmcvfs1uV3d1`（PanSou `check_mobile_crypto.go` L14），PKCS7 填充，随机 16 字节 IV 拼在密文前面，整体 base64。
- **请求体是这个 base64 字符串的 JSON 字面量（带引号）**；响应同样是 base64，按同样方法解密。
- 判定：
  - `resultCode:"0"` 且 `data.caLst` 或 `data.coLst` 有内容 → VALID；
  - `resultCode:"200000727"`（「外链不存在/外链被分享者取消」）→ INVALID；
  - `desc` 里含提取码或密码字样 → LOCKED（参照 PanSou L888-965，没抓到带码样本，未实测）。
- 链接格式是 `yun.139.com/shareweb/#/w/i/<linkID>`，ID 在 `#` 后面，我们的 `links.rs` 已经处理。
- **实测**：新帖 18 条，有效 17，失效 1；另取 20 条 `yunpan139` 的链接全部有效。

### 7. 光鸭云盘（实测可用）

**第一步：** `POST https://api.guangyapan.com/userres/v1/get_share_access_token`

- 请求体：`{"shareId":"<数字>_<用户码>","code":"<pw>"}`。旧路径 `/nd.bizuserres.s/v1/get_share_access_token` 也能用。
- 请求头：`Origin: https://www.guangyapan.com`、`Referer: https://www.guangyapan.com/`。
- `shareId` 是 `/s/` 后面整段，**用户码部分可能含 `_` 和 `-`**，例如 `1969473767451021338_adyPbY8EdLN_2AZv`。只取到数字部分时返回 `{"code":112,"msg":"参数错误"}`。
- 成功返回 `{"msg":"success","data":{"accessToken":"..."}}`；失败返回 `{"code":200,"msg":"分享链接错误"}` 或 `{"code":201,"msg":"分享已失效"}`。
- wenxi 把 209 当作需要提取码，未实测。

**第二步：** `POST https://api.guangyapan.com/userres/v1/get_share_page_files_list`

- 请求体：`{"pageSize":1,"accessToken":"<上一步>","parentId":"","orderBy":0,"sortType":0}`。
- `data.list` 非空 → VALID；列表为空 → INVALID（分享还在，但文件已删）。

来源：xinyue 二开 `GuangyaPan.php` L288-345，wenxi `resource_link_probe.dart` L556-599。

**实测**：

- 频道新帖 67 条：有效 64，失效 3。
- 搜索结果旧帖 11 条里有 6 条是「token 能拿到但列表为空」。所以光鸭**一定要走第二步**。

### 8. 夸克 / UC（现在的实现要补 detail）

**token 接口**（现有）：

- 夸克：`POST https://drive-h.quark.cn/1/clouddrive/share/sharepage/token?pr=ucpro&fr=pc`；UC：`https://pc-api.uc.cn/1/clouddrive/share/sharepage/token?entry=ft&fr=pc&pr=UCBrowser`。
- 请求体：`{"pwd_id","passcode","support_visit_limit_private_share":true}`。
- 实测失效码：
  - `41006` 分享不存在
  - `41011` 分享地址已失效
  - `41012` 好友已取消了分享
  - `41010` 文件涉及违规内容
  - `41031` 分享者用户封禁，链接查看受限（新发现，旧帖里很多）
  - `41004` 文件不存在
- `41008` 需要提取码，应判 LOCKED。现在的代码把所有 41xxx 都判成失效，会误杀这类链接。

**新增 detail 接口：**

- 夸克：`GET https://drive-pc.quark.cn/1/clouddrive/share/sharepage/detail?pwd_id=&stoken=&pdir_fid=0&_page=1&_size=1&pr=ucpro&fr=pc`；UC 换成 `pc-api.uc.cn` 加 `entry=ft&pr=UCBrowser`。
- `data.list` 为空 → 失效。

**实测**：

- 夸克新帖 416 条：失效 63，其中 7 条 token 正常但列表为空。
- 夸克旧帖 216 条：失效 83（38%），其中 **19 条 token 正常、列表为空**，现在的实现会当成有效。
- UC 新帖 54 条失效 6；旧帖 13 条失效 5，其中 4 条列表为空。
- 来源：PanSou L309-437。PanSou 还解析了 `share.status`、`partial_violation`，实测 detail 里多半没有 `share` 字段，可选。

### 9. 百度网盘（现在的实现基本正确，可加强）

**现有做法**：抓分享页，`404` 或 `share_page_type=error` 判失效，正确。实测失效链接的分享页是 `<title>百度网盘-链接不存在`，返回 404 或 `errno:145`。

**更准的做法**（PanSou L468-545）：

1. 有提取码时先 `POST https://pan.baidu.com/share/verify?surl=<去掉开头1的id>&web=1&clienttype=0`，表单字段 `pwd`、`vcode=`、`vcode_str=`，请求头 `Referer: https://pan.baidu.com/s/1<id>`。
   - `errno 0` 时拿到 `randsk`；
   - `-9` / `-12` 表示码错，判 LOCKED；
   - 分享不存在时 verify 可能返回空或 `105`。
2. 再 `GET https://pan.baidu.com/share/list?web=1&page=1&num=1&shorturl=<id>&root=1&clienttype=0`，带 Cookie `BDCLND=<randsk>`。
   - `errno 0` 且 list 非空 → VALID；
   - `-7` / `105` / `115` / `117` / `145` → INVALID；
   - **实测 `-21` 也是失效**（对应分享页「链接不存在」），PanSou 没把它列进失效码；
   - `9019 need verify` 表示没先过 verify。

**实测**：新帖 179 条，失效 25（全是 `-21`）；旧帖 76 条，失效 29（38%，同样全是 `-21`）。

### 10. 阿里云盘（现有代码有 bug，另有限流）

`POST https://api.aliyundrive.com/adrive/v3/share_link/get_share_by_anonymous?share_id=<id>`，请求体 `{"share_id":"<id>"}`，请求头建议带 `Origin` / `Referer: https://www.alipan.com/` 和 `x-canary: client=web,app=share,version=v2.3.1`。

实测返回的失效码：

- `NotFound.ShareLink`（不存在）；
- `ShareLink.Cancelled`；
- `ShareLink.Forbidden`；
- 其他仓库还列了 `ShareLink.Expired`。

**现在的代码用 `starts_with("ShareLink.")` 判失效，会漏掉 `NotFound.ShareLink`**，应改成 `contains("ShareLink")`。

**限流**：

- 2 个线程、每次间隔 0.25 秒时，70 条里 50 条返回 `{"code":"TooManyRequests"}`；
- 单线程、每次间隔 0.6 秒时，55 条里仍有 14 条被限流；
- 所以阿里要**单独限速到约 1 次/秒，遇到 429 就退避**，限流时记为未知。

**实测**：拿到结论的链接里，新帖有效 15、失效 5，旧帖有效 25、失效 16。

### 11. 小结：现在的 `checker.rs` 要改的点

| 网盘 | 现状 | 应改为 |
|---|---|---|
| 夸克 / UC | 只调 token；41xxx 一律判失效（41008 被误杀） | 加 detail 接口，列表为空判失效；41008 判需提取码 |
| 百度 | 抓分享页（基本正确） | 可改用 verify + list，`-21` / `105` / `145` 判失效 |
| 阿里 | `starts_with("ShareLink.")` 漏掉 `NotFound.ShareLink` | `contains("ShareLink")`；`TooManyRequests` 判未知并退避；单独限速 |
| 迅雷 | 匿名被拒，全部未知 | 加 captcha init，token 缓存约 270 秒 |
| PikPak | 只看 404 | 同迅雷，换 PikPak 的 client_id 和盐 |
| 天翼 | 只看 404 | `getShareInfoByCodeV2` + JSON |
| 123 | 只看 404 | 123865 域名 `/b/api/share/get`；5103 看 message 区分 |
| 115 | 只看 404 | `115cdn.com/webapi/share/snap`；`share_state≠1` 判失效 |
| 移动 | 只看 404 | AES 加密的 `getOutLinkInfoV6` |
| 光鸭 | 只看 404 | 拿 token，再列文件 |

全部实现可以照 `scratchpad/probe_all.py`，单文件约 250 行，已在 1500 条真实链接上跑通。移动云盘需要 AES，可用 Rust 的 `aes` + `cbc` crate。

---

## 三、资源来源清单与评估

### 1. TG 频道（主力来源）实测质量

方法：

- 把 PanSou `docker-compose.yml` 的 111 个频道和 pansou-edge `src/defaults.ts` 的 143 个频道合并去重，共 172 个，逐个抓 `t.me/s/<频道>`；
- 每个频道每种网盘抽最多 6 条链接判活，共 1013 条；
- 另外拿 106 个活频道用 `?q=庆余年 / 甄嬛传 / 流浪地球` 搜旧帖，每频道每网盘抽最多 4 条，共 489 条，带发帖日期。

**按网盘统计的失效率**（失效 ÷（有效 + 失效））：

| 网盘 | 新帖（各频道最新约 20 条） | 搜索结果（多为旧帖） | panhub 线上统计 |
|---|---:|---:|---:|
| 夸克 | 15% (n=416) | 38% (n=216) | 19% |
| UC | 11% (54) | 38% (13) | 54% |
| 百度 | 14% (179) | 38% (76) | - |
| 阿里 | 25% (20，另有 50 条限流) | 39% (41) | 70% |
| 迅雷 | 23% (103) | 32% (44) | 58% |
| 123 | 10% (41) | **71% (17)** | - |
| 115 | 18% (44) | 24% (34) | 53% |
| 天翼 | 100% (6，只来自 yunpan189) | 25% (8) | 79% |
| 移动 | 6% (18) | - | 71% |
| 光鸭 | 4% (67) | 55% (11) | - |
| PikPak | 0% (8) | 17% (6) | - |
| **合计** | **15%** | **38%** | |

**按发帖时间统计**（搜索结果样本）：

| 帖子年龄 | 失效率 |
|---|---:|
| 2 个月内 | 17% |
| 2～6 个月 | 27% |
| 6～12 个月 | 19% |
| 一年以上（样本占 2/3） | 40% |

**结论**：搜索会大量命中一年以上的旧帖，这是「大部分失效」的主要原因。光靠「按时间排序」解决不了，必须判活。

**问题频道**（建议下掉或降权）：

- 打不开或没有消息（30 个）：`Movie888035 WFYSFX02 a123fxme alyp_1 ammmziyuan baidu_yppan cctv1211 cili8888 cloudtianyi dianyingshare domgmingapk duan_ju gdsharing kkxlzy liangxingzhinan peccxin q_dianshiju qixingzhenren ruanjianfenxiang77 sbsbsnsqq tgsearchers5 tgyy678 txtyzy wydwpzy xlwpzy xuexixiaonengshou1 ydwpzy ydypzyfx yggpan zyywpzy`。其中 `a123fxme` 在我们的内置列表里。
- 有消息但最近 20 条没有网盘链接（只发广告或已转行）：`Lsp115 MCPH01 MCPH02 MCPH086 Oscar_4Kmovies QQZYDAPP gimy100 gimy115 godupan oneonefivewpfx dianying4k btzhi zyzhpd123 tyypzhpd baidyunpan yunpans regeng115 regeng123 xxzlzn` 等。
- 抽样全部失效或接近全部失效：
  - `yunpanquark` 6/6（2026-01 停更）
  - `pxyunpanxunlei` 6/6（2026-01 停更）
  - `yunpan189` 6/6（2025-07 停更）
  - `kuakenetpan` 6/6（2026-03 停更）
  - `yunpanNB` 12/15（2026-01 停更）
  - `wp123zy` 3/5（2025-07 停更）
  - `tgsearchers7` 5/10（2026-10 停更）
- 我们内置的 108 个频道里，**已死、停更或无链接的共 29 个**：`CBduanju Channel_Shares_115 Lsp115 MCPH02 PikPak_Share_Channel Q66Share a123fxme baidyunpan cilidianying ciliziyuanku dianying4k gimy100 gimy115iso gokuapan movielover8888_film3 pxyunpanxunlei regeng115 regeng123 taoxgzy tianyifc ucwpzy wp123zy xxzlzn yingshifenxiang123 yunpan189 yunpanNB yunpanquark yunpans zdqxm`。其中 `cilidianying`、`ciliziyuanku` 发的是磁力，留着也行。

**优质频道**（抽样 0 失效，且 2026-12 仍在更新）：

```
Baidu_netdisk D_wusun FLMdongtianfudi KaiPanshare Netdisk_Movies Panzi88com QuarkFree SharePanFilms
alyp_17362 bdwpzhpd djya5 douerpan dzsgx fcij5 gotopan guangya_hdhive guangyapindao guangyaya2026
guoman4K jdbigdiscount jpnd5 jxwpzy jzmm_123pan kduanju kkdj001
```

- 移动云盘主要来自 `douerpan`、`Panzi88com`；
- 光鸭来自 `guangyapindao`、`guangyaya2026`、`regengguangya`、`pan_guangya`；
- PikPak 来自 `PikPakShareChannel`。

**频道名单的来源**：

1. PanSou `docker-compose.yml` 的 `CHANNELS`（111 个，和我们内置的 108 个基本一致，我们少了 `domgmingapk gdsharing ruanjianfenxiang77`，这 3 个其实已死）；
2. pansou-edge `src/defaults.ts` 的 `RAW_CHANNELS`（143 个，取自 pansou-web 的旧配置，多出来的大多已死，只有 `PikPakShareChannel` 值得加）；
3. 公开的 PanSou 实例 `https://so.252035.xyz/api/health` 会返回它当前启用的 66 个频道和 6 个插件，等于别人维护好的精简名单，其中多出 `tgsearchers3`、`pikpakpan`；
4. 综合导航仓库，如 [jackvale/rectg](https://github.com/jackvale/rectg)（534 个中文 TG 资源，有「网盘资源」分类）、[DDsea/TelegramGroup](https://github.com/DDsea/TelegramGroup)。这些混杂较多，要自己筛。

没有找到比 PanSou 那份更干净的「网盘影视频道清单」。**最好的办法是在程序里给频道做存活和质量统计，自动维护**，见第四节。

### 2. 有公开搜索接口的网站

| 来源 | 接口 | 现状（12-05 实测） | 备注 |
|---|---|---|---|
| PanSou 公开实例 so.252035.xyz | `POST /api/search` `{"kw":..,"res":"merge","src":"all"}` | 可用，返回 351 条 | 匿名，不鉴权；`/api/check/links` 在该实例上返回 502，未开放 |
| pansou.de | `/api/health` 正常，`/api/search` 返回网页 | 只能用网页 | awesome-zhuiju-free 推荐 |
| api.naspt.vip | `/api/open/pansou/search?kw=` | 我们已在用（`sites/ikantv.rs`） | 本质是别人部署的 PanSou |
| PanSou 70 个左右的站点插件 | 各站点接口 | 我们已移植约 25 个（`core/src/sites/b1..b4`） | so.252035 实例只启用了 6 个插件。PanSou `liveness.go` 的注释提到 erxiao / qupanshe 每轮都报错，lou1 / duanjuw / zhizhen 窗口内零产出 |
| Gying 观影（教父.com，`www.xn--wcv59z.com`） | 需登录，有 PoW 验证 | 可用但要账号 | PanSou 有 gying 插件，ikantvs 也接了；对桌面客户端不友好 |
| SeedHub（seedhub.cc / sidhub.cc） | `/s/{kw}/` → `/movies/{id}/` → `/link_start/` | 本机直连 403（Cloudflare） | ikantvs 的 `SeedhubSource.java` 有实现；PanSou 没有这个插件 |
| 谷哥搜 / 追剧吧 / KK 网盘搜（gugeso.com、zhuiju.us、kkso.net） | 同一套建站程序：`/api/other/web_search?title=`、`/api/tool/ranking` | 首页 200，搜索接口直接请求返回 403 | 有反爬，不建议接 |
| panhub.shenzjd.com | `/api/...` 需要匿名票据，返回的是 tid 而不是直链 | 可用但闭源，非商用许可 | 不建议接 |
| 夸克影视热榜 | `https://biz.quark.cn/api/trending/ranking/getYingshiRanking` | ikantvs 用它灌片库 | 不返回网盘链接，可用来做「热门片名」推荐和搜索联想 |
| 共享文档（金山文档 kdocs、FlowUs） | ikantvs 的 DocMonitor：定时抓公开文档里的链接 | 思路 | 很多资源号把「全集合集」放在共享文档里，更新比 TG 稳定 |
| scenlinx/pan-resources | GitHub 原始 markdown | 每天更新 | 静态来源，可选 |

### 3. 资源导航和整理

- awesome-zhuiju-free「网盘资源搜索」一节：PanSou（pansou.de）、追剧吧、谷哥搜、KK 网盘搜，都是网页站；
- awesome-zhuiju-free「磁力& BT」一节：BD 影视聚合、BD 电影首发、找电影时光、磁力帝、SeedHub、POMO、BT 世界网等。

### 4. ikantvs 怎么保证链接可用

见 `research/kidoneself_ikantvs/docs/资源聚合与检测设计.md`、`docs/资源入池-自营与同行录入.md`。

1. **来源插件化**：pansou、gying、seedhub、人工录入、共享文档监控。都统一输出 `RawLink`，入库时按 `pan_type + share_id` 唯一键去重（`ON DUPLICATE KEY UPDATE`）。同一条链接再采到时更新 note（集数）和 `last_seen_at`。
2. **惰性检测**：采集时只入库、不判死活。用户**点「获取 / 转存」时才检测这一条**，结果全局缓存，TTL 照搬 PanSou（有效 24 小时、失效 6 小时……）。只有明确的 `bad` 才标 `invalid=1`（软删除，留着防止被重新采回来）；超时、不确定一律当未知。检测代码自写，「借鉴 pansou check_service.go」。
3. **转存换链**：
   - 「同行录入」的链接，用户获取时用源链**临时转存到站长号再分享**，用完清理；
   - 「自营录入」的链接，先转存到站长号，长期给我方的分享链。
   - 有追更监控 `TransferMonitorService`：定期探测，明确死链立即标失效，提示运营换源。
4. **片库**：用夸克热榜灌片名，再拿片名去各来源搜链。不按频道质量排序（没看到这部分），只有相关性打分、广告过滤和敏感词过滤。

结论：ikantvs 的「可用」靠两条：**点击时实时检测**，以及**转存到自己账号再分享**（需要网盘账号，适合网站，不适合我们这种匿名客户端）。我们能借鉴的是检测时机和缓存策略，加上 share_id 去重和 `last_seen_at`。

panhub 的做法类似：先展示结果，再异步探活、补角标；失效的标琥珀色提示，不直接隐藏；低活网盘整组排到最后；真正可用靠「获取」时转存。

---

## 四、给我们的落地建议（按收益排序）

1. **修好并补全 `checker.rs`**（收益最大，约半天到一天）。
   - 按第二节把迅雷、天翼、123、115、移动、PikPak、光鸭补上，再修阿里的错误码前缀和夸克 / UC 的 detail 检查。
   - 抽样数据显示，搜索结果里约 38% 是失效链接；补全后基本都能识别出来，现在只能识别夸克 / UC / 百度那部分。
   - 迅雷和 PikPak 的 captcha token 要全局缓存（270 秒），不能每条请求都申请一次。
   - 移动云盘需要 AES-CBC，加 `aes` + `cbc` 两个小 crate，或者手写也行。
2. **分网盘限速和退避**。现在是全局 12 并发；建议每个网盘单独限并发：阿里 1 并发、约 1 次/秒，其他 2～4 并发。遇到 429 或 `TooManyRequests` 记为未知，退避 60 秒后重测（panhub 也这么做）。
3. **加「需提取码」状态**，不能当失效。夸克 41008、123「5103 提取码错误」、115 4100012 / 4100008、迅雷 PASS_CODE_*、天翼 ErrorAccessCode 都属于这类。很多时候是提取码写在正文别处没被解析到，可以顺带改进 `links.rs` 的提取码查找范围。
4. **默认只展示「有效」，其次「需提取码」和「未知」**，失效的直接丢弃。先展示、再异步判活补角标（panhub 和 ikantvs 都这么做），避免搜索变慢。本地索引里 `INVALID` 的记录保留，用作黑名单，防止重新入库。
5. **清理内置频道**。下掉第三节列出的 29 个死、停更或无链接的频道，`PikPak_Share_Channel` 换成 `PikPakShareChannel`，可以加 `tgsearchers3`、`pikpakpan`。
6. **频道自动打分**（类似 PanSou 的 `liveness.go`）：
   - 每个频道记录最近一次有新帖的时间、近 N 次搜索产出数、判活后的有效率，存进现有 `channels` 表（已有 `last_error`、`resource_count`）。
   - 有效率低或长期没产出的频道自动降权或停用；搜索时先查高分频道，先出结果。
   - 这样频道名单可以自己维护，不用总追 PanSou 的列表。
7. **结果排序**：同等相关度下，按「判活结果 > 发帖时间」排，再按网盘分档：夸克、百度、迅雷、UC 在前，天翼、阿里、移动在后（参考 panhub 的分档和坏链率）。
8. **更多来源**（收益相对小）：
   - 增加 `so.252035.xyz/api/search` 作为备用聚合源（和 naspt 一样是别人部署的 PanSou）；
   - 共享文档监控（kdocs / FlowUs）和夸克热榜（只给片名）可以放到后面；
   - SeedHub 和谷哥搜一类有 Cloudflare 或 403 拦截，不建议接。
9. **不做转存换链**。ikantvs、panhub 靠转存到自己账号来保证「拿到就能用」，但这需要用户登录网盘，和我们「只给能直接用的公开链接」的定位不同。可以作为以后的可选功能：用户自己登录夸克后一键转存。

---

附：实测原始数据

- `scratchpad/survey/results.jsonl`：频道新帖 1013 条判活结果；
- `scratchpad/survey/q_results.jsonl`：搜索结果 489 条判活结果，带发帖日期；
- `scratchpad/survey/results.jsonl.meta.json`：172 个频道的消息数、最后发帖时间、各网盘链接数；
- `scratchpad/survey/channels.txt`：合并后的 172 个频道名。

（`scratchpad` = `/private/tmp/claude-501/-Users-liuri--claude-spares-spare-kr5qNi/bc287efd-f0e9-4c89-a689-cf086b39a20b/scratchpad`，属于临时目录，重启可能被清理。）
