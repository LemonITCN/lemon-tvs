// 柠檬影视库 Web 端入口：登录卡片 / 主窗口（顶栏 + 网盘筛选条 + 结果列表 + 详情面板 + 状态栏）。
// 界面与交互对照 macOS 客户端（macos/Sources/LemonTVs/MainWindow.swift 等）。

import { call, getSession, login, onEvent, onUnauthorized, connectEvents, disconnectEvents, eventsReady, kernel } from './api.js';
import { el, icon, button, spinner, copyText, openURL, highlight, Fmt, popover, contextMenu, closeMenu, isTouch, isNarrow } from './ui.js';
import { DetailPanel } from './detail.js';
import { Settings } from './settings.js';
import { UpdateState, createUpdatePill } from './update.js';
import { isDownload, statusInfo } from './resource.js';

const app = document.getElementById('app');
const DOWNLOAD_KEY = '@download';

// ---------------- 登录 ----------------

function showLogin(name, message) {
  disconnectEvents();
  document.body.classList.remove('modal-open');
  document.querySelectorAll('.s-overlay, .popover, .menu, .alert-overlay').forEach((e) => e.remove());
  const pwd = el('input.input.login-input', { type: 'password', placeholder: '访问密码', autocomplete: 'current-password', 'aria-label': '访问密码' });
  const err = el('div.form-error.selectable');
  err.hidden = !message;
  err.textContent = message || '';
  const submit = button('登录', { style: 'primary' });
  submit.type = 'submit';
  const f = el('form.login-card', null,
    el('img.login-logo', { src: '/assets/img/mark-128.png', width: 64, height: 64, alt: '' }),
    el('div.login-name', { text: name || '柠檬影视库' }),
    el('div.login-field', null, el('span.login-lock', { html: icon('lock', 15) }), pwd),
    err,
    el('div.login-actions', null, submit));
  f.addEventListener('submit', async (e) => {
    e.preventDefault();
    if (!pwd.value) { pwd.focus(); return; }
    submit.disabled = true;
    submit.setText('正在登录…');
    err.hidden = true;
    try {
      await login(pwd.value);
      location.reload();
    } catch (ex) {
      err.textContent = ex.message;
      err.hidden = false;
      submit.disabled = false;
      submit.setText('登录');
      pwd.select();
    }
  });
  app.replaceChildren(el('div.login-page', null, f));
  document.title = name || '柠檬影视库';
  setTimeout(() => pwd.focus(), 0);
}

async function boot() {
  let s;
  try {
    s = await getSession();
  } catch (e) {
    // 服务连不上：显示原因，稍后重试
    app.replaceChildren(el('div.login-page', null, el('div.login-card', null,
      el('img.login-logo', { src: '/assets/img/mark-128.png', width: 64, height: 64, alt: '' }),
      el('div.login-name', { text: '柠檬影视库' }),
      el('div.form-error', { text: e.message }))));
    setTimeout(boot, 3000);
    return;
  }
  if (s.name) document.title = s.name;
  if (!s.authenticated) { showLogin(s.name); return; }
  onUnauthorized(() => showLogin(s.name, '登录已过期，请重新登录'));
  connectEvents();
  let info;
  try {
    info = await call('app.info');
  } catch (e) {
    if (e.status === 401) return;
    app.replaceChildren(el('div.login-page', null, el('div.login-card', null,
      el('div.login-name', { text: '柠檬影视库无法启动' }), el('div.form-error.selectable', { text: e.message }))));
    return;
  }
  kernel.setInfo(info);
  if (!kernel.info.version && s.version) kernel.info.version = s.version;
  const main = new MainWindow();
  app.replaceChildren(main.el);
  main.didInit();
  // 更新检查由 serve 每天自己做；网页只取当前状态（不联网）
  UpdateState.refresh();
}

// ---------------- 主窗口 ----------------

