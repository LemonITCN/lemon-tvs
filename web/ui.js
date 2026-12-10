// 通用小部件：图标、按钮、弹层、菜单、确认框、复制、格式化、二维码。
//
// 图标路径取自 Lucide（https://lucide.dev），ISC License：
// Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2022 as part of Feather (MIT).
// All other copyright (c) for Lucide are held by Lucide Contributors 2022.
// Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee
// is hereby granted, provided that the above copyright notice and this permission notice appear in all copies.

const ICONS = {
  search: '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
  settings: '<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>',
  x: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
  history: '<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/>',
  copy: '<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>',
  external: '<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
  compass: '<circle cx="12" cy="12" r="10"/><polygon points="16.24 7.76 14.12 14.12 7.76 16.24 9.88 9.88 16.24 7.76"/>',
  shieldCheck: '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/>',
  send: '<path d="m22 2-7 20-4-9-9-4Z"/><path d="M22 2 11 13"/>',
  wifiOff: '<path d="M12 20h.01"/><path d="M8.5 16.429a5 5 0 0 1 7 0"/><path d="M5 12.859a10 10 0 0 1 5.17-2.69"/><path d="M19 12.859a10 10 0 0 0-2.007-1.523"/><path d="M2 8.82a15 15 0 0 1 4.177-2.643"/><path d="M22 8.82a15 15 0 0 0-11.288-3.764"/><path d="m2 2 20 20"/>',
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  rotate: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
  download: '<circle cx="12" cy="12" r="10"/><path d="M12 8v8"/><path d="m8 12 4 4 4-4"/>',
  alert: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
  globe: '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>',
  radio: '<path d="M4.9 19.1C1 15.2 1 8.8 4.9 4.9"/><path d="M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5"/><circle cx="12" cy="12" r="2"/><path d="M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5"/><path d="M19.1 4.9C23 8.8 23 15.1 19.1 19"/>',
  drive: '<line x1="22" x2="2" y1="12" y2="12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><line x1="6" x2="6.01" y1="16" y2="16"/><line x1="10" x2="10.01" y1="16" y2="16"/>',
  share: '<circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><line x1="8.59" x2="15.42" y1="13.51" y2="17.49"/><line x1="15.41" x2="8.59" y1="6.51" y2="10.49"/>',
  more: '<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>',
  chevronLeft: '<path d="m15 18-6-6 6-6"/>',
  chevronUp: '<path d="m18 15-6-6-6 6"/>',
  chevronDown: '<path d="m6 9 6 6 6-6"/>',
  logout: '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" x2="9" y1="12" y2="12"/>',
  lock: '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  transfer: '<path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/>',
};

