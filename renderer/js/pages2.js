'use strict';
/* ================= 统计总览 ================= */
function renderStats(root) {
  const m = S.model, st = m.stats, s = st.summary;
  $('#topbar-actions').innerHTML = `<button class="btn" id="btn-chart-expand-all">${EXPANDABLE_CHARTS.every((id) => S.chartsExpanded && S.chartsExpanded[id]) ? '全部收起' : '全部展开'}</button><button class="btn primary" id="btn-export-all">${IC.download} 一键导出全部图表</button>`;
  root.innerHTML = `
    <div class="stat-cards">
      ${statCard('收录作品', s.games, '部', s.gamesWithVN + ' 部已绑定 VNDB')}
      ${statCard('平均总评', s.avg, '', s.scored + ' 部有评分')}
      ${statCard('最高分', s.maxGame ? fx(s.maxGame.total) : '–', '', s.maxGame ? s.maxGame.name : '')}
      ${statCard('最低分', s.minGame ? fx(s.minGame.total) : '–', '', s.minGame ? s.minGame.name : '')}
      ${statCard('厂商数', s.devCount, '家', '按作品来源去重')}
      ${statCard('主线女角色', s.mainCharCount, '位', '声优 ' + s.vaCount + ' 人' + (s.mainCharDuplicates ? ' · 已去重 ' + s.mainCharDuplicates + ' 位' : ''))}
      ${statCard('最爱女主', s.favBound + s.favUnbound, '位', (s.favUnbound ? s.favUnbound + ' 位未绑定' : '全部已绑定') + (s.favDuplicates ? ' · 已去重 ' + s.favDuplicates + ' 张' : ''))}
      ${statCard('发色可归类', st.hairDist.reduce((a, b) => a + b.count, 0), '位', '来自表格第三张表')}
    </div>
    <div class="chart-grid">
      <div class="chart-box wide">
        ${chartHead('厂商分布', '每部作品的开发商（同作多厂商各计一次）', 'chart-dev', '厂商分布.png')}
        <div class="chart" id="chart-dev"></div>
        <div class="chart-note" id="note-dev"></div>
      </div>
      <div class="chart-box">
        ${chartHead('主线女角色 · 声优分布', 'VNDB 标记为 main/primary 的女性角色', 'chart-va-all', '主线女角色声优分布.png')}
        <div class="chart" id="chart-va-all"></div>
        <div class="chart-note" id="note-va-all"></div>
      </div>
      <div class="chart-box">
        ${chartHead('我最爱女主 · 声优分布', '来自表格第二张表', 'chart-va-fav', '最爱女主声优分布.png')}
        <div class="chart" id="chart-va-fav"></div>
        <div class="chart-note" id="note-va-fav"></div>
      </div>
      <div class="chart-box wide">
        ${chartHead('评分区间分布', '0.5 分一档；深色为人数最多的一档', 'chart-score', '评分区间分布.png')}
        <div class="chart" id="chart-score"></div>
      </div>
      <div class="chart-box wide">
        ${chartHead('发售年份 · 作品数', '按 VNDB 发售日统计；未绑定或没有发售日的作品不计入，悬停可看该年平均总评', 'chart-year', '发售年份分布.png')}
        <div class="chart" id="chart-year"></div>
        <div class="chart-note" id="note-year"></div>
      </div>
      <div class="chart-box">
        ${chartHead('女主发色分布', '外圈=全部女主 · 内圈=我最喜爱的女主 · 按表格第三张表分区统计，点图可改判', 'chart-hair', '女主发色分布.png')}
        <div class="chart" id="chart-hair"></div>
      </div>
      <div class="chart-box">
        ${chartHead('厂商平均分', '仅统计 ≥2 部作品的厂商', 'chart-dev-avg', '厂商平均分.png')}
        <div class="chart" id="chart-dev-avg"></div>
      </div>
    </div>`;
  renderStatsCharts(m);
  updateChartExpandUi();
  $('#btn-export-all').addEventListener('click', downloadAllCharts);
  $$('.chart-box .icon-btn[data-chart]').forEach((b) => b.addEventListener('click', () => downloadChart(b.dataset.chart, b.dataset.name)));
  $$('.chart-expand').forEach((b) => b.addEventListener('click', () => toggleChartExpand(b.dataset.expand)));
  if ($('#btn-chart-expand-all')) $('#btn-chart-expand-all').addEventListener('click', toggleAllChartExpand);
  if (S._resizeBound !== true) {
    window.addEventListener('resize', debounce(resizeCharts, 120));
    S._resizeBound = true;
  }
}
function statCard(k, v, unit, d) {
  return `<div class="stat-card"><div class="k">${k}</div><div class="v">${v}<small>${unit || ''}</small></div><div class="d">${esc(d || '')}</div></div>`;
}
/** 可以展开完整数据的图表（原本会折叠的 4 张，v2.7.5） */
const EXPANDABLE_CHARTS = ['chart-dev', 'chart-va-all', 'chart-va-fav', 'chart-dev-avg'];
function updateChartExpandUi() {
  const ex = S.chartsExpanded || {};
  $$('.chart-expand').forEach((b) => { b.textContent = ex[b.dataset.expand] ? '收起' : '展开完整'; });
  const all = EXPANDABLE_CHARTS.every((id) => ex[id]);
  const ab = document.getElementById('btn-chart-expand-all');
  if (ab) ab.textContent = all ? '全部收起' : '全部展开';
}
function toggleChartExpand(id) {
  S.chartsExpanded = S.chartsExpanded || {};
  S.chartsExpanded[id] = !S.chartsExpanded[id];
  renderStatsCharts(S.model);
  updateChartExpandUi();
}
function toggleAllChartExpand() {
  S.chartsExpanded = S.chartsExpanded || {};
  const all = EXPANDABLE_CHARTS.every((id) => S.chartsExpanded[id]);
  EXPANDABLE_CHARTS.forEach((id) => { S.chartsExpanded[id] = !all; });
  renderStatsCharts(S.model);
  updateChartExpandUi();
}
function chartHead(title, hint, id, name) {
  const expandable = EXPANDABLE_CHARTS.includes(id);
  const ex = !!(S.chartsExpanded && S.chartsExpanded[id]);
  const btn = expandable ? `<button class="btn sm chart-expand" data-expand="${id}">${ex ? '收起' : '展开完整'}</button>` : '';
  return `<div class="chart-head"><h3>${title}</h3><span class="hint">${hint}</span><span class="spacer"></span>${btn}
    <button class="icon-btn" title="导出这张图" data-chart="${id}" data-name="${esc(name)}">${IC.download}</button></div>`;
}