class MainWindow {
  constructor() {
    // 状态
    this.query = '';
    this.keywords = [];
    this.searchId = null;
    this.searching = false;
    this.store = new Map();
    this.all = [];
    this.shown = [];
    this.filter = null; // null = 全部
    this.selectedId = null;
    this.channelTotal = 0;
    this.channelReturned = 0;
    this.channelErrors = [];
    this.history = [];
    this.pending = [];
    this.searchToken = 0;
    this.checkOnOpen = true;
    this.activeDrives = {};
    this.build();
    onEvent((ev) => this.onEvent(ev));
    this.updateEmpty();
    this.updateStatus();
  }

  // ---- 布局 ----

  build() {
    // 顶栏 64
    const brand = el('div.brand', null,
      el('img.brand-logo', { src: '/assets/img/mark-64.png', width: 28, height: 28, alt: '' }),
      el('span.brand-name', { text: '柠檬影视库' }));
    this.input = el('input.search-input', {
      type: 'search', placeholder: '搜索影视、剧集、动漫…', 'aria-label': '搜索', autocomplete: 'off',
      spellcheck: 'false', enterkeyhint: 'search', autocapitalize: 'off', autocorrect: 'off',
    });
    this.clearBtn = el('button.search-clear', { type: 'button', title: '清空（Esc）', html: icon('clearFill', 16) });
    this.clearBtn.hidden = true;
    this.clearBtn.addEventListener('click', () => this.clearSearch());
    this.searchBox = el('div.search-box', null, el('span.search-icon', { html: icon('search', 15, 2.2) }), this.input, this.clearBtn);
    this.searchBox.addEventListener('mousedown', (e) => {
      if (e.target === this.searchBox) { e.preventDefault(); this.input.focus(); }
    });
    this.dropdown = el('div.history-dropdown', { role: 'listbox' });
    this.dropdown.hidden = true;
    // 点下拉里的条目不让输入框失焦
    this.dropdown.addEventListener('mousedown', (e) => e.preventDefault());
    const searchWrap = el('div.search-wrap', null, this.searchBox, this.dropdown);
    const gear = button('', { style: 'icon', icon: 'settings', size: 18, title: `设置（${mod()},）`, onClick: () => this.openSettings() });
    const top = el('header.topbar', null, brand, searchWrap, gear);

    this.input.addEventListener('focus', () => this.searchFocused());
    this.input.addEventListener('blur', () => {
      this.searchBox.classList.remove('focused');
      clearTimeout(this.hideDropdownTimer);
      this.hideDropdownTimer = setTimeout(() => this.hideDropdown(), 150);
    });
    this.input.addEventListener('input', () => {
      const empty = !this.input.value;
      this.clearBtn.hidden = empty;
      if (empty) this.showDropdownIfNeeded(); else this.hideDropdown();
    });
    this.input.addEventListener('keydown', (e) => this.searchKey(e));

    // 筛选条 44
    this.filterStack = el('div.filter-stack');
    this.filterBar = el('div.filterbar', null, this.filterStack);
    this.filterBar.hidden = true;

    // 提示条（全部频道失败）
    this.banner = el('div.banner', null,
      el('span.banner-icon', { html: icon('wifiOff', 15, 2.2) }),
      el('span.banner-text', { text: '连不上 Telegram，检查网络或在设置里配置代理' }),
      el('span.flex'),
      button('打开网络设置', { small: true, onClick: () => this.openSettings('network') }));
    this.banner.hidden = true;

    // 列表
    this.list = el('div.result-list', { tabindex: '0', role: 'listbox', 'aria-label': '搜索结果' });
    this.list.addEventListener('keydown', (e) => this.listKey(e));
    this.list.addEventListener('click', (e) => this.listClick(e));
    this.list.addEventListener('dblclick', (e) => {
      const row = e.target.closest('.row-item');
      if (row && !e.target.closest('.row-more')) this.copy(row.dataset.id);
    });
    this.list.addEventListener('contextmenu', (e) => {
      const row = e.target.closest('.row-item');
      if (!row) return;
      e.preventDefault();
      this.select(row.dataset.id, { scroll: false, openDetail: !isNarrow() });
      this.showMenu(row.dataset.id, e.clientX, e.clientY);
    });

    // 空状态
    this.emptyLogo = el('img.empty-logo', { src: '/assets/img/mark-128.png', width: 72, height: 72, alt: '' });
    this.emptyTitle = el('div.empty-title');
    this.emptyTags = el('div.empty-tags');
    this.empty = el('div.empty', null, this.emptyLogo, this.emptyTitle, this.emptyTags);

    this.listArea = el('main.list-area', null, this.banner, this.list, this.empty);

    // 详情面板
    this.detail = new DetailPanel();
    this.detail.onClose = () => this.deselect();
    this.detail.onCopied = () => this.showToast('已复制');
    this.detail.checkOnOpen = () => this.checkOnOpen;
    this.detail.activeDrives = () => this.activeDrives;
    this.detail.onHealthChanged = (r) => this.resourceChanged(r);

    const body = el('div.body', null, this.listArea, this.detail.el);

    // 状态栏 28
    this.statusSpin = spinner(true);
    this.statusLabel = el('span.status-label');
    this.failBtn = el('button.status-fail', { type: 'button', title: '查看不可用的频道' });
    this.failBtn.hidden = true;
    this.failBtn.addEventListener('click', () => this.showFailures());
    this.toast = el('span.toast');
    this.toast.hidden = true;
    this.updatePill = createUpdatePill(() => this.openSettings('update'));
    const status = el('footer.statusbar', null,
      el('div.status-left', null, this.statusSpin, this.statusLabel, this.failBtn),
      el('div.status-right', null, this.toast, this.updatePill));

    this.el = el('div.window', null, top, this.filterBar, body, status);

    this.settings = new Settings({ onChanged: () => { this.refreshSettings(); this.loadHistory(); } });
    this.settings.onClose = (fromPop) => {
      if (!fromPop && history.state && history.state.settings) { this.ignorePop = true; history.back(); }
    };

    document.addEventListener('keydown', (e) => this.globalKey(e));
    window.addEventListener('popstate', () => {
      // 窄屏抽屉 / 设置页：系统返回手势关闭
      if (this.ignorePop) { this.ignorePop = false; return; }
      if (this.settings.isOpen) this.settings.close(true);
      else if (this.selectedId && isNarrow()) this.deselect(true);
    });
  }

