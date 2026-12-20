'use strict';
/* ================= 新建作品 ================= */
function openCreateGameModal() {
  const scores = { plot: 5, art: 5, character: 5, music: 5, voice: 5, sugar: 5, system: 5, sleep: 0 };
  let adjust = 0;
  let pickedVN = null;
  let pickedChar = null;
  const seriesList = S.model.seriesEnabled === false ? [] : (S.model.series || []);

  const scoreRows = DIM_ORDER.map((k) => `
    <div class="score-line">
      <span class="lbl">${DIM_LABEL[k]}</span>
      <input type="range" min="0" max="${DIM_MAX[k]}" step="1" value="${scores[k]}" data-dim="${k}">
      <span class="val" data-val="${k}">${scores[k]}<span class="muted" style="font-size:10px">/${DIM_MAX[k]}</span></span>
    </div>`).join('');

  openModal(`
    <div class="modal-head"><h3>新建作品</h3><span class="hint">先搜 VNDB，会自动带出封面 / 厂商 / 女主</span><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div style="display:flex;gap:8px">
        <div class="search-wrap" style="flex:1">${IC.search}<input class="input" id="cg-q" placeholder="输入作品名（中/日/英文均可，如 千恋*万花 / Senren Banka）" style="width:100%"></div>
        <button class="btn primary" id="cg-search">搜索 VNDB</button>
      </div>
      <div id="cg-picked" style="margin-top:12px"></div>
      <div class="cand-list" id="cg-list" style="margin-top:10px"></div>

      <div id="cg-form" style="margin-top:14px">
        <div class="field"><label>表格内名称（第 1 张表「名称」列）</label>
          <input class="input" id="cg-name" placeholder="例如 千恋*万花">
        </div>
        <div class="section-title"><h2>评分</h2><span class="hint">剧情 / 画风为十分制，其余五分制</span></div>
        <div class="score-editor">${scoreRows}
          <div class="score-line"><span class="lbl">主观调整</span>
            <input class="input" id="cg-adj" type="number" step="0.01" value="0" style="height:28px"><span></span></div>
        </div>
        <div class="total-live"><span class="k">总评</span><span class="v" id="cg-total">–</span></div>
        <div class="field" style="margin-top:14px"><label>备注（可选，最多 200 字）</label>
          <textarea class="input note-input" id="cg-note" rows="2" maxlength="200" placeholder="非必填：记下这部剧的感想，会显示在导出的作品卡片上" style="height:auto;padding:8px 10px"></textarea>
        </div>
        <div class="section-title"><h2>最喜爱女主</h2><span class="hint">可留空；选中后同时写入第 2 张表</span></div>
        <div id="cg-chars" class="char-pick"><span class="muted" style="font-size:12px">先选择一个 VNDB 条目</span></div>
        <label style="display:flex;align-items:center;gap:8px;margin-top:14px;font-size:12.5px">
          <input type="checkbox" id="cg-wall" checked> 同时把该作主线女角色立绘按发色加入第 3 张表「女主统计」
        </label>
        ${seriesList.length ? `<div class="field" style="margin-top:14px"><label>加入系列（可选）</label>
          <select class="select" id="cg-series"><option value="">不加入</option>
            ${seriesList.map((s) => `<option value="${esc(s.name)}">${esc(s.name)}</option>`).join('')}
          </select>
          <p class="muted" style="font-size:11.5px;margin-top:5px">系列内作品默认共用最喜爱女主；女主不同时会弹窗问你怎么处理。</p>
        </div>` : ''}
      </div>
    </div>
    <div class="modal-foot">
      <button class="btn" data-close>取消</button>
      <button class="btn" id="cg-plain">不绑定 VNDB，直接建行</button>
      <button class="btn primary" id="cg-save">创建并写回表格</button>
    </div>`, { ctx: {} });

  const modal = $('#modal');
  const updTotal = () => {
    const t = calcTotal(scores, adjust);
    const el = $('#cg-total');
    el.textContent = fx(t);
    el.style.color = scoreColor(t);
  };
  modal.querySelectorAll('input[type=range]').forEach((r) => r.addEventListener('input', () => {
    scores[r.dataset.dim] = Number(r.value);
    modal.querySelector(`[data-val="${r.dataset.dim}"]`).innerHTML = `${r.value}<span class="muted" style="font-size:10px">/${DIM_MAX[r.dataset.dim]}</span>`;
    updTotal();
  }));
  $('#cg-adj').addEventListener('input', (e) => { adjust = Number(e.target.value) || 0; updTotal(); });
  updTotal();
  $$('[data-close]', modal).forEach((b) => b.addEventListener('click', closeModal));

  const doSearch = async () => {
    const q = $('#cg-q').value.trim();
    if (!q) return toast('先输入作品名', 'error');
    loading(true, '搜索 VNDB…');
    const list = await guard(() => API.invoke('vndb:search', { query: q, limit: 12 }));
    loading(false);
    if (!list) return;
    if (!list.length) { $('#cg-list').innerHTML = '<div class="muted" style="font-size:12px;padding:10px">没有搜到，换个写法（可用日文原名或英文名）</div>'; return; }
    $('#cg-list').innerHTML = list.map((v) => candHtml(v)).join('');
    $$('#cg-list .cand').forEach((c) => c.addEventListener('click', () => pickVN(list.find((x) => x.id === c.dataset.id))));
  };
  $('#cg-search').addEventListener('click', doSearch);
  $('#cg-q').addEventListener('keydown', (e) => { if (e.key === 'Enter') doSearch(); });

  async function pickVN(v) {
    pickedVN = v;
    pickedChar = null;
    $$('#cg-list .cand').forEach((c) => c.classList.toggle('on', c.dataset.id === v.id));
    $('#cg-picked').innerHTML = `<div class="cand on" style="cursor:default">
      ${v.thumb ? `<img src="${v.thumb}">` : `<div class="ph">?</div>`}
      <div class="cand-body"><div class="cand-title">${esc(v.title)}</div>
        <div class="cand-sub"><span class="mono">${esc(v.id)}</span><span>${esc(v.released || '—')}</span><span>${esc((v.developers || []).join(' / '))}</span>${v.rating ? '<span>★ ' + fx(v.rating, 1) + '</span>' : ''}</div></div></div>`;
    {
      const preferOrig = (S.prefs && S.prefs.titleFrom) === 'original';
      if (preferOrig) $('#cg-name').value = v ? (v.alttitle || v.title || '') : $('#cg-q').value.trim();
      else if (!$('#cg-name').value.trim()) $('#cg-name').value = $('#cg-q').value.trim() || (v && v.title) || '';
    }
    loading(true, '读取该作主线女主…', 'searching');
    const chars = await guard(() => API.invoke('vndb:primaryFemale', { vnId: v.id }));
    loading(false);
    if (!chars) return;
    $('#cg-chars').innerHTML = chars.length ? chars.map((c) => `
      <div class="char-cell" data-cid="${esc(c.id)}">
        ${c.img ? `<img src="${c.img}" loading="lazy">` : `<div style="height:118px;border-radius:7px;background:#eef0f7;display:grid;place-items:center;color:#b9bed0">?</div>`}
        <div class="n">${esc(charDisplayName(c) || c.name || c.original)}</div>
        <div class="s">${esc((c.va || []).map((x) => vaName(x)).join('/') || '—')}</div>
      </div>`).join('') : '<span class="muted" style="font-size:12px">这部作品没有主线女角色</span>';
    $$('#cg-chars .char-cell').forEach((cell) => cell.addEventListener('click', () => {
      const on = cell.classList.contains('on');
      $$('#cg-chars .char-cell').forEach((x) => x.classList.remove('on'));
      if (!on) {
        cell.classList.add('on');
        pickedChar = chars.find((x) => x.id === cell.dataset.cid) || null;
      } else pickedChar = null;
    }));
  }

  $('#cg-save').addEventListener('click', async () => {
    const name = $('#cg-name').value.trim();
    if (!name) return toast('请填写表格内名称', 'error');
    const seriesName = $('#cg-series') ? $('#cg-series').value : '';
    // 复用搜索时已经加载过的封面，避免后端再下载一次（失败则交给后端按原逻辑处理）
    let coverDataUrl = null;
    if (pickedVN) {
      const u = pickedVN.image || pickedVN.thumb;
      if (u) { try { coverDataUrl = await urlToDataUrl(u); } catch (_) { coverDataUrl = null; } }
    }
    loading(true, '写入表格…');
    const r = await guard(() => API.invoke('game:create', {
      name, scores, adjust,
      vnId: pickedVN ? pickedVN.id : null,
      favoriteCharId: pickedChar ? pickedChar.id : null,
      addWall: !!($('#cg-wall') && $('#cg-wall').checked),
      seriesName: seriesName || null,
      coverDataUrl,
      note: (($('#cg-note') && $('#cg-note').value.trim()) || null),
    }));
    loading(false);
    if (r && r.ok) {
      closeModal();
      toast(`已创建第 ${r.seq} 部作品${r.wallAdded ? `，图墙新增 ${r.wallAdded} 张` : ''}`, 'ok');
      if (seriesName) {
        await attachGameToSeries(seriesName, name, pickedChar && pickedVN ? {
          id: pickedChar.id,
          name: charDisplayName(pickedChar) || pickedChar.name || pickedChar.original,
          vnId: pickedVN.id,
          img: pickedChar.img || null,
          va: pickedChar.va || [],
        } : null);
      }
      // 留在当前页，不自动跳最后一页（v2.7.4 用户要求）
    }
  });
  $('#cg-plain').addEventListener('click', async () => {
    const name = $('#cg-name').value.trim();
    if (!name) return toast('请填写表格内名称', 'error');
    const seriesName = $('#cg-series') ? $('#cg-series').value : '';
    loading(true, '写入表格…');
    const r = await guard(() => API.invoke('game:create', {
      name, scores, adjust, vnId: null, favoriteCharId: null, addWall: false,
      seriesName: seriesName || null,
      note: (($('#cg-note') && $('#cg-note').value.trim()) || null),
    }));
    loading(false);
    if (r && r.ok) {
      closeModal();
      toast('已创建（未绑定 VNDB，可在匹配管理里补）', 'ok');
      if (seriesName) await attachGameToSeries(seriesName, name, null);
    }
  });
}