/* ================= 立绘图墙 ================= */
function renderWall(root) {
  const m = S.model;
  const rows = m.wall.rows.filter((r) => r.items.length || r.label);
  const totalImgs = rows.reduce((a, r) => a + r.items.length, 0);
  $('#topbar-actions').innerHTML = `
    <span class="chip">${totalImgs} 张立绘 · ${rows.length} 个分区</span>
    <button class="btn" id="btn-wall-add">从 VNDB 补图</button>`;
  if (!rows.length) {
    root.innerHTML = '<div class="empty"><h3>图墙还是空的</h3><p>在表格第三张表里插入图片，或用右上角「从 VNDB 补图」</p></div>';
  } else {
    root.innerHTML = rows.map((r) => {
      const key = r.label.replace(/\s/g, '');
      const css = HAIR_CSS[key === '灰/棕' ? '灰棕' : key] || '#ccc';
      return `<div class="wall-row">
        <div class="wall-row-head">
          <span class="wall-label"><span class="hair-dot" style="display:inline-block;vertical-align:middle;margin-right:6px;background:${css}"></span>${esc(r.label)}</span>
          <span class="wall-count">${r.items.length} 张</span>
        </div>
        <div class="wall-strip">${r.items.map((it) => `<div class="wall-item${it.isFav ? ' is-fav' : ''}" data-imageid="${esc(it.imageId)}" title="${esc(r.label)} · ${it.colLabel} 列 · 点击改判发色"><img src="${it.img}" loading="lazy" alt=""></div>`).join('')}</div>
      </div>`;
    }).join('');
  }
  $('#btn-wall-add').addEventListener('click', openWallAddModal);
  $$('.wall-item').forEach((el) => el.addEventListener('click', () => openWallMoveModal(el.dataset.imageid)));
}

/* ================= 匹配管理 ================= */
function renderMatching(root) {
  const m = S.model;
  const unGames = m.games.filter((g) => !g.vnId);
  const unFavs = m.favorites.filter((f) => !f.charId);
  const PER = 20;
  const gp = Math.max(1, Math.ceil(m.games.length / PER));
  const fp = Math.max(1, Math.ceil(m.favorites.length / PER));
  const gPage = Math.min(Math.max(0, S.matchPageG || 0), gp - 1);
  const fPage = Math.min(Math.max(0, S.matchPageF || 0), fp - 1);
  const pagedGames = m.games.slice(gPage * PER, gPage * PER + PER);
  const pagedFavs = m.favorites.slice(fPage * PER, fPage * PER + PER);
  $('#topbar-actions').innerHTML = `<span class="chip ${(unGames.length + unFavs.length) ? 'warn' : 'good'}">
    ${unGames.length + unFavs.length ? '待处理 ' + (unGames.length + unFavs.length) + ' 项' : '全部匹配完成'}</span>`;
  root.innerHTML = `
    <div class="section-title"><h2>作品 → VNDB 条目</h2><span class="hint">共 ${m.games.length} 部 · 未绑定 ${unGames.length} 部</span></div>
    <div class="card" id="tbl-games" style="overflow:hidden">
      <table class="table">
        <thead><tr><th style="width:52px">序号</th><th>表格内名称</th><th style="width:96px">VNDB</th><th>厂商</th><th style="width:92px">状态</th><th style="width:118px"></th></tr></thead>
        <tbody>
        ${pagedGames.map((g) => `<tr>
          <td class="num muted">#${g.seq}</td>
          <td><b>${esc(g.name)}</b></td>
          <td class="mono">${g.vnId ? esc(g.vnId) : '<span class="muted">—</span>'}</td>
          <td class="muted">${g.vn ? esc((g.vn.developers || []).join(' / ')) : '—'}</td>
          <td>${!g.vnId ? '<span class="chip bad">未匹配</span>' : g.vnPending ? '<span class="chip warn">抓取中</span>' : '<span class="chip good">已绑定</span>'}</td>
          <td><button class="btn sm" data-game-row="${g.row}">${g.vnId ? '重新绑定' : '去匹配'}</button></td>
        </tr>`).join('')}
        </tbody>
      </table>
      ${pagerBar('g', gPage, gp, m.games.length)}
    </div>

    <div class="section-title"><h2>最喜爱女主 → VNDB 角色</h2><span class="hint">共 ${m.favorites.length} 位 · 未绑定 ${unFavs.length} 位</span></div>
    <div class="card" id="tbl-favs" style="overflow:hidden">
      <table class="table">
        <thead><tr><th style="width:52px">#</th><th>作品</th><th>女主</th><th style="width:96px">角色 ID</th><th>声优</th><th style="width:100px"></th></tr></thead>
        <tbody>
        ${pagedFavs.map((f) => `<tr>
          <td class="num muted">${f.index + 1}</td>
          <td class="muted">${esc(f.title)}</td>
          <td><b>${esc(f.charName)}</b></td>
          <td class="mono">${f.charId ? esc(f.charId) : '<span class="muted">—</span>'}</td>
          <td class="muted">${(f.va || []).map((x) => esc(vaName(x))).join(' / ') || '—'}</td>
          <td><button class="btn sm" data-fav-idx="${f.index}">${f.charId ? '重选' : '去匹配'}</button></td>
        </tr>`).join('')}
        </tbody>
      </table>
      ${pagerBar('f', fPage, fp, m.favorites.length)}
    </div>`;
  $$('[data-mp]').forEach((b) => b.addEventListener('click', () => {
    const kind = b.dataset.mp;
    if (kind === 'g') S.matchPageG = Number(b.dataset.p);
    else S.matchPageF = Number(b.dataset.p);
    const flash = kind; // 记住是哪张表，渲染后滚回它
    render();
    const box = document.querySelector(flash === 'g' ? '#tbl-games' : '#tbl-favs');
    const pageEl = $('#page');
    if (box && pageEl) {
      pageEl.scrollTop = Math.max(0, box.offsetTop - 16);
      box.classList.add('flash');
      setTimeout(() => box.classList.remove('flash'), 700);
    }
  }));
  $$('[data-game-row]').forEach((b) => b.addEventListener('click', () => {
    const g = m.games.find((x) => x.row === Number(b.dataset.gameRow));
    if (g) openGameMatcher(g);
  }));
  $$('[data-fav-idx]').forEach((b) => b.addEventListener('click', () => {
    const f = m.favorites.find((x) => x.index === Number(b.dataset.favIdx));
    if (f) openFavoriteMatcher(f);
  }));
}

