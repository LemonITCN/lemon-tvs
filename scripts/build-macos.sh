#!/usr/bin/env bash
# 柠檬影视库 macOS 打包：Rust 内核静态库 + 命令行（arm64/x86_64 通用版）→ Swift 界面 → LemonTVs.app → DMG
#
# 用法：scripts/build-macos.sh --version <x.y.z> [--sign <证书通用名>] [--keychain <钥匙串路径>] [--out <目录，默认 dist>] [--selftest]
#   --sign      用指定证书签名（hardened runtime）；不给则 ad-hoc 签名
#   --keychain  证书所在钥匙串（CI 里临时钥匙串用）
#   --selftest  打包后对 .app 跑一遍离屏自测，截图与 report.json 放在 <out>/selftest/
#
# 注意：macOS 自带 bash 3.2 会把紧跟在 $变量 后面的中文当成变量名的一部分，变量后接中文一律写 ${V}。
set -euo pipefail

VERSION=""
SIGN=""
KEYCHAIN=""
OUT="dist"
SELFTEST=0

while [ $# -gt 0 ]; do
    case "$1" in
        --version) VERSION="${2:-}"; shift 2 ;;
        --sign) SIGN="${2:-}"; shift 2 ;;
        --keychain) KEYCHAIN="${2:-}"; shift 2 ;;
        --out) OUT="${2:-}"; shift 2 ;;
        --selftest) SELFTEST=1; shift ;;
        -h|--help) sed -n '2,8p' "$0"; exit 0 ;;
        *) echo "未知参数：${1}" >&2; exit 2 ;;
    esac
done