function candHtml(v) {
  const main = vnDisplayName(v);
  const alt = (S.prefs && S.prefs.namePrefer === 'romaji') ? (v.alttitle || '') : (v.title || '');
  return `<div class="cand" data-id="${esc(v.id)}">
    ${v.thumb ? `<img src="${v.thumb}" loading="lazy" onerror="this.style.display='none'">` : `<div class="ph">?</div>`}
    <div class="cand-body">
      <div class="cand-title">${esc(main)}${alt && alt !== main ? ` <span class="muted" style="font-weight:400;font-size:11.5px">${esc(alt)}</span>` : ''}</div>
      <div class="cand-sub">
        <span class="mono">${esc(v.id)}</span>
        <span>${esc(v.released || '—')}</span>
        <span>${esc((v.developers || []).join(' / ') || '—')}</span>
        ${v.rating ? `<span class="star">★ ${fx(v.rating, 1)}</span>` : ''}

      </div>
    </div></div>`;
}

/* ================= 作品匹配器 ================= */
function openGameMatcher(g) {
  openModal(`
    <div class="modal-head"><h3>匹配作品</h3><span class="chip">${esc(g.name)}</span><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div style="display:flex;gap:8px">
        <div class="search-wrap" style="flex:1">${IC.search}<input class="input" id="gm-q" value="${esc(g.name)}" style="width:100%"></div>
        <button class="btn primary" id="gm-search">搜索 VNDB</button>
      </div>
      <p class="muted" style="font-size:11.5px;margin:8px 0 4px">候选来自 VNDB 搜索（支持中文译名）；点选一个即可绑定。</p>
      <div class="cand-list" id="gm-list"></div>
      <div class="section-title"><h2>手动输入 VNDB ID</h2><span class="hint">找不到就自己填，如 v19073</span></div>
      <div style="display:flex;gap:8px">
        <input class="input mono" id="gm-id" placeholder="v19073">
        <button class="btn" id="gm-bind">绑定这个 ID</button>
      </div>
    </div>`, {});
  const modal = $('#modal');
  $$('[data-close]', modal).forEach((b) => b.addEventListener('click', closeModal));

  const doSearch = async () => {
    const q = $('#gm-q').value.trim();
    if (!q) return;
    loading(true, '搜索 VNDB…');
    const list = await guard(() => API.invoke('vndb:search', { query: q, limit: 12 }));
    loading(false);
    if (!list) return;
    $('#gm-list').innerHTML = list.length
      ? list.map((v) => candHtml(v)).join('')
      : '<div class="muted" style="font-size:12px;padding:8px">没有搜到。试试日文原名 / 英文名，或直接填 VNDB ID。</div>';
    $$('#gm-list .cand').forEach((c) => c.addEventListener('click', () => bind(c.dataset.id)));
  };
  async function bind(vnId) {
    loading(true, '绑定并抓取…', 'searching');
    const r = await guard(() => API.invoke('mapping:bindGame', { name: g.name, vnId }));
    loading(false);
    if (r) { closeModal(); toast(`已绑定 ${vnId}`, 'ok'); }
  }
  $('#gm-search').addEventListener('click', doSearch);
  $('#gm-q').addEventListener('keydown', (e) => { if (e.key === 'Enter') doSearch(); });
  $('#gm-bind').addEventListener('click', () => {
    const id = $('#gm-id').value.trim();
    if (!/^v?\d+$/.test(id)) return toast('ID 格式应为 v19073 或 19073', 'error');
    bind(id.startsWith('v') ? id : 'v' + id);
  });
  doSearch();
}