/** 点立绘 → 改判发色 */
function openWallMoveModal(imageId) {
  const rows = S.model.wall.rows.filter((r) => r.label);
  const curRow = rows.find((r) => r.items.some((it) => it.imageId === imageId));
  const curLabel = curRow ? curRow.label : '';
  const curItem = curRow ? curRow.items.find((it) => it.imageId === imageId) : null;
  openModal(`
    <div class="modal-head"><h3>改判发色 / 立绘</h3><span class="chip">${esc(curLabel)}</span><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <p class="muted" style="font-size:12px;margin-bottom:4px">这张立绘目前归在「${esc(curLabel)}」。点一个色块把它挪过去，表格里的位置会一起改。</p>
      <div class="hair-picker" id="hair-picker"></div>
      <div class="section-title" style="margin-top:16px"><h2>立绘</h2><span class="hint">本地上传会写回表格第三张表</span></div>
      <div style="display:flex;gap:8px;align-items:center;margin-top:8px;flex-wrap:wrap">
        <button class="btn" id="wm-img-change">更换立绘</button>
        <button class="btn" id="wm-img-reset" ${curItem && curItem.custom ? '' : 'disabled'}>还原默认</button>
        <button class="btn danger" id="wm-img-delete">删除女主</button>
        <input type="file" id="wm-img-file" accept="image/*" hidden>
        <span class="muted" style="font-size:11px">还原默认会优先从 VNDB 取该角色的原立绘；认不出角色时还原为上传前的那张。</span>
      </div>
      <p class="muted" style="font-size:11px;margin-top:12px">VNDB 的发色标签是众包的，经常和实际观感不一致（比如把粉发标成 Red）。这里改的是<strong>表格里的分区</strong>，不影响 VNDB 数据。</p>
    </div>`, {});
  const pick = $('#hair-picker');
  pick.innerHTML = S.model.hairColors.map((label) => {
    const key = label.replace(/\s/g, '').replace('灰/棕', '灰棕');
    const css = HAIR_CSS[key] || '#ccc';
    const on = label === curLabel;
    return `<button class="hair-cell ${on ? 'on' : ''}" data-label="${esc(label)}">
      <span class="hair-swatch" style="background:${css}"></span>
      <span>${esc(label)}</span>${on ? '<span class="hilite">当前</span>' : ''}</button>`;
  }).join('');
  $$('[data-close]', $('#modal')).forEach((b) => b.addEventListener('click', closeModal));
  $$('#hair-picker .hair-cell').forEach((b) => b.addEventListener('click', async () => {
    const toLabel = b.dataset.label;
    if (toLabel === curLabel) return closeModal();
    loading(true, '移动立绘…', 'writing');
    const r = await guard(() => API.invoke('wall:move', { imageId, toLabel }));
    loading(false);
    if (r && r.ok) { closeModal(); toast(`已移到「${toLabel}」`, 'ok'); }
  }));
  // 本地上传 / 还原（v2.7.4）
  if (curItem) {
    const fileEl = $('#wm-img-file');
    $('#wm-img-change').addEventListener('click', () => fileEl.click());
    fileEl.addEventListener('change', async () => {
      const f = fileEl.files && fileEl.files[0];
      if (!f) return;
      loading(true, '写入立绘…');
      try {
        const dataUrl = await fileToDataUrl(f);
        const r = await guard(() => API.invoke('wall:replaceImage', {
          imageId, row: curRow.row, col: curItem.col, dataUrl,
        }));
        if (r && r.model) { applyModel(r.model); closeModal(); toast('立绘已更换', 'ok'); }
      } finally { loading(false); }
    });
    $('#wm-img-delete').addEventListener('click', async () => {
      const ok = await askChoice('删除女主', '从立绘图墙删除这位女主？如果她也在「最喜爱女主」里，那张卡片会一起删掉；表格里的空缺会自动向前补齐。', '删除', '取消');
      if (ok !== true) return;
      loading(true, '删除女主…', 'writing');
      try {
        const r = await guard(() => API.invoke('wall:delete', { imageId, row: curRow.row, col: curItem.col }));
        if (r && r.model) {
          applyModel(r.model);
          closeModal();
          toast(r.deletedFavorites > 0 ? '已删除该女主（含最喜爱女主卡片）' : '已从图墙删除这位女主', 'ok');
        }
      } finally { loading(false); }
    });
    $('#wm-img-reset').addEventListener('click', async () => {
      const ok = await askChoice('确认', '还原这张立绘？会优先恢复成 VNDB 原图。', '继续', '取消');
      if (ok !== true) return;
      loading(true, '还原立绘…', 'writing');
      try {
        const r = await guard(() => API.invoke('wall:restoreImage', { imageId, row: curRow.row, col: curItem.col }));
        if (r && r.model) { applyModel(r.model); closeModal(); toast('已还原默认立绘', 'ok'); }
      } finally { loading(false); }
    });
  }
}