/** 内联 SVG 图标（字符串） */
export function icon(name, size = 16, stroke = 2) {
  if (name === 'clearFill') {
    // 实心圆 + 叉（对应 SF Symbols xmark.circle.fill）
    return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="10" fill="currentColor"/><path d="m15 9-6 6M9 9l6 6" stroke="var(--card)" stroke-width="2.2" stroke-linecap="round"/></svg>`;
  }
  return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="${stroke}" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name] || ''}</svg>`;
}

export function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

/**
 * 创建元素：el('div.cls.cls2', {attr, onclick, html, text, style}, ...children)
 * children 可以是元素、字符串（文本）、数组、null。
 */
export function el(spec, props, ...kids) {
  const [tag, ...classes] = spec.split('.');
  const e = document.createElement(tag || 'div');
  if (classes.length) e.className = classes.join(' ');
  if (props) {
    for (const [k, v] of Object.entries(props)) {
      if (v === undefined || v === null || v === false) continue;
      if (k === 'html') e.innerHTML = v;
      else if (k === 'text') e.textContent = v;
      else if (k === 'style' && typeof v === 'object') Object.assign(e.style, v);
      else if (k.startsWith('on') && typeof v === 'function') e.addEventListener(k.slice(2), v);
      else if (k === 'class') e.className += (e.className ? ' ' : '') + v;
      else if (v === true) e.setAttribute(k, '');
      else e.setAttribute(k, v);
    }
  }
  append(e, kids);
  return e;
}

function append(e, kids) {
  for (const k of kids) {
    if (k === null || k === undefined || k === false) continue;
    if (Array.isArray(k)) append(e, k);
    else if (k instanceof Node) e.appendChild(k);
    else e.appendChild(document.createTextNode(String(k)));
  }
}

export function show(e, on) { e.hidden = !on; }

/**
 * 扁平按钮：primary 柠檬黄 / secondary 卡片底描边 / danger 红字 / link 文字链接 / icon 图标按钮
 */
export function button(text, opts = {}) {
  const { style = 'secondary', icon: ic, title, onClick, small, size } = opts;
  const b = el(`button.btn.btn-${style}${small ? '.btn-sm' : ''}`, { type: 'button', title });
  if (ic) b.insertAdjacentHTML('beforeend', icon(ic, size || (style === 'icon' ? 16 : 14)));
  const label = el('span.btn-label', { text });
  if (!text) label.hidden = true;
  b.appendChild(label);
  if (onClick) b.addEventListener('click', onClick);
  b.setText = (t) => {
    if (b._flashTimer) b._saved = t;
    else { label.textContent = t; label.hidden = !t; }
  };
  b.getText = () => (b._flashTimer ? b._saved : label.textContent);
  return b;
}

/** 按钮文字短暂换成「已复制」等，1.5 秒后恢复 */
export function flash(b, text = '已复制') {
  const label = b.querySelector('.btn-label');
  if (!label) return;
  if (!b._flashTimer) b._saved = label.textContent;
  label.textContent = text;
  label.hidden = false;
  clearTimeout(b._flashTimer);
  b._flashTimer = setTimeout(() => {
    b._flashTimer = 0;
    label.textContent = b._saved;
    label.hidden = !b._saved;
  }, 1500);
}

export function spinner(small) {
  const s = el(`span.spinner${small ? '.spinner-sm' : ''}`, { role: 'progressbar', 'aria-label': '进行中' });
  s.hidden = true;
  return s;
}

/** 开关（NSSwitch） */
export function toggleSwitch(onChange, title) {
  const input = el('input', { type: 'checkbox', role: 'switch' });
  const w = el('label.switch', { title }, input, el('span.switch-track'));
  input.addEventListener('change', () => onChange(input.checked));
  w.input = input;
  Object.defineProperty(w, 'checked', { get: () => input.checked, set: (v) => { input.checked = !!v; } });
  return w;
}

// ---- 复制 / 打开 ----

/** 复制文字。非 HTTPS 页面没有 clipboard 接口时用隐藏文本框 + execCommand */
export function copyText(s) {
  s = String(s ?? '');
  if (window.isSecureContext && navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(s).catch(() => legacyCopy(s));
    return true;
  }
  return legacyCopy(s);
}

function legacyCopy(s) {
  let ok = false;
  const prev = document.activeElement;
  try {
    const ta = document.createElement('textarea');
    ta.value = s;
    ta.setAttribute('readonly', '');
    ta.style.cssText = 'position:fixed;top:0;left:0;width:1px;height:1px;opacity:0;pointer-events:none;font-size:16px';
    document.body.appendChild(ta);
    ta.focus({ preventScroll: true });
    ta.select();
    ta.setSelectionRange(0, s.length);
    ok = document.execCommand('copy');
    ta.remove();
  } catch { ok = false; }
  if (prev && prev.focus && prev !== document.body) prev.focus({ preventScroll: true });
  return ok;
}

/** 在浏览器打开；magnet / ed2k 这类交给系统里注册的程序 */
export function openURL(u) {
  u = String(u || '').trim();
  if (!u) return;
  if (/^https?:/i.test(u)) {
    window.open(u, '_blank', 'noopener,noreferrer');
  } else {
    const a = el('a', { href: u, rel: 'noopener noreferrer' });
    a.style.display = 'none';
    document.body.appendChild(a);
    a.click();
    a.remove();
  }
}

// ---- 弹层（NSPopover） ----

let currentPopover = null;

export function closePopover() {
  if (currentPopover) { currentPopover.close(); currentPopover = null; }
}

/** 在 anchor 旁边显示一个浮层；点外面或 Esc 关闭 */
export function popover(anchor, content, { edge = 'top', width } = {}) {
  closePopover();
  const box = el('div.popover', { role: 'dialog' }, content);
  if (width) box.style.width = `${width}px`;
  document.body.appendChild(box);
  const r = anchor.getBoundingClientRect();
  const bw = box.offsetWidth, bh = box.offsetHeight;
  const vw = window.innerWidth, vh = window.innerHeight;
  let left = Math.min(Math.max(8, r.left + r.width / 2 - bw / 2), vw - bw - 8);
  let top = edge === 'top' ? r.top - bh - 8 : r.bottom + 8;
  if (top < 8) top = r.bottom + 8;
  if (top + bh > vh - 8) top = Math.max(8, r.top - bh - 8);
  box.style.left = `${left}px`;
  box.style.top = `${top}px`;
  const onDown = (e) => { if (!box.contains(e.target) && !anchor.contains(e.target)) closePopover(); };
  const onKey = (e) => { if (e.key === 'Escape') { e.stopPropagation(); closePopover(); } };
  setTimeout(() => document.addEventListener('pointerdown', onDown, true), 0);
  document.addEventListener('keydown', onKey, true);
  window.addEventListener('resize', closePopover, { once: true });
  const p = {
    anchor,
    close() {
      document.removeEventListener('pointerdown', onDown, true);
      document.removeEventListener('keydown', onKey, true);
      box.remove();
    },
  };
  currentPopover = p;
  return p;
}

/** 同一个按钮再点一次关闭 */
export function togglePopover(anchor, makeContent, opts) {
  if (currentPopover && currentPopover.anchor === anchor) { closePopover(); return; }
  popover(anchor, makeContent(), opts);
}

// ---- 右键菜单 ----

let currentMenu = null;

export function closeMenu() {
  if (currentMenu) { currentMenu(); currentMenu = null; }
}

/** items: [{text, icon, action}]；在 (x, y) 处弹出 */
export function contextMenu(x, y, items) {
  closeMenu();
  closePopover();
  const m = el('div.menu', { role: 'menu' });
  let idx = -1;
  const btns = items.map((it) => {
    const b = el('button.menu-item', { type: 'button', role: 'menuitem', html: `${icon(it.icon, 15)}<span>${esc(it.text)}</span>` });
    b.addEventListener('click', () => { closeMenu(); it.action(); });
    m.appendChild(b);
    return b;
  });
  document.body.appendChild(m);
  const vw = window.innerWidth, vh = window.innerHeight;
  const mw = m.offsetWidth, mh = m.offsetHeight;
  m.style.left = `${Math.max(4, Math.min(x, vw - mw - 4))}px`;
  m.style.top = `${Math.max(4, y + mh > vh - 4 ? y - mh : y)}px`;
  const onDown = (e) => { if (!m.contains(e.target)) closeMenu(); };
  const onKey = (e) => {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeMenu(); }
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault(); e.stopPropagation();
      idx = (idx + (e.key === 'ArrowDown' ? 1 : -1) + btns.length) % btns.length;
      btns[idx].focus();
    }
  };
  setTimeout(() => document.addEventListener('pointerdown', onDown, true), 0);
  document.addEventListener('keydown', onKey, true);
  window.addEventListener('blur', closeMenu, { once: true });
  window.addEventListener('resize', closeMenu, { once: true });
  currentMenu = () => {
    document.removeEventListener('pointerdown', onDown, true);
    document.removeEventListener('keydown', onKey, true);
    m.remove();
  };
}

