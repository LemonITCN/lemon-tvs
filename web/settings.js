// 设置（对应 macOS Settings.swift / UpdateUI.swift）：偏好设置式标签栏 7 页，改动即时保存，出错就地红字。
// 桌面宽度为 680×540 的浮动窗口；窄屏为全屏页。Web 端多一个「退出登录」（通用页）。

import { call, onEvent, kernel, logout } from './api.js';
import { el, icon, button, flash, spinner, toggleSwitch, copyText, openURL, confirmDialog, togglePopover, Fmt } from './ui.js';
import { UpdateState, showRestartWait } from './update.js';

export const TABS = [
  { id: 'general', title: '通用', icon: 'settings' },
  { id: 'network', title: '网络', icon: 'globe' },
  { id: 'channels', title: '频道', icon: 'radio' },
  { id: 'drives', title: '我的网盘', icon: 'drive' },
  { id: 'mcp', title: 'MCP', icon: 'share' },
  { id: 'update', title: '更新', icon: 'download' },
  { id: 'about', title: '关于', icon: 'info' },
];

const REPO = 'https://github.com/LemonITCN/lemon-tvs';

// ---- 表单工具 ----

function form(rows) {
  const g = el('div.form');
  for (const [label, control, opts] of rows) {
    const row = el('div.form-row', null, el('div.form-label', { text: label }), el('div.form-control', null, control));
    if (opts && opts.top) row.classList.add('top');
    g.appendChild(row);
    if (opts && opts.ref) opts.ref(row);
  }
  return g;
}

function errorLabel() {
  const l = el('div.form-error.selectable');
  l.hidden = true;
  return l;
}

function showError(l, msg) {
  l.textContent = msg || '';
  l.hidden = !msg;
}

function textInput(placeholder, { width, secure, mono, cls } = {}) {
  const f = el(`input.input${mono ? '.mono' : ''}${cls ? '.' + cls : ''}`, {
    type: secure ? 'password' : 'text', placeholder, spellcheck: 'false', autocomplete: secure ? 'new-password' : 'off',
    autocapitalize: 'off', autocorrect: 'off',
  });
  if (width) f.style.width = `${width}px`;
  return f;
}

function resultLabel() {
  const l = el('div.result.selectable');
  l.hidden = true;
  return l;
}

function setResult(l, s, ok) {
  l.textContent = s || '';
  l.hidden = !s;
  l.classList.toggle('ok', !!ok);
  l.classList.toggle('error', !ok);
}

function prettyJSON(o) {
  return JSON.stringify(o, null, 2);
}

// ---- 设置窗口 ----

export class Settings {
  constructor({ onChanged }) {
    this.onChanged = onChanged || (() => {});
    this.onClose = () => {};
    this.panes = new Map();
    this.current = 'general';
    this.tabButtons = new Map();
    const toolbar = el('nav.s-toolbar', { role: 'tablist' });
    for (const t of TABS) {
      const b = el('button.s-tab', { type: 'button', role: 'tab', html: `${icon(t.icon, 20, 1.75)}<span>${t.title}</span>` });
      b.addEventListener('click', () => this.select(t.id));
      toolbar.appendChild(b);
      this.tabButtons.set(t.id, b);
    }
    this.titleEl = el('div.s-title');
    const close = button('', { style: 'icon', icon: 'x', title: '关闭（Esc）', onClick: () => this.close() });
    close.classList.add('s-close');
    const back = button('', { style: 'icon', icon: 'chevronLeft', title: '返回', onClick: () => this.close() });
    back.classList.add('s-back');
    this.body = el('div.s-body');
    this.win = el('div.s-window', { role: 'dialog', 'aria-modal': 'true', 'aria-label': '设置' },
      el('div.s-titlebar', null, back, this.titleEl, close), toolbar, this.body);
    this.overlay = el('div.s-overlay', null, this.win);
    this.overlay.hidden = true;
    this.overlay.addEventListener('pointerdown', (e) => { if (e.target === this.overlay) this.close(); });
    this.overlay.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && !e.defaultPrevented) { e.preventDefault(); this.close(); }
    });
    document.body.appendChild(this.overlay);
  }

  get isOpen() { return !this.overlay.hidden; }

  open(tab) {
    const wasOpen = this.isOpen;
    this.overlay.hidden = false;
    document.body.classList.add('modal-open');
    if (tab) this.select(tab);
    else if (!wasOpen || !this.panes.has(this.current)) this.select(this.current);
    else this.pane(this.current).reload();
    if (!wasOpen) {
      this.prevFocus = document.activeElement;
      this.tabButtons.get(this.current).focus({ preventScroll: true });
    }
  }

  close(fromPop) {
    if (!this.isOpen) return;
    this.overlay.hidden = true;
    this.onClose(!!fromPop);
    document.body.classList.remove('modal-open');
    if (this.prevFocus && this.prevFocus.focus) this.prevFocus.focus({ preventScroll: true });
  }

  pane(id) {
    if (this.panes.has(id)) return this.panes.get(id);
    const ctor = { general: GeneralPane, network: NetworkPane, channels: ChannelsPane, drives: DrivesPane, mcp: MCPPane, update: UpdatePane, about: AboutPane }[id];
    const p = new ctor();
    p.onChanged = () => this.onChanged();
    this.panes.set(id, p);
    return p;
  }

  select(id) {
    this.current = id;
    for (const [k, b] of this.tabButtons) {
      b.classList.toggle('selected', k === id);
      b.setAttribute('aria-selected', k === id ? 'true' : 'false');
    }
    const t = TABS.find((x) => x.id === id);
    this.titleEl.textContent = t ? t.title : '';
    const p = this.pane(id);
    this.body.replaceChildren(p.el);
    this.body.scrollTop = 0;
    const b = this.tabButtons.get(id);
    if (b && b.scrollIntoView) b.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    p.reload();
  }
}

