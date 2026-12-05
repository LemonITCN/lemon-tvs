#!/usr/bin/env bash
# 柠檬影视库 Linux 版构建与打包：编译图形界面（GTK 4）与命令行，打出 deb / rpm / tar.gz。
#
# 用法：scripts/build-linux.sh --version <x.y.z> [--out <目录，默认 dist>]
#
# 要在 Ubuntu 22.04（容器或 runner）里运行：GTK 4.6 / glibc 2.35 编出来的程序在 Ubuntu 22.04、Debian 12、
# Fedora 36 起都能运行。需要：Rust 工具链、build-essential、pkg-config、libgtk-4-dev、dpkg-dev、fakeroot、rpm。
# 架构跟随本机（uname -m）：x86_64 → amd64 / x86_64，aarch64 → arm64 / aarch64。
# 图标取自 assets/icon（LemonTVs.svg、png/<尺寸>.png），缺文件时打警告继续。
set -euo pipefail

VERSION=""
OUT="dist"
while [ $# -gt 0 ]; do
    case "$1" in
        --version) VERSION="${2:-}"; shift 2 ;;
        --out) OUT="${2:-}"; shift 2 ;;
        -h|--help) sed -n '2,9p' "$0"; exit 0 ;;
        *) echo "未知参数：$1" >&2; exit 2 ;;
    esac