/* ================= 女主匹配器 ================= */
function openFavoriteMatcher(f) {
  const isNew = !f;
  const title = isNew ? '' : f.title;
  const charName = isNew ? '' : f.charName;

  openModal(`
    <div class="modal-head"><h3>${isNew ? '新增最喜爱女主' : '重新绑定女主'}</h3>
      ${isNew ? '' : `<span class="chip">${esc(charName)}</span>`}<span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      ${isNew ? `<div class="field" style="margin-bottom:12px"><label>作品名（写入表 2 的标题）</label>
        <input class="input" id="fm-title" placeholder="例如 千恋*万花"></div>` : ''}
      <div class="seg" id="fm-tabs" style="margin-bottom:12px">
        <button data-tab="vn" class="on">按作品选</button>
        <button data-tab="search">全站搜角色</button>
        <button data-tab="manual">手动填 ID</button>
      </div>

      <div data-pane="vn">
        <div style="display:flex;gap:8px">
          <div class="search-wrap" style="flex:1">${IC.search}<input class="input" id="fm-q" value="${esc(title)}" placeholder="作品名（中/日/英）" style="width:100%"></div>
          <button class="btn primary" id="fm-search">搜索作品</button>
        </div>
        <div class="cand-list" id="fm-vns" style="margin-top:10px"></div>
        <div id="fm-chars" class="char-pick" style="margin-top:12px"></div>
      </div>

      <div data-pane="search" class="hidden">
        <div style="display:flex;gap:8px">
          <div class="search-wrap" style="flex:1">${IC.search}<input class="input" id="fm-cq" value="${esc(charName)}" placeholder="角色名（日文原名 / 罗马字）" style="width:100%"></div>
          <button class="btn primary" id="fm-csearch">搜索角色</button>
        </div>
        <p class="muted" style="font-size:11.5px;margin:8px 0 4px">适合中文译名对不上的情况，用日文名或罗马字搜。</p>
        <div class="cand-list" id="fm-chars-list"></div>
      </div>

      <div data-pane="manual" class="hidden">
        <div class="field"><label>角色 ID（必填）</label><input class="input mono" id="fm-cid" placeholder="c44768"></div>
        <div class="field" style="margin-top:10px"><label>作品 ID（可选，留空则自动推断）</label><input class="input mono" id="fm-vid" placeholder="v19073"></div>
        <p class="muted" style="font-size:11.5px;margin-top:10px">角色 ID 在 VNDB 角色页地址里，例如 vndb.org/c44768。</p>
        <div style="margin-top:12px"><button class="btn primary" id="fm-bind-manual">绑定</button></div>
      </div>
    </div>`, { wide: true });

  const modal = $('#modal');
  $$('[data-close]', modal).forEach((b) => b.addEventListener('click', closeModal));
  $$('#fm-tabs button').forEach((b) => b.addEventListener('click', () => {
    $$('#fm-tabs button').forEach((x) => x.classList.toggle('on', x === b));
    $$('[data-pane]', modal).forEach((p) => p.classList.toggle('hidden', p.dataset.pane !== b.dataset.tab));
  }));

  let curVN = null;

  async function bindChar(vnId, charId, dispName) {
    const t = isNew ? $('#fm-title').value.trim() : title;
    if (!t) return toast('请先填写作品名', 'error');
    // 修改已有女主时保持这张卡片原来的作品绑定（不要因为选了别处同角色就把整部作品切到别的 VN）
    const bindVn = isNew ? vnId : (f.vnId || vnId);
    loading(true, '绑定中…', 'writing');
    const r = await guard(() => (isNew
      ? API.invoke('favorite:create', { title: t, charName: dispName, vnId, charId })
      : API.invoke('favorite:rebind', { index: f.index, vnId: bindVn, charId, displayName: dispName, keepVn: true })));
    loading(false);
    if (r) { closeModal(); toast('已绑定 ' + charId, 'ok'); }
  }

  async function showChars(vn, preselect) {
    curVN = vn;
    $('#fm-chars').innerHTML = '<span class="muted" style="font-size:12px">读取中…</span>';
    const chars = await guard(() => API.invoke('vndb:primaryFemale', { vnId: vn.id }));
    if (!chars) return;
    if (!chars.length) { $('#fm-chars').innerHTML = '<span class="muted" style="font-size:12px">该作没有主线女角色</span>'; return; }
    $('#fm-chars').innerHTML = chars.map((c) => `
      <div class="char-cell" data-cid="${esc(c.id)}" data-cname="${esc(c.name || c.original)}">
        ${c.img ? `<img src="${c.img}" loading="lazy">` : `<div style="height:118px;border-radius:7px;background:#eef0f7;display:grid;place-items:center;color:#b9bed0">?</div>`}
        <div class="n">${esc(charDisplayName(c))}</div>
        <div class="s">${esc((c.va || []).map((x) => vaName(x)).join('/') || '—')}</div>
      </div>`).join('');
    if (preselect) {
      const cur = $$('#fm-chars .char-cell').find((c) => c.dataset.cid === preselect);
      if (cur) { cur.classList.add('on'); cur.insertAdjacentHTML('beforeend', '<div class="cur-tag">当前</div>'); }
    }
    $$('#fm-chars .char-cell').forEach((cell) => cell.addEventListener('click', () => {
      $$('#fm-chars .char-cell').forEach((x) => x.classList.remove('on'));
      cell.classList.add('on');
      bindChar(vn.id, cell.dataset.cid, cell.dataset.cname);
    }));
  }

  const doSearchVN = async () => {
    const q = $('#fm-q').value.trim();
    if (!q) return;
    loading(true, '搜索 VNDB…');
    const list = await guard(() => API.invoke('vndb:search', { query: q, limit: 10 }));
    loading(false);
    if (!list) return;
    $('#fm-vns').innerHTML = list.length ? list.map((v) => candHtml(v)).join('')
      : '<div class="muted" style="font-size:12px;padding:8px">没有搜到，试试「全站搜角色」或手动填 ID</div>';
    $$('#fm-vns .cand').forEach((c) => c.addEventListener('click', () => {
      const v = list.find((x) => x.id === c.dataset.id);
      $$('#fm-vns .cand').forEach((x) => x.classList.toggle('on', x === c));
      if (isNew && !$('#fm-title').value.trim()) $('#fm-title').value = $('#fm-q').value.trim() || (v && v.title) || '';
      if (v) showChars(v);
    }));
  };
  $('#fm-search').addEventListener('click', doSearchVN);
  $('#fm-q').addEventListener('keydown', (e) => { if (e.key === 'Enter') doSearchVN(); });

  $('#fm-csearch').addEventListener('click', async () => {
    const q = $('#fm-cq').value.trim();
    if (!q) return;
    loading(true, '搜索角色…');
    const list = await guard(() => API.invoke('vndb:searchCharacter', { query: q }));
    loading(false);
    if (!list) return;
    $('#fm-chars-list').innerHTML = list.length ? list.map((c) => `
      <div class="cand" data-cid="${esc(c.id)}">
        ${c.image ? `<img src="${c.image}" loading="lazy">` : `<div class="ph">?</div>`}
        <div class="cand-body">
          <div class="cand-title">${esc(charDisplayName(c))}${c.name && charDisplayName(c) !== c.name ? ` <span class="muted" style="font-weight:400">${esc(c.name)}</span>` : ''}</div>
          <div class="cand-sub"><span class="mono">${esc(c.id)}</span>
            ${(c.vns || []).slice(0, 3).map((v) => `<span>${esc(v.title)}${v.role ? ' · ' + esc(v.role) : ''}</span>`).join('')}</div>
        </div></div>`).join('') : '<div class="muted" style="font-size:12px;padding:8px">没搜到</div>';
    $$('#fm-chars-list .cand').forEach((el) => el.addEventListener('click', () => {
      const c = list.find((x) => x.id === el.dataset.cid);
      const mainVN = (c.vns || []).find((v) => ['main', 'primary'].includes(v.role)) || (c.vns || [])[0];
      if (isNew && !$('#fm-title').value.trim()) $('#fm-title').value = $('#fm-q').value.trim() || (mainVN && mainVN.title) || '';
      bindChar(mainVN ? mainVN.id : null, c.id, c.name || c.original);
    }));
  });

  $('#fm-bind-manual').addEventListener('click', () => {
    let cid = $('#fm-cid').value.trim();
    let vid = $('#fm-vid').value.trim();
    if (!/^c?\d+$/.test(cid)) return toast('角色 ID 形如 c44768', 'error');
    if (!cid.startsWith('c')) cid = 'c' + cid;
    if (vid && !/^v?\d+$/.test(vid)) return toast('作品 ID 形如 v19073', 'error');
    if (vid && !vid.startsWith('v')) vid = 'v' + vid;
    bindChar(vid || null, cid, charName || cid);
  });

  if (isNew) {
    if (title) doSearchVN();
  } else {
    // 已绑定的卡片：直接用缓存展示当前选择，不联网（避免每次点开都卡 1 秒）
    $('#fm-q').value = f.vnTitle || f.title || '';
    if (f.vnId) {
      showChars({ id: f.vnId }, f.charId);
      $('#fm-vns').innerHTML = '<div class="muted" style="font-size:12px;padding:8px">当前绑定 <span class="mono">'
        + esc(f.vnId) + '</span> · ' + esc(f.vnTitle || f.title) + '；要换作品请点「搜索 VNDB」</div>';
    }
  }
}