class Pane {
  constructor(cls) {
    this.onChanged = () => {};
    this.el = el(`div.pane${cls ? '.' + cls : ''}`);
  }
  reload() {}
}

// ---- 1 通用 ----

class GeneralPane extends Pane {
  constructor() {
    super();
    this.limit = el('input.input.num', { type: 'number', min: 20, max: 2000, step: 1, inputmode: 'numeric', title: '20～2000' });
    this.limit.addEventListener('change', () => this.save({ result_limit: this.clampLimit(this.limit.value) }));
    const up = el('button.stepper-btn', { type: 'button', title: '加 50', html: icon('chevronUp', 12, 2.4) });
    const down = el('button.stepper-btn', { type: 'button', title: '减 50', html: icon('chevronDown', 12, 2.4) });
    up.addEventListener('click', () => this.step(50));
    down.addEventListener('click', () => this.step(-50));
    const stepper = el('div.stepper', null, up, down);
    this.checkOnOpen = el('input', { type: 'checkbox' });
    this.checkOnOpen.addEventListener('change', () => this.save({ check_on_open: this.checkOnOpen.checked }));
    this.historyBtn = button('清除', { title: '清除全部搜索历史', onClick: () => this.clearHistory() });
    this.indexLabel = el('span', { text: '' });
    this.indexBtn = button('清空索引', { style: 'danger', title: '删除已缓存到本机的全部资源', onClick: () => this.clearIndex() });
    this.logoutBtn = button('退出登录', { icon: 'logout', title: '退出这个浏览器的登录', onClick: () => this.logout() });
    this.err = errorLabel();
    this.el.append(form([
      ['每次搜索最多显示', el('div.row', null, this.limit, stepper, el('span.secondary', { text: '条' }))],
      ['资源详情', el('label.check', null, this.checkOnOpen, el('span', { text: '打开资源时自动检测有效性' }))],
      ['搜索历史', this.historyBtn],
      ['本地索引', el('div.row.gap12', null, this.indexLabel, this.indexBtn)],
      ['Web 端', this.logoutBtn],
    ]), this.err);
  }

  clampLimit(v) {
    const n = parseInt(v, 10);
    return Math.max(20, Math.min(2000, isNaN(n) ? 300 : n));
  }

  step(d) {
    const n = this.clampLimit((parseInt(this.limit.value, 10) || 300) + d);
    this.limit.value = n;
    this.save({ result_limit: n });
  }

  async reload() {
    try {
      const d = await call('settings.get');
      this.limit.value = d.result_limit ?? 300;
      this.checkOnOpen.checked = d.check_on_open ?? true;
    } catch (e) { showError(this.err, e.message); }
    this.loadIndex();
  }

  async loadIndex() {
    try {
      const d = await call('index.stats');
      this.indexLabel.textContent = `共 ${d.total ?? 0} 条`;
    } catch { /* 忽略 */ }
  }

  async save(p) {
    try {
      const d = await call('settings.set', p);
      showError(this.err, null);
      if (d && d.result_limit != null) this.limit.value = d.result_limit;
      this.onChanged();
    } catch (e) { showError(this.err, e.message); }
  }

  async clearHistory() {
    try {
      await call('history.clear');
      flash(this.historyBtn, '已清除');
      this.onChanged();
    } catch (e) { showError(this.err, e.message); }
  }

