#!/usr/bin/env bash
# Git for Windows 默认按 CRLF 检出：下一行让 bash 忽略行尾的 \r（行尾的 # 不能删；其他系统上这行什么也不做）
(set -o igncr) 2>/dev/null && set -o igncr; #
# 柠檬影视库 Windows 版构建与打包：Rust 内核 DLL + 命令行，C# WPF 界面，免安装 zip 与 Inno Setup 安装包。
#
# 用法：scripts/build-windows.sh --version <x.y.z> --arch <x64|arm64> [--installer] [--out <目录，默认 dist>]
#       scripts/build-windows.sh --check [--arch <x64|arm64>]     只编译检查界面（任何系统，跳过 Rust 与打包）
#
# 在 Windows（GitHub windows-2025 runner 的 Git Bash）上运行。需要：Rust（对应的 *-pc-windows-msvc 目标）、
# .NET SDK（dotnet，编译 .NET Framework 4.8 程序）、--installer 时还要 Inno Setup 6（ISCC.exe，PATH 或 Program Files (x86)\Inno Setup 6）。
# macOS / Linux 上只能用 --check（dotnet 在 PATH、~/.dotnet 或 /usr/local/share/dotnet 里找；也可用环境变量 DOTNET 指定）。
#
# 产物（<out>/）：
#   LemonTVs-<版本>-windows-<架构>/                 组装好的程序目录：LemonTVs.exe、LemonTVs.exe.config、lemon_tvs_core.dll、lemon-tvs.exe、LICENSE
#   LemonTVs-<版本>-windows-<架构>-portable.zip     免安装版（解压即用）
#   LemonTVs-<版本>-windows-<架构>-setup.exe        安装包（--installer）
set -euo pipefail

VERSION=""
ARCH=""
INSTALLER=0
CHECK=0
OUT="dist"
while [ $# -gt 0 ]; do
    case "$1" in
        --version) VERSION="${2:-}"; shift 2 ;;
        --arch) ARCH="${2:-}"; shift 2 ;;
        --out) OUT="${2:-}"; shift 2 ;;
        --installer) INSTALLER=1; shift ;;
        --check) CHECK=1; shift ;;
        -h|--help) sed -n '4,16p' "$0"; exit 0 ;;
        *) echo "未知参数：$1" >&2; exit 2 ;;
    esac
done

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROJ="$ROOT/windows/LemonTVs/LemonTVs.csproj"
ISS="$ROOT/windows/installer/LemonTVs.iss"

IS_WINDOWS=0
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) IS_WINDOWS=1 ;; esac
winpath() { if [ "$IS_WINDOWS" = 1 ]; then cygpath -w "$1"; else printf '%s' "$1"; fi; }

if [ "$IS_WINDOWS" = 0 ] && [ "$CHECK" = 0 ]; then
    echo "不是 Windows：只能加 --check 做界面的编译检查（Rust 的 Windows 目标与打包要在 Windows 上做）" >&2
    exit 2
fi
if [ "$CHECK" = 1 ]; then
    [ -n "$ARCH" ] || ARCH=x64
    [ -n "$VERSION" ] || VERSION=0.0.0
fi
case "$ARCH" in
    x64) RUST_TARGET=x86_64-pc-windows-msvc; PLATFORM=x64 ;;
    arm64) RUST_TARGET=aarch64-pc-windows-msvc; PLATFORM=ARM64 ;;
    "") echo "缺少 --arch <x64|arm64>" >&2; exit 2 ;;
    *) echo "--arch 只能是 x64 或 arm64：${ARCH}" >&2; exit 2 ;;
esac
if [ -z "$VERSION" ]; then
    echo "缺少 --version <x.y.z>" >&2
    exit 2
fi
V="${VERSION#v}"
# 程序集版本只能是数字：去掉预发布与构建后缀（1.2.0-beta.1 → 1.2.0）
VNUM="${V%%[-+]*}"
case "$VNUM" in *[!0-9.]*|'') echo "版本号格式不对：${V}" >&2; exit 2 ;; esac

# ---------- dotnet ----------
DOTNET="${DOTNET:-}"
if [ -z "$DOTNET" ]; then
    if command -v dotnet >/dev/null 2>&1; then DOTNET=dotnet
    elif [ -x "$HOME/.dotnet/dotnet" ]; then DOTNET="$HOME/.dotnet/dotnet"
    elif [ -x /usr/local/share/dotnet/dotnet ]; then DOTNET=/usr/local/share/dotnet/dotnet
    else echo "没有找到 dotnet（装 .NET SDK 8 或更新，或用环境变量 DOTNET 指定）" >&2; exit 1
    fi
fi

