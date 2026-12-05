<p align="center"><img src="assets/icon/png/256.png" width="128" alt="柠檬影视库"></p>

<h1 align="center">柠檬影视库 LemonTVs</h1>

<p align="center">搜索公开分享的网盘影视资源。打开就能用，不需要服务器。</p>

---

- **搜索**：80 多个 Telegram 公开频道 + 30 多个影视 / 盘搜网站（参考 [PanSou](https://github.com/fish2018/pansou) 的插件用 Rust 重写）+ 本机索引，并发搜索、陆续追加。
- **获取链接**：夸克、百度、迅雷、阿里、UC、天翼、移动、115、123、PikPak、光鸭、磁力、ED2K，自动识别提取码，复制、二维码、浏览器打开。
- **只给能用的链接**：夸克、UC、百度、阿里、迅雷、PikPak、天翼、123、115、移动、光鸭 11 种网盘逐条匿名判活（失效、已取消、文件被删光、提取码不对都算不能用），默认只显示确认有效的；结果缓存，重复搜索很快。
- **转存到自己的网盘再分享（可选）**：在设置里填写自己的夸克 / 百度 Cookie 或迅雷授权并启用后，「获取链接」会先转存到你的网盘，再生成你自己的分享链接；没有配置就直接给原始分享链接。
- **MCP**：全部功能都能交给 AI 调用（25 个工具），支持 stdio 和本机 HTTP 两种方式。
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

macOS 版用自签名证书签名，第一次打开请在「访达」里右键 LemonTVs →「打开」。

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

工具：`search_resources`、`get_resource`、`get_link`、`get_delivery`、`list_deliveries`、`check_link`、`parse_share_links`、`list_channels`、`add_channel`、`remove_channel`、`set_channel_enabled`、`test_channel`、`reset_channels`、`get_settings`、`update_settings`、`list_drives`、`configure_drive`、`test_drive`、`search_history`、`clear_search_history`、`index_stats`、`clear_index`、`list_sites`、`set_site_enabled`、`app_info`。

## 命令行

```bash
lemon-tvs search 凡人修仙传 --provider quark,baidu
lemon-tvs link <资源ID>
lemon-tvs check <资源ID>
lemon-tvs channels add https://t.me/QuarkFree
lemon-tvs mcp-config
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