  async clearIndex() {
    if (!(await confirmDialog('清空本地索引？', '本机缓存的资源会全部删除，之后的搜索会重新从频道获取。', '清空'))) return;
    try {
      await call('index.clear');
      flash(this.indexBtn, '已清空');
      this.loadIndex();
    } catch (e) { showError(this.err, e.message); }
  }

  async logout() {
    this.logoutBtn.disabled = true;
    await logout();
    location.reload();
  }
}

// ---- 2 网络 ----

class NetworkPane extends Pane {
  constructor() {
    super();
    const radio = (value, text) => {
      const r = el('input', { type: 'radio', name: 'proxy_mode', value });
      r.addEventListener('change', () => { if (r.checked) this.modeChanged(value); });
      return [r, el('label.check', null, r, el('span', { text }))];
    };
    const [rSystem, lSystem] = radio('system', '跟随系统');
    const [rNone, lNone] = radio('none', '不使用代理');
    const [rCustom, lCustom] = radio('custom', '自定义');
    this.radios = { system: rSystem, none: rNone, custom: rCustom };
    this.proxy = textInput('http://127.0.0.1:7890 或 socks5://127.0.0.1:1080', { width: 340, mono: true });
    this.proxy.addEventListener('change', () => this.save({ proxy_mode: 'custom', proxy_url: this.proxy.value }));
    this.systemLabel = el('span.selectable');
    this.effectiveLabel = el('span.selectable');
    this.testBtn = button('测试连接', { title: '用第一个启用的频道试一次', onClick: () => this.test() });
    this.testSpin = spinner(true);
    this.testResult = resultLabel();
    this.err = errorLabel();
    this.el.append(form([
      ['代理', el('div.col', null, lSystem, lNone, lCustom), { top: true }],
      ['代理地址', this.proxy, { ref: (r) => { this.proxyRow = r; } }],
      ['系统代理', this.systemLabel],
      ['当前生效', this.effectiveLabel],
      ['', el('div.col', null, el('div.row', null, this.testBtn, this.testSpin), this.testResult)],
    ]), this.err);
  }

  async reload() {
    try { this.apply(await call('settings.get')); } catch (e) { showError(this.err, e.message); }
  }

  apply(d) {
    const mode = d.proxy_mode || 'system';
    for (const [k, r] of Object.entries(this.radios)) r.checked = k === mode;
    if (document.activeElement !== this.proxy) this.proxy.value = d.proxy_url || '';
    this.proxyRow.hidden = mode !== 'custom';
    this.systemLabel.textContent = d.system_proxy || '无';
    this.effectiveLabel.textContent = d.effective_proxy || '直连';
  }

  async save(p) {
    try {
      const d = await call('settings.set', p);
      showError(this.err, null);
      if (d) this.apply(d);
      this.onChanged();
    } catch (e) { showError(this.err, e.message); }
  }

  modeChanged(mode) {
    this.proxyRow.hidden = mode !== 'custom';
    if (mode === 'custom') {
      this.save({ proxy_mode: mode, proxy_url: this.proxy.value });
      this.proxy.focus();
    } else {
      this.save({ proxy_mode: mode });
    }
  }

  async test() {
    this.testBtn.disabled = true;
    this.testSpin.hidden = false;
    setResult(this.testResult, '', true);
    const finish = (s, ok) => {
      this.testBtn.disabled = false;
      this.testSpin.hidden = true;
      setResult(this.testResult, s, ok);
    };
    try {
      const list = await call('channels.list');
      const first = (list || []).find((c) => c.enabled);
      if (!first) { finish('没有启用的频道', false); return; }
      const d = await call('channels.test', { id: first.id });
      if (d && d.ok) finish(`连接正常：@${first.id} 返回 ${d.resources ?? 0} 条资源`, true);
      else finish(`@${first.id}：${(d && d.error) || '失败'}`, false);
    } catch (e) { finish(e.message, false); }
  }
}

// ---- 3 频道 ----

