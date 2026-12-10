# 无头版与 Web 端

给树莓派、香橙派、NAS、云服务器这类没有桌面的 Linux 用：一个静态链接的 `lemon-tvs` 程序（x86_64 / aarch64，musl，不依赖 GTK 与 glibc 版本），常驻运行，浏览器打开 Web 端使用，界面与 macOS 客户端一致。

发布包：`lemon-tvs-<版本>-linux-<x86_64|aarch64>-headless.tar.gz`，里面只有 `lemon-tvs` 一个程序。

## 用法

```bash
tar -xzf lemon-tvs-*-linux-aarch64-headless.tar.gz
cd lemon-tvs-*-headless
./lemon-tvs            # 终端里不带参数运行进入交互菜单
```

菜单：开启 / 关闭 Web 端（开启时设访问密码）、改端口、改访问密码、前台运行、装成开机自启的系统服务 / 卸载、检查更新。

对应的命令：

| 命令 | 作用 |
| --- | --- |
| `lemon-tvs serve` | 前台常驻运行：Web 端（开启时）、MCP HTTP（开启时）、每天检查更新。系统服务运行的就是它 |
| `lemon-tvs web` | 显示 Web 端状态与访问地址 |
| `lemon-tvs web on [--port 端口]` | 开启 Web 端（还没有密码时在终端里设置；非交互运行用 `--password-stdin`） |
| `lemon-tvs web off` | 关闭 Web 端 |
| `lemon-tvs web password [--password-stdin]` | 修改访问密码（所有已登录的浏览器需要重新登录） |
| `lemon-tvs web port <端口>` | 修改端口 |
| `sudo lemon-tvs install-service` | 拷到 `/opt/lemon-tvs/`，建 systemd 服务 `lemon-tvs` 并开机启动；以执行 sudo 的用户身份运行（数据目录与该用户在命令行里看到的一致），`/usr/local/bin/lemon-tvs` 指向它 |
| `sudo lemon-tvs uninstall-service` | 停止并删除服务与 `/opt/lemon-tvs/`（数据目录保留） |

设置存在 `<数据目录>/web.json`：`{enabled, port, password_hash, salt, secret}`。`serve` 每 2 秒看一次这个文件，菜单或命令改了之后不用重启服务就生效（开关、端口、密码）。

默认端口 17320，监听所有网卡（局域网内其他设备可访问）。没有设访问密码时不允许开启。

## 安全

- 密码：随机盐 + PBKDF2-HMAC-SHA256（10 万轮）存储；登录失败按来源 IP 计数，连续 5 次失败锁 5 分钟。
- 会话：登录成功发 `ltv_session` Cookie（HttpOnly、SameSite=Strict、30 天），服务端只存会话令牌的 SHA-256，保存在 `<数据目录>/web-sessions.json`，服务重启、升级后不用重新登录；改密码时全部作废。
- 防跨站：`/api/*` 的 POST 必须带请求头 `X-LTV: 1`；带 Origin 的请求要求 Origin 与 Host 一致。
- 走明文 HTTP，适合局域网；要从公网访问请放在带 HTTPS 的反向代理后面。

## 接口（浏览器 ⇄ lemon-tvs serve）

所有 JSON 请求与响应 `Content-Type: application/json; charset=utf-8`。

| 请求 | 说明 |
| --- | --- |
| `GET /` 与 `GET /assets/*` | 内嵌的网页（`web/` 目录，编译时打进程序） |
| `GET /api/session` | `{authenticated: bool, version, name}`，不需要登录 |
| `POST /api/login` `{password}` | 成功 `{ok:true}` 并设 Cookie；失败 401 `{ok:false,error}`；锁定时 429 `{ok:false,error}` |
| `POST /api/logout` | 作废当前会话 |
| `POST /api/call` `{method, params}` | 与 C 接口 `ltv_call` 相同：`{ok:true,result}` 或 `{ok:false,error}`；方法与参数见 docs/api.md。未登录 401 |
| `GET /api/events` | Server-Sent Events：每条 `data: <事件 JSON>`（docs/api.md「事件」），每 20 秒一条 `: ping` 注释保活。未登录 401 |

与客户端的差别：

- `update.install` 返回 `{action:"quit"}` 后，服务端在回完这个请求后退出；装成系统服务时由 systemd 在替换完成后重新拉起（前台运行时需要手动再运行）。网页收到 `quit` 后显示「正在安装并重启…」，每 2 秒请求 `/api/session`，版本号变了就刷新页面。
- 「在访达中显示数据目录」这类本机操作在网页上只显示路径。
- 「在浏览器打开」「复制」由网页自己做（`window.open`、`navigator.clipboard`；非 HTTPS 页面没有 clipboard 接口时用隐藏文本框 + `document.execCommand('copy')`）。
- 未登录时整页只有登录卡片。设置里多一个「退出登录」。

## 自动更新

安装方式 `headless`（UpdateInfo.kind）：程序所在目录里有 `lemon-tvs` 而没有图形界面 `LemonTVs`，且不在 `/usr/bin`。安装包为 `lemon-tvs-<版本>-linux-<arch>-headless.tar.gz`；替换程序只替换 `lemon-tvs` 一个文件，不负责重新打开（由 systemd 拉起）。systemd 单元用 `KillMode=process`，主进程退出时不会顺带杀掉替换程序；`RestartSec=3` 留出替换时间。