/* ================= 图墙补图 ================= */
function openWallAddModal() {
  const games = S.model.games.filter((g) => g.vnId);
  openModal(`
    <div class="modal-head"><h3>从 VNDB 补立绘</h3><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <p class="muted" style="font-size:12px;margin-bottom:10px">选择一部作品，把它所有主线女角色的立绘按 VNDB 发色标签追加到第 3 张表对应分区。</p>
      <div class="field"><label>作品</label>
        <select class="select" id="wa-game">
          ${games.map((g) => `<option value="${esc(g.vnId)}">${esc(g.name)} · ${esc(g.vnId)}</option>`).join('')}
        </select>
      </div>
    </div>
    <div class="modal-foot">
      <button class="btn" data-close>取消</button>
      <button class="btn primary" id="wa-go">开始补图</button>
    </div>`, {});
  $$('[data-close]', $('#modal')).forEach((b) => b.addEventListener('click', closeModal));
  $('#wa-go').addEventListener('click', async () => {
    const vnId = $('#wa-game').value;
    loading(true, '抓取立绘并写入…');
    const r = await guard(() => API.invoke('wall:appendForGame', { vnId }));
    loading(false);
    if (r && r.ok) { closeModal(); toast(`已追加 ${r.added} 张立绘`, 'ok'); }
  });
}