class ChannelsPane extends Pane {
  constructor() {
    super('pane-channels');
    this.channels = [];
    this.selected = null;
    this.tbody = el('tbody');
    const table = el('table.ch-table', null,
      el('thead', null, el('tr', null,
        el('th.c-en', { text: '启用' }), el('th.c-name', { text: '频道' }), el('th.c-count', { text: '已索引' }), el('th.c-last', { text: '上次结果' }))),
      this.tbody);
    this.tableWrap = el('div.ch-wrap', { tabindex: '0' }, table);
    this.tableWrap.addEventListener('keydown', (e) => this.onKey(e));
    this.input = textInput('频道名或 t.me 链接', { width: 240 });
    this.input.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); this.add(); } });
    this.addBtn = button('添加', { style: 'primary', onClick: () => this.add() });
    this.removeBtn = button('删除', { onClick: () => this.remove() });
    this.testBtn = button('测试', { onClick: () => this.test() });
    this.resetBtn = button('恢复默认', { title: '删除所有自定义频道，换回内置的默认列表', onClick: () => this.reset() });
    this.testSpin = spinner(true);
    this.result = resultLabel();
    this.el.append(this.tableWrap,
      el('div.ch-actions', null,
        el('div.row', null, this.input, this.addBtn),
        el('span.flex'),
        el('div.row', null, this.testSpin, this.removeBtn, this.testBtn, this.resetBtn)),
      this.result);
    this.updateButtons();
  }

  async reload() {
    try { this.handle(await call('channels.list')); } catch (e) { setResult(this.result, e.message, false); }
  }

  handle(list, success) {
    if (Array.isArray(list)) {
      this.channels = list;
      if (this.selected && !list.some((c) => c.id === this.selected)) this.selected = null;
      this.render();
    }
    if (success) setResult(this.result, success, true);
    this.onChanged();
  }

  render() {
    const rows = this.channels.map((c) => {
      const id = c.id || '';
      const cb = el('input', { type: 'checkbox', 'aria-label': `启用 @${id}` });
      cb.checked = !!c.enabled;
      cb.addEventListener('change', () => this.toggle(id, cb.checked));
      cb.addEventListener('click', (e) => e.stopPropagation());
      const name = c.name && c.name !== id ? `${c.name}（@${id}）` : `@${id}`;
      let last;
      if (c.last_error) last = el('td.c-last.error', { text: c.last_error, title: c.last_error });
      else last = el('td.c-last.secondary', { text: Fmt.dateTime(c.last_synced) || '—' });
      const tr = el('tr', { 'data-id': id, class: id === this.selected ? 'selected' : '' },
        el('td.c-en', null, cb),
        el('td.c-name', { text: name, title: `https://t.me/s/${id}` }),
        el('td.c-count.secondary', { text: String(c.resource_count ?? 0) }),
        last);
      tr.addEventListener('click', () => this.select(id));
      return tr;
    });
    this.tbody.replaceChildren(...rows);
    this.updateButtons();
  }

  select(id) {
    this.selected = id;
    for (const tr of this.tbody.children) tr.classList.toggle('selected', tr.dataset.id === id);
    this.updateButtons();
  }

  onKey(e) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    if (!this.channels.length) return;
    let i = this.channels.findIndex((c) => c.id === this.selected);
    i = i < 0 ? 0 : Math.max(0, Math.min(this.channels.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1)));
    this.select(this.channels[i].id);
    const tr = this.tbody.children[i];
    if (tr) tr.scrollIntoView({ block: 'nearest' });
  }

  updateButtons() {
    const has = !!this.selected;
    this.removeBtn.disabled = !has;
    this.testBtn.disabled = !has;
  }

  async toggle(id, on) {
    try { this.handle(await call('channels.set_enabled', { id, enabled: on })); } catch (e) { setResult(this.result, e.message, false); this.reload(); }
  }

  async add() {
    const s = this.input.value.trim();
    if (!s) return;
    try {
      const list = await call('channels.add', { id: s });
      this.input.value = '';
      this.handle(list, '已添加');
    } catch (e) { setResult(this.result, e.message, false); }
  }

  async remove() {
    const id = this.selected;
    if (!id) return;
    try { this.handle(await call('channels.remove', { id }), `已删除 @${id}`); } catch (e) { setResult(this.result, e.message, false); }
  }

  async test() {
    const id = this.selected;
    if (!id) return;
    this.testSpin.hidden = false;
    this.testBtn.disabled = true;
    setResult(this.result, '', true);
    try {
      const d = await call('channels.test', { id });
      if (d && d.ok) setResult(this.result, `@${id} 可用，返回 ${d.resources ?? 0} 条资源`, true);
      else setResult(this.result, `@${id}：${(d && d.error) || '失败'}`, false);
      this.reload();
    } catch (e) { setResult(this.result, e.message, false); }
    this.testSpin.hidden = true;
    this.updateButtons();
  }

  async reset() {
    if (!(await confirmDialog('恢复默认频道？', '自定义添加的频道会被删除，换回内置的默认列表。', '恢复默认'))) return;
    try { this.handle(await call('channels.reset'), '已恢复默认频道'); } catch (e) { setResult(this.result, e.message, false); }
  }
}

// ---- 4 我的网盘 ----

const FIELD_NAMES = { cookie: 'Cookie', client_id: 'Client ID', device_id: 'Device ID', refresh_token: 'Refresh Token' };