done
if [ -z "$VERSION" ]; then
    echo "缺少 --version <x.y.z>" >&2
    exit 2
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
case "$OUT" in /*) ;; *) OUT="$ROOT/$OUT" ;; esac
mkdir -p "$OUT"

case "$(uname -m)" in
    x86_64|amd64) DEB_ARCH=amd64; RPM_ARCH=x86_64 ;;
    aarch64|arm64) DEB_ARCH=arm64; RPM_ARCH=aarch64 ;;
    *) echo "不支持的架构：$(uname -m)" >&2; exit 1 ;;
esac
APP_ID="cn.lemonit.LemonTVs"
ICON_DIR="$ROOT/assets/icon"
PKG_DIR="$ROOT/linux/packaging"

warn() { echo "警告：$*" >&2; }

# ---------- 编译 ----------
cd "$ROOT"
if [ ! -f Cargo.lock ]; then
    echo "没有 Cargo.lock，生成一份"
    cargo generate-lockfile
fi
echo "编译 ${VERSION}（${RPM_ARCH}）"
LEMON_TVS_VERSION="$VERSION" cargo build --release --locked -p lemon-tvs-linux -p lemon-tvs-cli
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN_GUI="$TARGET_DIR/release/LemonTVs"
BIN_CLI="$TARGET_DIR/release/lemon-tvs"
for b in "$BIN_GUI" "$BIN_CLI"; do
    [ -x "$b" ] || { echo "找不到编译结果：$b" >&2; exit 1; }
done
"$BIN_GUI" --version
"$BIN_CLI" --version

# ---------- 组装安装目录（/usr 布局） ----------
WORK="$(mktemp -d "${TMPDIR:-/tmp}/lemon-tvs-pkg.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
STAGE="$WORK/root"
install -Dm0755 "$BIN_GUI" "$STAGE/usr/bin/LemonTVs"
install -Dm0755 "$BIN_CLI" "$STAGE/usr/bin/lemon-tvs"
mkdir -p "$STAGE/usr/share/applications" "$STAGE/usr/share/metainfo" "$STAGE/usr/share/doc/lemon-tvs"
sed "s|@EXEC@|LemonTVs|" "$PKG_DIR/$APP_ID.desktop" > "$STAGE/usr/share/applications/$APP_ID.desktop"
sed -e "s|@VERSION@|$VERSION|" -e "s|@DATE@|$(date -u +%Y-%m-%d)|" "$PKG_DIR/$APP_ID.metainfo.xml" > "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
install -m0644 "$ROOT/LICENSE" "$STAGE/usr/share/doc/lemon-tvs/copyright"

# 图标：hicolor 下 scalable + 各尺寸 PNG
ICONS="$WORK/icons"   # 平铺一份给 tar.gz 用
mkdir -p "$ICONS"
if [ -f "$ICON_DIR/LemonTVs.svg" ]; then
    install -Dm0644 "$ICON_DIR/LemonTVs.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
    cp "$ICON_DIR/LemonTVs.svg" "$ICONS/$APP_ID.svg"
else
    warn "缺少 assets/icon/LemonTVs.svg"
fi
PNG_COUNT=0
for s in 16 24 32 48 64 128 256 512; do
    f="$ICON_DIR/png/$s.png"
    if [ -f "$f" ]; then
        install -Dm0644 "$f" "$STAGE/usr/share/icons/hicolor/${s}x${s}/apps/$APP_ID.png"
        cp "$f" "$ICONS/$APP_ID-$s.png"
        PNG_COUNT=$((PNG_COUNT + 1))
    fi
done
[ "$PNG_COUNT" -gt 0 ] || warn "assets/icon/png/ 下没有 PNG 图标"

INSTALLED_KB="$(du -sk "$STAGE/usr" | cut -f1)"

# ---------- deb ----------
DEB_VERSION="${VERSION//-/\~}"
DEB_ROOT="$WORK/deb"
cp -a "$STAGE" "$DEB_ROOT"
mkdir -p "$DEB_ROOT/DEBIAN"
cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: lemon-tvs
Version: $DEB_VERSION
Architecture: $DEB_ARCH
Maintainer: LemonIT.CN <opensource@lemonit.cn>
Installed-Size: $INSTALLED_KB
Depends: libgtk-4-1 (>= 4.6), libc6 (>= 2.35)
Section: video
Priority: optional
Homepage: https://github.com/LemonITCN/lemon-tvs
Description: 柠檬影视库：搜索网盘里分享的影视资源
 从公开的 Telegram 频道检索网盘分享（夸克、百度、迅雷、阿里等），
 建立本地索引、检测链接有效性，可先转存到自己的网盘再分享；
 附带命令行 lemon-tvs 与给 AI 客户端用的 MCP 服务。
EOF
cat > "$DEB_ROOT/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
EOF
cp "$DEB_ROOT/DEBIAN/postinst" "$DEB_ROOT/DEBIAN/postrm"
sed -i 's/= "configure"/= "remove"/' "$DEB_ROOT/DEBIAN/postrm"
chmod 0755 "$DEB_ROOT/DEBIAN/postinst" "$DEB_ROOT/DEBIAN/postrm"
DEB_FILE="$OUT/lemon-tvs_${VERSION}_${DEB_ARCH}.deb"
dpkg-deb --root-owner-group -Zxz --build "$DEB_ROOT" "$DEB_FILE" >/dev/null
echo "deb：$DEB_FILE"

# ---------- rpm ----------
if command -v rpmbuild >/dev/null 2>&1; then
    RPM_VERSION="${VERSION//-/\~}"
    RPM_TOP="$WORK/rpmbuild"
    mkdir -p "$RPM_TOP"/{BUILD,RPMS,SOURCES,SPECS,SRPMS,BUILDROOT}
    sed "s|@VERSION@|$RPM_VERSION|" "$PKG_DIR/lemon-tvs.spec" > "$RPM_TOP/SPECS/lemon-tvs.spec"
    rpmbuild -bb --quiet --target "$RPM_ARCH" \
        --define "_topdir $RPM_TOP" --define "ltv_root $STAGE" \
        --define "_binary_payload w9.xzdio" \
        "$RPM_TOP/SPECS/lemon-tvs.spec" >/dev/null
    RPM_BUILT="$(find "$RPM_TOP/RPMS" -name '*.rpm' | head -n 1)"
    RPM_FILE="$OUT/lemon-tvs-${VERSION}-1.${RPM_ARCH}.rpm"
    cp "$RPM_BUILT" "$RPM_FILE"
    echo "rpm：$RPM_FILE"
else
    echo "没有 rpmbuild（apt install rpm），打不了 rpm 包" >&2
    exit 1
fi

# ---------- tar.gz（装到 ~/.local） ----------
TAR_NAME="LemonTVs-${VERSION}-linux-${RPM_ARCH}"
TAR_DIR="$WORK/$TAR_NAME"
mkdir -p "$TAR_DIR/icons"
install -m0755 "$BIN_GUI" "$TAR_DIR/LemonTVs"
install -m0755 "$BIN_CLI" "$TAR_DIR/lemon-tvs"
cp "$PKG_DIR/$APP_ID.desktop" "$TAR_DIR/$APP_ID.desktop"
cp -a "$ICONS/." "$TAR_DIR/icons/"
cp "$ROOT/LICENSE" "$TAR_DIR/LICENSE"
cat > "$TAR_DIR/install.sh" <<'EOF'
#!/bin/sh
# 柠檬影视库：装到当前用户的 ~/.local（不需要 root）。卸载：./install.sh --uninstall
# 需要系统里有 GTK 4.6 以上（Ubuntu 22.04 / Debian 12 / Fedora 36 起自带的 libgtk-4-1 / gtk4）。
set -e
APP_ID=cn.lemonit.LemonTVs
HERE="$(cd "$(dirname "$0")" && pwd)"
BIN="$HOME/.local/bin"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
APPS="$DATA/applications"
HICOLOR="$DATA/icons/hicolor"

refresh() {
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$APPS" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f "$HICOLOR" 2>/dev/null || true
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$BIN/LemonTVs" "$BIN/lemon-tvs" "$APPS/$APP_ID.desktop"
    rm -f "$HICOLOR"/*/apps/$APP_ID.png "$HICOLOR/scalable/apps/$APP_ID.svg"
    refresh
    echo "已卸载（数据目录 $DATA/lemon-tvs 保留）"
    exit 0
