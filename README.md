<p align="center"><img src="assets/icon/png/256.png" width="128" alt="柠檬影视库"></p>

<h1 align="center">柠檬影视库 LemonTVs</h1>

<p align="center">搜索公开分享的网盘影视资源。打开就能用，不需要服务器。</p>

---

- **搜索**：80 多个 Telegram 公开频道 + 30 多个影视 / 盘搜网站（参考 [PanSou](https://github.com/fish2018/pansou) 的插件用 Rust 重写）+ 本机索引，并发搜索、陆续追加。
- **获取链接**：夸克、百度、迅雷、阿里、UC、天翼、移动、115、123、PikPak、光鸭、磁力、ED2K，自动识别提取码，复制、二维码、浏览器打开。
- **下载分区**：磁力 / ED2K 单独放在「下载」分区，来自频道、网站和 BT4G、BTDigg、Bitsearch、TorrentKitty、磁力猫等种子站；向公共 Tracker 查做种人数，无人做种的不显示，按做种多少排序，一键交给迅雷、qBittorrent 等下载工具。
- **只给能用的链接**：夸克、UC、百度、阿里、迅雷、PikPak、天翼、123、115、移动、光鸭 11 种网盘逐条匿名判活（失效、已取消、文件被删光、提取码不对都算不能用），默认只显示确认有效的；结果缓存，重复搜索很快。
- **转存到自己的网盘再分享（可选）**：在设置里填写自己的夸克 / 百度 Cookie 或迅雷授权并启用后，「获取链接」会先转存到你的网盘，再生成你自己的分享链接；没有配置就直接给原始分享链接。
- **MCP**：全部功能都能交给 AI 调用（26 个工具），支持 stdio 和本机 HTTP 两种方式。
- **自动更新**：启动后与之后每天检查一次新版本（可在设置里关闭），在设置 → 更新 里下载并「重启并安装」；安装包都经官方签名清单校验。
- **三端原生**：macOS（Swift + AppKit）、Windows（C# + WPF）、Linux（Rust + GTK 4），业务逻辑是同一个 Rust 内核，常驻内存小。

## 下载

到 [Releases](https://github.com/LemonITCN/lemon-tvs/releases) 下载最新版本（每次更新自动发布）：

| 系统 | 文件 |
| --- | --- |
| macOS 13 起（Apple 芯片 / Intel） | `LemonTVs-<版本>-macos-universal.dmg` |
| Windows 10 / 11 | `LemonTVs-<版本>-windows-x64-setup.exe`，ARM64 设备用 `-arm64-setup.exe`；免安装版为 `-portable.zip` |
| Ubuntu 22.04+ / Debian 12+ | `lemon-tvs_<版本>_amd64.deb` / `_arm64.deb` |
| Fedora / openSUSE 等 | `lemon-tvs-<版本>-1.x86_64.rpm` / `.aarch64.rpm` |
| 其他 Linux（需 GTK 4.6+） | `LemonTVs-<版本>-linux-<架构>.tar.gz`，解压后运行 `install.sh` |
| 无桌面的 Linux（树莓派 3B 起、香橙派、NAS、服务器） | `lemon-tvs-<版本>-linux-aarch64-headless.tar.gz` / `-x86_64-headless.tar.gz`，见下文「无头版」 |

macOS 版用自签名证书签名，第一次打开请在「访达」里右键 LemonTVs →「打开」。

## 自动更新

- 同时查官网镜像（`https://product.lemonit.cn/lemon-tvs/releases/`）与 GitHub Releases，取版本较新的一边；官网的文件下载失败时改从 GitHub 下载。环境变量 `LEMON_TVS_UPDATE_PORTAL=off` 关闭官网、`=<地址>` 换镜像。
- 每个 Release 附带 `SHA256SUMS` 与 `SHA256SUMS.sig`（Ed25519 签名，公钥 `tr42h0RyGmBkNn4GiMQbd83w+p9Uizolvh2pK9BpH14=` 编在程序里）。先验签，再下载安装包并核对 SHA-256，任何一项不符都拒绝安装；没有签名的版本不能在线更新。
- 安装：macOS 替换 `.app`（要求新版本与当前程序是同一张签名证书）；Windows 安装版静默运行新安装包，免安装版整个目录替换；Linux tar.gz 替换安装目录里的程序；deb / rpm 只下载校验，给出 `apt` / `dnf` 命令。失败时保留原程序，原因在下次启动时显示。
- 命令行：`lemon-tvs update`（检查）、`lemon-tvs update download`、`lemon-tvs update install`。

手工核对某个版本的签名（在源码目录里，`SHA256SUMS.sig` 与 `SHA256SUMS` 放在同一目录）：

```bash
cargo run -p lemon-tvs-release-sign -- verify /路径/SHA256SUMS
```

**发布签名的 Secret**：私钥是 GitHub Secrets 里的 `LEMON_TVS_RELEASE_SIGNING_KEY`（32 字节 Ed25519 种子的 base64，维护者本机备份在 `~/.lemon-tvs-secrets/release-signing.seed`），设置方法：

```bash
gh secret set LEMON_TVS_RELEASE_SIGNING_KEY -R LemonITCN/lemon-tvs < ~/.lemon-tvs-secrets/release-signing.seed
```

发布作业签名前会核对私钥与内置公钥是否匹配（不匹配则发布失败）；没有设置这个 Secret 时照常发布但不带签名，客户端会拒绝自动更新到这样的版本。换私钥等于换公钥，已安装的旧版本将无法在线更新。

## 网络

搜索要能访问 `t.me`。默认跟随系统代理（macOS 系统设置、Windows Internet 选项、GNOME 代理设置及 `HTTPS_PROXY` 等环境变量），也可以在 设置 → 网络 里改成不使用代理或自定义代理（`http://`、`socks5://`）。

## MCP

**stdio（推荐）**：在 AI 客户端（Claude Desktop、Claude Code、Cursor 等）的 MCP 配置里加入：

```json
{
  "mcpServers": {
    "lemon-tvs": { "command": "<命令行程序路径>", "args": ["mcp"] }
  }
}
```

命令行程序路径在 设置 → MCP 里可以直接复制整段配置：

- macOS：`/Applications/LemonTVs.app/Contents/Helpers/lemon-tvs`
- Windows：安装目录下的 `lemon-tvs.exe`
- Linux：`/usr/bin/lemon-tvs`

**HTTP**：在 设置 → MCP 里打开「HTTP 服务」，地址 `http://127.0.0.1:17321/mcp`，请求头 `Authorization: Bearer <令牌>`。只监听本机。

工具：`search_resources`、`get_resource`、`get_link`、`get_delivery`、`list_deliveries`、`check_link`、`parse_share_links`、`list_channels`、`add_channel`、`remove_channel`、`set_channel_enabled`、`test_channel`、`reset_channels`、`get_settings`、`update_settings`、`list_drives`、`configure_drive`、`test_drive`、`search_history`、`clear_search_history`、`index_stats`、`clear_index`、`list_sites`、`set_site_enabled`、`app_info`、`check_update`。

## 无头版（树莓派、香橙派、服务器）

一个静态链接的 `lemon-tvs`（64 位 ARM / x86_64，不依赖 GTK 与 glibc 版本），常驻运行，在局域网里用浏览器打开 Web 端，界面与桌面客户端一样。

```bash
tar -xzf lemon-tvs-*-linux-aarch64-headless.tar.gz
```

```bash
cd lemon-tvs-*-headless && ./lemon-tvs
```

在交互菜单里「开启 Web 端」（设访问密码）、「装成开机自启的系统服务」，然后浏览器打开菜单里显示的地址（默认端口 17320）。也可以直接用命令：`lemon-tvs web on`、`sudo ./lemon-tvs install-service`、`lemon-tvs serve`（前台运行）。说明见 [docs/web.md](docs/web.md)。

## 命令行

```bash
lemon-tvs search 凡人修仙传 --provider quark,baidu
lemon-tvs link <资源ID>
lemon-tvs check <资源ID>
lemon-tvs channels add https://t.me/QuarkFree
lemon-tvs mcp-config
lemon-tvs update            # 检查新版本
```

## 数据

全部数据在本机：macOS `~/Library/Application Support/LemonTVs`，Windows `%APPDATA%\LemonTVs`，Linux `~/.local/share/lemon-tvs`。网盘凭据用 AES-256-GCM 加密保存，密钥单独放在同一目录（`secret.key`），备份时两者要一起拷贝。

## 构建

| 部分 | 目录 | 构建 |
| --- | --- | --- |
| 内核（Rust） | `core/`、`ffi/`（C 接口）、`cli/`（命令行与 MCP） | `cargo test` |
| macOS | `macos/` | `scripts/build-macos.sh --version 1.0.0` |
| Windows | `windows/` | `bash scripts/build-windows.sh --version 1.0.0 --arch x64 --installer` |
| Linux | `linux/` | `scripts/build-linux.sh --version 1.0.0`（Ubuntu 22.04） |
| 图标 | `scripts/brand/gen-brand.py` → `assets/icon/` | `python3 scripts/brand/gen-brand.py` |

接口契约见 [docs/api.md](docs/api.md)，界面规范见 [docs/design.md](docs/design.md)。持续集成见 `.github/workflows/build.yml`：每次推送 main 都会编译三端全部安装包并发布 Release。

## 声明

本程序只检索公开网络上的分享信息，不存储、不上传任何影视文件；资源版权归原权利人所有，请遵守当地法律与各网盘的使用规则。

## 许可证

[MIT](LICENSE)