class DrivesPane extends Pane {
  constructor() {
    super();
    this.blocks = new Map();
    this.list = el('div.drives');
    this.el.append(el('p.note', { text: '配置并启用后，「获取链接」会先转存到自己的网盘再分享。' }), this.list);
  }

  async reload() {
    let list;
    try { list = await call('drives.list'); } catch { return; }
    for (const d of list || []) {
      if (!d.provider) continue;
      let b = this.blocks.get(d.provider);
      if (!b) {
        b = new DriveBlock(d.provider, (d.fields || []).map((f) => f.key));
        b.onChanged = () => this.onChanged();
        this.blocks.set(d.provider, b);
        this.list.appendChild(b.el);
      }
      b.apply(d);
    }
  }
}

class DriveBlock {
  constructor(provider, keys) {
    this.provider = provider;
    this.onChanged = () => {};
    this.title = el('span.drive-title');
    this.status = el('span.drive-status');
    this.toggle = toggleSwitch(() => this.call({ provider, enabled: this.toggle.checked }, null));
    this.fields = new Map();
    const rows = [];
    for (const k of keys) {
      const f = textInput('', { secure: true, cls: 'wide' });
      this.fields.set(k, f);
      rows.push([FIELD_NAMES[k] || k, f]);
    }
    this.folder = textInput('', { cls: 'wide' });
    // 目标目录失焦即保存；凭据要点「保存」
    this.folder.addEventListener('change', () => this.call({ provider, folder: this.folder.value }, null));
    rows.push(['目标目录', this.folder]);
    this.saveBtn = button('保存', { style: 'primary', onClick: () => this.save() });
    this.testBtn = button('测试', { title: '用保存的凭据登录一次，显示账号名', onClick: () => this.test() });
    this.spin = spinner(true);
    rows.push(['', el('div.row', null, this.saveBtn, this.testBtn, this.spin)]);
    this.result = resultLabel();
    const g = form(rows);
    g.classList.add('form-drive');
    this.el = el('div.drive-block', null,
      el('div.drive-head', null, this.title, this.status, el('span.flex'), el('span.secondary.small', { text: '启用' }), this.toggle),
      g, this.result);
  }

  apply(d) {
    this.title.textContent = d.name || this.provider;
    this.toggle.checked = !!d.enabled;
    const active = !!d.active;
    this.status.textContent = active ? '已启用' : d.configured ? '已配置，未启用' : '未配置';
    this.status.classList.toggle('accent', active);
    for (const f of d.fields || []) {
      const tf = this.fields.get(f.key);
      if (tf) tf.placeholder = f.set ? '已保存，留空不修改' : `粘贴 ${FIELD_NAMES[f.key] || f.key}`;
    }
    if (document.activeElement !== this.folder) this.folder.value = d.folder || '';
    this.folder.placeholder = d.folder_hint || '';
    this.folder.title = d.folder_hint || '';
  }

  async call(p, done) {
    try {
      const list = await call('drives.set', p);
      const d = (list || []).find((x) => x.provider === this.provider);
      if (d) this.apply(d);
      if (done) setResult(this.result, done, true);
      this.onChanged();
    } catch (e) { setResult(this.result, e.message, false); }
  }

  save() {
    const p = { provider: this.provider, enabled: this.toggle.checked, folder: this.folder.value };
    for (const [k, f] of this.fields) if (f.value) p[k] = f.value;
    this.call(p, '已保存');
    for (const f of this.fields.values()) f.value = '';
  }

  async test() {
    this.spin.hidden = false;
    this.testBtn.disabled = true;
    setResult(this.result, '', true);
    try {
      const d = await call('drives.test', { provider: this.provider });
      const acc = (d && d.account) || '';
      setResult(this.result, acc ? `连接正常：${acc}` : '连接正常', true);
    } catch (e) { setResult(this.result, e.message, false); }
    this.spin.hidden = true;
    this.testBtn.disabled = false;
  }
}

// ---- 5 MCP ----