/* ================= 从作品详情直接选 / 改最喜爱女主 ================= */
async function openFavPickerForGame(g) {
  if (!g.vnId) return toast('这部作品还没绑定 VNDB，先在匹配管理里绑定', 'error');
  openModal('<div class="modal-head"><h3>选择最喜爱女主</h3><span class="chip">' + esc(g.name) + '</span>'
    + '<span class="spacer"></span><button class="icon-btn" data-close>' + IC.close + '</button></div>'
    + '<div class="modal-body"><p class="muted" style="font-size:12px;margin-bottom:8px">'
    + '来自 VNDB 的本作主线女角色；选中后会写入表格第二张表。</p>'
    + '<div id="fp-chars" class="char-pick"><span class="muted" style="font-size:12px">读取中…</span></div></div>', { wide: true });
  const modal = $('#modal');
  $$('[data-close]', modal).forEach((b) => b.addEventListener('click', closeModal));
  const chars = await guard(() => API.invoke('vndb:primaryFemale', { vnId: g.vnId }));
  if (!chars) return;
  if (!chars.length) { $('#fp-chars').innerHTML = '<span class="muted" style="font-size:12px">该作没有主线女角色</span>'; return; }
  const fav = favoriteOfGame(g);
  $('#fp-chars').innerHTML = chars.map((c) => '<div class="char-cell' + (fav && fav.charId === c.id ? ' on' : '')
    + '" data-cid="' + esc(c.id) + '" data-cname="' + esc(charDisplayName(c)) + '">'
    + (c.img ? '<img src="' + c.img + '" loading="lazy">' : '<div style="height:118px;border-radius:7px;background:#eef0f7;display:grid;place-items:center;color:#b9bed0">?</div>')
    + '<div class="n">' + esc(c.name || c.original) + '</div>'
    + '<div class="s">' + esc((c.va || []).map((x) => vaName(x)).join('/') || '—') + '</div></div>').join('');
  $$('#fp-chars .char-cell').forEach((cell) => cell.addEventListener('click', async () => {
    const cid = cell.dataset.cid, cname = cell.dataset.cname;
    $$('#fp-chars .char-cell').forEach((x) => x.classList.remove('on'));
    cell.classList.add('on');
    loading(true, '写入中…');
    const r = await guard(() => (fav
      ? API.invoke('favorite:rebind', { index: fav.index, vnId: g.vnId, charId: cid, displayName: cname })
      : API.invoke('favorite:create', { title: g.name, charName: cname, vnId: g.vnId, charId: cid })));
    loading(false);
    if (r) { closeModal(); toast((fav ? '已改为 ' : '已设为 ') + cname, 'ok'); }
  }));
}

