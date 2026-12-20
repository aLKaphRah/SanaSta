'use strict';
/* ================= 图标 ================= */
const IC = {
  search: '<svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>',
  download: '<svg viewBox="0 0 24 24"><path d="M12 3v12"/><path d="m7 11 5 5 5-5"/><path d="M5 21h14"/></svg>',
  close: '<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18"/></svg>',
  mic: '<svg viewBox="0 0 24 24"><rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0"/><path d="M12 18v3"/></svg>',
  link: '<svg viewBox="0 0 24 24"><path d="M10 13a5 5 0 0 0 7 0l2-2a5 5 0 0 0-7-7l-1 1"/><path d="M14 11a5 5 0 0 0-7 0l-2 2a5 5 0 0 0 7 7l1-1"/></svg>',
  refresh: '<svg viewBox="0 0 24 24"><path d="M21 12a9 9 0 1 1-3-6.7"/><path d="M21 3v6h-6"/></svg>',
  edit: '<svg viewBox="0 0 24 24"><path d="M4 20h4l10-10-4-4L4 16v4Z"/><path d="m14 6 4 4"/></svg>',
};

/* ================= 计算 ================= */
function calcTotal(scores, adjust) {
  let t = 0;
  for (const w of S.model.weights) {
    const v = Number(scores[w.key]);
    if (Number.isFinite(v)) t += (w.coef || 0) * v;
  }
  const a = Number(adjust);
  if (Number.isFinite(a)) t += a;
  return Math.round(t * 1e6) / 1e6;
}

/* ================= 作品库 ================= */
function libFilter() {
  return S.libFilter || (S.libFilter = { dev: [], year: [], score: [], note: '', series: [], dims: {} });
}
function libFilterCount() {
  const f = libFilter();
  return (f.dev.length ? 1 : 0) + (f.year.length ? 1 : 0) + (f.score.length ? 1 : 0) +
    (f.note ? 1 : 0) + (f.series.length ? 1 : 0) + (Object.values(f.dims || {}).filter((v) => v > 0).length ? 1 : 0);
}
function releaseYearOf(g) {
  const s = (g.vn && g.vn.released) || '';
  const y = parseInt(String(s).slice(0, 4), 10);
  return Number.isFinite(y) ? y : 0;
}
function libMatches(g) {
  const f = libFilter();
  if (f.dev.length && !((g.vn && g.vn.developers) || []).some((d) => f.dev.includes(d))) return false;
  if (f.year.length && !f.year.includes(releaseYearOf(g))) return false;
  if (f.score.length) {
    if (g.total == null) return false;
    const bucket = Math.min(10, Math.floor(Number(g.total) + 1e-9));
    if (!f.score.includes(bucket)) return false;
  }
  const hasNote = !!(g.note && String(g.note).trim());
  if (f.note === 'has' && !hasNote) return false;
  if (f.note === 'none' && hasNote) return false;
  if (f.series.length && !((g.series || []).some((s) => f.series.includes(s)))) return false;
  for (const [k, min] of Object.entries(f.dims || {})) {
    if (min > 0 && !((Number(g.scores && g.scores[k]) || 0) >= min)) return false;
  }
  return true;
}
function sortLibrary(list) {
  const dir = S.libDir === 'asc' ? 1 : -1;
  const key = S.libSort || 'seq';
  const coll = new Intl.Collator('zh-Hans', { numeric: true, sensitivity: 'base' });
  list.sort((a, b) => {
    switch (key) {
      case 'score': return dir * ((a.total ?? -1) - (b.total ?? -1));
      case 'vndb': return dir * (((a.vn && a.vn.rating) || -1) - ((b.vn && b.vn.rating) || -1));
      case 'name': return dir * coll.compare(a.name || '', b.name || '');
      case 'date': return dir * String((a.vn && a.vn.released) || '').localeCompare(String((b.vn && b.vn.released) || ''));
      default: return dir * (a.seq - b.seq);
    }
  });
}

function renderLibrary(root) {
  const m = S.model;
  let list = m.games.slice();
  if (S.libQ) {
    const q = S.libQ.toLowerCase();
    list = list.filter((g) =>
      g.name.toLowerCase().includes(q) ||
      (g.vn && g.vn.title && g.vn.title.toLowerCase().includes(q)) ||
      (g.vn && (g.vn.developers || []).join(',').toLowerCase().includes(q)));
  }
  list = list.filter(libMatches);
  sortLibrary(list);

  const total = list.length;
  // 全库总评排名（同分并列）
  const scoredAll = m.games.filter((g) => g.total != null).slice().sort((a, b) => (b.total || 0) - (a.total || 0));
  const rankMap = new Map();
  scoredAll.forEach((g, i) => {
    const prev = i > 0 ? scoredAll[i - 1] : null;
    rankMap.set(g.row, prev && prev.total === g.total ? rankMap.get(prev.row) : i + 1);
  });
  const allCount = m.games.length;
  const per = S.libPageSize;
  const pages = Math.max(1, Math.ceil(total / per));
  if (S.libPage >= pages) S.libPage = pages - 1;
  const slice = list.slice(S.libPage * per, S.libPage * per + per);
  const nf = libFilterCount();
  const sorts = [['seq', '游玩顺序'], ['score', '个人评分'], ['vndb', 'VNDB 评分'], ['name', '作品名'], ['date', '发售日期']];

  $('#topbar-actions').innerHTML = `
    <div class="search-wrap">${IC.search}<input class="input" id="lib-q" placeholder="搜索作品 / 厂商…" value="${esc(S.libQ)}"></div>
    <button class="btn" id="btn-filter">筛选${nf ? ` · ${nf}` : ''}</button>
    <select class="input" id="lib-sort">
      ${sorts.map(([v, l]) => `<option value="${v}"${(S.libSort || 'seq') === v ? ' selected' : ''}>${l}</option>`).join('')}
    </select>
    <button class="btn" id="btn-sort-dir" title="切换升序 / 降序">${S.libDir === 'asc' ? '升序 ↑' : '降序 ↓'}</button>
    <button class="btn sm" id="btn-batch">批量导入</button>
    <button class="btn sm" id="btn-export-all">总表</button>
    <button class="btn primary" id="btn-new-game">＋ 新建作品</button>`;

  if (!slice.length) {
    root.innerHTML = `<div class="empty"><h3>没有匹配的作品</h3><p>换个关键词 / 筛选条件，或点右上角「新建作品」</p></div>`;
  } else {
    root.innerHTML = `<div class="game-grid">${slice.map((g) => gameCard(g, rankMap.get(g.row) || 0, allCount)).join('')}</div>
      ${pagerHtml(S.libPage, pages, total, 'lib')}`;
  }

  // 绑定
  const qi = $('#lib-q');
  if (qi) qi.addEventListener('input', debounce((e) => { S.libQ = e.target.value; S.libPage = 0; render(); }, 220));
  $('#lib-sort').addEventListener('change', (e) => { S.libSort = e.target.value; S.libPage = 0; render(); });
  $('#btn-sort-dir').addEventListener('click', () => { S.libDir = S.libDir === 'asc' ? 'desc' : 'asc'; render(); });
  $('#btn-filter').addEventListener('click', openFilterModal);
  $('#btn-new-game').addEventListener('click', openCreateGameModal);
  if ($('#btn-export-all')) $('#btn-export-all').addEventListener('click', openExportAllModal);
  if ($('#btn-batch')) $('#btn-batch').addEventListener('click', openBatchImportModal);
  $$('.game-card').forEach((c) => c.addEventListener('click', () => {
    const g = m.games.find((x) => x.row === Number(c.dataset.row));
    if (g) openGameDrawer(g);
  }));
  bindPager(pages, 'lib', (p) => { S.libPage = p; render(); $('#page').scrollTop = 0; });
}