class MCPPane extends Pane {
  constructor() {
    super();
    this.status = {};
    this.tokenVisible = false;
    this.stdioField = el('div.mono.selectable.break');
    this.stdioCopy = button('复制配置', { icon: 'copy', title: '复制给 AI 客户端用的 mcpServers 配置', onClick: () => this.copyStdio() });
    this.toggle = toggleSwitch((on) => this.toggled(on));
    this.state = el('span.small');
    this.port = el('input.input.num', { type: 'number', min: 1, max: 65535, placeholder: '17321', inputmode: 'numeric' });
    this.port.style.width = '90px';
    this.port.addEventListener('change', () => this.portCommitted());
    this.urlField = el('span.mono.selectable.small');
    this.tokenField = el('span.mono.selectable.small');
    this.showToken = button('显示', { style: 'link', onClick: () => { this.tokenVisible = !this.tokenVisible; this.apply(this.status); } });
    this.copyToken = button('复制', { style: 'link', onClick: () => { copyText(this.status.token || ''); flash(this.copyToken); } });
    this.resetToken = button('重置', { style: 'link', title: '生成新令牌，旧令牌立即失效', onClick: () => this.reset() });
    this.resetToken.classList.add('danger-link');
    this.httpCopy = button('复制配置', { icon: 'copy', title: '复制给 AI 客户端用的 mcpServers 配置（含令牌）', onClick: () => this.copyHTTP() });
    this.err = errorLabel();
    const section = (s) => el('div.section-head', { text: s });
    this.el.append(
      section('本机程序（stdio）'),
      form([['命令', this.stdioField, { top: true }], ['', this.stdioCopy]]),
      section('HTTP 服务'),
      form([
        ['开启', el('div.row.gap10', null, this.toggle, this.state)],
        ['端口', this.port],
        ['地址', this.urlField],
        ['令牌', el('div.row.gap10.wrap', null, this.tokenField, this.showToken, this.copyToken, this.resetToken)],
        ['', this.httpCopy],
      ]),
      this.err);
    onEvent((ev) => { if (ev.type === 'mcp.status' && ev.status) this.apply(ev.status); });
  }

  async reload() {
    try { this.apply(await call('mcp.status')); } catch (e) { showError(this.err, e.message); }
  }

  apply(d) {
    this.status = d || {};
    const running = !!d.running;
    this.stdioField.textContent = d.stdio_command || '';
    this.toggle.checked = running;
    this.state.textContent = running ? '运行中' : d.enabled ? '未运行（端口被占用？）' : '已关闭';
    this.state.classList.toggle('accent', running);
    this.state.classList.toggle('secondary', !running);
    if (document.activeElement !== this.port) this.port.value = d.port ?? 17321;
    this.urlField.textContent = d.url || '';
    const token = d.token || '';
    this.tokenField.textContent = !token ? '（开启后生成）' : this.tokenVisible ? token : '•'.repeat(16);
    this.showToken.setText(this.tokenVisible ? '隐藏' : '显示');
    for (const b of [this.showToken, this.copyToken, this.resetToken]) b.disabled = !token;
  }

  async handle(p) {
    try {
      const d = await p;
      showError(this.err, null);
      if (d) this.apply(d);
    } catch (e) {
      showError(this.err, e.message);
      this.reload();
    }
  }

  toggled(on) {
    if (on) this.handle(call('mcp.start', { port: parseInt(this.port.value, 10) || 17321 }));
    else this.handle(call('mcp.stop'));
  }

  portCommitted() {
    const p = parseInt(this.port.value, 10);
    if (!(p > 0 && p < 65536)) { showError(this.err, '端口要在 1～65535 之间'); return; }
    if (this.status.running && this.status.port !== p) this.handle(call('mcp.start', { port: p }));
  }

  async reset() {
    if (!(await confirmDialog('重置令牌？', '已经配置了旧令牌的 AI 客户端需要换成新令牌。', '重置'))) return;
    this.handle(call('mcp.reset_token'));
  }

  copyStdio() {
    copyText(prettyJSON({ mcpServers: { 'lemon-tvs': { args: ['mcp'], command: this.status.stdio_command || '' } } }));
    flash(this.stdioCopy);
  }

  copyHTTP() {
    copyText(prettyJSON({ mcpServers: { 'lemon-tvs': { headers: { Authorization: `Bearer ${this.status.token || ''}` }, type: 'http', url: this.status.url || '' } } }));
    flash(this.httpCopy);
  }
}

// ---- 6 更新 ----

