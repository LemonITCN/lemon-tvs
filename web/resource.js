// 资源（docs/api.md「Resource」）的界面辅助：下载分区、状态标签

import { el } from './ui.js';

export const DOWNLOAD_PROVIDERS = new Set(['magnet', 'ed2k']);

/** 磁力 / ED2K：放在「下载」分区 */
export const isDownload = (r) => DOWNLOAD_PROVIDERS.has(r.provider);

/** 状态标签文字用：磁力显示做种人数 */
export function swarmText(r) {
  if (r.provider !== 'magnet') return null;
  if (r.health_status === 'INVALID') return '无人做种';
  if (r.seeders == null) return null;
  return `做种 ${r.seeders}`;
}

/** {text, cls}；未检测返回 null */
export function statusInfo(r) {
  let text = '', cls = '';
  if (r.health_status === 'VALID') { text = '有效'; cls = 'valid'; }
  else if (r.health_status === 'INVALID') { text = '失效'; cls = 'invalid'; }
  const sw = swarmText(r);
  if (sw) { text = sw; if (!cls) cls = 'valid'; }
  return text ? { text, cls } : null;
}

export function statusTag(r) {
  const s = statusInfo(r);
  if (!s) return document.createTextNode('');
  return el(`span.tag.${s.cls}`, { text: s.text });
}