  // ---- 启动 ----

  didInit() {
    this.refreshSettings();
    this.loadHistory();
    if (!isTouch()) this.focusSearch();
  }

  async refreshSettings() {
    call('settings.get').then((d) => { this.checkOnOpen = d.check_on_open ?? true; }).catch(() => {});
    call('drives.list').then((list) => {
      const m = {};
      for (const d of list || []) if (d.active && d.provider) m[d.provider] = d.name || d.provider;
      this.activeDrives = m;
    }).catch(() => {});
  }

  focusSearch() {
    this.input.focus();
  }

  openSettings(tab) {
    closeMenu();
    if (!this.settings.isOpen && isNarrow()) history.pushState({ settings: true }, '');
    this.settings.open(tab);
  }

  // ---- 搜索 ----

  async startSearch(text) {
    const q = String(text || '').trim();
    if (!q) return;
    if (this.input.value !== q) this.input.value = q;
    this.clearBtn.hidden = false;
    this.hideDropdown();
    this.cancelSearch();
    const token = ++this.searchToken;
    this.query = q;
    this.keywords = q.split(/[ \u3000]+/).filter(Boolean);
    this.store = new Map();
    this.all = [];
    this.filter = null;
    this.channelReturned = 0;
    this.channelErrors = [];
    this.channelTotal = 0;
    this.searching = true;
    this.banner.hidden = true;
    this.deselect();
    this.list.scrollTop = 0;
    this.applyFilter(false);
    this.updateStatus();
    // 先拿启用的频道数（状态栏要显示「已返回 x/y」），再开始
    try {
      const list = await call('channels.list');
      if (token !== this.searchToken || !this.searching) return;
      this.channelTotal = (list || []).filter((c) => c.enabled).length;
    } catch { if (token !== this.searchToken) return; }
    await eventsReady();
    if (token !== this.searchToken || !this.searching) return;
    try {
      const d = await call('search.start', { query: q });
      const id = d && d.search_id;
      if (token === this.searchToken && this.searching) {
        this.searchId = id;
        this.flushPending();
      } else if (id) {
        call('search.cancel', { search_id: id }).catch(() => {});
      }
    } catch (e) {
      if (token !== this.searchToken) return;
      this.searching = false;
      this.updateEmpty();
      this.updateStatus();
      this.statusLabel.textContent = e.message;
    }
  }