class UpdatePane extends Pane {
  constructor() {
    super();
    this.info = {};
    this.installing = false;
    // 顶部
    this.currentLabel = el('span.u-current');
    this.infoBtn = button('', { style: 'icon', icon: 'info', title: '关于在线更新', onClick: () => this.showInfo() });
    this.checkSpin = spinner(true);
    this.checkBtn = button('检查更新', { icon: 'rotate', onClick: () => this.check() });
    this.statusLabel = el('div.u-status.selectable');
    // 上次失败
    this.failText = el('div.u-fail-text.selectable');
    const failClose = button('', { style: 'icon', icon: 'x', title: '关闭', onClick: () => this.dismissFailure() });
    failClose.classList.add('danger-icon');
    this.failBox = el('div.u-fail', null, el('span.u-fail-icon', { html: icon('alert', 15) }), this.failText, failClose);
    // 新版本卡片
    this.versionLabel = el('span.u-version');
    this.dateLabel = el('span.u-date');
    this.notes = el('div.u-notes.selectable');
    this.downloadBtn = button('下载更新', { style: 'primary', icon: 'download', onClick: () => this.download() });
    this.installBtn = button('重启并安装', { style: 'primary', icon: 'refresh', onClick: () => this.install() });
    this.cancelBtn = button('取消', { onClick: () => this.cancel() });
    this.progress = el('progress.u-progress', { max: 1, value: 0 });
    this.progressLabel = el('span.u-progress-label');
    this.openPage = button('打开下载页', { icon: 'compass', onClick: () => openURL(this.info.release_url) });
    this.reasonLabel = el('div.u-reason.selectable');
    this.actionError = el('div.form-error.selectable');
    this.commandLabel = el('div.mono.selectable.break.flex');
    this.commandCopy = button('复制', { icon: 'copy', onClick: () => { copyText(this.commandLabel.textContent); flash(this.commandCopy); } });
    this.commandBox = el('div.u-command', null, this.commandLabel, this.commandCopy);
    this.commandBox.hidden = true;
    this.card = el('div.u-card', null,
      el('div.u-card-title', null, this.versionLabel, this.dateLabel),
      this.notes, el('div.hsep'),
      el('div.row.gap10.wrap', null, this.downloadBtn, this.installBtn, this.progress, this.progressLabel, this.cancelBtn, this.openPage),
      this.reasonLabel, this.actionError, this.commandBox);
    // 自动检查
    this.autoSwitch = toggleSwitch((on) => this.toggleAuto(on));
    const autoRow = el('div.row.gap10', { title: '启动后与之后每天检查一次' }, this.autoSwitch, el('span', { text: '自动检查更新' }));
    this.err = errorLabel();
    this.el.append(
      el('div.u-header', null, this.currentLabel, this.infoBtn, el('span.flex'), this.checkSpin, this.checkBtn),
      this.statusLabel, this.failBox, this.card, autoRow, this.err);
    UpdateState.observe((d) => this.apply(d));
    this.apply(UpdateState.info);
  }

  async reload() {
    UpdateState.refresh();
    try {
      const d = await call('settings.get');
      this.autoSwitch.checked = d.update_auto_check ?? true;
    } catch { /* 忽略 */ }
    // 打开过「更新」页就不再在状态栏提示当前这一条
    const p = UpdateState.prompt;
    if (p) { UpdateState.seen.add(p.key); UpdateState.apply(UpdateState.info); }
  }

  apply(d) {
    this.info = d || {};
    const str = (k) => (typeof d[k] === 'string' ? d[k] : '');
    const current = d.current || kernel.info.version || '';
    this.currentLabel.textContent = `当前版本 ${current}`;
    const checking = !!d.checking;
    this.checkSpin.hidden = !checking;
    this.checkBtn.disabled = checking;
    const available = !!d.available;
    const latest = str('latest');
    const error = str('error');
    let status;
    if (checking) status = '正在检查…';
    else if (error) status = `检查失败：${error}`;
    else if (available) status = `发现新版本 ${latest}`;
    else if (latest) status = '已是最新版本';
    else if (!d.checked_at) status = '还没有检查过更新';
    else status = '已是最新版本';
    if (!checking && d.checked_at) {
      const t = Fmt.dateTime(d.checked_at);
      if (t) status += ` · 上次检查 ${t}`;
    }
    this.statusLabel.textContent = status;
    this.statusLabel.classList.toggle('error', !!error && !checking);

    const last = d.last_result;
    if (last && last.ok === false) {
      this.failText.textContent = `上次更新到 ${last.to || ''} 没有完成：${last.message || ''}`;
      this.failBox.hidden = false;
    } else {
      this.failBox.hidden = true;
    }
    if (typeof d.auto_check === 'boolean') this.autoSwitch.checked = d.auto_check;

    this.card.hidden = !available;
    if (!available) return;
    this.versionLabel.textContent = `版本 ${latest}`;
    this.dateLabel.textContent = d.published_at ? Fmt.dateTime(d.published_at) : '';
    const notes = str('notes').trim();
    this.notes.textContent = notes || '没有更新说明';
    this.notes.classList.toggle('secondary', !notes);

    const canInstall = !!d.can_install;
    const action = str('action');
    const dl = d.download || {};
    const state = dl.state || 'idle';
    const done = Number(dl.done) || 0;
    let total = Number(dl.total) || 0;
    const size = Number(d.size) || 0;
    if (total <= 0) total = size;

    for (const x of [this.downloadBtn, this.installBtn, this.progress, this.progressLabel, this.cancelBtn, this.openPage, this.reasonLabel, this.actionError]) x.hidden = true;
    if (state !== 'ready' || action !== 'manual') this.commandBox.hidden = true;

    if (!canInstall) {
      const reason = str('reason');
      this.reasonLabel.textContent = reason;
      this.reasonLabel.hidden = !reason;
      this.openPage.hidden = !str('release_url');
      return;
    }
    if (state === 'downloading') {
      this.progress.hidden = false;
      this.progressLabel.hidden = false;
      this.cancelBtn.hidden = false;
      if (total > 0) this.progress.value = Math.min(1, done / total);
      else this.progress.removeAttribute('value');
      this.progressLabel.textContent = total > 0 ? `${Fmt.bytes(done)} / ${Fmt.bytes(total)}` : Fmt.bytes(done);
    } else if (state === 'ready') {
      this.installBtn.hidden = false;
      this.installBtn.setText(action === 'manual' ? '安装' : '重启并安装');
      this.installBtn.disabled = this.installing;
    } else {
      this.downloadBtn.hidden = false;
      this.downloadBtn.setText(size > 0 ? `下载更新（${Fmt.bytes(size)}）` : '下载更新');
      if (state === 'failed' && dl.error) {
        this.actionError.textContent = dl.error;
        this.actionError.hidden = false;
      }
    }
  }