// ---- 确认框（NSAlert） ----

export function confirmDialog(message, info, buttonText) {
  return new Promise((resolve) => {
    const prev = document.activeElement;
    const done = (v) => {
      overlay.remove();
      document.removeEventListener('keydown', onKey, true);
      if (prev && prev.focus) prev.focus({ preventScroll: true });
      resolve(v);
    };
    const ok = button(buttonText, { style: 'primary', onClick: () => done(true) });
    const cancel = button('取消', { onClick: () => done(false) });
    const box = el('div.alert', { role: 'alertdialog', 'aria-modal': 'true' },
      el('div.alert-icon', { html: icon('alert', 22) }),
      el('div.alert-title', { text: message }),
      el('div.alert-info', { text: info }),
      el('div.alert-buttons', null, cancel, ok));
    const overlay = el('div.alert-overlay', null, box);
    overlay.addEventListener('pointerdown', (e) => { if (e.target === overlay) done(false); });
    const onKey = (e) => {
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); done(false); }
    };
    document.addEventListener('keydown', onKey, true);
    document.body.appendChild(overlay);
    ok.focus();
  });
}

// ---- 格式化 ----

const pad = (n) => String(n).padStart(2, '0');

function parseDate(s) {
  if (!s) return null;
  const d = new Date(s);
  return isNaN(d.getTime()) ? null : d;
}

