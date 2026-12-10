// 右侧详情面板（宽 360；窄屏为全屏抽屉）。只持有当前资源，切换时整体重填。
// 对应 macOS DetailPanel.swift：标题 / 网盘·状态·检测 / 链接卡片 / 二维码 / 我的网盘 / 原文 / 来源

import { call, onEvent, kernel } from './api.js';
import { el, button, flash, spinner, copyText, openURL, highlight, drawQR, Fmt } from './ui.js';
import { statusTag, isDownload } from './resource.js';

export class DetailPanel {
  constructor() {
    this.onClose = () => {};
    this.onCopied = () => {};
    this.onHealthChanged = () => {};
    this.checkOnOpen = () => false;
    this.activeDrives = () => ({});
    this.resource = null;
    this.delivery = null;
    this.deliveryId = null;
    this.pollTimer = 0;
    this.noteExpanded = false;
    this.build();
    onEvent((ev) => this.onEvent(ev));
  }

  build() {
    // 1 标题 + 关闭
    this.titleEl = el('h2.d-title');
    this.closeBtn = button('', { style: 'icon', icon: 'x', title: '关闭详情', onClick: () => this.onClose() });
    this.backBtn = button('', { style: 'icon', icon: 'chevronLeft', title: '返回', onClick: () => this.onClose() });
    this.backBtn.classList.add('d-back');
    const head = el('div.d-head', null, this.backBtn, this.titleEl, this.closeBtn);
    this.closeBtn.classList.add('d-close');

    // 2 网盘 · 状态 · 检测
    this.dot = el('span.dot');
    this.providerEl = el('span.d-provider');
    this.tagEl = el('span');
    this.checkSpin = spinner(true);
    this.checkBtn = button('检测', { small: true, title: '检测分享链接是否还有效', onClick: () => this.check() });
    const meta = el('div.d-meta', null, this.dot, this.providerEl, this.tagEl, el('span.flex'), this.checkSpin, this.checkBtn);

    // 3 链接卡片
    this.urlTitle = el('div.d-label', { text: '分享地址' });
    this.urlEl = el('div.d-url.mono.selectable');
    this.pwdEl = el('span.d-pwd.mono.selectable');
    this.pwdCopy = button('复制', { style: 'link', icon: 'copy', title: '复制提取码', onClick: () => this.copyPassword() });
    this.pwdRow = el('div.d-pwd-row', null, el('span.d-label', { text: '提取码' }), this.pwdEl, this.pwdCopy);
    this.copyBtn = button('复制链接', { style: 'primary', title: '复制分享地址', onClick: () => this.copyLink() });
    this.openBtn = button('打开', { icon: 'external', title: '在浏览器中打开', onClick: () => this.resource && openURL(this.resource.url) });
    const card = el('div.d-card', null, this.urlTitle, this.urlEl, this.pwdRow, el('div.d-buttons', null, this.copyBtn, this.openBtn));

    // 4 二维码
    this.qr = el('canvas.d-qr', { width: 160, height: 160, 'aria-label': '二维码' });
    const qrWrap = el('div.d-qr-wrap', null, this.qr);

    // 5 我的网盘
    this.driveBtn = button('转存', { icon: 'transfer', onClick: () => this.transfer() });
    this.driveSpin = spinner(true);
    this.driveStatus = el('div.d-drive-status');
    this.driveUrl = el('div.d-url.mono.selectable');
    this.drivePwd = el('div.d-drive-pwd.selectable');
    this.driveCopy = button('复制', { style: 'primary', onClick: () => this.copyDelivery() });
    this.driveOpen = button('打开', { onClick: () => this.delivery && openURL(this.delivery.url) });
    this.driveResult = el('div.d-drive-result', null, this.driveUrl, this.drivePwd, el('div.d-buttons', null, this.driveCopy, this.driveOpen));
    this.driveBox = el('section.d-section', null,
      el('div.d-section-title', { text: '我的网盘' }),
      el('div.row', null, this.driveBtn, this.driveSpin),
      this.driveStatus, this.driveResult);

    // 6 原文
    this.noteEl = el('div.d-note.selectable');
    this.noteToggle = button('展开', { style: 'link', onClick: () => { this.noteExpanded = !this.noteExpanded; this.updateNote(); } });
    this.noteBox = el('section.d-section', null, el('div.d-section-title', { text: '原文' }), this.noteEl, this.noteToggle);

    // 7 来源
    this.sourceLink = button('', { style: 'link', title: '在浏览器中打开来源消息', onClick: () => this.resource && openURL(this.resource.source_url) });
    this.sourcePlain = el('div.d-source-plain');
    const sourceBox = el('section.d-section', null, el('div.d-section-title', { text: '来源' }), this.sourceLink, this.sourcePlain);

    this.scroller = el('div.d-scroll', null, head, meta, card, qrWrap, this.driveBox, this.noteBox, sourceBox);
    this.el = el('aside.detail', { 'aria-label': '资源详情' }, this.scroller);
    this.el.hidden = true;
  }