fi

mkdir -p "$BIN" "$APPS"
install -m0755 "$HERE/LemonTVs" "$BIN/LemonTVs"
install -m0755 "$HERE/lemon-tvs" "$BIN/lemon-tvs"
sed "s|@EXEC@|$BIN/LemonTVs|" "$HERE/$APP_ID.desktop" > "$APPS/$APP_ID.desktop"
if [ -f "$HERE/icons/$APP_ID.svg" ]; then
    mkdir -p "$HICOLOR/scalable/apps"
    cp "$HERE/icons/$APP_ID.svg" "$HICOLOR/scalable/apps/$APP_ID.svg"
fi
for f in "$HERE"/icons/$APP_ID-*.png; do
    [ -f "$f" ] || continue
    s="${f##*-}"; s="${s%.png}"
    mkdir -p "$HICOLOR/${s}x${s}/apps"
    cp "$f" "$HICOLOR/${s}x${s}/apps/$APP_ID.png"
done
refresh
echo "已安装到 $BIN（菜单里搜「柠檬影视库」；命令行 lemon-tvs）"
case ":$PATH:" in *":$BIN:"*) ;; *) echo "提示：$BIN 不在 PATH 里，命令行要用完整路径" ;; esac
EOF
chmod 0755 "$TAR_DIR/install.sh"
TAR_FILE="$OUT/$TAR_NAME.tar.gz"
tar -C "$WORK" --owner=0 --group=0 -czf "$TAR_FILE" "$TAR_NAME"
echo "tar.gz：$TAR_FILE"

( cd "$OUT" && sha256sum "$(basename "$DEB_FILE")" "$(basename "$RPM_FILE")" "$(basename "$TAR_FILE")" > "SHA256SUMS-linux-${RPM_ARCH}" )
echo "完成"
