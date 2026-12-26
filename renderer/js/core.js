'use strict';
/* ============ 全局状态 ============ */
const S = {
  model: null,
  page: 'library',
  libPage: 0,
  libPageSize: 12,
  libSort: 'seq',
  libDir: 'asc',
  libFilter: null,
  favPage: 0,
  libQ: '',
  libView: 'card',
  charts: {},
  chartsExpanded: {},
  busy: 0,
  drawerCtx: null,
  modalCtx: null,
  ready: false,
};

const API = window.api;
const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

/* ============ 小工具 ============ */
/* 导出文件名用的时间戳：YYYY-MM-DD-HHmm（Windows 文件名不能带冒号） */
function exportStamp() {
  const d = new Date();
  const p = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}`;
}
function fileToDataUrl(file) {
  return new Promise((resolve, reject) => {
    const fr = new FileReader();
    fr.onload = () => resolve(String(fr.result));
    fr.onerror = () => reject(new Error('读取图片失败'));
    fr.readAsDataURL(file);
  });
}
async function urlToDataUrl(url) {
  const resp = await fetch(url);
  const blob = await resp.blob();
  return await new Promise((resolve, reject) => {
    const fr = new FileReader();
    fr.onload = () => resolve(String(fr.result));
    fr.onerror = () => reject(new Error('读取图片失败'));
    fr.readAsDataURL(blob);
  });
}
function esc(s) {
  return String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}
function fx(n, d = 2) { return n == null || !Number.isFinite(Number(n)) ? '–' : Number(n).toFixed(d); }
function scoreColor(v) {
  if (v == null) return '#9095ab';
  if (v >= 9) return '#0f9d58';
  if (v >= 8.5) return '#6f5ce6';
  if (v >= 8) return '#3d7ef0';
  if (v >= 7) return '#d99a1c';
  return '#d9536a';
}
const HAIR_CSS = { '白': '#eef0f4', '黑': '#2b2f3d', '红': '#e0556e', '橙': '#e8863c', '黄': '#e8c547', '绿': '#4ea86b', '蓝': '#4a86d8', '紫': '#8b6cd6', '灰棕': '#9a8b7d' };
const DIM_LABEL = { plot: '剧情', art: '画风', character: '人设', music: '音乐', voice: '配音', sugar: '糖分', system: '系统', sleep: '催眠' };
const DIM_MAX_FALLBACK = { plot: 10, art: 10, character: 5, music: 5, voice: 5, sugar: 5, system: 5, sleep: 5 };
/** 某维度的分制（5 或 10），跟随设置 */
function dimMax(k) {
  const list = (S.model && S.model.dims) || [];
  const hit = list.find(function (d) { return d.key === k; });
  if (hit && (hit.max === 10 || hit.max === 5)) return hit.max;
  const s = (S.model && S.model.scales) || {};
  const v = Number(s[k]);
  if (v === 10 || v === 5) return v;
  return DIM_MAX_FALLBACK[k] || 5;
}
/** 某维度的折算系数（由权重与分制算出） */
function dimCoef(k) {
  const list = (S.model && S.model.weights) || [];
  const d = list.find(function (x) { return x.key === k; });
  return d ? d.coef : 0;
}
/** 兼容旧写法 DIM_MAX[k]：动态代理到 dimMax() */
const DIM_MAX = new Proxy({}, { get: function (_t, k) { return dimMax(k); } });
const DIM_ORDER = ['plot', 'art', 'character', 'music', 'voice', 'sugar', 'system', 'sleep'];

/** 把模型里的评分项（顺序 / 名称 / 分制）同步到全局常量。
 *  注意全部用「原地修改」，这样各处对 DIM_ORDER/DIM_LABEL 的引用都不用改。 */
function syncDims() {
  const list = (S.model && S.model.dims) || [];
  if (!list.length) return;
  for (const k of Object.keys(DIM_LABEL)) delete DIM_LABEL[k];
  DIM_ORDER.length = 0;
  for (const d of list) {
    DIM_LABEL[d.key] = d.label;
    DIM_ORDER.push(d.key);
  }
}
/** 声优显示名：优先日文原名，退化到罗马音 */
function vaName(x) { return (x && (x.original || x.name)) || '—'; }

/** 找某部作品在表 2 的女主卡片：先按表格内作品名，再按 VNDB ID。
 *  注意：同系列共用女主时，卡片的 vnId 是「女主的作品」，不是这部作品的 VN，
 *  所以只按 vnId 找会漏。 */
function favoriteOfGame(g) {
  const favs = (S.model && S.model.favorites) || [];
  if (!g) return null;
  return favs.find((f) => f.title === g.name) || favs.find((f) => f.vnId && f.vnId === g.vnId) || null;
}

function debounce(fn, ms = 260) {
  let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); };
}

/* ============ toast / loading ============ */
function toast(msg, type = '') {
  const d = document.createElement('div');
  d.className = 'toast ' + (type === 'error' ? 'err' : type === 'ok' ? 'ok' : '');
  d.textContent = msg;
  $('#toasts').appendChild(d);
  setTimeout(() => { d.style.transition = 'opacity .3s'; d.style.opacity = '0'; setTimeout(() => d.remove(), 320); }, type === 'error' ? 5200 : 2600);
}
const LOADING_MIN_MS = 380;
let __loadingShownAt = 0;
let __loadingHideTimer = 0;
function loading(on, text = '加载中…', kind) {
  S.busy = Math.max(0, S.busy + (on ? 1 : -1));
  const el = $('#loading');
  if (on) {
    if (__loadingHideTimer) { clearTimeout(__loadingHideTimer); __loadingHideTimer = 0; }
    if (el.hidden) __loadingShownAt = performance.now();
    $('#loading-text').textContent = text;
    const img = $('#loading-img');
    // kind 显式指定用哪张图：writing=写入表格/保存，searching=VNDB 搜索/抓取；缺省按文字推断
    const k = kind || (/写/.test(text) ? 'writing' : (/搜索|VNDB/.test(text) ? 'searching' : 'loading'));
    if (img) img.src = 'assets/' + k + '.png';
    el.hidden = false;
  }
  else if (S.busy === 0) {
    // 至少显示一小段时间：很快完成的操作（如删除非收藏女主）不会在第一次绘制前就被隐藏，
    // 避免用户看到"有时候没有加载图"（v2.7.6）
    const remain = LOADING_MIN_MS - (performance.now() - __loadingShownAt);
    if (remain > 0) {
      if (!__loadingHideTimer) {
        __loadingHideTimer = setTimeout(() => {
          __loadingHideTimer = 0;
          if (S.busy === 0) el.hidden = true;
        }, remain);
      }
    } else {
      if (__loadingHideTimer) { clearTimeout(__loadingHideTimer); __loadingHideTimer = 0; }
      el.hidden = true;
    }
  }
  else { /* 仍有任务 */ }
}
// 预先加载三张加载遮罩图，避免第一次显示时短暂空白（v2.7.6）
try { ['assets/loading.png', 'assets/writing.png', 'assets/searching.png'].forEach((u) => { const im = new Image(); im.src = u; }); } catch (_) {}

async function guard(fn, text) {
  try { return await fn(); }
  catch (e) { console.error(e); toast(e.message || String(e), 'error'); return null; }
  finally { loading(false); }
}

/* ============ 模态 / 抽屉 ============ */
function openModal(html, opts = {}) {
  const m = $('#modal');
  m.className = 'modal' + (opts.wide ? ' wide' : '');
  m.innerHTML = html;
  $('#modal-mask').hidden = false;
  S.modalCtx = opts.ctx || null;
  if (opts.onMount) opts.onMount(m);
  return m;
}
function closeModal() {
  $('#modal-mask').hidden = true;
  $('#modal').innerHTML = '';
  S.modalCtx = null;
}
function openDrawer(html, ctx) {
  const d = $('#drawer');
  d.innerHTML = html;
  d.hidden = false;
  $('#drawer-mask').hidden = false;
  S.drawerCtx = ctx || null;
  return d;
}
function closeDrawer() {
  $('#drawer').hidden = true;
  $('#drawer-mask').hidden = true;
  $('#drawer').innerHTML = '';
  if (S.drawerCtx && S.drawerCtx.dispose) { try { S.drawerCtx.dispose(); } catch (_) {} }
  S.drawerCtx = null;
}

/* ============ 数据加载 ============ */
async function loadModel() {
  const m = await API.invoke('model:load');
  applyModel(m);
  return m;
}
/* ================= 检测更新 ================= */
async function checkUpdate(manual) {
  try {
    if (manual) loading(true, '检查更新…', 'searching');
    const r = await API.invoke('update:check');
    loading(false);
    if (!r || r.ok === false) {
      if (manual) toast('检查更新失败：' + ((r && r.error) || '网络不可用'), 'error');
      return;
    }
    if (r.hasUpdate) {
      window.__latestRelease = r;
      openUpdateModal(r, manual);
    } else if (manual) {
      toast('已是最新版本 v' + r.current, 'ok');
    }
  } catch (e) {
    loading(false);
    if (manual) toast('检查更新失败：' + e, 'error');
  }
}

function applyPrefs() {
  const c = (S.bootstrap && S.bootstrap.config) || {};
  S.prefs = {
    namePrefer: c.namePrefer === 'romaji' ? 'romaji' : 'original',
    titleFrom: c.titleFrom === 'original' ? 'original' : 'input',
    clickOutsideClose: c.clickOutsideClose !== false,
  };
  // 界面美化（默认开）：侧边栏 / 页面背景叠加装饰图
  try { document.body.classList.toggle('beauty-on', c.uiBeautify !== false); } catch (_) {}
}

/** 点遮罩是否关闭当前界面（偏好，默认开） */
function outsideCloseEnabled() {
  return !S.prefs || S.prefs.clickOutsideClose !== false;
}

/** 按偏好取"显示名"：默认日文原名，romaji 时用罗马音 */
function vnDisplayName(v) {
  if (!v) return '';
  const roman = v.title || '';
  const jp = v.alttitle || '';
  const prefer = (S.prefs && S.prefs.namePrefer) || 'original';
  if (prefer === 'romaji') return roman || jp;
  return jp || roman;
}
/** 角色显示名：默认日文原名 */
function charDisplayName(c) {
  if (!c) return '';
  const roman = c.name || '';
  const jp = c.original || c.displayName || '';
  const prefer = (S.prefs && S.prefs.namePrefer) || 'original';
  if (prefer === 'romaji') return roman || jp;
  return jp || roman;
}

applyPrefs();

function applyBrandProfile() {
  try {
    const prof = (S.model && S.model.profile) || (S.bootstrap && S.bootstrap.profile) || {};
    const title = document.querySelector('.brand-title');
    const mark = document.querySelector('.brand-mark img');
    if (title && prof.name) title.textContent = prof.name;
    if (mark && prof.avatar) mark.src = prof.avatar;
  } catch (_) {}
}

function applyModel(m) {
  S.model = m;
  syncDims();          // 必须在 S.model 赋值之后，否则同步的还是上一份模型
  applyBrandProfile();
  syncSeriesNav();
  syncAchievementsNav();
  try { maybeShowAchievementToasts(m); } catch (e) { console.error('[achievement]', e); }
  const st = m.stats.summary;
  $('#foot-games').textContent = st.games;
  $('#foot-bound').textContent = st.gamesWithVN;
  const unmatched = m.games.filter((g) => !g.vnId).length + m.favorites.filter((f) => !f.charId).length;
  const badge = $('#badge-unmatched');
  if (unmatched > 0) { badge.hidden = false; badge.textContent = unmatched; } else badge.hidden = true;
  render();
}

/* ============ 路由 / 渲染 ============ */
const PAGE_META = {
  library: ['作品库', '按你记录的游玩顺序排列，卡片展示 VNDB 封面与各项评分'],
  favorites: ['最喜爱女主', '每部作品最爱的女主角（对应表格第二张表）'],
  series: ['系列管理', '把同一系统的作品收进一个系列；系列内作品默认共用最喜爱女主'],
  achievements: ['成就', '阶段 / 勋章 / 统计 / 特殊，全部按你的游玩数据自动判定'],
  stats: ['统计总览', '厂商 / 声优 / 评分分布 · 支持一键导出图表'],
  wall: ['立绘图墙', '按发色分组的女主立绘（对应表格第三张表）'],
  matching: ['匹配管理', '把表格里的名字绑定到 VNDB 条目；匹配不到可手动填 ID'],
  settings: ['设置', '数据路径、备份与缓存'],
};

/** 「系列」功能是否启用（设置里可关；关掉后侧边栏入口置灰不可点） */
function seriesEnabled() {
  if (S.model && typeof S.model.seriesEnabled === 'boolean') return S.model.seriesEnabled;
  const c = (S.bootstrap && S.bootstrap.config) || {};
  return c.seriesEnabled !== false;
}
/** 同步侧边栏「系列管理」的置灰 / 可点状态 */
function syncSeriesNav() {
  const btn = $$('.nav-item').find((b) => b.dataset.page === 'series');
  if (!btn) return;
  const on = seriesEnabled();
  btn.classList.toggle('disabled', !on);
  btn.setAttribute('aria-disabled', on ? 'false' : 'true');
  btn.title = on ? '' : '「系列」功能已在设置里关闭';
}

/** 「成就」功能是否启用（设置里可关；关掉后侧边栏入口置灰不可点） */
function achievementsEnabled() {
  const a = S.model && S.model.achievements;
  if (a && typeof a.enabled === 'boolean') return a.enabled;
  const c = (S.bootstrap && S.bootstrap.config) || {};
  return c.achievementsEnabled !== false;
}
function syncAchievementsNav() {
  const btn = $$('.nav-item').find((b) => b.dataset.page === 'achievements');
  if (!btn) return;
  const on = achievementsEnabled();
  btn.classList.toggle('disabled', !on);
  btn.setAttribute('aria-disabled', on ? 'false' : 'true');
  btn.title = on ? '' : '「成就」功能已在设置里关闭';
}

function go(page) {
  if (!PAGE_META[page]) return;
  if (page === 'series' && !seriesEnabled()) {
    toast('「系列」功能已在设置里关闭，先去设置里打开', 'error');
    return;
  }
  if (page === 'achievements' && !achievementsEnabled()) {
    toast('「成就」功能已在设置里关闭，先去设置里打开', 'error');
    return;
  }
  closeDrawer();
  const leavingSettings = S.page === 'settings' && page !== 'settings';
  const leavingStats = S.page === 'stats' && page !== 'stats';
  S.page = page;
  if (leavingStats) S.chartsExpanded = {};
  $$('.nav-item').forEach((b) => b.classList.toggle('active', b.dataset.page === page));
  // 设置页里的改动先攒着，离开设置页时再一次性应用（避免每改一项就重渲染跳回顶部）
  if (leavingSettings && S.pendingSettingsModel) {
    const m = S.pendingSettingsModel;
    S.pendingSettingsModel = null;
    applyModel(m);
    return;
  }
  render();
}
/* 记住用户停在哪个页面/第几页，刷新或重开程序后还原 */
function saveViewState() {
  try {
    const pageEl = document.getElementById('page');
    localStorage.setItem('sanasta_view', JSON.stringify({
      page: S.page || 'library',
      libPage: S.libPage || 0,
      scroll: pageEl ? pageEl.scrollTop : 0,
    }));
  } catch (_) {}
}

function restoreViewState() {
  try {
    const v = JSON.parse(localStorage.getItem('sanasta_view') || '{}');
    if (typeof v.libPage === 'number') S.libPage = v.libPage;
    return v;
  } catch (_) { return {}; }
}

/* 应用模型但保留当前页的滚动位置与页码（用于写操作后的自动刷新） */
/* 任何返回 model 的命令（都是写操作）成功后，自动把新模型刷进界面。
 * 以前只有部分调用点自己 applyModel，新建作品/批量导入等就会"要按 F5 才看到"。
 * 后端 watcher 会跳过自己写入的 2.5 秒内事件，所以界面必须靠这里刷新。 */
(function wrapInvokeForModel() {
  if (!API || typeof API.invoke !== 'function' || API._modelWrapped) return;
  API._modelWrapped = true;
  const raw = API.invoke.bind(API);
  API.invoke = async function (cmd, args) {
    const r = await raw(cmd, args);
    // 偏好类命令（config:/profile:）自己已经更新了控件，再整页重渲染反而会把
    // 刚点的开关/滑块画回旧状态，表现为"要点两次"。这类命令只回填 S.model。
    const isPref = /^(config|profile):/.test(String(cmd));
    if (r && r.model) {
      if (isPref) { S.model = r.model; }
      else { try { applyModelKeepingView(r.model); } catch (e) { console.error('[refresh]', e); } }
    }
    return r;
  };
})();

function applyModelKeepingView(m) {
  const pageEl = document.getElementById('page');
  const scroll = pageEl ? pageEl.scrollTop : 0;
  const libPage = S.libPage;
  applyModel(m);
  S.libPage = libPage;
  if (pageEl) {
    // render() 会把非作品库页的滚动清零，这里还原
    pageEl.scrollTop = scroll;
    requestAnimationFrame(() => { if (pageEl) pageEl.scrollTop = scroll; });
  }
}

function render() {
  if (!S.model) return;
  // 功能被关掉时不让停在对应页面（比如在设置里刚关掉）
  if (S.page === 'series' && !seriesEnabled()) S.page = 'library';
  if (S.page === 'achievements' && !achievementsEnabled()) S.page = 'library';
  const [title, sub] = PAGE_META[S.page];
  $('#page-title').textContent = title;
  $('#page-sub').textContent = sub;
  const page = $('#page');
  const renderers = {
    library: renderLibrary, favorites: renderFavorites, stats: renderStats,
    wall: renderWall, series: renderSeries, achievements: renderAchievements,
    matching: renderMatching, settings: renderSettings,
  };
  // 统计页图表实例需清理
  if (S.page !== 'stats') { disposeCharts(); }
  page.innerHTML = '';
  $('#topbar-actions').innerHTML = '';
  S.drawerCtx = null;
  (renderers[S.page] || renderLibrary)(page);
  page.scrollTop = S.page === 'library' ? page.scrollTop : 0;
  saveViewState();
}

/* ============ 事件绑定（一次） ============ */
function bindGlobal() {
  $$('.nav-item').forEach((b) => b.addEventListener('click', () => go(b.dataset.page)));
  // 只有"按下与松开都发生在遮罩上"才算点外部关闭：
  // 否则拖动滑块/选中文字时把鼠标拖出窗口，会在松开瞬间把弹窗关掉。
  let maskDown = false, drawerDown = false;
  $('#modal-mask').addEventListener('pointerdown', (e) => { maskDown = e.target.id === 'modal-mask'; });
  $('#modal-mask').addEventListener('pointerup', (e) => {
    if (maskDown && e.target.id === 'modal-mask' && outsideCloseEnabled()) closeModal();
    maskDown = false;
  });
  $('#drawer-mask').addEventListener('pointerdown', (e) => { drawerDown = e.target.id === 'drawer-mask'; });
  $('#drawer-mask').addEventListener('pointerup', (e) => {
    if (drawerDown && e.target.id === 'drawer-mask' && outsideCloseEnabled()) closeDrawer();
    drawerDown = false;
  });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      if (!$('#modal-mask').hidden) closeModal();
      else if (!$('#drawer').hidden) closeDrawer();
    }
  });
  // 启动后自动检测更新（失败静默）
  setTimeout(() => { try { checkUpdate(false); } catch (_) {} }, 2500);
  if (API.onModel) API.onModel((m) => { applyModel(m); });
  if (API.onRefresh) API.onRefresh(async (d) => {
    $('#sync-state').textContent = '同步中…';
    try { await loadModel(); } finally { setTimeout(() => { $('#sync-state').textContent = '就绪'; }, 600); }
  });
  if (API.onExternal) API.onExternal(() => toast('检测到表格被外部修改，已重新载入', 'ok'));
  if (API.onProgress) API.onProgress((d) => {
    if (d && d.stage) {
      if (typeof window.__batchProgress === 'function') window.__batchProgress(d);
      return;
    }
    $('#sync-state').textContent = d.phase === 'vn' ? `抓取 VNDB… (${d.left})` : '同步中…';
  });
}