  flushPending() {
    const p = this.pending;
    this.pending = [];
    for (const ev of p) this.onEvent(ev);
  }

  cancelSearch() {
    if (this.searchId) call('search.cancel', { search_id: this.searchId }).catch(() => {});
    this.searchId = null;
    this.pending = [];
    this.searching = false;
  }

  onEvent(ev) {
    if (ev.type !== 'search.batch' && ev.type !== 'search.done') return;
    if (!this.searching || !ev.search_id) return;
    if (!this.searchId) { this.pending.push(ev); return; } // 结果先于 search.start 的返回到达
    if (ev.search_id !== this.searchId) return;
    if (ev.type === 'search.batch') this.onBatch(ev); else this.onDone();
  }

  onBatch(ev) {
    const source = ev.source || '';
    if (source !== 'local') {
      this.channelReturned += 1;
      if (ev.error) this.channelErrors.push([Fmt.source(source), ev.error]);
    }
    const items = (ev.items || []).filter((r) => r && r.id);
    if (items.length) {
      for (const r of items) this.store.set(r.id, normalize(r));
      this.all = [...this.store.values()].sort((a, b) =>
        a.updated_at === b.updated_at ? (a.id < b.id ? -1 : a.id > b.id ? 1 : 0) : (a.updated_at > b.updated_at ? -1 : 1));
      this.applyFilter(true);
    } else {
      this.updateEmpty();
    }
    this.updateStatus();
  }

  onDone() {
    this.searching = false;
    this.searchId = null;
    if (this.channelTotal > 0 && this.channelErrors.length >= this.channelTotal) this.banner.hidden = false;
    this.updateEmpty();
    this.updateStatus();
  }

  /** 重新过滤 / 排序后刷新列表；保持选中的资源不变，并尽量保持它在屏幕上的位置 */
  applyFilter(keepSelection) {
    const selId = this.selectedId;
    let offset = null;
    if (selId) {
      const row = this.rowEl(selId);
      if (row) offset = row.offsetTop - this.list.scrollTop;
    }
    if (this.filter === DOWNLOAD_KEY) {
      // 下载分区：做种多的在前
      this.shown = this.all.filter(isDownload).sort((a, b) => {
        const x = a.seeders ?? -1, y = b.seeders ?? -1;
        return x !== y ? y - x : (a.updated_at > b.updated_at ? -1 : a.updated_at < b.updated_at ? 1 : 0);
      });
    } else {
      this.shown = this.filter ? this.all.filter((r) => r.provider === this.filter) : this.all;
    }
    this.renderList();
    if (keepSelection && selId && this.shown.some((r) => r.id === selId)) {
      const row = this.rowEl(selId);
      if (row && offset !== null) this.list.scrollTop = Math.max(0, row.offsetTop - offset);
      this.detail.update(this.store.get(selId));
    } else if (selId) {
      this.deselect();
    }
    this.rebuildFilterBar();
    this.updateEmpty();
  }

  renderList() {
    const kw = this.keywords;
    let html = '';
    for (const r of this.shown) {
      const p = kernel.provider(r.provider);
      const parts = [p.name, Fmt.source(r.source)];
      const d = Fmt.day(r.updated_at);
      if (d) parts.push(d);
      if (r.size) parts.push(r.size);
      const st = statusInfo(r);
      const sel = r.id === this.selectedId;
      html += `<div class="row-item${sel ? ' selected' : ''}" role="option" aria-selected="${sel}" data-id="${escAttr(r.id)}" title="${escAttr(r.title)}">`
        + `<div class="row-text"><div class="row-title">${highlight(r.title, kw)}</div>`
        + `<div class="row-meta"><span class="dot" style="background:${escAttr(p.color || 'var(--secondary)')}"></span>`
        + `<span class="row-meta-text">${escHTML(parts.join(' · '))}</span>`
        + (st ? `<span class="tag ${st.cls}">${escHTML(st.text)}</span>` : '')
        + `</div></div><button type="button" class="row-more" title="更多" aria-label="更多">${icon('more', 18)}</button></div>`;
    }
    this.list.innerHTML = html;
  }