export const Fmt = {
  /** 今年 MM-dd，往年 yyyy-MM-dd */
  day(s) {
    const d = parseDate(s);
    if (!d) return '';
    const md = `${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
    return d.getFullYear() === new Date().getFullYear() ? md : `${d.getFullYear()}-${md}`;
  },
  dateTime(s) {
    const d = parseDate(s);
    if (!d) return '';
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  },
  /** tg:xxx → @xxx，local → 本地索引，site:xxx → xxx */
  source(s) {
    if (!s || s === 'local') return '本地索引';
    if (s.startsWith('tg:')) return '@' + s.slice(3);
    if (s.startsWith('site:')) return s.slice(5);
    return s;
  },
  /** 文件大小（十进制单位，与 macOS ByteCountFormatter .file 一致） */
  bytes(n) {
    n = Number(n) || 0;
    if (n < 1000) return `${n} 字节`;
    const units = ['KB', 'MB', 'GB', 'TB'];
    let v = n, i = -1;
    do { v /= 1000; i++; } while (v >= 1000 && i < units.length - 1);
    return `${i === 0 ? Math.round(v) : v.toFixed(v < 10 ? 2 : 1).replace(/\.?0+$/, '')} ${units[i]}`;
  },
};

/** 关键词高亮（不区分大小写），返回 HTML */
export function highlight(text, keywords) {
  text = String(text ?? '');
  const lower = text.toLowerCase();
  const ranges = [];
  if (lower.length === text.length) {
    for (const k of keywords) {
      if (!k) continue;
      const kl = k.toLowerCase();
      let from = 0;
      for (;;) {
        const i = lower.indexOf(kl, from);
        if (i < 0) break;
        ranges.push([i, i + kl.length]);
        from = i + kl.length;
      }
    }
  }
  if (!ranges.length) return esc(text);
  ranges.sort((a, b) => a[0] - b[0]);
  const merged = [];
  for (const r of ranges) {
    const last = merged[merged.length - 1];
    if (last && r[0] <= last[1]) last[1] = Math.max(last[1], r[1]);
    else merged.push([...r]);
  }
  let out = '', pos = 0;
  for (const [a, b] of merged) {
    out += esc(text.slice(pos, a)) + '<mark>' + esc(text.slice(a, b)) + '</mark>';
    pos = b;
  }
  return out + esc(text.slice(pos));
}

/** 二维码（qr.encode 的 rows）：白底黑码，四周 4 格白边，深色模式也一样 */
export function drawQR(canvas, rows, side = 160) {
  const dpr = Math.max(1, Math.round(window.devicePixelRatio || 1));
  canvas.width = side * dpr;
  canvas.height = side * dpr;
  canvas.style.width = `${side}px`;
  canvas.style.height = `${side}px`;
  const ctx = canvas.getContext('2d');
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = '#fff';
  const r = 6 * dpr, w = canvas.width;
  ctx.beginPath();
  ctx.moveTo(r, 0); ctx.arcTo(w, 0, w, w, r); ctx.arcTo(w, w, 0, w, r); ctx.arcTo(0, w, 0, 0, r); ctx.arcTo(0, 0, w, 0, r);
  ctx.closePath();
  ctx.fill();
  const n = rows.length;
  if (!n) return;
  // 模块取整到设备像素，剩下的平均分到两边白边
  const m = Math.max(1, Math.floor(w / (n + 8)));
  const origin = Math.round((w - m * n) / 2);
  ctx.fillStyle = '#000';
  for (let y = 0; y < n; y++) {
    const row = rows[y];
    for (let x = 0; x < row.length; x++) {
      if (row.charCodeAt(x) === 49) ctx.fillRect(origin + x * m, origin + y * m, m, m);
    }
  }
}

export const isTouch = () => window.matchMedia('(hover: none)').matches;
export const isNarrow = () => window.matchMedia('(max-width: 720px)').matches;
