# 柠檬影视库 Linux 版的 RPM 描述。只打包 scripts/build-linux.sh 组装好的文件，不在这里编译：
# rpmbuild -bb --target <架构> --define "_topdir <目录>" --define "ltv_root <组装目录>" lemon-tvs.spec
# @VERSION@ 由构建脚本替换（RPM 版本号不能带 -，预发布后缀写成 ~）。

Name:           lemon-tvs
Version:        @VERSION@
Release:        1
Summary:        Search movies and series shared on cloud drives
License:        MIT
URL:            https://github.com/LemonITCN/lemon-tvs
# 依赖手写：界面只链接 GTK 4（及其依赖），内核是静态链接的 Rust 代码（SQLite 内置、TLS 用 rustls）
AutoReqProv:    no
Requires:       gtk4 >= 4.6

%global debug_package %{nil}
%global _build_id_links none
%global __os_install_post %{nil}

%description
LemonTVs searches public Telegram channels for cloud drive shares, keeps a
local index, checks whether links still work, and can save a share into your
own drive before sharing it again. Includes an MCP server for AI clients.

%install
mkdir -p %{buildroot}
cp -a %{ltv_root}/. %{buildroot}/

%files
/usr/bin/LemonTVs
/usr/bin/lemon-tvs
/usr/share/applications/cn.lemonit.LemonTVs.desktop
/usr/share/metainfo/cn.lemonit.LemonTVs.metainfo.xml
/usr/share/icons/hicolor/*/apps/cn.lemonit.LemonTVs.*
%license /usr/share/doc/lemon-tvs/copyright