  rowEl(id) {
    return this.list.querySelector(`.row-item[data-id="${cssEsc(id)}"]`);
  }

  rebuildFilterBar() {
    this.filterStack.replaceChildren();
    if (!this.all.length) { this.filterBar.hidden = true; return; }
    this.filterBar.hidden = false;
    const counts = new Map();
    let downloads = 0;
    for (const r of this.all) {
      if (isDownload(r)) downloads++;
      else counts.set(r.provider, (counts.get(r.provider) || 0) + 1);
    }
    const chip = (key, text, color, title) => {
      const c = el('button.chip', { type: 'button', title, 'aria-pressed': String(this.filter === key) });
      if (this.filter === key) c.classList.add('selected');
      if (color !== undefined) c.appendChild(el('span.dot', { style: { background: color || 'var(--secondary)' } }));
      c.appendChild(el('span', { text }));
      c.addEventListener('click', () => {
        this.filter = key;
        this.applyFilter(true);
        this.updateStatus();
      });
      this.filterStack.appendChild(c);
    };
    chip(null, `全部 ${this.all.length}`, undefined);
    const order = kernel.providerOrder;
    const idx = (k) => { const i = order.indexOf(k); return i < 0 ? 99 : i; };
    const sorted = [...counts.entries()].sort((a, b) => (a[1] !== b[1] ? b[1] - a[1] : idx(a[0]) - idx(b[0])));
    for (const [p, n] of sorted) {
      const prov = kernel.provider(p);
      chip(p, `${prov.name} ${n}`, prov.color, prov.fullName);
    }
    if (downloads > 0) {
      chip(DOWNLOAD_KEY, `下载 ${downloads}`, kernel.provider('magnet').color, '磁力 / ED2K 下载地址，用迅雷、qBittorrent 等下载工具打开');
    }
  }

  filterName(f) {
    return f === DOWNLOAD_KEY ? '下载' : kernel.provider(f).name;
  }

  updateEmpty() {
    const hasRows = this.shown.length > 0;
    this.list.hidden = !hasRows;
    this.empty.hidden = hasRows;
    this.emptyTags.replaceChildren();
    if (hasRows) return;
    if (!this.query) {
      this.emptyLogo.hidden = false;
      this.emptyTitle.textContent = '搜索网盘里的影视资源';
      this.emptyTitle.classList.remove('secondary');
      for (const k of this.history.slice(0, 6)) {
        const c = el('button.chip', { type: 'button', title: `搜索「${k}」` }, el('span', { text: k }));
        c.addEventListener('click', () => this.startSearch(k));
        this.emptyTags.appendChild(c);
      }
      this.emptyTags.hidden = !this.emptyTags.children.length;
    } else if (this.searching) {
      this.emptyLogo.hidden = true;
      this.emptyTitle.textContent = `正在搜索「${this.query}」…`;
      this.emptyTitle.classList.add('secondary');
      this.emptyTags.hidden = true;
    } else {
      this.emptyLogo.hidden = true;
      this.emptyTitle.textContent = `没有找到「${this.query}」`;
      this.emptyTitle.classList.remove('secondary');
      this.emptyTags.hidden = true;
    }
  }

  updateStatus() {
    this.statusSpin.hidden = !this.searching;
    if (!this.query) {
      this.statusLabel.textContent = '就绪';
      this.failBtn.hidden = true;
      return;
    }
    const parts = [];
    if (this.filter) parts.push(`共 ${this.all.length} 条（${this.filterName(this.filter)} ${this.shown.length} 条）`);
    else parts.push(`共 ${this.all.length} 条`);
    if (this.searching) parts.push(this.channelTotal > 0 ? `已返回 ${this.channelReturned}/${this.channelTotal} 个频道` : '正在搜索…');
    else if (this.channelTotal > 0) parts.push(`${this.channelTotal} 个频道`);
    this.statusLabel.textContent = parts.join(' · ') + (this.channelErrors.length ? ' ·' : '');
    this.failBtn.hidden = !this.channelErrors.length;
    this.failBtn.textContent = `${this.channelErrors.length} 个频道不可用`;
  }