/* ================= 更新提示弹窗 ================= */
function openUpdateModal(r, manual) {
  const sizeMB = r.size ? (r.size / 1024 / 1024).toFixed(1) + ' MB' : '';
  const notes = String(r.notes || '')
    .split('\n')
    .filter((l) => l.trim() && !l.startsWith('#'))
    .slice(0, 8)
    .map((l) => `<li>${esc(l.replace(/^[-*]\s*/, '').replace(/\*\*/g, ''))}</li>`)
    .join('');
  openModal(`<div class="modal-head"><h3>发现新版本 v${esc(r.latest)}</h3><span class="spacer"></span>
      <button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div class="upd-row">
        <span class="chip">当前 v${esc(r.current)}</span>
        <span class="chip good">最新 v${esc(r.latest)}</span>
        ${sizeMB ? `<span class="chip">${sizeMB}</span>` : ''}
      </div>
      ${notes ? `<div class="upd-notes"><div class="upd-notes-title">更新内容</div><ul>${notes}</ul></div>` : ''}
      <p class="muted" style="font-size:12px;margin-top:12px">
        点「立即更新」会自动下载安装包并启动安装程序（静默安装，装完请重新打开 SanaSta），
        你的表格与数据不会被动过。</p>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:16px">
        <button class="btn" id="upd-later">稍后</button>
        <button class="btn primary" id="upd-now">立即更新</button>
      </div>
      <div id="upd-progress" class="bi-progress" hidden></div>
    </div>`, {});
  $$('[data-close]').forEach((b) => b.addEventListener('click', closeModal));
  $('#upd-later').addEventListener('click', () => {
    S.snoozeVersion = r.latest;
    closeModal();
    toast('已跳过 v' + r.latest + '，下次启动仍会提示', 'ok');
  });
  $('#upd-now').addEventListener('click', async () => {
    const btn = $('#upd-now');
    btn.disabled = true; btn.textContent = '下载中…';
    const bar = $('#upd-progress');
    bar.hidden = false; bar.textContent = '正在下载安装包，请稍候…';
    try {
      const res = await API.invoke('update:install', { url: r.url });
      bar.textContent = '已启动安装程序，SanaSta 即将退出并自动更新…';
      toast('正在安装 v' + r.latest + '，程序随后会退出', 'ok');
      void res;
    } catch (e) {
      btn.disabled = false; btn.textContent = '立即更新';
      bar.hidden = true;
      toast('更新失败：' + e, 'error');
    }
  });
}