/* ---------------- 筛选面板 ---------------- */
function openFilterModal() {
  const m = S.model;
  const f = libFilter();
  const devs = [...new Set((m.games || []).flatMap((g) => (g.vn && g.vn.developers) || []))].filter(Boolean).sort((a, b) => a.localeCompare(b, 'zh-Hans'));
  const years = [...new Set((m.games || []).map(releaseYearOf).filter((y) => y > 0))].sort((a, b) => b - a);
  const series = ((m.series || []).map((s) => s.name)).filter(Boolean);
  const chips = (arr, sel, cls) => arr.map((v) => `<button class="chip-btn${sel.includes(v) ? ' on' : ''}" data-${cls}="${esc(v)}">${esc(v)}</button>`).join('');
  const dimRows = DIM_ORDER.map((k) => {
    const max = DIM_MAX[k];
    const cur = Number((f.dims || {})[k]) || 0;
    return `<div class="filter-dim"><span class="lbl">${DIM_LABEL[k]}</span>
      <select class="input" data-dim="${k}" style="width:110px;height:30px;padding:0 6px">
        <option value="0">不限</option>
        ${Array.from({ length: max }, (_, k) => k + 1).map((i) => `<option value="${i}"${cur === i ? ' selected' : ''}>≥ ${i}</option>`).join('')}
      </select></div>`;
  }).join('');
  openModal(`<div class="modal-head"><h3>筛选作品</h3><span class="spacer"></span><button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body" style="max-height:70vh;overflow:auto">
      <div class="filter-sec"><div class="filter-title">发售商</div><div class="chip-list" id="flt-dev">${chips(devs, f.dev, 'dev')}</div></div>
      <div class="filter-sec"><div class="filter-title">发售年份</div><div class="chip-list" id="flt-year">${chips(years, f.year, 'year')}</div></div>
      <div class="filter-sec"><div class="filter-title">评分（整分档）</div><div class="chip-list" id="flt-score">${chips(['0','1','2','3','4','5','6','7','8','9','10'].map(Number), f.score, 'score')}</div></div>
      <div class="filter-sec"><div class="filter-title">备注</div><div class="chip-list" id="flt-note">
        <button class="chip-btn${f.note === 'has' ? ' on' : ''}" data-note="has">有备注</button>
        <button class="chip-btn${f.note === 'none' ? ' on' : ''}" data-note="none">无备注</button></div></div>
      <div class="filter-sec"><div class="filter-title">各细则（≥ 分数）</div>${dimRows}</div>
      <div class="filter-sec"><div class="filter-title">系列</div><div class="chip-list" id="flt-series">${chips(series, f.series, 'series')}</div></div>
      <div class="filter-sec"><div class="filter-title">排序</div>
        <select class="input" id="flt-sort" style="width:160px;height:30px">
          ${[['seq','游玩顺序'],['score','个人评分'],['vndb','VNDB 评分'],['name','作品名'],['date','发售日期']].map(([v,l]) => `<option value="${v}"${(S.libSort || 'seq') === v ? ' selected' : ''}>${l}</option>`).join('')}
        </select>
        <div class="seg" id="flt-dir" style="margin-left:10px">
          <button data-dir="asc" class="${S.libDir === 'asc' ? 'on' : ''}">升序</button>
          <button data-dir="desc" class="${S.libDir !== 'asc' ? 'on' : ''}">降序</button>
        </div>
      </div>
    </div>
    <div class="modal-foot" style="display:flex;gap:8px;justify-content:flex-end;padding:12px 18px">
      <button class="btn" id="flt-clear">清空</button>
      <button class="btn" data-close>取消</button>
      <button class="btn primary" id="flt-apply">应用</button>
    </div>`, { wide: true });
  const toggle = (arr, v) => { const i = arr.indexOf(v); if (i >= 0) arr.splice(i, 1); else arr.push(v); };
  $$('#flt-dev .chip-btn').forEach((b) => b.addEventListener('click', () => { toggle(f.dev, b.dataset.dev); b.classList.toggle('on'); }));
  $$('#flt-year .chip-btn').forEach((b) => b.addEventListener('click', () => { const v = Number(b.dataset.year); toggle(f.year, v); b.classList.toggle('on'); }));
  $$('#flt-score .chip-btn').forEach((b) => b.addEventListener('click', () => { const v = Number(b.dataset.score); toggle(f.score, v); b.classList.toggle('on'); }));
  $$('#flt-note .chip-btn').forEach((b) => b.addEventListener('click', () => {
    const v = b.dataset.note;
    f.note = f.note === v ? '' : v;
    $$('#flt-note .chip-btn').forEach((x) => x.classList.toggle('on', x.dataset.note === f.note));
  }));
  $$('#flt-series .chip-btn').forEach((b) => b.addEventListener('click', () => { toggle(f.series, b.dataset.series); b.classList.toggle('on'); }));
  $$('.filter-dim select').forEach((s) => s.addEventListener('change', () => { f.dims[s.dataset.dim] = Number(s.value) || 0; }));
  $('#flt-sort').addEventListener('change', (e) => { S.libSort = e.target.value; });
  $$('#flt-dir button').forEach((b) => b.addEventListener('click', () => {
    S.libDir = b.dataset.dir;
    $$('#flt-dir button').forEach((x) => x.classList.toggle('on', x.dataset.dir === S.libDir));
  }));
  $('#flt-clear').addEventListener('click', () => {
    S.libFilter = { dev: [], year: [], score: [], note: '', series: [], dims: {} };
    closeModal(); render();
  });
  $('#flt-apply').addEventListener('click', () => { closeModal(); S.libPage = 0; render(); });
  $$('[data-close]').forEach((b) => b.addEventListener('click', closeModal));
}

function rankMapOf(row) {
  const gs = (S.model.games || []).filter((g) => g.total != null).slice().sort((a, b) => (b.total || 0) - (a.total || 0));
  let rank = 0, last = null;
  for (let i = 0; i < gs.length; i++) {
    if (last === null || gs[i].total !== last) { rank = i + 1; last = gs[i].total; }
    if (gs[i].row === row) return rank;
  }
  return 0;
}