  showFailures() {
    const list = el('div.fail-list', null, el('div.fail-title', { text: '不可用的频道' }));
    for (const [ch, err] of this.channelErrors) {
      list.appendChild(el('div.fail-item', null, el('div.fail-name', { text: ch }), el('div.fail-error.selectable', { text: err })));
    }
    popover(this.failBtn, list, { edge: 'top', width: 340 });
  }

  // ---- 搜索框 ----

  searchKey(e) {
    if (e.isComposing || e.keyCode === 229) return; // 输入法选词中
    if (e.key === 'Enter') {
      e.preventDefault();
      this.startSearch(this.input.value);
      if (isTouch()) this.input.blur();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      this.escape();
    } else if (e.key === 'ArrowDown') {
      if (this.shown.length) {
        e.preventDefault();
        this.hideDropdown();
        this.list.focus({ preventScroll: true });
        if (!this.selectedId || !this.shown.some((r) => r.id === this.selectedId)) this.select(this.shown[0].id);
      }
    }
  }

  searchFocused() {
    this.searchBox.classList.add('focused');
    clearTimeout(this.hideDropdownTimer);
    // 历史可能被别处（命令行 / MCP / 其他浏览器）改过：每次聚焦都刷新
    this.loadHistory().then(() => this.showDropdownIfNeeded());
  }

  showDropdownIfNeeded() {
    if (document.activeElement !== this.input || this.input.value || !this.history.length) {
      this.hideDropdown();
      return;
    }
    const items = this.history.slice(0, 10);
    const rows = items.map((k) => {
      const del = el('button.hd-del', { type: 'button', title: '删除这条记录', html: icon('x', 12, 2.6) });
      del.addEventListener('click', (e) => { e.stopPropagation(); this.deleteHistory(k); });
      const row = el('div.hd-row', { role: 'option' },
        el('span.hd-icon', { html: icon('history', 13) }), el('span.hd-text', { text: k }), del);
      row.addEventListener('click', () => this.startSearch(k));
      return row;
    });
    const clear = el('button.hd-clear', { type: 'button', text: '清除历史' });
    clear.addEventListener('click', () => this.clearHistory());
    this.dropdown.replaceChildren(el('div.hd-header', { text: '最近搜索' }), ...rows, el('div.hsep'), el('div.hd-footer', null, clear));
    this.dropdown.hidden = false;
  }

  hideDropdown() {
    this.dropdown.hidden = true;
  }

  async loadHistory() {
    try {
      const list = await call('history.list', { limit: 10 });
      this.history = (list || []).map((x) => x.keyword).filter(Boolean);
    } catch { /* 忽略 */ }
    if (!this.query && !this.shown.length) this.updateEmpty();
  }

  deleteHistory(k) {
    this.history = this.history.filter((x) => x !== k);
    this.showDropdownIfNeeded();
    call('history.clear', { keyword: k }).catch(() => {}).then(() => this.loadHistory());
  }

  clearHistory() {
    this.history = [];
    this.hideDropdown();
    call('history.clear').catch(() => {}).then(() => this.loadHistory());
  }

  clearSearch() {
    this.cancelSearch();
    this.resetToEmpty();
    this.focusSearch();
  }

  resetToEmpty() {
    this.searchToken++;
    this.input.value = '';
    this.clearBtn.hidden = true;
    this.query = '';
    this.keywords = [];
    this.store = new Map();
    this.all = [];
    this.filter = null;
    this.channelErrors = [];
    this.banner.hidden = true;
    this.deselect();
    this.applyFilter(false);
    this.updateStatus();
    this.loadHistory();
  }

  /** Esc：下拉开着 → 收起；正在搜索 → 取消；否则清空 */
  escape() {
    if (!this.dropdown.hidden) { this.hideDropdown(); return; }
    if (this.searching) {
      this.searchToken++;
      this.cancelSearch();
      this.updateEmpty();
      this.updateStatus();
      return;
    }
    if (this.input.value || this.query) this.resetToEmpty();
    this.focusSearch();
  }

