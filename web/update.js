// 自动更新状态（docs/api.md「自动更新」）：保存最近一次 UpdateInfo，转发 update.status 事件；
// 设置的「更新」页与状态栏胶囊都订阅它。另含 update.install 之后的「正在安装并重启…」等待页（docs/web.md）。

import { call, onEvent, onReconnect, getSession } from './api.js';
import { el, icon } from './ui.js';

class UpdateStateClass {
  constructor() {
    this.info = {};
    this.observers = new Set();
    /** 本次打开网页后已提示过（点过或关过）的版本 / 失败记录，不再出现胶囊 */
    this.seen = new Set();
    onEvent((ev) => { if (ev.type === 'update.status' && ev.status) this.apply(ev.status); });
    onReconnect(() => this.refresh());
  }

  apply(d) {
    this.info = d || {};
    this.observers.forEach((f) => f(this.info));
  }

  observe(f) {
    this.observers.add(f);
    return () => this.observers.delete(f);
  }

  async refresh() {
    try { this.apply(await call('update.status')); } catch { /* 忽略 */ }
  }

  /** 调用返回 UpdateInfo 的方法并刷新；失败抛出 */
  async call(method) {
    const d = await call(method);
    if (d && typeof d === 'object') this.apply(d);
    return d;
  }

  /** 状态栏要提示的内容：{key, text, failed}；没有返回 null */
  get prompt() {
    const info = this.info;
    const last = info.last_result;
    if (last && last.ok === false) {
      const key = `fail:${last.to || ''}:${last.at || ''}`;
      if (!this.seen.has(key)) return { key, text: '更新没有完成', failed: true };
    }
    if (info.available && info.latest) {
      const key = `new:${info.latest}`;
      if (!this.seen.has(key)) return { key, text: `新版本 ${info.latest}`, failed: false };
    }
    return null;
  }
}

export const UpdateState = new UpdateStateClass();

/** 状态栏右侧的小胶囊（不弹窗、不抢焦点） */
export function createUpdatePill(onOpen) {
  const pill = el('button.update-pill', { type: 'button', title: '打开设置中的「更新」' });
  pill.hidden = true;
  let key = null;
  const refresh = () => {
    const p = UpdateState.prompt;
    if (!p) { pill.hidden = true; key = null; return; }
    key = p.key;
    pill.classList.toggle('failed', p.failed);
    pill.innerHTML = `${icon(p.failed ? 'alert' : 'download', 11, 2.4)}<span>${p.text}</span>`;
    pill.hidden = false;
  };
  pill.addEventListener('click', () => {
    if (key) UpdateState.seen.add(key);
    pill.hidden = true;
    onOpen();
  });
  UpdateState.observe(refresh);
  pill.refresh = refresh;
  return pill;
}

/**
 * update.install 返回 quit 后：服务端退出、由 systemd 拉起新版本。
 * 每 2 秒请求 /api/session，版本号变了就刷新页面。
 */
export function showRestartWait(fromVersion) {
  const hint = el('div.restart-hint', { text: '前台运行的 lemon-tvs serve 需要手动重新运行' });
  hint.hidden = true;
  const box = el('div.restart-card', null,
    el('span.spinner.spinner-lg'),
    el('div.restart-title', { text: '正在安装并重启…' }),
    el('div.restart-sub', { text: `当前版本 ${fromVersion || ''}`.trim() }),
    hint);
  const overlay = el('div.restart-overlay', null, box);
  document.body.appendChild(overlay);
  const started = Date.now();
  const tick = async () => {
    try {
      const s = await getSession();
      if (s && s.version && s.version !== fromVersion) {
        location.reload();
        return;
      }
    } catch { /* 正在重启，连不上是正常的 */ }
    if (Date.now() - started > 60000) hint.hidden = false;
    setTimeout(tick, 2000);
  };
  setTimeout(tick, 2000);
}