  async check() {
    showError(this.err, null);
    this.checkBtn.disabled = true;
    this.checkSpin.hidden = false;
    try { await UpdateState.call('update.check'); } catch (e) {
      showError(this.err, e.message);
      this.checkBtn.disabled = false;
      this.checkSpin.hidden = true;
    }
  }

  async download() {
    showError(this.err, null);
    try { await UpdateState.call('update.download'); } catch (e) { showError(this.err, e.message); }
  }

  async cancel() {
    try { await UpdateState.call('update.cancel'); } catch (e) { showError(this.err, e.message); }
  }

  async install() {
    showError(this.err, null);
    this.installing = true;
    this.installBtn.disabled = true;
    try {
      const d = (await call('update.install')) || {};
      this.installing = false;
      if (d.action === 'quit') {
        // 服务端回完这个请求后退出，由 systemd 换上新版本再拉起
        showRestartWait(this.info.current || kernel.info.version);
        return;
      }
      this.installBtn.disabled = false;
      const cmd = d.command || '';
      this.commandLabel.textContent = cmd;
      this.commandBox.hidden = !cmd;
      if (d.message) { this.reasonLabel.textContent = d.message; this.reasonLabel.hidden = false; }
    } catch (e) {
      this.installing = false;
      this.installBtn.disabled = false;
      showError(this.err, e.message);
      UpdateState.refresh();
    }
  }

  async dismissFailure() {
    const p = UpdateState.prompt;
    if (p && p.failed) UpdateState.seen.add(p.key);
    try { await UpdateState.call('update.dismiss'); } catch (e) { showError(this.err, e.message); }
  }

  async toggleAuto(on) {
    try {
      await call('settings.set', { update_auto_check: on });
      showError(this.err, null);
      this.onChanged();
      UpdateState.refresh();
    } catch (e) {
      showError(this.err, e.message);
      this.autoSwitch.checked = !on;
    }
  }

  showInfo() {
    togglePopover(this.infoBtn, () => el('div.popover-text', {
      text: '新版本的安装包先经官方 Ed25519 签名清单验签、再核对 SHA-256，全部一致才会安装。安装失败会保留原来的程序，原因在下次启动时显示。',
    }), { edge: 'bottom', width: 300 });
  }
}

// ---- 7 关于 ----

class AboutPane extends Pane {
  constructor() {
    super('pane-about');
    this.version = el('div.secondary.selectable');
    this.dataDir = el('div.about-dir.mono.selectable');
    const link = el('a.link.small', { href: REPO, target: '_blank', rel: 'noopener noreferrer', text: REPO });
    this.el.append(
      el('img.about-icon', { src: '/assets/img/icon-256.png', width: 96, height: 96, alt: '' }),
      el('div.about-name', { text: '柠檬影视库' }),
      el('div.secondary', { text: 'LemonTVs' }),
      this.version,
      el('div.about-dir-title', { text: '数据目录' }),
      this.dataDir,
      link,
      el('div.about-disclaimer', { text: '资源均来自公开网络分享，本程序只做检索，不存储任何文件。' }));
  }

  reload() {
    this.version.textContent = `版本 ${kernel.info.version || ''}`;
    this.dataDir.textContent = kernel.info.data_dir || '';
  }
}
