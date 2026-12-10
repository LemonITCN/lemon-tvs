#!/bin/sh
# 柠檬影视库 Linux 无头版（docs/web.md）：musl 静态链接的单个 lemon-tvs，内嵌 Web 端网页，不依赖 GTK 与 glibc 版本，
# 树莓派 3B 起的 64 位 ARM、香橙派与 x86_64 服务器都能直接运行。
#
# 用法：scripts/build-headless.sh --version <x.y.z> [--out <目录，默认 dist>]
#
# 要在 Alpine（musl）容器里运行，架构跟随本机：x86_64 / aarch64。需要：Rust 工具链、build-base（rusqlite 自带的 SQLite 要编 C）。
#   docker run --rm -v "$PWD":/w -w /w rust:1-alpine sh -c 'apk add -q build-base && scripts/build-headless.sh --version 1.0.0'
# 产物：<out>/lemon-tvs-<版本>-linux-<arch>-headless.tar.gz（里面一个目录，目录里只有 lemon-tvs）
set -eu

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
[ -n "$VERSION" ] || { echo "缺少 --version <x.y.z>" >&2; exit 2; }

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
case "$OUT" in /*) ;; *) OUT="$ROOT/$OUT" ;; esac
mkdir -p "$OUT"

case "$(uname -m)" in
    x86_64|amd64) ARCH=x86_64 ;;
    aarch64|arm64) ARCH=aarch64 ;;
    *) echo "不支持的架构：$(uname -m)" >&2; exit 1 ;;
esac
TARGET="${ARCH}-unknown-linux-musl"
[ -f /etc/alpine-release ] || echo "警告：不是在 Alpine 里编译，确认已装 ${TARGET} 工具链与 musl C 编译器" >&2

cd "$ROOT"
echo "编译无头版 ${VERSION}（${TARGET}）"
LEMON_TVS_VERSION="$VERSION" LEMON_TVS_HEADLESS=1 RUSTFLAGS="-C target-feature=+crt-static" \
    cargo build --release --locked --target "$TARGET" -p lemon-tvs-cli
BIN="${CARGO_TARGET_DIR:-$ROOT/target}/$TARGET/release/lemon-tvs"
[ -x "$BIN" ] || { echo "找不到编译结果：$BIN" >&2; exit 1; }

# 必须是静态程序（不依赖系统的 C 库），版本号对得上
if command -v file >/dev/null 2>&1; then
    file "$BIN"
    file "$BIN" | grep -Eq 'static(ally|-pie) linked' || { echo "不是静态链接的程序" >&2; exit 1; }
fi
"$BIN" version | grep -qx "LemonTVs ${VERSION}" || { echo "版本号不对：$("$BIN" version)" >&2; exit 1; }

NAME="lemon-tvs-${VERSION}-linux-${ARCH}-headless"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/lemon-tvs-headless.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/$NAME"
install -m 0755 "$BIN" "$WORK/$NAME/lemon-tvs"
tar -C "$WORK" --owner=0 --group=0 -czf "$OUT/$NAME.tar.gz" "$NAME" 2>/dev/null || tar -C "$WORK" -czf "$OUT/$NAME.tar.gz" "$NAME"
ls -l "$OUT/$NAME.tar.gz"
