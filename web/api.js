// 浏览器 ⇄ lemon-tvs serve 接口（docs/web.md「接口」）
// /api/call 转发内核方法（docs/api.md），/api/events 为 Server-Sent Events。

const JSON_HEADERS = { 'Content-Type': 'application/json; charset=utf-8', 'X-LTV': '1' };

let unauthorized = () => {};
/** 会话过期（401）时调用：回到登录卡片 */
export function onUnauthorized(f) { unauthorized = f; }

export class ApiError extends Error {
  constructor(message, status = 0) { super(message); this.status = status; }
}

async function post(path, body) {
  let res;
  try {
    res = await fetch(path, {
      method: 'POST',
      headers: JSON_HEADERS,
      credentials: 'same-origin',
      cache: 'no-store',
      body: JSON.stringify(body ?? {}),
    });
  } catch {
    throw new ApiError('连不上柠檬影视库服务，检查服务是否在运行');
  }
  let data = null;
  try { data = await res.json(); } catch { /* 非 JSON */ }
  return { res, data };
}

export async function getSession() {
  let res;
  try {
    res = await fetch('/api/session', { credentials: 'same-origin', cache: 'no-store' });
  } catch {
    throw new ApiError('连不上柠檬影视库服务，检查服务是否在运行');
  }
  if (!res.ok) throw new ApiError(`服务返回 ${res.status}`, res.status);
  return res.json();
}

export async function login(password) {
  const { res, data } = await post('/api/login', { password });
  if (res.ok && data && data.ok) return true;
  if (res.status === 429) throw new ApiError((data && data.error) || '尝试次数过多，请稍后再试', 429);
  throw new ApiError((data && data.error) || (res.status === 401 ? '密码不对' : `登录失败（${res.status}）`), res.status);
}

export async function logout() {
  try { await post('/api/logout', {}); } catch { /* 忽略 */ }
}

/** 调用内核方法：成功返回 result，失败抛出带中文信息的 ApiError */
export async function call(method, params = {}) {
  const { res, data } = await post('/api/call', { method, params });
  if (res.status === 401) {
    unauthorized();
    throw new ApiError('登录已过期，请重新登录', 401);
  }
  if (!data) throw new ApiError(`服务返回 ${res.status}`, res.status);
  if (data.ok) return data.result;
  throw new ApiError(data.error || '未知错误', res.status);
}

// ---- 事件 ----

const listeners = new Set();
let source = null;
let retryTimer = 0;
let openWaiters = [];
let connected = false;
let everConnected = false;
const reconnectHandlers = new Set();

/** 订阅内核事件，返回取消函数 */
export function onEvent(f) {
  listeners.add(f);
  return () => listeners.delete(f);
}

/** 事件流断线后重新连上时调用（用来补拉状态） */
export function onReconnect(f) {
  reconnectHandlers.add(f);
  return () => reconnectHandlers.delete(f);
}

export function connectEvents() {
  clearTimeout(retryTimer);
  if (source) source.close();
  let wasOpen = false;
  const es = new EventSource('/api/events', { withCredentials: true });
  source = es;
  es.onopen = () => {
    const reconnect = !connected && everConnected;
    connected = true;
    everConnected = true;
    wasOpen = true;
    openWaiters.forEach((f) => f());
    openWaiters = [];
    if (reconnect) reconnectHandlers.forEach((f) => { try { f(); } catch (e) { console.error(e); } });
  };
  es.onmessage = (m) => {
    let ev;
    try { ev = JSON.parse(m.data); } catch { return; }
    listeners.forEach((f) => { try { f(ev); } catch (e) { console.error(e); } });
  };
  es.onerror = () => {
    connected = false;
    if (es.readyState !== EventSource.CLOSED) return; // 浏览器自己在重连
    // 被关掉（401 或服务端断开且不再重试）：看会话是否还在，再自己重连
    es.close();
    if (source !== es) return;
    source = null;
    retryTimer = setTimeout(async () => {
      try {
        const s = await getSession();
        if (!s.authenticated) { unauthorized(); return; }
      } catch { /* 服务暂时连不上，稍后再试 */ }
      connectEvents();
    }, wasOpen ? 1000 : 3000);
  };
}
export function disconnectEvents() {
  clearTimeout(retryTimer);
  if (source) source.close();
  source = null;
  connected = false;
}

/** 等事件流连上（最多等 timeout 毫秒），免得搜索开始后的第一批事件丢失 */
export function eventsReady(timeout = 3000) {
  if (connected) return Promise.resolve();
  return new Promise((resolve) => {
    const t = setTimeout(resolve, timeout);
    openWaiters.push(() => { clearTimeout(t); resolve(); });
  });
}

// ---- 内核信息（app.info） ----

export const kernel = {
  info: {},
  providers: new Map(),
  providerOrder: [],
  setInfo(info) {
    this.info = info || {};
    this.providers = new Map();
    this.providerOrder = [];
    for (const p of this.info.providers || []) {
      if (!p || !p.id) continue;
      this.providers.set(p.id, { id: p.id, name: p.name || p.id, fullName: p.full_name || p.name || p.id, color: p.color || '' });
      this.providerOrder.push(p.id);
    }
  },
  provider(id) {
    return this.providers.get(id) || { id, name: id, fullName: id, color: '' };
  },
};