function pagerBar(kind, cur, pages, total) {
  if (pages <= 1) return '<div class="pager"><span class="info">共 ' + total + ' 项</span></div>';
  const nums = [];
  for (let i = 0; i < pages; i++) {
    if (i === 0 || i === pages - 1 || Math.abs(i - cur) <= 1) nums.push(i);
    else if (nums[nums.length - 1] !== '…') nums.push('…');
  }
  return '<div class="pager">' +
    '<button data-mp="' + kind + '" data-p="' + (cur - 1) + '" ' + (cur === 0 ? 'disabled' : '') + '>‹</button>' +
    nums.map((n) => n === '…' ? '<span class="info">…</span>'
      : '<button data-mp="' + kind + '" data-p="' + n + '" class="' + (n === cur ? 'on' : '') + '">' + (n + 1) + '</button>').join('') +
    '<button data-mp="' + kind + '" data-p="' + (cur + 1) + '" ' + (cur === pages - 1 ? 'disabled' : '') + '>›</button>' +
    '<span class="info">共 ' + total + ' 项 / ' + pages + ' 页</span></div>';
}

/* ================= 设置 ================= */
function renderSettings(root) {
  const cfg = (S.bootstrap && S.bootstrap.config) || {};
  const meta = S.model.meta;
  const prof = S.model.profile || {};
  const prefs = S.prefs || {};
  const prefName = prefs.namePrefer || 'original';
  const prefTitle = prefs.titleFrom || 'input';
  const exportDir = (S.bootstrap && S.bootstrap.exportDir) || '';
  const chartFull = cfg.chartExportFull === true;
  const sumCols = cfg.sumSheetColumns === '2' ? '2' : '1';
  const clickOutside = !(cfg.clickOutsideClose === false);
  const openExport = !(cfg.openExportDir === false);
  const beautyOn = cfg.uiBeautify !== false;
  const backupKeep = cfg.backupKeep == null ? 10 : Number(cfg.backupKeep);
  const autoWrite = !(cfg.autoWrite === false);
  const closeAction = cfg.closeAction === 'tray' ? 'tray' : 'exit';
  const seriesOn = cfg.seriesEnabled !== false;
  const seriesMulti = cfg.seriesFavMulti === true;
  const achOn = cfg.achievementsEnabled !== false;
  const achToast = cfg.achievementToast || '5s';
  root.innerHTML = `
    <div class="section-title"><h2>个人资料</h2><span class="hint">导出总表时会显示在图片顶部</span></div>
    <div class="card" style="padding:16px 18px">
      <div class="prof-row">
        <div class="prof-avatar" id="prof-avatar">
          ${prof.avatar ? `<img src="${prof.avatar}" alt="">` : `<img src="assets/icon.png" alt="">`}
          <div class="prof-avatar-mask">更换</div>
        </div>
        <div style="flex:1;min-width:0">
          <div class="field"><label>用户名</label>
            <input class="input" id="prof-name" maxlength="24" value="${esc(prof.name || 'Sana')}" placeholder="Sana">
          </div>
          <div class="muted" style="font-size:11.5px;margin-top:8px">点头像可以换图（支持 PNG / JPG，会自动缩放存储）。</div>
        </div>
        <button class="btn primary" id="prof-save" style="align-self:flex-end">保存</button>
      </div>
      <input type="file" id="prof-file" accept="image/png,image/jpeg,image/webp" style="display:none">
    </div>

    <div class="section-title"><h2>版本与更新</h2><span class="hint">启动时会自动检测一次</span></div>
    <div class="card" style="padding:16px 18px;display:flex;align-items:center;gap:14px">
      <div style="flex:1">
        <div style="font-size:15px;font-weight:700">SanaSta v${esc((S.bootstrap && S.bootstrap.version) || '')}</div>
        <div class="muted" style="font-size:11.5px;margin-top:3px">发布页：github.com/aLKaphRah/SanaSta</div>
      </div>
      <button class="btn primary" id="btn-check-update">检查更新</button>
    </div>

    <div class="section-title"><h2>显示与命名偏好</h2><span class="hint">影响搜索候选、新建作品与界面观感</span></div>
    <div class="card" style="padding:16px 18px;display:flex;flex-direction:column;gap:14px">
      <div class="pref-row">
        <div class="pref-label">界面美化<small>侧边栏与页面背景叠加装饰图（默认开）</small></div>
        <label class="chk"><input type="checkbox" id="pref-beauty" ${beautyOn ? 'checked' : ''}> 启用界面美化</label>
      </div>
      <div class="pref-row">
        <div class="pref-label">VNDB 名称显示<small>搜作品 / 角色时优先显示哪个名字</small></div>
        <div class="seg" id="pref-name">
          <button data-v="original" class="${prefName === 'original' ? 'on' : ''}">日文原名（默认）</button>
          <button data-v="romaji" class="${prefName === 'romaji' ? 'on' : ''}">罗马音</button>
        </div>
      </div>
      <div class="pref-row">
        <div class="pref-label">新建作品的表格内名称<small>新建时"表格内名称"默认填什么</small></div>
        <div class="seg" id="pref-title">
          <button data-v="input" class="${prefTitle === 'input' ? 'on' : ''}">输入的搜索名（默认）</button>
          <button data-v="original" class="${prefTitle === 'original' ? 'on' : ''}">游戏原名</button>
        </div>
      </div>
      <div class="pref-row">
        <div class="pref-label">关闭窗口时<small>选"最小化到托盘"后，只有从托盘菜单「退出」才会落盘</small></div>
        <div class="seg" id="pref-close-action">
          <button data-v="exit" class="${closeAction === 'exit' ? 'on' : ''}">直接退出（默认）</button>
          <button data-v="tray" class="${closeAction === 'tray' ? 'on' : ''}">最小化到托盘</button>
        </div>
      </div>
      <div class="pref-row">
        <div class="pref-label">写回表格<small>关掉后先在内存里改，点右侧按钮或退出程序时才落盘</small></div>
        <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
          <label class="chk"><input type="checkbox" id="pref-auto-write" ${autoWrite ? 'checked' : ''}> 每次改动自动写回</label>
          <span class="pending-hint" id="pref-pending"></span>
          <button class="btn" id="pref-flush" style="display:none">立即写入本地</button>
        </div>
      </div>
      <div class="pref-row">
        <div class="pref-label">点击界面外关闭<small>关掉后只能用叉号 / 取消按钮退出弹窗</small></div>
        <label class="chk"><input type="checkbox" id="pref-outside" ${clickOutside ? 'checked' : ''}> 允许点击遮罩关闭当前界面</label>
      </div>
      <div class="pref-row">
        <div class="pref-label">系列功能<small>关掉后侧边栏「系列管理」置灰不可点，作品卡片上的系列胶囊也不显示；系列数据仍保留</small></div>
        <label class="chk"><input type="checkbox" id="pref-series" ${seriesOn ? 'checked' : ''}> 启用「系列」</label>
      </div>
      <div class="pref-row">
        <div class="pref-label">同一系列的最喜爱女主<small>默认单个；允许多个时，同一个系列下多位女主都算作「本系列的最喜爱女主」</small></div>
        <div class="seg" id="pref-series-multi">
          <button data-v="single" class="${seriesMulti ? '' : 'on'}">默认单个</button>
          <button data-v="multi" class="${seriesMulti ? 'on' : ''}">允许多个</button>
        </div>
      </div>
    </div>

    <div class="section-title"><h2>成就</h2><span class="hint">按你的游玩数据自动判定，只增不减</span></div>
    <div class="card" style="padding:16px 18px;display:flex;flex-direction:column;gap:14px">
      <div class="pref-row">
        <div class="pref-label">启用「成就」<small>关掉后侧边栏「成就」置灰不可点，已获得的数据保留</small></div>
        <label class="chk"><input type="checkbox" id="pref-ach" ${achOn ? 'checked' : ''}> 启用成就</label>
      </div>
      <div class="pref-row">
        <div class="pref-label">获得成就时<small>右上角弹出提示，不打断当前操作</small></div>
        <div class="seg" id="pref-ach-toast">
          ${[['off', '不弹出'], ['3s', '3 秒'], ['5s', '5 秒'], ['10s', '10 秒'], ['manual', '手动关闭']]
            .map(([v, l]) => `<button data-v="${v}" class="${achToast === v ? 'on' : ''}">${l}</button>`).join('')}
        </div>
      </div>
      <div class="pref-row">
        <div class="pref-label">重新计算<small>清空已获得的成就，并立刻按当前表格重新判定</small></div>
        <button class="btn danger" id="pref-ach-reset">清空成就并重新计算</button>
      </div>
    </div>

    <div class="section-title"><h2>导出</h2><span class="hint">图表 / 作品卡片 / 总表的保存方式</span></div>
    <div class="card" style="padding:16px 18px;display:flex;flex-direction:column;gap:14px">
      <div class="pref-row">
        <div class="pref-label">导出后打开文件夹<small>每次导出图片后自动定位到文件</small></div>
        <label class="chk"><input type="checkbox" id="pref-open-export" ${openExport ? 'checked' : ''}> 自动打开导出文件夹</label>
      </div>
      <div class="pref-row">
        <div class="pref-label">导出目录<small>图表 / 作品卡片 / 总表都放这里，不再每次选</small></div>
        <div style="display:flex;gap:8px;align-items:center;min-width:0;flex:1">
          <input class="input mono" id="pref-export" readonly value="${esc(exportDir || '')}" style="flex:1;min-width:0">
          <button class="btn" id="pref-export-pick">选择…</button>
          <button class="btn" id="pref-export-reset">恢复默认</button>
        </div>
      </div>
      <div class="pref-row">
        <div class="pref-label">统计图表导出完整全表<small>软件内显示保持折叠；导出时展开全部数据，避免图表被截断。默认折叠</small></div>
        <label class="chk"><input type="checkbox" id="pref-chart-full" ${chartFull ? 'checked' : ''}> 导出完整图表</label>
      </div>
      <div class="pref-row">
        <div class="pref-label">作品总表形式<small>双列时每行显示两个作品，整张总表更短</small></div>
        <div class="seg" id="pref-sum-cols">
          <button data-v="1" class="${sumCols === '1' ? 'on' : ''}">单列（默认）</button>
          <button data-v="2" class="${sumCols === '2' ? 'on' : ''}">双列</button>
        </div>
      </div>
    </div>

    <div class="section-title"><h2>数据文件</h2></div>
    <div class="card" style="padding:16px 18px">
      <div class="field"><label>评分表路径</label>
        <div style="display:flex;gap:8px">
          <input class="input mono" id="set-path" value="${esc(meta.xlsxPath)}" readonly>
          <button class="btn" id="set-pick">选择…</button>
          <button class="btn" id="set-open">打开</button>
        </div>
      </div>
      <div style="display:flex;gap:16px;margin-top:14px;flex-wrap:wrap;font-size:12px" class="muted">
        <span>工作表：${meta.sheetNames.map(esc).join(' / ')}</span>
        <span>上次读取 ${meta.elapsedMs} ms</span>
        <span>数据目录 ${esc((S.bootstrap && S.bootstrap.dataDir) || '')}</span>
        <span>单元格图片 ${meta.imagesNeeded} 张（本次新提取 ${meta.imagesMissing}）</span>
        <span>${meta.isLocked ? '<b style="color:#e0a325">表格正被 WPS 打开，写入会被阻止</b>' : '未被占用，可安全写入'}</span>
      </div>
    </div>

    <div class="section-title"><h2>备份</h2><span class="hint">每次写回前自动备份，默认保留 10 份</span></div>
    <div class="card" style="padding:14px 18px">
      <div class="pref-row">
        <div class="pref-label">保留份数<small>调小时会先确认再清理多余旧备份；选「不备份」不会删现有文件</small></div>
        <div class="seg" id="pref-backup">
          ${[[0, '不备份'], [10, '10 份'], [20, '20 份'], [30, '30 份'], [32767, '无上限']]
            .map(([v, l]) => `<button data-v="${v}" class="${backupKeep === v ? 'on' : ''}">${l}</button>`).join('')}
        </div>
      </div>
      <div style="display:flex;gap:8px;margin:12px 0 10px;flex-wrap:wrap">
        <button class="btn" id="set-open-backup">打开备份目录</button>
        <button class="btn" id="set-open-data">打开数据目录</button>
        <button class="btn" id="set-reload">重新读取表格</button>
        <button class="btn danger" id="set-clear-backup">清理备份文件</button>
      </div>
      <div id="backup-list" class="muted" style="font-size:12px">加载中…</div>
    </div>

    <div class="section-title"><h2>统计口径</h2></div>
    <div class="card" style="padding:14px 18px">
      <label style="display:flex;align-items:center;gap:9px;font-size:13px">
        <input type="checkbox" id="set-va-all" ${cfg.vaCountAll !== false ? 'checked' : ''}>
        同一角色有多位声优（全年龄版 / 移植版）时，全部计入统计
      </label>
      <p class="muted" style="font-size:11.5px;margin-top:6px">取消勾选则每个角色只计首位声优，统计更集中。</p>
      <div style="margin-top:14px;display:flex;gap:8px">
        <button class="btn danger" id="set-clear-cache">清空 VNDB 缓存并重新抓取</button>
      </div>
      <div style="margin-top:10px;display:flex;gap:8px;align-items:center;flex-wrap:wrap">
        <button class="btn" id="set-wall-dedupe">清理图墙重复立绘</button>
        <span class="muted" style="font-size:11.5px" id="set-wall-dup-hint"></span>
      </div>
    </div>

    <div class="section-title"><h2>关于</h2></div>
    <div class="card" style="padding:14px 18px;font-size:12px">
      <p class="muted">SanaSta v${esc((S.bootstrap && S.bootstrap.version) || '')} · 数据来源 VNDB（Kana API）</p>
      <p class="muted" style="margin-top:6px">总评公式（以表格内公式为准）：0.32×剧情 + 0.17×画风 + 0.32×人设 + 0.30×音乐 + 0.20×配音 + 0.12×糖分 + 0.08×系统 − 0.30×催眠 + 主观调整</p>
      <p class="muted" style="margin-top:6px">剧情 / 画风为十分制，其余为五分制，故公式系数是标注权重的两倍。</p>
      <div style="margin-top:14px;padding-top:12px;border-top:1px solid var(--line)">
        <div style="font-weight:700;margin-bottom:6px">联系作者</div>
        <p class="muted" style="margin-top:3px">Bilibili：<a href="https://space.bilibili.com/378814685?spm_id_from=333.1007.0.0" onclick="window.api.invoke('url:open',{url:'https://space.bilibili.com/378814685?spm_id_from=333.1007.0.0'});return false;">aL_KaphRah（个人空间）</a></p>
        <p class="muted" style="margin-top:3px">GitHub：<a href="https://github.com/aLKaphRah" onclick="window.api.invoke('url:open',{url:'https://github.com/aLKaphRah'});return false;">https://github.com/aLKaphRah</a></p>
        <p class="muted" style="margin-top:3px">QQ：1019791758</p>
      </div>
    </div>`;

  $('#set-pick').addEventListener('click', async () => {
    loading(true, '切换表格…');
    const r = await guard(() => API.invoke('dialog:pickXlsx'));
    loading(false);
    if (r && r.ok && r.model) applyModel(r.model);
  });
  $('#set-open').addEventListener('click', () => API.invoke('file:openXlsx'));
  if ($('#btn-check-update')) $('#btn-check-update').addEventListener('click', () => checkUpdate(true));
  $('#set-open-backup').addEventListener('click', () => API.invoke('dir:open', { which: 'backup' }));
  // 备份策略（v2.7.4）：不备份 / 10 / 20 / 30 / 无上限；降档先确认再清理
  // 用事件委托 + 序号防并发：连续点击时只让最后一次的结果生效
  const backupSeg = document.getElementById('pref-backup');
  let backupSeq = 0;
  if (backupSeg) backupSeg.addEventListener('click', async (e) => {
    const b = e.target.closest('button[data-v]');
    if (!b) return;
    const v = Number(b.dataset.v);
    if (v > 0 && v < 32767 && backupKeep > 0 && backupKeep < 32767 && v < backupKeep) {
      const ok = await askChoice('确认', `备份上限将从 ${backupKeep} 份降到 ${v} 份，多出来的旧备份会被删除。`, '继续', '取消');
      if (ok !== true) return;
    }
    const seq = ++backupSeq;
    // 先乐观更新，避免等 build_model 的延迟
    S.bootstrap.config = Object.assign((S.bootstrap.config || {}), { backupKeep: v });
    $$('#pref-backup button').forEach((x) => x.classList.toggle('on', Number(x.dataset.v) === v));
    const r = await guard(() => API.invoke('config:set', { backupKeep: v }));
    if (seq !== backupSeq) return;
    if (r && r.ok) {
      if (r.model) S.pendingSettingsModel = r.model;
      if (v > 0) {
        const pr = await guard(() => API.invoke('backup:prune'));
        if (pr && seq === backupSeq) {
          toast(v >= 32767 ? `已按无上限清理备份（现有 ${pr.left} 份）` : `已按 ${v} 份上限清理备份（现有 ${pr.left} 份）`, 'ok');
        }
      } else {
        toast('已关闭自动备份（现有备份保留，可点「清理备份文件」删除）', 'ok');
      }
    }
  });
  $('#set-clear-backup').addEventListener('click', async () => {
    const ok = await askChoice('确认', '删除全部备份文件？此操作不可撤销。', '删除', '取消');
    if (ok !== true) return;
    const r = await guard(() => API.invoke('backup:clear'));
    if (r && r.ok) toast(`已清理 ${r.removed} 份备份`, 'ok');
  });
  // 显示与命名偏好
  (() => {
    const save = async (patch) => {
      const r = await guard(() => API.invoke('config:set', patch));
      // 先把新值写回 S.bootstrap.config，再重渲染；否则 renderSettings 读到的还是旧值，
      // 会把你刚点的勾选框/开关画回原样（表现为"要点两次"）。
      if (r && r.ok) {
        S.bootstrap = S.bootstrap || {};
        S.bootstrap.config = Object.assign((S.bootstrap.config || {}), patch);
        if (patch.exportDir !== undefined) S.bootstrap.exportDir = patch.exportDir || S.bootstrap.exportDir;
        applyPrefs();
      }
      // 在设置页里改动：先攒着，离开设置页时再统一重渲染（避免每改一项就跳回顶部）
      if (r && r.model) {
        if (S.page === 'settings') S.pendingSettingsModel = r.model;
        else applyModel(r.model);
      }
    };
    $$('#pref-name button').forEach((b) => b.addEventListener('click', () => {
      $$('#pref-name button').forEach((x) => x.classList.toggle('on', x === b));
      save({ namePrefer: b.dataset.v });
    }));
    $$('#pref-title button').forEach((b) => b.addEventListener('click', () => {
      $$('#pref-title button').forEach((x) => x.classList.toggle('on', x === b));
      save({ titleFrom: b.dataset.v });
    }));
    $$('#pref-close-action button').forEach((b) => b.addEventListener('click', async () => {
      $$('#pref-close-action button').forEach((x) => x.classList.toggle('on', x === b));
      const r = await guard(() => API.invoke('config:set', { closeAction: b.dataset.v }));
      if (r && r.ok) {
        if (S.bootstrap) S.bootstrap.config = Object.assign((S.bootstrap.config || {}), { closeAction: b.dataset.v });
        toast(b.dataset.v === 'tray' ? '关闭窗口将最小化到托盘' : '关闭窗口将直接退出', 'ok');
      }
    }));
    const awEl = $('#pref-auto-write');
    if (awEl) awEl.addEventListener('change', async () => {
      const r = await guard(() => API.invoke('config:set', { autoWrite: awEl.checked }));
      if (r && r.model) { if (S.page === 'settings') S.pendingSettingsModel = r.model; else applyModel(r.model); }
      if (r && r.ok) {
        if (S.bootstrap) S.bootstrap.config = Object.assign((S.bootstrap.config || {}), { autoWrite: awEl.checked });
        toast(awEl.checked ? '已改为每次改动自动写回' : '已改为延迟写入：点「立即写入本地」或退出程序时才落盘', 'ok');
      }
    });
    const pendEl = $('#pref-pending');
    const flushEl = $('#pref-flush');
    if (pendEl && flushEl) {
      const n = (S.model && S.model.pendingWrites) || 0;
      if (n > 0) {
        pendEl.textContent = '有 ' + n + ' 处改动尚未写入';
        flushEl.style.display = '';
      } else {
        pendEl.textContent = (S.model && S.model.autoWrite === false) ? '当前没有未写入的改动' : '';
      }
      flushEl.addEventListener('click', async () => {
        flushEl.disabled = true;
        loading(true, '写入表格…');
        const r = await guard(() => API.invoke('flush:writes'));
        loading(false);
        flushEl.disabled = false;
        if (r && r.ok) {
          if (r.model) applyModel(r.model);
          toast('已写入本地表格（' + (r.flushed || 0) + ' 处改动）', 'ok');
          render();
        }
      });
    }
    const oeEl = $('#pref-open-export');
    if (oeEl) oeEl.addEventListener('change', () => save({ openExportDir: oeEl.checked }));
    const cfEl = $('#pref-chart-full');
    if (cfEl) cfEl.addEventListener('change', () => save({ chartExportFull: cfEl.checked }));
    const btEl = $('#pref-beauty');
    if (btEl) btEl.addEventListener('change', () => {
      document.body.classList.toggle('beauty-on', btEl.checked);
      save({ uiBeautify: btEl.checked });
    });
    $$('#pref-sum-cols button').forEach((b) => b.addEventListener('click', () => {
      $$('#pref-sum-cols button').forEach((x) => x.classList.toggle('on', x === b));
      save({ sumSheetColumns: b.dataset.v });
    }));
    const outEl = $('#pref-outside');
    if (outEl) outEl.addEventListener('change', () => save({ clickOutsideClose: outEl.checked }));
    // 系列功能开关 / 女主单个或多个
    const seEl = $('#pref-series');
    if (seEl) seEl.addEventListener('change', async () => {
      await save({ seriesEnabled: seEl.checked });
      toast(seEl.checked ? '已启用「系列」' : '已关闭「系列」：入口置灰、卡片胶囊隐藏（数据保留）', 'ok');
    });
    $$('#pref-series-multi button').forEach((b) => b.addEventListener('click', async () => {
      $$('#pref-series-multi button').forEach((x) => x.classList.toggle('on', x === b));
      await save({ seriesFavMulti: b.dataset.v === 'multi' });
      toast(b.dataset.v === 'multi' ? '同一系列现在允许多位最喜爱女主' : '同一系列默认只保留一位最喜爱女主', 'ok');
    }));
    // 成就开关 / 提示时长 / 清空重算
    const achEl = $('#pref-ach');
    if (achEl) achEl.addEventListener('change', async () => {
      await save({ achievementsEnabled: achEl.checked });
      toast(achEl.checked ? '已启用「成就」' : '已关闭「成就」：入口置灰不可点（数据保留）', 'ok');
    });
    $$('#pref-ach-toast button').forEach((b) => b.addEventListener('click', async () => {
      $$('#pref-ach-toast button').forEach((x) => x.classList.toggle('on', x === b));
      await save({ achievementToast: b.dataset.v });
      toast('成就提示已设为：' + b.textContent, 'ok');
    }));
    const achReset = $('#pref-ach-reset');
    if (achReset) achReset.addEventListener('click', async () => {
      const ok = await askChoice('确认', '清空已获得的成就，并按当前表格重新计算？（表格与其它数据不受影响）', '清空重算', '取消');
    if (ok !== true) return;
      loading(true, '重新计算成就…', 'writing');
      const r = await guard(() => API.invoke('achievements:reset'));
      loading(false);
      if (r && r.model) { applyModel(r.model); }
      if (r && r.ok) toast('已清空并重新计算', 'ok');
    });
    const pickBtn = $('#pref-export-pick');
    if (pickBtn) pickBtn.addEventListener('click', async () => {
      const r = await guard(() => API.invoke('dialog:pickExportDir'));
      if (r && r.ok) {
        if (S.bootstrap) S.bootstrap.exportDir = r.exportDir;
        const el = $('#pref-export'); if (el) el.value = r.exportDir;
        toast('导出目录已改为 ' + r.exportDir, 'ok');
      }
    });
    const resetBtn = $('#pref-export-reset');
    if (resetBtn) resetBtn.addEventListener('click', async () => {
      await save({ exportDir: '' });
      toast('已恢复默认导出目录（程序目录\\output）', 'ok');
      render();
    });
  })();

  // 个人资料
  (() => {
    const nameEl = $('#prof-name');
    const fileEl = $('#prof-file');
    const avEl = $('#prof-avatar');
    let pendingAvatar = null;
    if (!nameEl) return;
    if (avEl && fileEl) {
      avEl.addEventListener('click', () => fileEl.click());
      fileEl.addEventListener('change', () => {
        const f = fileEl.files && fileEl.files[0];
        if (!f) return;
        const rd = new FileReader();
        rd.onload = () => {
          pendingAvatar = String(rd.result);
          avEl.innerHTML = `<img src="${pendingAvatar}" alt=""><div class="prof-avatar-mask">更换</div>`;
        };
        rd.readAsDataURL(f);
      });
    }
    const btn = $('#prof-save');
    if (btn) btn.addEventListener('click', async () => {
      loading(true, '保存资料…', 'writing');
      const r = await guard(() => API.invoke('profile:set', { name: nameEl.value.trim() || 'Sana', avatar: pendingAvatar }));
      loading(false);
      if (r && r.ok) {
        S.model.profile = r.profile;
        if (S.bootstrap) S.bootstrap.profile = r.profile;
        applyBrandProfile();
        toast('已保存个人资料', 'ok');
      }
    });
  })();

  $('#set-open-data').addEventListener('click', () => API.invoke('dir:open', { which: 'data' }));
  $('#set-reload').addEventListener('click', async () => {
    loading(true, '重新读取…');
    await guard(loadModel);
    loading(false);
    toast('已重新读取表格', 'ok');
  });
  $('#set-va-all').addEventListener('change', async (e) => {
    loading(true, '重算统计…');
    await guard(() => API.invoke('config:set', { vaCountAll: e.target.checked }));
    await guard(loadModel);
    loading(false);
    toast('统计口径已更新', 'ok');
  });
  $('#set-clear-cache').addEventListener('click', async () => {
    const ok = await askChoice('确认', '将清空本地 VNDB 数据缓存，随后重新从 VNDB 抓取。', '继续', '取消');
    if (ok !== true) return;
    loading(true, '清空缓存…');
    await guard(() => API.invoke('cache:clear'));
    loading(false);
    toast('缓存已清空，正在后台重新抓取…', 'ok');
    await guard(loadModel);
    API.invoke('model:ensure');
  });

  // 图墙重复立绘清理（同一角色被追加多次）
  (() => {
    const btn = $('#set-wall-dedupe');
    if (!btn) return;
    const dupN = (S.model && S.model.meta && S.model.meta.wallDuplicateHidden) || 0;
    const hint = $('#set-wall-dup-hint');
    if (hint) hint.textContent = dupN > 0 ? `界面里已隐藏 ${dupN} 张重复（表格里还没删）` : '未发现重复立绘';
    btn.addEventListener('click', async () => {
      const n = (S.model && S.model.meta && S.model.meta.wallDuplicateHidden) || 0;
      const ok = await askChoice('确认', `清理图墙里重复的立绘？检测到 ${n} 张重复（同一角色的图被追加过多次）。写回前会自动备份整张表格。`, '清理', '取消');
    if (ok !== true) return;
      loading(true, '清理中…', 'writing');
      const r = await guard(() => API.invoke('wall:dedupe'));
      loading(false);
      if (r && r.ok) {
        if (r.model) applyModel(r.model);
        toast(`已清理 ${r.removed} 张重复立绘`, 'ok');
        render();
      }
    });
  })();

  API.invoke('backup:list').then((list) => {
    const el = $('#backup-list');
    if (!el) return;
    if (!list.length) { el.textContent = '还没有备份（第一次写入后会自动生成）'; return; }
    el.innerHTML = '<table class="table"><thead><tr><th>文件</th><th>大小</th><th>时间</th><th></th></tr></thead><tbody>' +
      list.slice(0, 12).map((b) => `<tr><td class="mono">${esc(b.name)}</td><td>${(b.size / 1024 / 1024).toFixed(2)} MB</td>
        <td class="muted">${new Date(b.mtime).toLocaleString('zh-CN')}</td>
        <td><button class="btn sm" data-restore="${esc(b.name)}">恢复</button></td></tr>`).join('') + '</tbody></table>';
    $$('[data-restore]').forEach((btn) => btn.addEventListener('click', async () => {
      const ok = await askChoice('确认', '用这份备份覆盖当前表格？（当前文件会先再备份一次）', '覆盖', '取消');
    if (ok !== true) return;
      loading(true, '恢复中…', 'writing');
      const r = await guard(() => API.invoke('backup:restore', { name: btn.dataset.restore }));
      loading(false);
      if (r && r.model) { applyModel(r.model); toast('已恢复', 'ok'); }
    }));
  });
}