  // ---- 填充 ----

  show(r, keywords) {
    const same = this.resource && this.resource.id === r.id;
    this.resource = r;
    this.titleEl.innerHTML = highlight(r.title, keywords);
    const p = kernel.provider(r.provider);
    this.dot.style.background = p.color || 'var(--secondary)';
    this.providerEl.textContent = r.size ? `${p.fullName} · ${r.size}` : p.fullName;
    this.tagEl.replaceChildren(statusTag(r));
    // 下载类：地址叫「下载地址」，打开交给系统里的下载工具
    const dl = isDownload(r);
    this.urlTitle.textContent = dl ? '下载地址' : '分享地址';
    this.copyBtn.title = dl ? '复制下载地址' : '复制分享地址';
    this.openBtn.setText(dl ? '用下载工具打开' : '打开');
    this.openBtn.title = dl ? '交给系统默认的下载工具（迅雷、qBittorrent 等）' : '在浏览器中打开';
    this.checkBtn.title = r.provider === 'magnet' ? '向公共 Tracker 查询做种人数' : '检测分享链接是否还有效';
    this.urlEl.textContent = r.url || '';
    this.pwdRow.hidden = !r.password;
    this.pwdEl.textContent = r.password || '';
    const note = String(r.note || '').trim();
    this.noteEl.textContent = note;
    this.noteBox.hidden = !note;
    const hasLink = !!r.source_url && r.source !== 'local';
    const src = Fmt.source(r.source);
    this.sourceLink.setText(src);
    this.sourceLink.hidden = !hasLink;
    this.sourcePlain.textContent = src;
    this.sourcePlain.hidden = hasLink;
    if (!same) {
      this.scroller.scrollTop = 0;
      this.noteExpanded = false;
      this.setChecking(false);
      this.loadQR(r);
      this.resetDrive(r);
      if (this.checkOnOpen() && (r.health_status || 'UNKNOWN') === 'UNKNOWN') this.check();
    } else {
      this.loadQR(r);
    }
    this.updateNote();
  }

  /** 列表里的资源被更新（检测结果、追加批次覆盖） */
  update(r) {
    if (!this.resource || this.resource.id !== r.id) return;
    this.resource = r;
    this.tagEl.replaceChildren(statusTag(r));
  }

  async loadQR(r) {
    const id = r.id;
    drawQR(this.qr, []);
    if (!r.url) return;
    try {
      const d = await call('qr.encode', { text: r.url });
      if (this.resource && this.resource.id === id) drawQR(this.qr, (d && d.rows) || []);
    } catch { /* 画不出就留白 */ }
  }

  updateNote() {
    this.noteEl.classList.toggle('clamped', !this.noteExpanded);
    this.noteToggle.setText(this.noteExpanded ? '收起' : '展开');
    if (this.noteExpanded) { this.noteToggle.hidden = false; return; }
    // 短文本不显示展开按钮（面板可见时才能量出高度）
    requestAnimationFrame(() => {
      this.noteToggle.hidden = this.noteEl.scrollHeight <= this.noteEl.clientHeight + 2;
    });
  }

  // ---- 检测 ----

  setChecking(on) {
    this.checkSpin.hidden = !on;
    this.checkBtn.hidden = on || (this.resource && this.resource.provider === 'ed2k');
  }

  async check() {
    const r = this.resource;
    if (!r) return;
    this.setChecking(true);
    try {
      const d = await call('resource.check', { id: r.id });
      if (this.resource && this.resource.id === r.id) this.setChecking(false);
      const nr = { ...r, health_status: (d && d.health_status) || 'UNKNOWN' };
      if (d && d.seeders != null) nr.seeders = d.seeders;
      if (d && d.leechers != null) nr.leechers = d.leechers;
      if (this.resource && this.resource.id === r.id) {
        this.resource = nr;
        this.tagEl.replaceChildren(statusTag(nr));
        if (nr.health_status === 'UNKNOWN') flash(this.checkBtn, '无法判断');
      }
      this.onHealthChanged(nr);
    } catch (e) {
      if (this.resource && this.resource.id === r.id) {
        this.setChecking(false);
        this.checkBtn.title = e.message;
        flash(this.checkBtn, '检测失败');
      }
    }
  }