if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "缺少或不合法的 --version（例如 1.0.0）：${VERSION}" >&2
    exit 2
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
case "$OUT" in /*) ;; *) OUT="${ROOT}/${OUT}" ;; esac
mkdir -p "$OUT"

log() { echo "==> $*"; }
warn() { echo "警告：$*" >&2; }

# ---------- 1 Rust：两个架构的静态库与命令行，再合成通用版 ----------
# 单独的产物目录，免得和其他平台的构建（同一个 target/）互相踩
export CARGO_TARGET_DIR="${ROOT}/target/macos"
export LEMON_TVS_VERSION="$VERSION"
export MACOSX_DEPLOYMENT_TARGET=13.0
# 工作区 release 配置 strip=true；交叉指定 --target 时它也会作用到宿主的过程宏 dylib，
# 被剥掉元数据后 rustc 报「can't find crate for xxx_derive」。过程宏 / 构建脚本不剥。
export CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP=false

TARGETS="aarch64-apple-darwin x86_64-apple-darwin"
if command -v rustup >/dev/null 2>&1; then
    for t in $TARGETS; do
        if ! rustup target list --installed | grep -qx "$t"; then
            log "安装 Rust 目标 ${t}"
            rustup target add "$t"
        fi
    done
fi
for t in $TARGETS; do
    log "编译内核与命令行（${t}，版本 ${VERSION}）"
    cargo build --release --locked -p lemon-tvs-ffi -p lemon-tvs-cli --target "$t"
done

UNI="${CARGO_TARGET_DIR}/universal"
mkdir -p "$UNI"
# 目录里只放 .a，避免链接器优先挑到 dylib
rm -f "$UNI"/*.dylib
lipo -create -output "${UNI}/liblemon_tvs_core.a" \
    "${CARGO_TARGET_DIR}/aarch64-apple-darwin/release/liblemon_tvs_core.a" \
    "${CARGO_TARGET_DIR}/x86_64-apple-darwin/release/liblemon_tvs_core.a"
lipo -create -output "${UNI}/lemon-tvs" \
    "${CARGO_TARGET_DIR}/aarch64-apple-darwin/release/lemon-tvs" \
    "${CARGO_TARGET_DIR}/x86_64-apple-darwin/release/lemon-tvs"
lipo -info "${UNI}/liblemon_tvs_core.a" "${UNI}/lemon-tvs"

# ---------- 2 Swift 界面（通用版） ----------
log "编译界面（arm64 + x86_64）"
export LEMON_TVS_RUST_LIB_DIR="$UNI"
SWIFT_ARGS=(-c release --arch arm64 --arch x86_64 --package-path "${ROOT}/macos")
BIN_DIR="$(swift build "${SWIFT_ARGS[@]}" --show-bin-path)"
# SwiftPM 不跟踪 -L 指过去的静态库：先删掉旧的可执行文件，保证重新链接到刚编出的内核
rm -f "${BIN_DIR}/LemonTVs"
swift build "${SWIFT_ARGS[@]}"
lipo -info "${BIN_DIR}/LemonTVs"

# ---------- 3 组装 .app ----------
APP="${OUT}/LemonTVs.app"
log "组装 ${APP}"
rm -rf "$APP"
mkdir -p "${APP}/Contents/MacOS" "${APP}/Contents/Helpers" "${APP}/Contents/Resources"
cp "${BIN_DIR}/LemonTVs" "${APP}/Contents/MacOS/LemonTVs"
cp "${UNI}/lemon-tvs" "${APP}/Contents/Helpers/lemon-tvs"
chmod 755 "${APP}/Contents/MacOS/LemonTVs" "${APP}/Contents/Helpers/lemon-tvs"

ICON_DIR="${ROOT}/assets/icon"
HAS_ICON=0
if [ -f "${ICON_DIR}/AppIcon.icns" ]; then
    cp "${ICON_DIR}/AppIcon.icns" "${APP}/Contents/Resources/AppIcon.icns"
    HAS_ICON=1
else
    warn "没有找到 ${ICON_DIR}/AppIcon.icns，程序将使用系统默认图标"
fi
for s in 32 64 128; do
    if [ -f "${ICON_DIR}/mark-${s}.png" ]; then
        cp "${ICON_DIR}/mark-${s}.png" "${APP}/Contents/Resources/mark-${s}.png"
    else
        warn "没有找到 ${ICON_DIR}/mark-${s}.png，界面里不显示该尺寸的标志"
    fi
done

BUILD_NUMBER="$(git -C "$ROOT" rev-list --count HEAD 2>/dev/null || echo 0)"
YEAR="$(date +%Y)"
ICON_KEY=""
if [ "$HAS_ICON" = 1 ]; then
    ICON_KEY="<key>CFBundleIconFile</key><string>AppIcon</string>"
fi
cat > "${APP}/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>cn.lemonit.lemontvs</string>
    <key>CFBundleName</key><string>LemonTVs</string>
    <key>CFBundleDisplayName</key><string>柠檬影视库</string>
    <key>CFBundleExecutable</key><string>LemonTVs</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleShortVersionString</key><string>${VERSION}</string>
    <key>CFBundleVersion</key><string>${BUILD_NUMBER}</string>
    <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
    <key>CFBundleAllowMixedLocalizations</key><true/>
    ${ICON_KEY}
    <key>LSMinimumSystemVersion</key><string>13.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.entertainment</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    <key>NSSupportsAutomaticTermination</key><false/>
    <key>NSHumanReadableCopyright</key><string>Copyright © ${YEAR} LemonIT.CN. MIT License.</string>
</dict>
</plist>
PLIST
plutil -lint "${APP}/Contents/Info.plist" >/dev/null

# ---------- 4 签名 ----------
SIGN_ARGS=(--force)
if [ -n "$SIGN" ]; then
    log "签名：${SIGN}"
    SIGN_ARGS+=(--sign "$SIGN" --options runtime --timestamp=none)
    if [ -n "$KEYCHAIN" ]; then
        SIGN_ARGS+=(--keychain "$KEYCHAIN")
    fi
else
    log "未指定证书，使用 ad-hoc 签名"
    SIGN_ARGS+=(--sign -)
fi
# 先签内层的命令行，再签整个 app
codesign "${SIGN_ARGS[@]}" --identifier cn.lemonit.lemontvs.cli "${APP}/Contents/Helpers/lemon-tvs"
codesign "${SIGN_ARGS[@]}" "$APP"
codesign --verify --deep --strict "$APP"

# ---------- 5 DMG ----------
DMG="${OUT}/LemonTVs-${VERSION}-macos-universal.dmg"
log "制作 ${DMG}"
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/lemontvs-dmg.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
cp -R "$APP" "${STAGE}/"
ln -s /Applications "${STAGE}/Applications"
rm -f "$DMG"
hdiutil create -volname LemonTVs -srcfolder "$STAGE" -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov "$DMG" >/dev/null
if [ -n "$SIGN" ]; then
    DMG_ARGS=(--force --sign "$SIGN" --timestamp=none)
    if [ -n "$KEYCHAIN" ]; then
        DMG_ARGS+=(--keychain "$KEYCHAIN")
    fi
    codesign "${DMG_ARGS[@]}" "$DMG"
fi

# ---------- 6 自测（可选） ----------
if [ "$SELFTEST" = 1 ]; then
    ST="${OUT}/selftest"
    rm -rf "$ST"
    log "离屏自测 → ${ST}"
    if ! "${APP}/Contents/MacOS/LemonTVs" --selftest "$ST"; then
        echo "自测失败，详见 ${ST}/report.json" >&2
        exit 1
    fi
    "${APP}/Contents/Helpers/lemon-tvs" --version >/dev/null 2>&1 || warn "命令行 lemon-tvs --version 运行失败"
fi

log "完成"
echo "  App：${APP}"
echo "  DMG：${DMG}（$(du -h "$DMG" | cut -f1)）"