  // ---- 列表 ----

  listClick(e) {
    const row = e.target.closest('.row-item');
    if (!row) return;
    const id = row.dataset.id;
    if (e.target.closest('.row-more')) {
      e.stopPropagation();
      const b = e.target.closest('.row-more').getBoundingClientRect();
      this.select(id, { scroll: false, openDetail: !isNarrow() });
      this.showMenu(id, b.right - 4, b.bottom);
      return;
    }
    this.select(id, { scroll: false });
    if (!isTouch()) this.list.focus({ preventScroll: true });
  }

  listKey(e) {
    const i = this.shown.findIndex((r) => r.id === this.selectedId);
    const mod = e.metaKey || e.ctrlKey;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (this.shown.length) this.select(this.shown[Math.min(this.shown.length - 1, i + 1)].id);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (i <= 0) { this.focusSearch(); return; } // 顶行再按上：回到搜索框
      this.select(this.shown[i - 1].id);
    } else if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      if (this.shown.length) this.select(this.shown[e.key === 'Home' ? 0 : this.shown.length - 1].id);
    } else if (e.key === 'PageDown' || e.key === 'PageUp') {
      e.preventDefault();
      const step = Math.max(1, Math.floor(this.list.clientHeight / 64) - 1);
      const j = Math.max(0, Math.min(this.shown.length - 1, (i < 0 ? 0 : i) + (e.key === 'PageDown' ? step : -step)));
      if (this.shown.length) this.select(this.shown[j].id);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (this.selectedId) this.copy(this.selectedId);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      this.escape();
    } else if (mod && (e.key === 'c' || e.key === 'C')) {
      const sel = window.getSelection();
      if (sel && String(sel).length) return; // 选中了文字：照常复制文字
      e.preventDefault();
      if (this.selectedId) this.copy(this.selectedId);
    } else if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
      e.preventDefault();
      const row = this.selectedId && this.rowEl(this.selectedId);
      if (row) { const b = row.getBoundingClientRect(); this.showMenu(this.selectedId, b.left + 24, b.top + 40); }
    }
  }

  select(id, { scroll = true, openDetail = true } = {}) {
    const r = this.store.get(id);
    if (!r) return;
    if (this.selectedId !== id) {
      const old = this.selectedId && this.rowEl(this.selectedId);
      if (old) { old.classList.remove('selected'); old.setAttribute('aria-selected', 'false'); }
      this.selectedId = id;
    }
    const row = this.rowEl(id);
    if (row) {
      row.classList.add('selected');
      row.setAttribute('aria-selected', 'true');
      if (scroll) row.scrollIntoView({ block: 'nearest' });
    }
    if (openDetail) this.showDetail(r);
  }

  showDetail(r) {
    const wasHidden = this.detail.el.hidden;
    this.detail.el.hidden = false;
    this.el.classList.add('has-detail');
    this.detail.show(r, this.keywords);
    if (wasHidden && isNarrow()) {
      document.body.classList.add('drawer-open');
      history.pushState({ detail: true }, '');
    }
  }

  deselect(fromPopState) {
    const wasOpen = !this.detail.el.hidden;
    if (this.selectedId) {
      const row = this.rowEl(this.selectedId);
      if (row) { row.classList.remove('selected'); row.setAttribute('aria-selected', 'false'); }
    }
    this.selectedId = null;
    this.detail.el.hidden = true;
    this.detail.hide();
    this.el.classList.remove('has-detail');
    if (document.body.classList.contains('drawer-open')) {
      document.body.classList.remove('drawer-open');
      if (wasOpen && !fromPopState && history.state && history.state.detail) { this.ignorePop = true; history.back(); }
    }
  }

  copy(id) {
    const r = this.store.get(id);
    if (!r) return;
    copyText(r.url);
    this.showToast('已复制');
  }

  showMenu(id, x, y) {
    const r = this.store.get(id);
    if (!r) return;
    const items = [
      { text: '复制链接', icon: 'copy', action: () => this.copy(id) },
      { text: '在浏览器打开', icon: 'compass', action: () => openURL(r.url) },
    ];
    if (r.provider !== 'ed2k') {
      items.push({ text: r.provider === 'magnet' ? '查询做种人数' : '检测有效性', icon: 'shieldCheck', action: () => this.checkResource(id) });
    }
    if (r.source_url && r.source !== 'local') {
      items.push({ text: '打开来源消息', icon: 'send', action: () => openURL(r.source_url) });
    }
    contextMenu(x, y, items);
  }

  async checkResource(id) {
    this.showToast('正在检测…');
    try {
      const d = (await call('resource.check', { id })) || {};
      const st = d.health_status || 'UNKNOWN';
      const old = this.store.get(id);
      if (!old) return;
      const r = { ...old, health_status: st };
      if (d.seeders != null) r.seeders = d.seeders;
      if (d.leechers != null) r.leechers = d.leechers;
      this.resourceChanged(r);
      if (this.selectedId === id) this.detail.update(r);
      if (r.provider === 'magnet') {
        this.showToast(st === 'UNKNOWN' ? '查不到做种人数' : (st === 'INVALID' ? '无人做种' : (r.seeders != null ? `做种 ${r.seeders}` : '')));
      } else {
        this.showToast(st === 'VALID' ? '链接有效' : st === 'INVALID' ? '链接已失效' : '无法判断');
      }
    } catch (e) {
      this.showToast(e.message);
    }
  }

  resourceChanged(nr) {
    const old = this.store.get(nr.id);
    if (!old) return;
    const r = { ...old, health_status: nr.health_status, seeders: nr.seeders, leechers: nr.leechers };
    this.store.set(r.id, r);
    const ai = this.all.findIndex((x) => x.id === r.id);
    if (ai >= 0) this.all[ai] = r;
    const si = this.shown.findIndex((x) => x.id === r.id);
    if (si >= 0) {
      if (this.shown !== this.all) this.shown[si] = r;
      const row = this.rowEl(r.id);
      const meta = row && row.querySelector('.row-meta');
      if (meta) {
        const old = meta.querySelector('.tag');
        if (old) old.remove();
        const st = statusInfo(r);
        if (st) meta.appendChild(el(`span.tag.${st.cls}`, { text: st.text }));
      }
    }
  }

  showToast(s) {
    this.toast.textContent = s;
    this.toast.hidden = !s;
    clearTimeout(this.toastTimer);
    this.toastTimer = setTimeout(() => { this.toast.hidden = true; }, 1500);
  }

  // ---- 快捷键 ----

  globalKey(e) {
    const mod = e.metaKey || e.ctrlKey;
    if (mod && !e.shiftKey && !e.altKey && (e.key === 'f' || e.key === 'F' || e.key === 'l' || e.key === 'L')) {
      e.preventDefault();
      if (this.settings.isOpen) this.settings.close();
      this.focusSearch();
      this.input.select();
    } else if (mod && e.key === ',') {
      e.preventDefault();
      this.openSettings();
    } else if (e.key === 'Escape' && !e.defaultPrevented && this.settings.isOpen) {
      if (!document.querySelector('.popover, .menu, .alert-overlay')) this.settings.close();
    } else if (e.key === 'Escape' && !e.defaultPrevented) {
      if (document.activeElement === this.input || document.activeElement === this.list) return; // 各自处理
      if (this.selectedId && isNarrow()) { this.deselect(); return; }
      if (!document.querySelector('.popover, .menu, .alert-overlay')) this.escape();
    }
  }
}

// ---------------- 工具 ----------------

function normalize(r) {
  return {
    ...r,
    title: r.title || '',
    note: r.note || '',
    url: r.url || '',
    password: r.password || '',
    provider: r.provider || '',
    source: r.source || '',
    source_url: r.source_url || '',
    updated_at: r.updated_at || '',
    health_status: r.health_status || 'UNKNOWN',
    size: r.size || '',
  };
}

function escHTML(s) {
  return String(s ?? '').replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' }[c]));
}

function escAttr(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

function cssEsc(s) {
  return window.CSS && CSS.escape ? CSS.escape(s) : String(s).replace(/["\\]/g, '\\$&');
}

function mod() {
  return /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent) ? '⌘' : 'Ctrl+';
}

boot();