function gameCard(g, rank, allCount) {
  const cover = g.cover
    ? `<img src="${g.cover}" alt="" onerror="this.style.display='none';this.nextElementSibling.style.display='grid'"><div class="ph" style="display:none">${esc((g.name || '?')[0])}</div>`
    : `<div class="ph">${esc((g.name || '?')[0])}</div>`;
  const devs = (g.vn && g.vn.developers) || [];
  const meta = [];
  if (devs.length) meta.push(`<span class="chip">${esc(devs.slice(0, 2).join(' / '))}</span>`);
  if (g.vn && g.vn.released) meta.push(`<span class="chip">${esc(String(g.vn.released).slice(0, 4))}</span>`);
  if (g.vn && g.vn.rating) meta.push(`<span class="chip"><span class="star">★</span> ${fx(g.vn.rating, 1)}</span>`);
  if (!g.vnId) meta.push('<span class="chip bad">未匹配</span>');
  else if (g.vnPending) meta.push('<span class="chip warn">抓取中…</span>');

  // 跟随当前评分项列表（以前硬编码 8 项，导致新增第 9 项、改顺序后卡片不跟着变）
  const bars = DIM_ORDER.map((k) => {
    const v = Number(g.scores[k]) || 0;
    const max = DIM_MAX[k] || 5;
    const col = k === 'sleep' ? '#f0a8b6' : '';
    return `<div class="dim-bar" title="${DIM_LABEL[k]} ${v}/${max}"><b>${DIM_LABEL[k]}</b>
      <div class="dim-track"><div class="dim-fill" style="width:${Math.min(100, (v / max) * 100)}%;${col ? 'background:' + col : ''}"></div></div></div>`;
  }).join('');

  return `<div class="game-card" data-row="${g.row}" title="点击查看 / 编辑">
    <div class="rank-no">#${g.seq}</div>
    <div class="game-cover">${cover}</div>
    <div class="game-body">
      <div class="game-name">${esc(g.name)}</div>
      <div class="game-meta">${meta.join('')}</div>
      ${seriesChipRow(g)}
      <div class="game-score-row">
        <div class="total-badge" style="color:${scoreColor(g.total)}">${fx(g.total)}<small>总评</small>${rank ? `<small class="rank-gray">#${rank}/${allCount}</small>` : ''}</div>
        <div class="dim-bars">${bars}</div>
      </div>
    </div>
  </div>`;
}

function pagerHtml(cur, pages, total, kind = 'lib') {
  const jump = `<span class="pager-jump">跳到 <input class="input" id="${kind}-jump" type="number" min="1" max="${pages}" value="${cur + 1}" style="width:58px;height:28px;padding:0 6px"> 页</span>`;
  if (pages <= 1) return `<div class="pager" data-kind="${kind}"><span class="info">共 ${total} 项</span>${jump}</div>`;
  let nums = [];
  for (let i = 0; i < pages; i++) {
    if (i === 0 || i === pages - 1 || Math.abs(i - cur) <= 1) nums.push(i);
    else if (nums[nums.length - 1] !== '…') nums.push('…');
  }
  return `<div class="pager" data-kind="${kind}">
    <button data-p="${cur - 1}" ${cur === 0 ? 'disabled' : ''}>‹</button>
    ${nums.map((n) => n === '…' ? `<span class="info">…</span>` : `<button data-p="${n}" class="${n === cur ? 'on' : ''}">${n + 1}</button>`).join('')}
    <button data-p="${cur + 1}" ${cur === pages - 1 ? 'disabled' : ''}>›</button>
    <span class="info">共 ${total} 项 / ${pages} 页</span>
    ${jump}
  </div>`;
}
function bindPager(pages, kind = 'lib', goTo) {
  $$(`.pager[data-kind="${kind}"] button[data-p]`).forEach((b) => b.addEventListener('click', () => {
    if (b.disabled) return;
    const p = Number(b.dataset.p);
    if (p >= 0 && p < pages) goTo(p);
  }));
  const jump = document.getElementById(`${kind}-jump`);
  if (jump) {
    const apply = () => {
      const p = Math.max(1, Math.min(pages, parseInt(jump.value, 10) || 1)) - 1;
      if (p !== (kind === 'fav' ? S.favPage : S.libPage)) goTo(p);
    };
    jump.addEventListener('keydown', (e) => { if (e.key === 'Enter') apply(); });
    jump.addEventListener('change', apply);
  }
}

/* ================= 作品详情抽屉 ================= */
function openGameDrawer(g) {
  const cover = g.cover ? `<img src="${g.cover}" style="width:76px;height:108px;object-fit:cover;border-radius:9px">` : `<div style="width:76px;height:108px;border-radius:9px;background:#eef0f7;display:grid;place-items:center;color:#b9bed0;font-size:22px">${esc(g.name[0])}</div>`;
  const vn = g.vn;
  const facts = vn ? `
    <div class="vn-facts">
      <div><span class="k">VNDB</span><span class="v mono">${esc(vn.id)}</span></div>
      <div><span class="k">发售</span><span class="v">${esc(vn.released || '—')}</span></div>
      <div><span class="k">厂商</span><span class="v">${esc((vn.developers || []).join(' / ') || '—')}</span></div>
      <div><span class="k">VNDB分</span><span class="v">${vn.rating ? '★ ' + fx(vn.rating, 1) + ` <span class="muted">(${vn.votecount || 0} 票)</span>` : '—'}</span></div>
      <div><span class="k">原名</span><span class="v">${esc(vn.alttitle || vn.title || '—')}</span></div>
      <div><span class="k">时长</span><span class="v">${lengthText(vn.length)}</span></div>
    </div>` : `<div class="empty" style="padding:16px"><p>尚未绑定 VNDB 条目 · 点下方「重新匹配」</p></div>`;

  const rows = DIM_ORDER.map((k) => {
    const v = Number(g.scores[k]) || 0;
    const max = DIM_MAX[k];
    return `<div class="score-line">
      <span class="lbl">${DIM_LABEL[k]}</span>
      <input type="range" min="0" max="${max}" step="1" value="${v}" data-dim="${k}">
      <span class="val" data-val="${k}">${v}<span class="muted" style="font-size:10px">/${max}</span></span>
    </div>`;
  }).join('');

  const html = `
    <div class="drawer-head">
      <div style="display:flex;flex-direction:column;gap:5px;align-items:center">
        ${cover}
        ${vn ? `<button class="btn sm" id="dr-cover-change" title="从本地上传图片替换封面">更换封面</button>
        <button class="btn sm ghost" id="dr-cover-reset" title="还原为 VNDB 的原封面">还原默认</button>
        <input type="file" id="dr-cover-file" accept="image/*" hidden>` : ''}
      </div>
      <div style="flex:1;min-width:0">
        <div class="drawer-title-row">
          <span class="drawer-title" id="dr-title">${esc(g.name)}</span>
          <button class="icon-btn tiny" id="dr-rename" title="重命名这部作品">${IC.edit}</button>
        </div>
        <div style="display:flex;gap:5px;margin-top:6px;flex-wrap:wrap">
          <span class="chip accent">序号 #${g.seq}</span>
          <span class="chip ${g.vnId ? 'good' : 'bad'}">${g.vnId ? '已绑定 ' + esc(g.vnId) : '未匹配 VNDB'}</span>
          ${g.vnSource ? `<span class="chip">${g.vnSource === 'seed' ? '预置映射' : '手动绑定'}</span>` : ''}
        </div>
        ${seriesChipRow(g)}
      </div>
      <button class="icon-btn" id="dr-close">${IC.close}</button>
    </div>
    <div class="drawer-body">
      ${(() => {
        const fav = favoriteOfGame(g);
        const va = fav && fav.va && fav.va.length ? fav.va.map((x) => vaName(x)).join(' / ') : '';
        const img = fav && fav.img ? `<img src="${fav.img}" alt="">` : '<div class="ph">?</div>';
        return `<div class="dr-fav">
          <div class="dr-fav-img">${img}</div>
          <div class="dr-fav-body">
            <div class="k">最喜爱女主</div>
            <div class="n">${fav ? esc(fav.charName) : '未设置'}</div>
            <div class="s">${esc(va || (fav ? '' : '点右侧按钮，从本作主线女角色里选一位'))}</div>
          </div>
          <button class="btn small" id="dr-fav-btn">${fav ? '修改' : '设为女主'}</button>
        </div>`;
      })()}
      <div class="section-title"><h2>VNDB 资料</h2><span class="hint">真实评分来自 VNDB 用户投票</span></div>
      ${facts}
      <div id="dr-radar" style="height:230px;margin:10px -6px 0"></div>
      <div class="section-title"><h2>我的评分</h2><span class="hint">拖动滑块，总评自动按表内公式(系数以公式为准)重算</span></div>
      <div class="score-editor">${rows}
        <div class="score-line" style="grid-template-columns:54px 1fr 46px">
          <span class="lbl">主观调整</span>
          <input class="input" id="dr-adj" type="number" step="0.01" value="${g.adjust || 0}" style="height:28px">
          <span></span>
        </div>
      </div>
      <div class="total-live"><span class="k">总评</span><span class="v" id="dr-total">${fx(g.total)}</span>
        ${Number(g.adjust) ? `<span class="adj-chip">主观调整 ${g.adjust > 0 ? '+' : ''}${fx(g.adjust)}</span>` : ''}
        <span class="muted" style="font-size:11px;margin-left:auto">表内缓存值 ${fx(g.total)}</span></div>
      <div class="note-wrap">
        <div class="note-head"><span>备注</span><span class="muted" id="dr-note-cnt">${(g.note || '').length}/200</span></div>
        <textarea class="input note-input" id="dr-note" rows="2" maxlength="200"
          placeholder="非必填：记下这部剧的感想，会显示在导出的作品卡片上">${esc(g.note || '')}</textarea>
      </div>
    </div>
    <div class="drawer-foot">
      <button class="btn danger" id="dr-del">删除作品</button>
      <button class="btn" id="dr-shot">导出卡片 PNG</button>
      <button class="btn" id="dr-rematch">重新匹配</button>
      <button class="btn" id="dr-vndb">在 VNDB 打开</button>
      <button class="btn primary" id="dr-save">保存评分</button>
    </div>`;
  openDrawer(html);
  $('#dr-close').addEventListener('click', closeDrawer);
  // 封面：本地上传替换 / 还原默认（v2.7.4）
  if (vn && $('#dr-cover-change')) {
    const fileEl = $('#dr-cover-file');
    $('#dr-cover-change').addEventListener('click', () => fileEl.click());
    fileEl.addEventListener('change', async () => {
      const f = fileEl.files && fileEl.files[0];
      if (!f) return;
      loading(true, '写入封面…');
      try {
        const dataUrl = await fileToDataUrl(f);
        const r = await guard(() => API.invoke('game:setCover', { vnId: vn.id, dataUrl }));
        if (r && r.model) { applyModel(r.model); closeDrawer(); toast('封面已更换', 'ok'); }
      } finally { loading(false); }
    });
    $('#dr-cover-reset').addEventListener('click', async () => {
      const ok = await askChoice('确认', '还原为 VNDB 的原封面？（本地上传的那张会被替换）', '继续', '取消');
      if (ok !== true) return;
      loading(true, '还原封面…', 'writing');
      try {
        const r = await guard(() => API.invoke('game:resetCover', { vnId: vn.id }));
        if (r && r.model) { applyModel(r.model); closeDrawer(); toast('已还原默认封面', 'ok'); }
      } finally { loading(false); }
    });
  }

  const scores = Object.assign({}, g.scores);
  let adjust = g.adjust || 0;
  const upd = () => {
    $('#dr-total').textContent = fx(calcTotal(scores, adjust));
    $('#dr-total').style.color = scoreColor(calcTotal(scores, adjust));
  };
  $$('#drawer input[type=range]').forEach((r) => r.addEventListener('input', () => {
    scores[r.dataset.dim] = Number(r.value);
    $(`[data-val="${r.dataset.dim}"]`).innerHTML = `${r.value}<span class="muted" style="font-size:10px">/${DIM_MAX[r.dataset.dim]}</span>`;
    upd();
  }));
  const adjEl = $('#dr-adj');
  adjEl.addEventListener('input', () => { adjust = Number(adjEl.value) || 0; upd(); });
  upd();

  const radar = echarts.init($('#dr-radar'));
  radar.setOption(radarOption(g));
  S.drawerCtx = { radar, dispose: () => { try { radar.dispose(); } catch (_) {} } };

  const noteEl = $('#dr-note');
  if (noteEl) noteEl.addEventListener('input', () => { $('#dr-note-cnt').textContent = noteEl.value.length + '/200'; });
  $('#dr-save').addEventListener('click', async () => {
    loading(true, '写回表格…');
    const note = noteEl ? noteEl.value : '';
    const r = await guard(() => API.invoke('game:save', { row: g.row, scores, adjust, note }));
    if (r && r.ok) {
      toast(`已保存（总评 ${fx(r.result.total)}，备份：${r.backup ? '已生成' : '无'}）`, 'ok');
      closeDrawer();
    }
  });
  if ($('#dr-rename')) $('#dr-rename').addEventListener('click', () => openRenameGameModal(g));
  if ($('#dr-del')) $('#dr-del').addEventListener('click', () => confirmDeleteGame(g));
  if ($('#dr-fav-btn')) $('#dr-fav-btn').addEventListener('click', () => openFavPickerForGame(g));
  if ($('#dr-shot')) $('#dr-shot').addEventListener('click', () => exportGameCard(g, rankMapOf(g.row)));
  $('#dr-rematch').addEventListener('click', () => openGameMatcher(g));
  $('#dr-vndb').addEventListener('click', () => {
    if (!g.vnId) return toast('还没有绑定 VNDB 条目', 'error');
    window.open('https://vndb.org/' + g.vnId, '_blank');
  });
}

/* 把作品卡片画成一张可分享的 PNG（封面用 fetch+bitmap 读，避免 canvas 被跨域污染） */
async function exportGameCard(g, rank) {
  loading(true, '生成卡片…');
  try {
    const W = 820, pad = 28;
    // 备注按宽度折行，画布高度自适应（字多就拉长）
    const noteText = String(g.note || '').trim();
    const noteFont = '15px "Microsoft YaHei","PingFang SC",sans-serif';
    const noteBoxW = W - pad * 2 - 24;
    const measure = document.createElement('canvas').getContext('2d');
    measure.font = noteFont;
    const noteLines = [];
    if (noteText) {
      let line = '';
      for (const ch of noteText) {
        if (measure.measureText(line + ch).width > noteBoxW) { noteLines.push(line); line = ch; }
        else line += ch;
      }
      if (line) noteLines.push(line);
    }
    // 版面高度必须跟着评分项数量走：以前写死 566 / 女主条 458，
    // 评分项超过 8 个时评分条会溢出、被"最喜爱女主"条盖住。
    const barsTop = 272, barsStep = 23;
    const favY = Math.max(458, barsTop + DIM_ORDER.length * barsStep + 16);
    const baseH = favY + 78 + 28;
    const noteH = noteLines.length ? noteLines.length * 24 + 64 : 2;
    const H = baseH + noteH;
    const cv = document.createElement('canvas');
    cv.width = W; cv.height = H;
    const ctx = cv.getContext('2d');
    const grd = ctx.createLinearGradient(0, 0, W, H);
    grd.addColorStop(0, '#ffffff'); grd.addColorStop(1, '#f4f2ff');
    ctx.fillStyle = grd; ctx.fillRect(0, 0, W, H);
    const cw = 210, chh = 300, cx = pad, cy = 74;
    ctx.fillStyle = '#eef0f7'; ctx.fillRect(cx, cy, cw, chh);
    if (!g.cover) {
      ctx.fillStyle = '#c9cddb';
      ctx.font = '700 96px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText(String(g.name || '?')[0], cx + cw / 2, cy + chh / 2);
      ctx.textAlign = 'left';
    }
    if (g.cover) {
      try {
        const resp = await fetch(g.cover);
        const bmp = await createImageBitmap(await resp.blob());
        const sc = Math.max(cw / bmp.width, chh / bmp.height);
        const dw = bmp.width * sc, dh = bmp.height * sc;
        ctx.save();
        ctx.beginPath(); ctx.rect(cx, cy, cw, chh); ctx.clip();
        ctx.drawImage(bmp, cx + (cw - dw) / 2, cy + (chh - dh) / 2, dw, dh);
        ctx.restore();
      } catch (_) {}
    }
    const tx = cx + cw + 26;
    ctx.fillStyle = '#1f2333';
    // 标题按可用宽度自动缩字号，避免截断
    let titlePx = 30;
    const titleMaxW = W - tx - pad;
    while (titlePx > 18) {
      ctx.font = '700 ' + titlePx + 'px "Microsoft YaHei","PingFang SC",sans-serif';
      if (ctx.measureText(String(g.name)).width <= titleMaxW) break;
      titlePx -= 1;
    }
    ctx.fillText(String(g.name), tx, 60);
    ctx.font = '17px "Microsoft YaHei","PingFang SC",sans-serif';
    ctx.fillStyle = '#7b8199';
    const dev = ((g.vn && g.vn.developers) || []).slice(0, 2).join(' / ');
    const year = g.vn && g.vn.released ? String(g.vn.released).slice(0, 4) : '';
    ctx.fillText([dev, year].filter(Boolean).join('   '), tx, 94);
    ctx.fillStyle = scoreColor(g.total);
    ctx.font = '700 62px "Microsoft YaHei","PingFang SC",sans-serif';
    ctx.fillText(fx(g.total), tx, 170);
    ctx.font = '18px "Microsoft YaHei","PingFang SC",sans-serif';
    ctx.fillStyle = '#7b8199';
    ctx.fillText('总评', tx + 4, 200);
    if (rank) {
      ctx.font = '600 17px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillStyle = '#a8adc0';
      ctx.fillText('全库排名 #' + rank + ' / ' + S.model.games.length, tx + 150, 182);
    }
    {
      const adj = Number(g.adjust) || 0;
      ctx.font = '600 15px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillStyle = adj > 0 ? '#3f8f5f' : adj < 0 ? '#c0343f' : '#a8adc0';
      ctx.fillText('主观调整 ' + (adj > 0 ? '+' : '') + fx(adj || 0), tx + 150, 208);
    }
    if (g.vn && g.vn.rating) {
      ctx.fillStyle = '#b98a2e';
      ctx.font = '600 17px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillText('VNDB ★ ' + fx(g.vn.rating, 1), tx, 240);
    }
    let by = barsTop;
    // 标签列宽度按最长标签自适应（自定义评分项名字可能很长，原来写死 46px 会被截断）
    ctx.font = '15px "Microsoft YaHei","PingFang SC",sans-serif';
    const labelW = Math.min(
      120,
      Math.max(46, Math.ceil(Math.max(...DIM_ORDER.map((k) => ctx.measureText(DIM_LABEL[k] || '').width))) + 8)
    );
    for (const k of DIM_ORDER) {
      const v = Number(g.scores[k]) || 0, max = DIM_MAX[k];
      ctx.fillStyle = '#5b6076';
      ctx.font = '15px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillText(DIM_LABEL[k], tx, by + 4);
      const bx = tx + labelW, bw = W - bx - pad - 46;
      ctx.fillStyle = '#e9ebf3'; ctx.fillRect(bx, by - 5, bw, 10);
      ctx.fillStyle = k === 'sleep' ? '#f0a8b6' : '#7c5cff';
      ctx.fillRect(bx, by - 5, Math.max(2, (bw * Math.min(v, max)) / max), 10);
      ctx.fillStyle = '#8b90a6';
      ctx.font = '13px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillText(v + '/' + max, bx + bw + 8, by + 4);
      by += barsStep;
    }
    // 本作最喜爱女主
    const fav = favoriteOfGame(g);
    if (fav) {
      const fy = favY, fh = 78;
      ctx.fillStyle = '#f6f4ff';
      ctx.fillRect(pad, fy, W - pad * 2, fh);
      ctx.strokeStyle = '#8fd6a8';
      ctx.lineWidth = 2;
      ctx.strokeRect(pad + 1, fy + 1, W - pad * 2 - 2, fh - 2);
      // 立绘
      const px = pad + 10, py = fy + 8, pw = 42, ph = 58;
      ctx.fillStyle = '#e7e9f2';
      ctx.fillRect(px, py, pw, ph);
      if (fav.img) {
        try {
          const resp2 = await fetch(fav.img);
          const bmp2 = await createImageBitmap(await resp2.blob());
          const s2 = Math.max(pw / bmp2.width, ph / bmp2.height);
          const dw2 = bmp2.width * s2, dh2 = bmp2.height * s2;
          ctx.save();
          ctx.beginPath(); ctx.rect(px, py, pw, ph); ctx.clip();
          ctx.drawImage(bmp2, px + (pw - dw2) / 2, py + (ph - dh2) / 2, dw2, dh2);
          ctx.restore();
        } catch (_) {}
      }
      ctx.fillStyle = '#7d8398';
      ctx.font = '13px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillText('本作最喜爱女主', px + pw + 12, fy + 22);
      ctx.fillStyle = '#232838';
      ctx.font = '700 21px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillText(String(fav.charName || '').slice(0, 18), px + pw + 12, fy + 47);
      const vaTxt = (fav.va || []).map((x) => vaName(x)).join(' / ');
      if (vaTxt) {
        ctx.fillStyle = '#8b90a6';
        ctx.font = '13px "Microsoft YaHei","PingFang SC",sans-serif';
        ctx.textAlign = 'right';
        ctx.fillText('CV  ' + vaTxt.slice(0, 22), W - pad - 12, fy + 47);
        ctx.textAlign = 'left';
      }
    }
    // 备注（自动换行，画布已按行数拉长）
    let noteBottom = baseH - 30;
    if (noteLines.length) {
      const ny = baseH;
      ctx.fillStyle = '#7d8398';
      ctx.font = '13px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillText('备注', pad, ny);
      ctx.font = noteFont;
      ctx.fillStyle = '#3a3f52';
      noteLines.forEach((ln, i) => ctx.fillText(ln, pad + 44, ny + i * 24));
      noteBottom = ny + (noteLines.length - 1) * 24;
    }
    ctx.fillStyle = '#b3b8c9';
    ctx.font = '15px "Microsoft YaHei","PingFang SC",sans-serif';
    // 统一贴着画布底部画：之前用 max(备注底部, H-14)，没有备注时会算到画布外被裁掉
    ctx.fillText('SanaSta  Galgame 游玩数据统计', pad, H - 14);
    const fname = String(g.name || 'card').replace(/[\\\/:*?"<>|]/g, '_') + '.png';
    const r = await guard(() => API.invoke('export:savePng', { files: [{ name: fname, dataUrl: cv.toDataURL('image/png') }], subdir: 'SanaSta作品卡片' }));
    if (r && r.ok) toast('已保存：' + r.saved[0], 'ok');
  } catch (e) {
    toast('生成失败：' + e.message, 'error');
  } finally {
    loading(false);
  }
}

/* 删除作品的二级确认（会连带清理表 2 与表 3 的数据） */
function confirmDeleteGame(g) {
  const fav = favoriteOfGame(g);
  openModal(`<div class="modal-head"><h3 style="color:#c0343f">删除这部作品？</h3><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div class="del-target"><b>${esc(g.name)}</b>（序号 #${g.seq}）</div>
      <p class="muted" style="font-size:12.5px;line-height:1.7;margin:10px 0 0">
        这个操作会同时清除以下数据，且**不可撤销**（表格写回前会自动备份一份）：</p>
      <ul class="del-list">
        <li>评分表里这一整行（后面作品的序号自动重排）</li>
        <li>「最喜爱女主」表里属于本作的卡片${fav ? `（<b>${esc(fav.charName)}</b>）` : ''}</li>
        <li>「女主统计」图墙里属于本作主线女角色的立绘</li>
        <li>本作与 VNDB 条目的绑定关系</li>
      </ul>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:16px">
        <button class="btn" data-close>取消</button>
        <button class="btn danger" id="del-yes">确认删除</button>
      </div>
    </div>`, {});
  $$('[data-close]').forEach((b) => b.addEventListener('click', closeModal));
  $('#del-yes').addEventListener('click', async () => {
    const btn = $('#del-yes');
    btn.disabled = true; btn.textContent = '删除中…';
    const r = await guard(() => API.invoke('game:delete', { row: g.row }));
    if (r && r.ok) {
      closeModal(); closeDrawer();
      const res = r.result || {};
      toast(`已删除（女主卡片 ${res.favCleared || 0} 张、图墙 ${res.wallCleared || 0} 张一并清理）`, 'ok');
    } else {
      btn.disabled = false; btn.textContent = '确认删除';
    }
  });
}

/* ================= 导出总表（整库一张大图） ================= */
/** 总表布局：1=单列（默认）/ 2=双列，设置 → 导出 */
function sumSheetColumns() {
  const c = (S.bootstrap && S.bootstrap.config) || {};
  return c.sumSheetColumns === '2' ? '2' : '1';
}

function openExportAllModal() {
  openModal(`<div class="modal-head"><h3>导出总表</h3><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <p class="muted" style="font-size:12.5px;margin:0 0 10px">把整个作品库排成一张大图，顶部显示你的头像与用户名。
        每部作品只保留封面、名称、总评与八项分数（数字），不含备注 / 厂商 / 发售日。
        当前总表形式：<b>${sumSheetColumns() === '2' ? '双列' : '单列'}</b>（可在 设置 → 导出 里切换）。</p>
      <div class="field"><label>排序方式</label>
        <div class="seg" id="ex-sort" style="margin-top:6px">
          <button data-sort="score" class="on">按总评</button>
          <button data-sort="date">按发售日</button>
          <button data-sort="seq">按游玩顺序</button>
        </div>
      </div>
      <div class="field" style="margin-top:12px"><label>顺序</label>
        <div class="seg" id="ex-dir" style="margin-top:6px">
          <button data-dir="desc" class="on">降序</button>
          <button data-dir="asc">升序</button>
        </div>
      </div>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:18px">
        <button class="btn" data-close>取消</button>
        <button class="btn primary" id="ex-go">生成大图</button>
      </div>
    </div>`, {});
  $$('[data-close]').forEach((b) => b.addEventListener('click', closeModal));
  $$('#ex-sort button').forEach((b) => b.addEventListener('click', () => {
    $$('#ex-sort button').forEach((x) => x.classList.toggle('on', x === b));
  }));
  $$('#ex-dir button').forEach((b) => b.addEventListener('click', () => {
    $$('#ex-dir button').forEach((x) => x.classList.toggle('on', x === b));
  }));
  $('#ex-go').addEventListener('click', () => {
    const on = $('#ex-sort button.on');
    const sort = on ? on.dataset.sort : 'score';
    const dirOn = $('#ex-dir button.on');
    const dir = dirOn && dirOn.dataset.dir === 'asc' ? 'asc' : 'desc';
    closeModal();
    exportAllGames(sort, dir);
  });
}

function wrapText(ctx, text, maxWidth) {
  const out = [];
  let line = '';
  for (const ch of String(text)) {
    if (ctx.measureText(line + ch).width > maxWidth && line) { out.push(line); line = ch; }
    else line += ch;
  }
  if (line) out.push(line);
  return out;
}

async function exportAllGames(sortKey, dir = 'desc') {
  loading(true, '生成总表…');
  try {
    const games = (S.model.games || []).slice();
    const k = dir === 'asc' ? 1 : -1;
    if (sortKey === 'score') games.sort((a, b) => k * ((a.total ?? -1) - (b.total ?? -1)));
    else if (sortKey === 'date') games.sort((a, b) => k * String((a.vn && a.vn.released) || '').localeCompare(String((b.vn && b.vn.released) || '')));
    else games.sort((a, b) => k * (a.seq - b.seq));
    const n = games.length;
    if (!n) return toast('还没有作品', 'error');

    const cols = sumSheetColumns() === '2' ? 2 : 1;
    const W = cols === 2 ? 1720 : 1280, pad = 40, rowH = 100, headH = 168, footH = 56;
    const cellW = (W - pad * 2) / cols;
    const rows = Math.ceil(n / cols);
    const H = headH + rows * rowH + footH;
    const cv = document.createElement('canvas');
    cv.width = W; cv.height = H;
    const ctx = cv.getContext('2d');
    ctx.fillStyle = '#ffffff'; ctx.fillRect(0, 0, W, H);
    const grd = ctx.createLinearGradient(0, 0, 0, headH);
    grd.addColorStop(0, '#f6f4ff'); grd.addColorStop(1, '#ffffff');
    ctx.fillStyle = grd; ctx.fillRect(0, 0, W, headH);
    ctx.strokeStyle = '#e6e8f0'; ctx.lineWidth = 2;
    ctx.beginPath(); ctx.moveTo(pad, headH - 8); ctx.lineTo(W - pad, headH - 8); ctx.stroke();

    // 头像（没有就用首字母圆角块）
    const prof = (S.model && S.model.profile) || {};
    const av = 76, ax = pad, ay = (headH - 8 - av) / 2;
    let drew = false;
    {
      // 没设头像就用软件图标（和侧边栏一致）
      const src = prof.avatar || 'assets/icon.png';
      try {
        const resp = await fetch(src);
        const bmp = await createImageBitmap(await resp.blob());
        ctx.save();
        ctx.beginPath();
        const r = 18;
        ctx.moveTo(ax + r, ay);
        ctx.arcTo(ax + av, ay, ax + av, ay + av, r);
        ctx.arcTo(ax + av, ay + av, ax, ay + av, r);
        ctx.arcTo(ax, ay + av, ax, ay, r);
        ctx.arcTo(ax, ay, ax + av, ay, r);
        ctx.closePath(); ctx.clip();
        ctx.drawImage(bmp, ax, ay, av, av);
        ctx.restore();
        drew = true;
      } catch (_) {}
    }
    if (!drew) {
      ctx.fillStyle = '#7c5cff';
      ctx.beginPath();
      const r = 18;
      ctx.moveTo(ax + r, ay);
      ctx.arcTo(ax + av, ay, ax + av, ay + av, r);
      ctx.arcTo(ax + av, ay + av, ax, ay + av, r);
      ctx.arcTo(ax, ay + av, ax, ay, r);
      ctx.arcTo(ax, ay, ax + av, ay, r);
      ctx.closePath(); ctx.fill();
      ctx.fillStyle = '#fff';
      ctx.font = '700 34px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
      ctx.fillText(String(prof.name || 'Sana').slice(0, 1), ax + av / 2, ay + av / 2 + 2);
      ctx.textAlign = 'left'; ctx.textBaseline = 'alphabetic';
    }
    ctx.fillStyle = '#1f2333';
    ctx.font = '700 30px "Microsoft YaHei","PingFang SC",sans-serif';
    ctx.fillText(String(prof.name || 'Sana'), ax + av + 20, ay + 34);
    const avg = games.reduce((a, g) => a + (Number(g.total) || 0), 0) / n;
    ctx.fillStyle = '#8b90a6';
    ctx.font = '16px "Microsoft YaHei","PingFang SC",sans-serif';
    ctx.fillText(`Galgame 游玩数据统计 · 共 ${n} 部 · 平均总评 ${avg.toFixed(2)}`, ax + av + 20, ay + 62);

    // 每部作品一格（单列=一行一格，双列=一行两格）
    const coverW = 58, coverH = 82;
    for (let i = 0; i < n; i++) {
      const g = games[i];
      const col = i % cols, rowi = Math.floor(i / cols);
      const x0 = pad + col * cellW;
      const y = headH + rowi * rowH;
      if (col === 0 && rowi % 2 === 1) { ctx.fillStyle = '#fafbff'; ctx.fillRect(0, y, W, rowH); }
      // 序号
      ctx.fillStyle = '#b3b8c9';
      ctx.font = '600 16px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillText(String(i + 1).padStart(2, '0'), x0, y + rowH / 2 + 6);
      // 封面
      const cx = x0 + 34, cy = y + (rowH - coverH) / 2;
      ctx.fillStyle = '#eef0f7'; ctx.fillRect(cx, cy, coverW, coverH);
      if (g.cover) {
        try {
          const resp = await fetch(g.cover);
          const bmp = await createImageBitmap(await resp.blob());
          const sc = Math.max(coverW / bmp.width, coverH / bmp.height);
          const dw = bmp.width * sc, dh = bmp.height * sc;
          ctx.save();
          ctx.beginPath(); ctx.rect(cx, cy, coverW, coverH); ctx.clip();
          ctx.drawImage(bmp, cx + (coverW - dw) / 2, cy + (coverH - dh) / 2, dw, dh);
          ctx.restore();
        } catch (_) {}
      }
      // 名称
      const nx = cx + coverW + (cols === 2 ? 14 : 18);
      ctx.fillStyle = '#232838';
      ctx.font = '700 19px "Microsoft YaHei","PingFang SC",sans-serif';
      const lines = wrapText(ctx, g.name, cols === 2 ? 170 : 360).slice(0, 2);
      lines.forEach((ln, li) => ctx.fillText(ln, nx, y + rowH / 2 - (lines.length - 1) * 12 + li * 24 + 6));
      // 总评
      const scoreX = nx + (cols === 2 ? 215 : 390);
      ctx.fillStyle = scoreColor(g.total);
      ctx.font = '700 40px "Microsoft YaHei","PingFang SC",sans-serif';
      ctx.fillText(fx(g.total), scoreX, y + rowH / 2 + 14);
      // 八项数字（两行四列）
      const dims = DIM_ORDER;
      const dx = scoreX + (cols === 2 ? 115 : 120), colW = cols === 2 ? 100 : 118;
      dims.forEach((k, di) => {
        const c2 = di % 4, r2 = Math.floor(di / 4);
        const px = dx + c2 * colW, py = y + rowH / 2 - 12 + r2 * 30;
        ctx.fillStyle = '#9aa0b4';
        ctx.font = '13px "Microsoft YaHei","PingFang SC",sans-serif';
        ctx.fillText(DIM_LABEL[k], px, py);
        ctx.fillStyle = k === 'sleep' ? '#c0343f' : '#3a3f52';
        ctx.font = '700 18px "Microsoft YaHei","PingFang SC",sans-serif';
        const v = Number(g.scores[k]) || 0;
        ctx.fillText(String(v), px + 54, py + 1);
      });
    }
    ctx.fillStyle = '#b3b8c9';
    ctx.font = '15px "Microsoft YaHei","PingFang SC",sans-serif';
    ctx.fillText('SanaSta · Galgame 游玩数据统计', pad, H - 22);
    const stamp = new Date().toISOString().slice(0, 10);
    ctx.textAlign = 'right';
    ctx.fillText(stamp, W - pad, H - 22);
    ctx.textAlign = 'left';

    const sortLabel = sortKey === 'score' ? '总评' : sortKey === 'date' ? '发售日' : '游玩顺序';
    const name = `SanaSta总表-${sortLabel}-${exportStamp()}.png`;
    const r = await guard(() => API.invoke('export:savePng', { files: [{ name, dataUrl: cv.toDataURL('image/png') }], subdir: 'SanaSta总表' }));
    if (r && r.ok) toast('已保存：' + r.saved[0], 'ok');
  } catch (e) {
    toast('生成失败：' + e.message, 'error');
  } finally {
    loading(false);
  }
}

/* ================= 批量导入 ================= */
function openBatchImportModal() {
  openModal(`<div class="modal-head"><h3>批量导入作品</h3><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <p class="muted" style="font-size:12.5px;margin:0 0 8px">
        一行一部作品。格式：<b class="mono">作品名</b> 或 <b class="mono">作品名 | v19073</b>（后半可省略，会自动按名字搜 VNDB）。</p>
      <textarea class="input" id="bi-text" rows="7" style="width:100%;font-size:12.5px;line-height:1.7"
        placeholder="千恋*万花 | v19073
魔女的夜宴 | v16044
从朋友到恋人～Friend to Lover～"></textarea>
      <div class="bi-opts">
        <label class="chk"><input type="checkbox" id="bi-wall" checked> 自动抓图墙立绘（按发色填进第三张表）</label>
        <label class="chk"><input type="checkbox" id="bi-fav" checked> 自动把首位主线女角色设为最喜爱女主</label>
        <div class="bi-score">默认评分：<input class="input" id="bi-score" type="number" min="0" max="10" step="0.5" value="5" style="width:70px">（八项统一填这个值，之后可逐个改）</div>
      </div>
      <div id="bi-progress" class="bi-progress" hidden></div>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:16px">
        <button class="btn" data-close>取消</button>
        <button class="btn primary" id="bi-go">开始导入</button>
      </div>
    </div>`, { wide: true });
  $$('[data-close]').forEach((b) => b.addEventListener('click', closeModal));
  $('#bi-go').addEventListener('click', async () => {
    const raw = $('#bi-text').value.split('\n').map((x) => x.trim()).filter(Boolean);
    if (!raw.length) return toast('先填几行作品名', 'error');
    const defScore = Number($('#bi-score').value) || 0;
    const addWall = $('#bi-wall').checked;
    const autoFav = $('#bi-fav').checked;
    const items = raw.map((line) => {
      const parts = line.split('|').map((x) => x.trim());
      const name = parts[0];
      let vnId = parts[1] || null;
      if (vnId && !/^v\d+$/i.test(vnId)) vnId = /^\d+$/.test(vnId) ? 'v' + vnId : null;
      const scores = {};
      DIM_ORDER.forEach((k) => { scores[k] = defScore; });
      return { name, vnId, scores, adjust: 0, addWall, autoFav };
    });
    const bar = $('#bi-progress');
    bar.hidden = false;
    bar.textContent = `准备导入 ${items.length} 部…`;
    window.__batchProgress = (d) => {
      if (!d) return;
      if (d.stage === 'fetch') bar.textContent = `抓取 VNDB 资料 ${d.i}/${d.n}：${d.name}`;
      else if (d.stage === 'write') bar.textContent = `写入表格（共 ${d.n} 部）…`;
    };
    $('#bi-go').disabled = true;
    loading(true, '批量导入…', 'writing');
    const r = await guard(() => API.invoke('game:create.batch', { items }));
    loading(false);
    window.__batchProgress = null;
    $('#bi-go').disabled = false;
    if (r && r.ok) {
      closeModal();
      toast(`已导入 ${r.count} 部${r.result && r.result.wallAdded ? `，图墙新增 ${r.result.wallAdded} 张` : ''}`, 'ok');
    } else {
      bar.textContent = '';
    }
  });
}

/* 重命名作品（写回表 1 B 列，同名的女主卡片标题也同步） */
function openRenameGameModal(g) {
  openModal(`<div class="modal-head"><h3>重命名作品</h3><span class="chip">序号 #${g.seq}</span><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div class="field"><label>表格内名称（第 1 张表「名称」列）</label>
        <input class="input" id="rn-name" value="${esc(g.name)}" maxlength="120" style="width:100%">
      </div>
      <p class="muted" style="font-size:11.5px;margin-top:8px">改的是表格里的名字；「最喜爱女主」表里同名卡片的标题会一起改，VNDB 绑定不变。</p>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:16px">
        <button class="btn" data-close>取消</button>
        <button class="btn primary" id="rn-go">保存</button>
      </div>
    </div>`, {});
  $$('[data-close]').forEach((b) => b.addEventListener('click', closeModal));
  const el = $('#rn-name');
  el.focus();
  el.select();
  const go = async () => {
    const v = el.value.trim();
    if (!v) return toast('名字不能为空', 'error');
    if (v === g.name) return closeModal();
    loading(true, '写回表格…');
    const r = await guard(() => API.invoke('game:rename', { row: g.row, name: v }));
    loading(false);
    if (r && r.ok) {
      closeModal();
      closeDrawer();
      toast('已重命名为 ' + r.name, 'ok');
    }
  };
  $('#rn-go').addEventListener('click', go);
  el.addEventListener('keydown', (e) => { if (e.key === 'Enter') go(); });
}

function lengthText(l) {
  return ['—', '极短', '偏短', '中等', '偏长', '超长'][l || 0] || '—';
}

/* 修改女主角名称（只改表 2 里显示的名字，VNDB 绑定不变；系列里同名女主一起改） */
function openFavRenameModal(f) {
  openModal(`<div class="modal-head"><h3>修改女主角名称</h3><span class="chip">${esc(f.title)}</span><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div class="field"><label>表格内的女主角名字（表 2 第二行）</label>
        <input class="input" id="fr-name" maxlength="60" value="${esc(f.charName)}" style="width:100%" placeholder="例如 琴寄文乃"></div>
      <p class="muted" style="font-size:11.5px;margin-top:8px">
        只改显示名：VNDB 角色绑定（声优 / 立绘 / 发色 / 系列）不变，系列里同一个名字也会一起改。</p>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:16px">
        <button class="btn" data-close>取消</button>
        <button class="btn primary" id="fr-go">保存</button>
      </div>
    </div>`, {});
  $$('[data-close]').forEach((b) => b.addEventListener('click', closeModal));
  const el = $('#fr-name');
  el.focus();
  el.select();
  const go = async () => {
    const v = el.value.trim();
    if (!v) return toast('名字不能为空', 'error');
    if (v === f.charName) return closeModal();
    loading(true, '写回表格…');
    const r = await guard(() => API.invoke('favorite:rename', { index: f.index, name: v }));
    loading(false);
    if (r && r.ok) {
      closeModal();
      toast('已改名为 ' + v + '（VNDB 绑定保持不变）', 'ok');
    }
  };
  $('#fr-go').addEventListener('click', go);
  el.addEventListener('keydown', (e) => { if (e.key === 'Enter') go(); });
}

/* ================= 最喜爱女主 ================= */
function renderFavorites(root) {
  const m = S.model;
  const favs = m.favorites;
  $('#topbar-actions').innerHTML = `
    <span class="chip">${favs.length} 位 · 还可添加 ${Math.max(0, m.favSlots)} 张</span>
    <button class="btn primary" id="btn-new-fav">＋ 新增女主</button>`;

  const per = 20;
  const pages = Math.max(1, Math.ceil(favs.length / per));
  if ((S.favPage || 0) >= pages) S.favPage = pages - 1;
  if (S.favPage < 0) S.favPage = 0;
  const slice = favs.slice(S.favPage * per, S.favPage * per + per);
  if (!favs.length) {
    root.innerHTML = `<div class="empty"><h3>还没有女主数据</h3><p>在表格「最喜爱女主」里填写后会自动显示</p></div>`;
  } else {
    root.innerHTML = `<div class="fav-grid">${slice.map(favCard).join('')}</div>${pagerHtml(S.favPage, pages, favs.length, 'fav')}`;
  }
  $('#btn-new-fav').addEventListener('click', () => openFavoriteMatcher(null));
  $$('[data-fav-rename]').forEach((b) => b.addEventListener('click', (e) => {
    e.stopPropagation();
    const f = favs.find((x) => x.index === Number(b.dataset.favRename));
    if (f) openFavRenameModal(f);
  }));
  $$('.fav-card').forEach((c) => c.addEventListener('click', () => {
    const f = favs.find((x) => x.index === Number(c.dataset.idx));
    if (f) openFavoriteMatcher(f);
  }));
  bindPager(pages, 'fav', (p) => { S.favPage = p; render(); $('#page').scrollTop = 0; });
}

function favCard(f) {
  const img = f.img
    ? `<img src="${f.img}" alt="" onerror="this.style.display='none'">`
    : `<div class="fav-ph">${esc((f.charName || '?')[0] || '?')}</div>`;
  const va = (f.va && f.va.length) ? f.va.map((x) => esc(vaName(x))).join(' / ') : '未标注声优';
  const hairColor = (f && (f.hairColor || (f.chObj && f.chObj.hairColor))) || null;
  return `<div class="fav-card" data-idx="${f.index}" title="点击更换 / 重新绑定">
    <div class="fav-img">${img}<div class="fav-vn">${esc(f.title)}</div></div>
    <div class="fav-info">
      <div class="fav-name">${hairColor ? `<span class="hair-dot" style="background:${HAIR_CSS[hairColor] || '#ccc'}"></span>` : ''}<span class="fav-name-text">${esc(f.charName)}</span>
        <button class="icon-btn tiny fav-rename" data-fav-rename="${f.index}" title="修改女主角名称">${IC.edit}</button></div>
      <div class="fav-va">${IC.mic}${va}</div>
      <div class="fav-flags">
        ${f.charId ? `<span class="chip good mono">${esc(f.charId)}</span>` : `<span class="chip bad">未绑定角色</span>`}
        ${f.vnTitle ? `<span class="chip">${esc(f.vnTitle)}</span>` : ''}
      </div>
    </div>
  </div>`;
}