# ---------- 只做编译检查 ----------
if [ "$CHECK" = 1 ]; then
    CHECK_OUT="$(mktemp -d "${TMPDIR:-/tmp}/lemon-tvs-win-check.XXXXXX")"
    trap 'rm -rf "$CHECK_OUT"' EXIT
    echo "编译检查 Windows 界面（${PLATFORM}，版本 ${V}）"
    "$DOTNET" build "$(winpath "$PROJ")" -c Release -nologo -v minimal \
        -p:Version="$VNUM" -p:InformationalVersion="$V" -p:PlatformTarget="$PLATFORM" \
        -p:TreatWarningsAsErrors=true -o "$(winpath "$CHECK_OUT")"
    echo "编译检查通过"
    exit 0
fi

case "$OUT" in /*|[A-Za-z]:*) ;; *) OUT="$ROOT/$OUT" ;; esac
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/lemon-tvs-win.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
NAME="LemonTVs-$V-windows-$ARCH"
echo "柠檬影视库 Windows 版 ${V}（${ARCH}），输出到 ${OUT}"

# ---------- 1. Rust 内核 DLL 与命令行 ----------
cd "$ROOT"
echo "编译内核与命令行（${RUST_TARGET}）"
LEMON_TVS_VERSION="$V" cargo build --release --locked --target "$RUST_TARGET" -p lemon-tvs-ffi -p lemon-tvs-cli
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
DLL="$TARGET_DIR/$RUST_TARGET/release/lemon_tvs_core.dll"
CLI="$TARGET_DIR/$RUST_TARGET/release/lemon-tvs.exe"
for f in "$DLL" "$CLI"; do
    [ -f "$f" ] || { echo "找不到编译结果：${f}" >&2; exit 1; }
done

# ---------- 2. 界面 LemonTVs.exe ----------
echo "编译界面（${PLATFORM}）"
"$DOTNET" build "$(winpath "$PROJ")" -c Release -nologo -v minimal \
    -p:Version="$VNUM" -p:InformationalVersion="$V" -p:PlatformTarget="$PLATFORM" \
    -o "$(winpath "$WORK/ui")"

# ---------- 3. 组装与 zip ----------
STAGE="$OUT/$NAME"
rm -rf "$STAGE"
mkdir -p "$STAGE"
for f in LemonTVs.exe LemonTVs.exe.config; do
    [ -f "$WORK/ui/$f" ] || { echo "界面编译产物里缺少 ${f}" >&2; exit 1; }
    cp "$WORK/ui/$f" "$STAGE/"
done
cp "$DLL" "$STAGE/lemon_tvs_core.dll"
cp "$CLI" "$STAGE/lemon-tvs.exe"
if [ -f "$ROOT/LICENSE" ]; then
    cp "$ROOT/LICENSE" "$STAGE/LICENSE"
else
    echo "警告：仓库根目录没有 LICENSE，包里不带许可证文件" >&2
fi

ZIP="$NAME-portable.zip"
rm -f "$OUT/$ZIP"
WIN_TAR=/c/Windows/System32/tar.exe
if command -v zip >/dev/null 2>&1; then
    (cd "$OUT" && zip -q -r -X "$ZIP" "$NAME")
elif [ -x "$WIN_TAR" ]; then
    (cd "$OUT" && "$WIN_TAR" -a -c -f "$ZIP" "$NAME")
else
    powershell.exe -NoProfile -NonInteractive -Command "Compress-Archive -Path '$(winpath "$STAGE")' -DestinationPath '$(winpath "$OUT/$ZIP")' -Force"
fi
echo "  免安装版 ${ZIP}"

# ---------- 4. 安装包（Inno Setup 6） ----------
if [ "$INSTALLER" = 1 ]; then
    ISCC="${ISCC:-}"
    if [ -z "$ISCC" ]; then
        for c in iscc ISCC.exe "/c/Program Files (x86)/Inno Setup 6/ISCC.exe" "/c/Program Files/Inno Setup 6/ISCC.exe"; do
            if command -v "$c" >/dev/null 2>&1; then ISCC="$(command -v "$c")"; break; fi
            if [ -x "$c" ]; then ISCC="$c"; break; fi
        done
    fi
    [ -n "$ISCC" ] || { echo "没有找到 Inno Setup 6（ISCC.exe）；装好后再试，或用环境变量 ISCC 指定路径" >&2; exit 1; }
    echo "生成安装包（${ISCC}）"
    # /D 开头的参数不能让 Git Bash 当成路径改写
    MSYS2_ARG_CONV_EXCL='*' "$ISCC" /Q \
        "/DAppVersion=$V" "/DAppVersionNum=$VNUM" "/DArch=$ARCH" \
        "/DSourceDir=$(winpath "$STAGE")" "/DOutputDir=$(winpath "$OUT")" \
        "$(winpath "$ISS")"
    [ -f "$OUT/$NAME-setup.exe" ] || { echo "安装包没有生成：$OUT/$NAME-setup.exe" >&2; exit 1; }
    echo "  安装包 ${NAME}-setup.exe"
fi

echo "完成"
