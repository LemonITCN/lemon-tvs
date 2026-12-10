#!/usr/bin/env bash
# 无头版冒烟测试（docs/web.md）：解压发布包，开 Web 端，起 serve，测网页、未登录拒绝、登录、调用内核、错误密码锁定。
# 只用 bash 自带的 /dev/tcp，不需要 curl，干净的 Debian / Ubuntu 容器里就能跑。
#
# 用法：scripts/test-headless.sh <lemon-tvs-…-headless.tar.gz> <版本>
set -euo pipefail
PKG="$1"
VER="$2"
PORT=17399
W="$(mktemp -d)"
trap 'kill "$SP" 2>/dev/null || true; rm -rf "$W"' EXIT
tar -xzf "$PKG" -C "$W"
B="$(echo "$W"/lemon-tvs-*-headless/lemon-tvs)"
[ -x "$B" ] || { echo "包里没有 lemon-tvs" >&2; exit 1; }
"$B" version | grep -qx "LemonTVs ${VER}"
export LEMON_TVS_DATA_DIR="$W/data"

echo "ci-password-1" | "$B" web on --port "$PORT" --password-stdin
"$B" serve > "$W/serve.log" 2>&1 &
SP=$!

# req <方法> <路径> <请求体> [额外请求头…] → 打印整个响应
req() {
    local method="$1" path="$2" body="$3"
    shift 3
    exec 3<>"/dev/tcp/127.0.0.1/${PORT}"
    {
        printf '%s %s HTTP/1.1\r\nHost: 127.0.0.1:%s\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: %s\r\n' "$method" "$path" "$PORT" "${#body}"
        for h in "$@"; do printf '%s\r\n' "$h"; done
        printf '\r\n%s' "$body"
    } >&3
    cat <&3
    exec 3<&-
}

for _ in $(seq 1 30); do
    (exec 3<>"/dev/tcp/127.0.0.1/${PORT}") 2>/dev/null && break
    sleep 1
done

fail() { echo "失败：$*" >&2; echo "---- serve 日志 ----" >&2; cat "$W/serve.log" >&2; exit 1; }

req GET / "" | head -1 | grep -q "200 OK" || fail "首页"
req GET / "" | grep -q "<html" || fail "首页不是网页"
req POST /api/call '{"method":"app.info"}' "X-LTV: 1" | head -1 | grep -q 401 || fail "未登录应拒绝"
req POST /api/call '{"method":"app.info"}' | head -1 | grep -q 403 || fail "缺 X-LTV 应拒绝"
req POST /api/login '{"password":"wrong-pass"}' "X-LTV: 1" "Origin: http://evil.example" | head -1 | grep -q 403 || fail "跨站应拒绝"
req POST /api/login '{"password":"wrong-pass"}' "X-LTV: 1" | head -1 | grep -q 401 || fail "错误密码应 401"
C="$(req POST /api/login '{"password":"ci-password-1"}' "X-LTV: 1" | tr -d '\r' | sed -n 's/^Set-Cookie: \(ltv_session=[0-9a-f]*\).*/\1/p')"
[ -n "$C" ] || fail "登录没有拿到会话"
req GET /api/session "" "Cookie: $C" | grep -q '"authenticated":true' || fail "会话无效"
req POST /api/call '{"method":"app.info"}' "X-LTV: 1" "Cookie: $C" | grep -q "\"version\":\"${VER}\"" || fail "app.info"
req POST /api/call '{"method":"update.status"}' "X-LTV: 1" "Cookie: $C" | grep -q '"kind":"headless"' || fail "安装方式应为 headless"

# 改密码后旧会话作废（serve 每 2 秒看一次设置）
echo "ci-password-2" | "$B" web password --password-stdin
sleep 3
req POST /api/call '{"method":"app.info"}' "X-LTV: 1" "Cookie: $C" | head -1 | grep -q 401 || fail "改密码后旧会话应失效"

# 连续 5 次错误锁定
for _ in 1 2 3 4 5; do req POST /api/login '{"password":"nope-nope"}' "X-LTV: 1" >/dev/null; done
req POST /api/login '{"password":"ci-password-2"}' "X-LTV: 1" | head -1 | grep -q 429 || fail "连续错误应锁定"

# 关闭后端口不再监听
"$B" web off
sleep 3
if (exec 3<>"/dev/tcp/127.0.0.1/${PORT}") 2>/dev/null; then fail "关闭后端口仍在监听"; fi

cat "$W/serve.log"
echo "无头版测试通过"