  // ---- 复制 ----

  copyLink() {
    if (!this.resource) return;
    copyText(this.resource.url);
    flash(this.copyBtn);
    this.onCopied();
  }

  copyPassword() {
    if (!this.resource) return;
    copyText(this.resource.password);
    flash(this.pwdCopy);
  }

  // ---- 我的网盘（转存） ----

  resetDrive(r) {
    clearInterval(this.pollTimer);
    this.deliveryId = null;
    this.delivery = null;
    const name = this.activeDrives()[r.provider];
    if (!name) { this.driveBox.hidden = true; return; }
    this.driveBox.hidden = false;
    this.driveBtn.setText(`转存到我的${name}并分享`);
    this.driveBtn.disabled = false;
    this.driveSpin.hidden = true;
    this.driveStatus.hidden = true;
    this.driveResult.hidden = true;
    // 同一资源已有转存记录：直接显示
    const id = r.id;
    call('delivery.list', { limit: 200 }).then((list) => {
      if (!this.resource || this.resource.id !== id || !Array.isArray(list)) return;
      const d = list.find((x) => x.resource_id === id && !String(x.id || '').startsWith('direct-'));
      if (d) this.render(d);
    }).catch(() => {});
  }

  async transfer() {
    const r = this.resource;
    if (!r) return;
    this.driveBtn.disabled = true;
    this.driveSpin.hidden = false;
    this.driveStatus.hidden = false;
    this.driveStatus.classList.remove('error');
    this.driveStatus.textContent = '正在转存…';
    this.driveResult.hidden = true;
    try {
      const d = await call('link.get', { id: r.id });
      if (this.resource && this.resource.id === r.id) this.render(d || {});
    } catch (e) {
      if (!this.resource || this.resource.id !== r.id) return;
      this.driveSpin.hidden = true;
      this.driveBtn.disabled = false;
      this.driveStatus.classList.add('error');
      this.driveStatus.textContent = e.message;
    }
  }

  render(d) {
    this.delivery = d;
    this.deliveryId = d.id || null;
    const status = d.status || '';
    clearInterval(this.pollTimer);
    this.driveStatus.hidden = false;
    this.driveResult.hidden = true;
    this.driveStatus.classList.remove('error');
    if (status === 'RUNNING') {
      this.driveBtn.disabled = true;
      this.driveSpin.hidden = false;
      this.driveStatus.textContent = d.message || '正在转存…';
      // 事件为主，每 3 秒兜底查一次
      this.pollTimer = setInterval(() => this.poll(), 3000);
    } else if (status === 'READY') {
      this.driveSpin.hidden = true;
      this.driveBtn.disabled = false;
      this.driveStatus.hidden = true;
      this.driveResult.hidden = false;
      this.driveUrl.textContent = d.url || '';
      this.drivePwd.textContent = d.password ? `提取码：${d.password}` : '无提取码';
    } else {
      this.driveSpin.hidden = true;
      this.driveBtn.disabled = false;
      if (status === 'FAILED') this.driveStatus.classList.add('error');
      this.driveStatus.textContent = d.message || (status === 'FAILED' ? '转存失败' : '结果不确定，请到自己的网盘里确认');
    }
  }

  async poll() {
    const id = this.deliveryId;
    const rid = this.resource && this.resource.id;
    if (!id || !rid) return;
    try {
      const d = await call('delivery.get', { id });
      if (this.resource && this.resource.id === rid && this.deliveryId === id && d && d.status !== 'RUNNING') this.render(d);
    } catch { /* 下次再查 */ }
  }

  onEvent(ev) {
    if (ev.type !== 'delivery.update' || !ev.delivery) return;
    const d = ev.delivery;
    if (this.driveBox.hidden || !this.resource) return;
    if ((d.id && d.id === this.deliveryId) || d.resource_id === this.resource.id) {
      if (String(d.id || '').startsWith('direct-')) return;
      this.render(d);
    }
  }

  copyDelivery() {
    if (!this.delivery || !this.delivery.url) return;
    copyText(this.delivery.url);
    flash(this.driveCopy);
    this.onCopied();
  }

  /** 面板隐藏时停掉兜底轮询 */
  hide() {
    clearInterval(this.pollTimer);
    this.resource = null;
    this.deliveryId = null;
  }
}

