'use strict';
/* ================= 成就（v2.7.0） =================
 * 数据来源：后端每次建模型时按当前表格数据评估，状态存 %APPDATA%\SanaSta\achievements.json。
 * 前端只负责画卡片 + 弹右上角提示。
 */

function achievementItems() {
  const a = (S.model && S.model.achievements) || {};
  const raw = (a.items || []).filter((i) => !i.hidden || i.unlocked);
  // 已获得的隐藏成就固定排在成就页最下面
  return raw.filter((i) => !i.hidden).concat(raw.filter((i) => i.hidden));
}

function renderAchievements(root) {
  const items = achievementItems();
  const unlocked = items.filter((i) => i.unlocked).length;
  $('#topbar-actions').innerHTML = `
    <span class="chip">已获得 ${unlocked} / ${items.length}</span>
    <span class="chip accent">成就奖励会随数据自动更新</span>`;
  if (!items.length) {
    root.innerHTML = '<div class="empty"><h3>还没有成就</h3><p>读取表格后会自动计算</p></div>';
    return;
  }
  root.innerHTML = `<div class="ach-grid">${items.map(achCard).join('')}</div>`;
}

function achCard(it) {
  const unlocked = !!it.unlocked;
  const isStage = it.kind === 'stage';
  const stageName = isStage && it.stage > 0 ? `<span class="ach-stage-name">${esc(it.stageName)}</span>` : '';
  let stars = '';
  if (isStage) {
    const max = Math.max(1, Number(it.maxStage) || 1);
    const cur = Math.min(max, Number(it.stage) || 0);
    stars = `<div class="ach-stars">${Array.from({ length: max }, (_, i) =>
      `<span class="ach-star${i < cur ? ' on' : ''}">★</span>`).join('')}</div>`;
  }
  let medals = '';
  if (it.kind === 'medal' && it.medals && it.medals.length) {
    const shown = it.medals.slice(0, 4);
    const rest = it.medals.length - shown.length;
    medals = `<div class="ach-medals">${shown
      .map((m) => `<span class="ach-medal" title="${esc(m.label)}">${esc(m.label)}</span>`)
      .join('')}${rest > 0
        ? `<span class="ach-medal more" title="${esc(it.medals.slice(4).map((m) => m.label).join('、'))}">+${rest}</span>`
        : ''}</div>`;
  }
  let progress = '';
  if (it.kind === 'work') {
    const total = Math.max(1, Number(it.total) || 1);
    const cur = Math.max(0, Math.min(total, Number(it.progress) || 0));
    const full = cur >= total;
    const pct = (cur / total) * 100;
    progress = `<div class="ach-progress">
      <div class="ach-progress-bar"><i class="${full ? 'full' : ''}" style="width:${Math.min(100, pct)}%"></i></div>
      <span class="ach-progress-txt${full ? ' full' : ''}">${cur}/${total}</span>
    </div>`;
  }
  return `<div class="ach-card${unlocked ? ' unlocked' : ''}">
    <div class="ach-head">
      <div class="ach-title">${esc(it.title)}${stageName}</div>
      ${it.hidden ? '<span class="ach-badge hidden-badge">隐藏</span>' : ''}
      ${unlocked ? '<span class="ach-badge">已获得</span>' : ''}
    </div>
    <div class="ach-cond">${esc(it.condition)}</div>
    ${stars}${medals}${progress}
  </div>`;
}

/* ---------------- 右上角成就提示 ---------------- */
const ACH_TOAST_VISIBLE_MAX = 3;
let __achToastActive = 0;
let __achToastQueue = [];
let __achSeen = null;

function achToastMode() {
  const a = (S.model && S.model.achievements) || {};
  const v = a.toast;
  return ['off', '3s', '5s', '10s', 'manual'].includes(v) ? v : '5s';
}

function maybeShowAchievementToasts(m) {
  const a = m && m.achievements;
  if (!a || a.enabled === false) return;
  if (!__achSeen) __achSeen = new Set();
  const events = [];
  if (a.summary && a.summary.count > 0) {
    const key = 'summary:' + a.summary.at;
    if (!__achSeen.has(key)) {
      __achSeen.add(key);
      events.push({
        kind: 'summary',
        title: '成就已按现有数据回溯',
        body: '共解锁 ' + a.summary.count + ' 项',
      });
    }
  }
  (a.unlocks || []).forEach((u) => {
    const key = u.kind + ':' + u.id + ':' + (u.at || 0) + ':' + (u.label || '') + ':' +
      (u.field || '') + ':' + (u.progress == null ? '' : u.progress + '/' + u.total);
    if (__achSeen.has(key)) return;
    __achSeen.add(key);
    let title = '解锁成就';
    let body = u.title || u.id;
    if (u.kind === 'stage') { title = '阶段进阶'; body = u.title + ' · ' + u.stageName; }
    else if (u.kind === 'medal') { title = '获得勋章'; body = u.title + ' · ' + u.label; }
    else if (u.kind === 'stat') { title = u.updated ? '成就更新' : '解锁成就'; body = u.title; }
    else if (u.kind === 'work') {
      if (u.unlocked) { title = u.hidden ? '解锁隐藏成就' : '解锁成就'; body = u.title; }
      else { title = '成就进度'; body = u.title + ' · ' + u.progress + '/' + u.total; }
    }
    events.push({ kind: u.kind, title, body });
  });
  if (events.length) enqueueAchToasts(events);
}

function enqueueAchToasts(events) {
  __achToastQueue = __achToastQueue.concat(events);
  drainAchToasts();
}

function drainAchToasts() {
  const box = document.getElementById('ach-toasts');
  if (!box) return;
  while (__achToastActive < ACH_TOAST_VISIBLE_MAX && __achToastQueue.length) {
    showAchToast(box, __achToastQueue.shift());
  }
}

function showAchToast(box, ev) {
  const mode = achToastMode();
  if (mode === 'off') return;
  const el = document.createElement('div');
  el.className = 'ach-toast' + (ev.kind === 'summary' ? ' summary' : '');
  el.innerHTML = `<div class="ach-toast-icon">★</div>
    <div class="ach-toast-main">
      <div class="ach-toast-title">${esc(ev.title)}</div>
      <div class="ach-toast-body">${esc(ev.body)}</div>
    </div>
    ${mode === 'manual' ? '<button class="ach-toast-x" title="关闭">×</button>' : ''}`;
  box.appendChild(el);
  __achToastActive += 1;
  const close = () => {
    if (!el.parentNode) return;
    el.remove();
    __achToastActive = Math.max(0, __achToastActive - 1);
    drainAchToasts();
  };
  if (mode === 'manual') {
    el.addEventListener('click', close);
  } else {
    const ms = mode === '3s' ? 3000 : mode === '10s' ? 10000 : 5000;
    setTimeout(close, ms);
  }
}
