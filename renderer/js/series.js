'use strict';
/* ================= 系列（v2.6） =================
 * 数据来源：表格第 4 张表「系列」
 *   A 系列名 · B 最喜爱女主（「、」分隔）· C 成员（一行一个，未入库作品写成 名称 (v12345)）
 * 系列内作品默认共用同一位最喜爱女主；设置里可切换"单个 / 多个"。
 */

/** 卡片 / 抽屉上的系列胶囊（关闭系列功能时整个隐藏） */
function seriesChipRow(g) {
  const names = (g && g.series) || [];
  if (!names.length || !seriesEnabled()) return '';
  return `<div class="series-line">${names
    .map((n) => `<span class="series-chip" title="系列：${esc(n)}">${esc(n)}</span>`)
    .join('')}</div>`;
}

/** 模型里的系列 → series:save 需要的数据 */
function seriesPayloadList() {
  return (S.model.series || []).map((s) => ({
    name: s.name,
    favorites: (s.favorites || []).map((f) => ({
      name: f.displayName || f.name,
      charId: f.charId || '',
      vnId: f.vnId || '',
    })),
    members: (s.members || []).map((m) => ({ name: m.name, vnId: m.vnId || '' })),
  }));
}

function sameFav(a, b) {
  if (!a || !b) return false;
  if (a.charId && b.charId) return a.charId === b.charId;
  return (a.name || '') === (b.name || '');
}

/** 表 2 里属于某部作品的女主（先按表格内作品名，再按 VNDB ID） */
function favOfMember(m) {
  const favs = S.model.favorites || [];
  const f =
    favs.find((x) => x.title === m.name) ||
    (m.vnId ? favs.find((x) => x.vnId === m.vnId) : null);
  if (!f) return null;
  return {
    name: f.displayName || f.charName,
    charId: f.charId || '',
    vnId: f.vnId || '',
    img: f.img || null,
    va: f.va || [],
  };
}

/* ================= 系列管理页 ================= */
function renderSeries(root) {
  const m = S.model;
  const list = m.series || [];
  const multi = !!(m.seriesFavMulti || false);
  $('#topbar-actions').innerHTML = `
    <span class="chip">${list.length} 个系列 · ${multi ? '多女主模式' : '单女主模式'}</span>
    <button class="btn primary" id="btn-new-series">＋ 新建系列</button>`;

  if (!list.length) {
    root.innerHTML = `<div class="empty"><h3>还没有系列</h3>
      <p>点右上角「新建系列」，把同一系统的作品收进来（可以只选已在库里的作品，也可以从 VNDB 搜未入库的）</p></div>`;
  } else {
    root.innerHTML = `<div class="series-list">${list.map(seriesBar).join('')}</div>`;
  }
  $('#btn-new-series').addEventListener('click', () => openSeriesEditor(null));
  $$('.series-bar').forEach((el) => el.addEventListener('click', () => {
    const s = (S.model.series || []).find((x) => x.name === el.dataset.name);
    if (s) openSeriesEditor(s);
  }));
}

const SERIES_COVER_LIMIT = 8;

function seriesBar(s) {
  const members = s.members || [];
  const shown = members.slice(0, SERIES_COVER_LIMIT);
  const rest = members.length - shown.length;
  const covers = shown
    .map(
      (m) => `<div class="series-cover" title="${esc(m.name)}${m.inLibrary ? '' : ' · 未入库'}">
        ${m.cover ? `<img src="${m.cover}" loading="lazy" alt="">` : `<div class="ph">${esc((m.name || '?')[0] || '?')}</div>`}
        <div class="series-cover-name">${esc(m.name)}</div>
      </div>`
    )
    .join('');
  const plus = rest > 0 ? `<div class="series-more" title="${esc(
    members.slice(SERIES_COVER_LIMIT).map((x) => x.name).join('、')
  )}">+${rest}</div>` : '';
  const favs = (s.favorites || [])
    .map(
      (f) => `<span class="series-fav" title="${esc((f.va || []).map(vaName).join(' / ') || '声优未知')}">
        ${f.img ? `<img src="${f.img}" alt="">` : '<span class="series-fav-ph">?</span>'}
        <b>${esc(f.displayName || f.name)}</b></span>`
    )
    .join('');
  return `<div class="series-bar" data-name="${esc(s.name)}" title="点击编辑这个系列">
    <div class="series-bar-head">
      <div class="series-name">${esc(s.name)}</div>
      <div class="series-sub">${members.length} 部作品${favs ? ' · 最喜爱女主 ' + favs : ''}</div>
      <span class="spacer"></span>
      <button class="btn small" data-edit="1">编辑</button>
    </div>
    <div class="series-covers">
      ${covers || '<span class="muted" style="font-size:12px">还没有作品，点「编辑」添加</span>'}${plus}
    </div>
  </div>`;
}

/* ================= 二级浮层（不顶掉背后的编辑器） =================
 * 系列编辑器里点「选择女主 / 添加作品」时，不能再用 openModal —— 那会把编辑器整块换掉，
 * 回调回来时 #se-name / #se-members 已经不存在了。这里做一个叠在编辑器之上的小浮层。 */
let __subModal = null;
function openSubModal(html, opts = {}) {
  closeSubModal();
  const wrap = document.createElement('div');
  wrap.className = 'sub-mask';
  wrap.innerHTML = `<div class="modal${opts.wide ? ' wide' : ''}">${html}</div>`;
  document.body.appendChild(wrap);
  __subModal = wrap;
  return wrap.querySelector('.modal');
}
function closeSubModal() {
  if (__subModal) {
    __subModal.remove();
    __subModal = null;
  }
}

/* ================= 通用：是 / 否 弹窗（Promise） =================
 * 返回值：true=是 · false=否 · null=用户直接关掉（叉号 / Esc）= 放弃本次操作 */
function askChoice(title, text, yesLabel, noLabel) {
  return new Promise((resolve) => {
    const modal = openSubModal(`<div class="modal-head"><h3>${esc(title)}</h3><span class="spacer"></span>
        <button class="icon-btn" data-close>${IC.close}</button></div>
      <div class="modal-body"><p class="muted" style="font-size:13px;line-height:1.8;white-space:pre-line">${esc(text)}</p>
        <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:16px">
          <button class="btn" id="ask-no">${esc(noLabel || '否')}</button>
          <button class="btn primary" id="ask-yes">${esc(yesLabel || '是')}</button>
        </div></div>`);
    const done = (v) => {
      try { closeSubModal(); } catch (_) {}
      document.removeEventListener('keydown', onKey);
      resolve(v);
    };
    const onKey = (e) => { if (e.key === 'Escape') done(null); };
    document.addEventListener('keydown', onKey);
    // 叉号 = 取消（不是"否"）：所以这里关掉提示必须放弃整次保存，而不是按"否"处理
    modal.querySelectorAll('[data-close]').forEach((b) => b.addEventListener('click', () => done(null)));
    modal.querySelector('#ask-no').addEventListener('click', () => done(false));
    modal.querySelector('#ask-yes').addEventListener('click', () => done(true));
  });
}

/* ================= 系列编辑器 ================= */
function openSeriesEditor(series) {
  const isNew = !series;
  const originalName = isNew ? '' : series.name;
  let favorites = (isNew ? [] : series.favorites || []).map((f) => ({
    name: f.displayName || f.name,
    charId: f.charId || '',
    vnId: f.vnId || '',
    img: f.img || null,
    va: f.va || [],
  }));
  let members = (isNew ? [] : series.members || []).map((m) => ({
    name: m.name,
    vnId: m.vnId || null,
    inLibrary: !!m.inLibrary,
    cover: m.cover || null,
  }));

  openModal(`
    <div class="modal-head"><h3>${isNew ? '新建系列' : '编辑系列'}</h3>
      <span class="hint">${isNew ? '系列名由你自己起' : esc(originalName)}</span>
      <span class="spacer"></span><button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div class="field"><label>系列名称</label>
        <input class="input" id="se-name" maxlength="60" value="${isNew ? '' : esc(originalName)}" placeholder="例如 千恋*万花系列"></div>

      <div class="section-title" style="margin-top:16px"><h2>最喜爱女主</h2>
        <span class="hint">同系列作品默认共用；可同时选多位（设置里可改默认单个 / 多个）</span></div>
      <div id="se-favs" class="se-favs"></div>
      <div style="margin-top:8px;display:flex;align-items:center;gap:10px;flex-wrap:wrap">
        <button class="btn small" id="se-fav-pick">选择女主…</button>
        <span class="muted" id="se-mode-hint" style="font-size:11.5px"></span>
      </div>

      <div class="section-title" style="margin-top:18px"><h2>系列作品</h2>
        <span class="hint">顺序即横栏里的排列顺序；未入库的作品不会进作品库</span></div>
      <div id="se-members" class="se-members"></div>
      <div style="display:flex;gap:8px;margin-top:10px;flex-wrap:wrap">
        <button class="btn" id="se-add-lib">＋ 从作品库添加</button>
        <button class="btn" id="se-add-vn">＋ 从 VNDB 搜索添加</button>
      </div>
    </div>
    <div class="modal-foot">
      ${isNew ? '' : '<button class="btn danger" id="se-del">删除系列</button>'}
      <button class="btn" data-close>取消</button>
      <button class="btn primary" id="se-save">保存</button>
    </div>`, { wide: true });

  const modal = $('#modal');
  $$('[data-close]', modal).forEach((b) => b.addEventListener('click', closeModal));

  function renderFavs() {
    const el = $('#se-favs');
    if (!favorites.length) {
      el.innerHTML = '<span class="muted" style="font-size:12px">还没有设置；第一次加入作品时会自动采用该作的女主</span>';
    } else {
      el.innerHTML = favorites.map((f, i) => `<span class="se-fav-chip" data-i="${i}">
        ${f.img ? `<img src="${f.img}" alt="">` : '<span class="se-fav-ph">?</span>'}
        <b>${esc(f.name)}</b>
        ${f.va && f.va.length ? `<small>${esc(f.va.map(vaName).join(' / '))}</small>` : ''}
        <button class="se-fav-x" data-del="${i}" title="移除">×</button></span>`).join('');
    }
    $$('#se-favs .se-fav-x').forEach((b) => b.addEventListener('click', () => {
      favorites.splice(Number(b.dataset.del), 1);
      renderFavs();
    }));
    const hint = $('#se-mode-hint');
    if (hint) {
      hint.textContent = favorites.length > 1
        ? `当前：多位女主（${favorites.length} 位）`
        : favorites.length === 1 ? '当前：单个女主' : '';
    }
  }

  function renderMembers() {
    const el = $('#se-members');
    if (!members.length) {
      el.innerHTML = '<div class="muted" style="font-size:12px;padding:6px 2px">还没有作品</div>';
      return;
    }
    el.innerHTML = members.map((m, i) => `<div class="se-member" data-i="${i}">
      <span class="se-idx">${i + 1}</span>
      <div class="se-cover">${m.cover ? `<img src="${m.cover}" alt="">` : `<div class="ph">${esc((m.name || '?')[0] || '?')}</div>`}</div>
      <div class="se-mname"><b>${esc(m.name)}</b>
        ${m.vnId ? `<span class="mono muted">${esc(m.vnId)}</span>` : ''}
        ${m.inLibrary ? '' : '<span class="chip warn">未入库</span>'}</div>
      <button class="icon-btn tiny" data-move="-1" ${i === 0 ? 'disabled' : ''} title="上移">↑</button>
      <button class="icon-btn tiny" data-move="1" ${i === members.length - 1 ? 'disabled' : ''} title="下移">↓</button>
      <button class="icon-btn tiny" data-rm="1" title="从系列里移出">${IC.close}</button>
    </div>`).join('');
    $$('#se-members .se-member').forEach((row) => {
      const i = Number(row.dataset.i);
      $$('[data-move]', row).forEach((b) => b.addEventListener('click', () => {
        const d = Number(b.dataset.move);
        const j = i + d;
        if (j < 0 || j >= members.length) return;
        const t = members[i];
        members[i] = members[j];
        members[j] = t;
        renderMembers();
      }));
      const rm = row.querySelector('[data-rm]');
      if (rm) rm.addEventListener('click', () => { members.splice(i, 1); renderMembers(); });
    });
  }

  renderFavs();
  renderMembers();

  $('#se-fav-pick').addEventListener('click', () => {
    openSeriesFavPicker(members, favorites, (picked) => {
      favorites = picked;
      renderFavs();
    });
  });

  $('#se-add-lib').addEventListener('click', () => {
    openSeriesLibraryPicker(members, (picked) => {
      picked.forEach((p) => {
        if (!members.some((m) => (p.vnId && m.vnId === p.vnId) || (!p.vnId && m.name === p.name))) {
          members.push({ name: p.name, vnId: p.vnId || null, inLibrary: true, cover: p.cover || null });
        }
      });
      renderMembers();
    });
  });

  $('#se-add-vn').addEventListener('click', () => {
    openSeriesVnPicker(async (picked) => {
      for (const p of picked) {
        if (!members.some((m) => (p.vnId && m.vnId === p.vnId) || (!p.vnId && m.name === p.name))) {
          members.push({ name: p.name, vnId: p.vnId || null, inLibrary: false, cover: p.cover || null });
        }
      }
      renderMembers();
    });
  });

  if (!isNew) {
    $('#se-del').addEventListener('click', async () => {
      const yes = await askChoice('删除这个系列？', `「${originalName}」会从表格第 4 张表里移除。\n作品库、女主卡片、图墙都不会受影响。`, '删除', '取消');
      if (!yes) return;
      const list = seriesPayloadList().filter((s) => s.name !== originalName);
      const r = await guard(() => API.invoke('series:save', { rows: list }));
      if (r && r.ok) { closeModal(); toast('已删除系列', 'ok'); }
    });
  }

  $('#se-save').addEventListener('click', async () => {
    const nm = ($('#se-name').value || '').trim();
    if (!nm) return toast('请填写系列名称', 'error');
    if ((S.model.series || []).some((s) => s.name === nm && s.name !== originalName)) {
      return toast('已经有同名系列了，换个名字', 'error');
    }
    if (!members.length) return toast('先往系列里加几部作品', 'error');

    // 1) 系列还没有女主 → 采用第一部有女主的成员作品的女主
    if (!favorites.length) {
      const first = members.map(favOfMember).find(Boolean);
      if (first) favorites = [first];
    }
    let multi = favorites.length > 1;
    let needMulti = false;

    // 2) 单个模式下的冲突检测：成员自己的女主 vs 系列女主
    let inheritTitles = [];
    let fixedTitles = [];
    if (!multi && favorites.length === 1) {
      const F = favorites[0];
      for (const m of members) {
        if (!m.inLibrary) continue;
        const of = favOfMember(m);
        if (!of) { inheritTitles.push(m.name); continue; }
        if (!sameFav(F, of)) fixedTitles.push(m.name);
      }
    }
    if (fixedTitles.length) {
      const diffNames = fixedTitles
        .map((t) => favOfMember({ name: t, inLibrary: true }))
        .filter(Boolean)
        .map((f) => f.name);
      const yes = await askChoice(
        '这个系列是"单个最喜爱女主"',
        `系列女主是「${favorites[0].name}」，但有 ${fixedTitles.length} 部作品的女主不同：${[...new Set(diffNames)].join('、')}。\n\n` +
        `是 → 把系列改成允许多个女主，这些女主都算本系列的最喜爱女主；\n` +
        `否 → 把这些作品的女主统一改成「${favorites[0].name}」。`,
        '是，改为多个',
        '否，统一成系列女主'
      );
      // 直接关掉提示 = 放弃这次保存（不要按"否"继续保存并统一女主）
      if (yes === null) return;
      if (yes) {
        multi = true;
        needMulti = true;
        fixedTitles.forEach((t) => {
          const of = favOfMember({ name: t, inLibrary: true });
          if (of && !favorites.some((f) => sameFav(f, of))) favorites.push(of);
        });
      }
    }

    // 3) 保存系列（全量）
    if (multi && !S.model.seriesFavMulti) {
      // 手动选了多位女主 → 也要把开关切到"允许多个"，否则以后加成员又会按单个弹提示。
      // 放到保存之后再异步落盘：config:set 会重建一次模型，放前面会让编辑器多等一两秒。
      needMulti = true;
    }
    const list = seriesPayloadList();
    const item = {
      name: nm,
      favorites: favorites.map((f) => ({ name: f.name, charId: f.charId || '', vnId: f.vnId || '' })),
      members: members.map((m) => ({ name: m.name, vnId: m.vnId || '' })),
    };
    const idx = list.findIndex((s) => s.name === originalName);
    if (idx >= 0) list[idx] = item; else list.push(item);
    const r = await guard(() => API.invoke('series:save', { rows: list }));
    if (!r || !r.ok) return;

    // 4) 单个模式：把没女主 / 冲突的作品统一成系列女主
    if (!multi && favorites.length === 1) {
      const titles = inheritTitles.concat(fixedTitles);
      if (titles.length) {
        await guard(() => API.invoke('series:applySingleFavorite', { seriesName: nm, titles }));
      }
    }
    // 开关最后异步落盘，不阻塞编辑器关闭
    if (needMulti && !S.model.seriesFavMulti) {
      API.invoke('config:set', { seriesFavMulti: true }).catch(() => {});
    }
    closeModal();
    toast('系列已保存：' + nm, 'ok');
  });
}

/* ================= 从作品库多选添加 ================= */
function openSeriesLibraryPicker(existing, onDone) {
  const games = (S.model.games || []).slice().sort((a, b) => a.seq - b.seq);
  const inSeries = new Set(
    (existing || []).map((m) => (m.vnId ? 'v:' + m.vnId : 'n:' + m.name))
  );
  const chosen = new Set();
  const modal = openSubModal(`
    <div class="modal-head"><h3>从作品库添加</h3><span class="hint">勾选多部后一起加入</span>
      <span class="spacer"></span><button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div class="search-wrap" style="margin-bottom:10px">${IC.search}
        <input class="input" id="sl-q" placeholder="筛选作品名 / 厂商…" style="width:100%"></div>
      <div class="pick-list" id="sl-list"></div>
      <p class="muted" style="font-size:11.5px;margin-top:10px">已在系列里的作品会标灰；可以一次勾多部。</p>
    </div>
    <div class="modal-foot">
      <span class="muted" id="sl-count" style="font-size:12px;margin-right:auto"></span>
      <button class="btn" data-close>取消</button>
      <button class="btn primary" id="sl-ok">加入系列</button>
    </div>`, { wide: true });

  $$('[data-close]', modal).forEach((b) => b.addEventListener('click', closeSubModal));

  const keyOf = (g) => (g.vnId ? 'v:' + g.vnId : 'n:' + g.name);
  function draw() {
    const q = ($('#sl-q').value || '').trim().toLowerCase();
    const list = games.filter((g) => {
      if (!q) return true;
      const dev = ((g.vn && g.vn.developers) || []).join(' ');
      return (g.name || '').toLowerCase().includes(q) || dev.toLowerCase().includes(q);
    });
    $('#sl-list').innerHTML = list.length ? list.map((g) => {
      const k = keyOf(g);
      const already = inSeries.has(k);
      return `<label class="pick-row ${already ? 'already' : ''}">
        <input type="checkbox" data-key="${esc(k)}" ${already ? 'disabled' : ''} ${chosen.has(k) ? 'checked' : ''}>
        <div class="pick-cover">${g.cover ? `<img src="${g.cover}" loading="lazy" alt="">` : `<div class="ph">${esc((g.name || '?')[0] || '?')}</div>`}</div>
        <div class="pick-body"><b>${esc(g.name)}</b>
          <span class="muted"> #${g.seq}${g.vnId ? ' · ' + esc(g.vnId) : ''}${already ? ' · 已在系列' : ''}</span></div>
      </label>`;
    }).join('') : '<div class="muted" style="font-size:12px;padding:8px">没有匹配的作品</div>';
    $$('#sl-list input[type=checkbox]').forEach((cb) => cb.addEventListener('change', () => {
      if (cb.checked) chosen.add(cb.dataset.key); else chosen.delete(cb.dataset.key);
      $('#sl-count').textContent = chosen.size ? '已选 ' + chosen.size + ' 部' : '';
    }));
    $('#sl-count').textContent = chosen.size ? '已选 ' + chosen.size + ' 部' : '';
  }
  draw();
  $('#sl-q').addEventListener('input', debounce(draw, 160));
  $('#sl-ok').addEventListener('click', () => {
    const picked = games.filter((g) => chosen.has(keyOf(g))).map((g) => ({
      name: g.name, vnId: g.vnId || null, cover: g.cover || null,
    }));
    if (!picked.length) return toast('还没勾选作品', 'error');
    closeSubModal();
    onDone(picked);
  });
}

/* ================= 从 VNDB 搜索添加（不进作品库） ================= */
function openSeriesVnPicker(onDone) {
  const modal = openSubModal(`
    <div class="modal-head"><h3>从 VNDB 添加作品</h3>
      <span class="hint">只加入系列，不会加进作品库</span>
      <span class="spacer"></span><button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div style="display:flex;gap:8px">
        <div class="search-wrap" style="flex:1">${IC.search}
          <input class="input" id="sv-q" placeholder="作品名（中/日/英文）" style="width:100%"></div>
        <button class="btn primary" id="sv-search">搜索</button>
      </div>
      <div class="pick-list" id="sv-list" style="margin-top:10px"></div>
      <p class="muted" style="font-size:11.5px;margin-top:10px">可以连续勾选多个作品，最后点「加入系列」。</p>
    </div>
    <div class="modal-foot">
      <span class="muted" id="sv-count" style="font-size:12px;margin-right:auto"></span>
      <button class="btn" data-close>取消</button>
      <button class="btn primary" id="sv-ok">加入系列</button>
    </div>`, { wide: true });

  $$('[data-close]', modal).forEach((b) => b.addEventListener('click', closeSubModal));
  let results = [];
  const chosen = new Set();

  const doSearch = async () => {
    const q = $('#sv-q').value.trim();
    if (!q) return toast('先输入作品名', 'error');
    loading(true, '搜索 VNDB…');
    const list = await guard(() => API.invoke('vndb:search', { query: q, limit: 12 }));
    loading(false);
    if (!list) return;
    results = list;
    draw();
  };
  function draw() {
    $('#sv-list').innerHTML = results.length ? results.map((v) => `
      <label class="pick-row">
        <input type="checkbox" data-id="${esc(v.id)}" ${chosen.has(v.id) ? 'checked' : ''}>
        <div class="pick-cover">${v.thumb ? `<img src="${v.thumb}" loading="lazy" alt="">` : `<div class="ph">?</div>`}</div>
        <div class="pick-body"><b>${esc(vnDisplayName(v))}</b>
          <span class="muted"> ${esc(v.id)}${v.released ? ' · ' + esc(v.released) : ''}${v.rating ? ' · ★ ' + fx(v.rating, 1) : ''}</span></div>
      </label>`).join('')
      : '<div class="muted" style="font-size:12px;padding:8px">没有搜到，换个写法（日文原名 / 英文名）</div>';
    $$('#sv-list input[type=checkbox]').forEach((cb) => cb.addEventListener('change', () => {
      if (cb.checked) chosen.add(cb.dataset.id); else chosen.delete(cb.dataset.id);
      $('#sv-count').textContent = chosen.size ? '已选 ' + chosen.size + ' 部' : '';
    }));
    $('#sv-count').textContent = chosen.size ? '已选 ' + chosen.size + ' 部' : '';
  }
  $('#sv-search').addEventListener('click', doSearch);
  $('#sv-q').addEventListener('keydown', (e) => { if (e.key === 'Enter') doSearch(); });
  $('#sv-ok').addEventListener('click', async () => {
    const picked = results.filter((v) => chosen.has(v.id));
    if (!picked.length) return toast('还没勾选作品', 'error');
    loading(true, '准备封面…', 'searching');
    const out = [];
    try {
      for (const v of picked) {
        let cover = v.thumb || null;
        try {
          const vn = await API.invoke('vndb:vn', { vnId: v.id });
          const url = (vn && (vn.image && vn.image.url)) || (vn && vn.thumb) || v.thumb;
          if (url) cover = await API.invoke('img:ensure', { url, key: 'vn_' + v.id });
        } catch (_) { /* 封面拿不到不影响加入 */ }
        out.push({ name: vnDisplayName(v), vnId: v.id, cover });
      }
    } finally {
      loading(false);
    }
    closeSubModal();
    onDone(out);
  });
}

/* ================= 新建作品后：并入系列（处理共用女主） ================= */
function favOfGameName(title) {
  const f = (S.model.favorites || []).find((x) => x.title === title);
  if (!f) return null;
  return {
    name: f.displayName || f.charName,
    charId: f.charId || '',
    vnId: f.vnId || '',
    img: f.img || null,
    va: f.va || [],
  };
}

/** 只改某个系列的女主列表（其它系列原样带回） */
async function updateSeriesFavs(seriesName, favs) {
  const list = seriesPayloadList();
  const i = list.findIndex((s) => s.name === seriesName);
  if (i < 0) return null;
  list[i].favorites = favs.map((f) => ({ name: f.name, charId: f.charId || '', vnId: f.vnId || '' }));
  return await guard(() => API.invoke('series:save', { rows: list }));
}

/**
 * 新建作品并勾了"加入系列"后调用：处理共用女主
 * picked = { id, name, vnId, img, va } | null（新建时没选女主）
 */
async function attachGameToSeries(seriesName, gameTitle, picked) {
  const s = (S.model.series || []).find((x) => x.name === seriesName);
  if (!s) return;
  const favs = (s.favorites || []).map((f) => ({
    name: f.displayName || f.name,
    charId: f.charId || '',
    vnId: f.vnId || '',
    img: f.img || null,
    va: f.va || [],
  }));
  const pickedFav = picked
    ? { name: picked.name, charId: picked.id || '', vnId: picked.vnId || '', img: picked.img || null, va: picked.va || [] }
    : null;

  // 系列还没有女主 → 采用新作品的女主
  if (!favs.length) {
    const src = pickedFav || favOfGameName(gameTitle);
    if (src) {
      await updateSeriesFavs(seriesName, [src]);
      toast('已把 ' + src.name + ' 设为「' + seriesName + '」的最喜爱女主', 'ok');
    }
    return;
  }

  const multi = !!(S.model.seriesFavMulti || favs.length > 1);
  if (multi) {
    if (pickedFav && !favs.some((f) => sameFav(f, pickedFav))) {
      await updateSeriesFavs(seriesName, favs.concat([pickedFav]));
      toast('已把 ' + pickedFav.name + ' 加入「' + seriesName + '」的女主', 'ok');
    }
    return;
  }

  const F = favs[0];
  // 新作品没选女主 → 继承系列女主
  if (!pickedFav) {
    await guard(() => API.invoke('series:applySingleFavorite', { seriesName, titles: [gameTitle] }));
    toast('已按系列共用女主设为 ' + F.name, 'ok');
    return;
  }
  if (sameFav(F, pickedFav)) return;

  const yes = await askChoice(
    '系列女主不一致',
    `「${seriesName}」目前是"单个最喜爱女主"（${F.name}），新作品选的是 ${pickedFav.name}。\n\n` +
    `是 → 改成允许多个女主，两位都算本系列的最喜爱女主；\n` +
    `否 → 把新作品的女主改成 ${F.name}。`,
    '是，改为多个',
    '否，统一成 ' + F.name
  );
  if (yes === null) return; // 关掉提示 = 不处理
  if (yes) {
    await updateSeriesFavs(seriesName, favs.concat([pickedFav]));
    API.invoke('config:set', { seriesFavMulti: true }).catch(() => {});
  } else {
    await guard(() => API.invoke('series:applySingleFavorite', { seriesName, titles: [gameTitle] }));
    toast('已把该作女主改成 ' + F.name, 'ok');
  }
}

function openSeriesFavPicker(members, selected, onDone) {
  const sel = (selected || []).slice();
  const chosen = new Set(sel.map((f) => (f.charId ? f.charId : 'n:' + f.name)));
  let dynamic = [];
  let loaded = false;

  const modal = openSubModal(`
    <div class="modal-head"><h3>选择最喜爱女主</h3><span class="hint">可以多选</span>
      <span class="spacer"></span><button class="icon-btn" data-close>${IC.close}</button></div>
    <div class="modal-body">
      <div class="section-title"><h2>表 2 已录入的女主</h2><span class="hint">直接勾选即可</span></div>
      <div class="pick-list" id="sf-known"></div>
      <div class="section-title" style="margin-top:16px"><h2>系列作品的主线女角色</h2>
        <span class="hint">从 VNDB 读取（需要联网）</span></div>
      <div style="margin-bottom:8px"><button class="btn small" id="sf-load">读取系列作品的女角色</button>
        <span class="muted" id="sf-load-hint" style="font-size:11.5px;margin-left:8px"></span></div>
      <div class="pick-list" id="sf-dyn"></div>
    </div>
    <div class="modal-foot">
      <span class="muted" id="sf-count" style="font-size:12px;margin-right:auto"></span>
      <button class="btn" data-close>取消</button>
      <button class="btn primary" id="sf-ok">确定</button>
    </div>`, { wide: true });

  $$('[data-close]', modal).forEach((b) => b.addEventListener('click', closeSubModal));

  function candRow(c) {
    const key = c.charId ? c.charId : 'n:' + c.name;
    return `<label class="pick-row">
      <input type="checkbox" data-key="${esc(key)}" ${chosen.has(key) ? 'checked' : ''}>
      <div class="pick-cover">${c.img ? `<img src="${c.img}" loading="lazy" alt="">` : `<div class="ph">${esc((c.name || '?')[0] || '?')}</div>`}</div>
      <div class="pick-body"><b>${esc(c.name)}</b>
        <span class="muted">${(c.va || []).map(vaName).join(' / ') || ''}${c.vnId ? ' · ' + esc(c.vnId) : ''}</span></div>
    </label>`;
  }

  function drawKnown() {
    const favs = S.model.favorites || [];
    const seen = new Set();
    const rows = [];
    favs.forEach((f) => {
      const cid = f.charId || '';
      const key = cid ? cid : 'n:' + (f.displayName || f.charName);
      if (seen.has(key)) return;
      seen.add(key);
      rows.push({
        name: f.displayName || f.charName,
        charId: cid,
        vnId: f.vnId || '',
        img: f.img || null,
        va: f.va || [],
      });
    });
    $('#sf-known').innerHTML = rows.length
      ? rows.map(candRow).join('')
      : '<div class="muted" style="font-size:12px;padding:8px">表 2 还没有绑定女主，可以点下面的按钮从系列作品里读</div>';
    bindChecks();
  }

  function drawDyn() {
    $('#sf-dyn').innerHTML = dynamic.length
      ? dynamic.map(candRow).join('')
      : `<div class="muted" style="font-size:12px;padding:8px">${loaded ? '系列里没有可读的女角色' : '还没读取'}</div>`;
    bindChecks();
  }

  function bindChecks() {
    $$('.pick-row input[type=checkbox]', modal).forEach((cb) => {
      cb.onchange = () => { if (cb.checked) chosen.add(cb.dataset.key); else chosen.delete(cb.dataset.key); updCount(); };
    });
    updCount();
  }
  function updCount() {
    $('#sf-count').textContent = chosen.size ? '已选 ' + chosen.size + ' 位' : '';
  }

  drawKnown();
  drawDyn();

  $('#sf-load').addEventListener('click', async () => {
    const targets = (members || []).filter((m) => m.vnId);
    if (!targets.length) return toast('系列里还没有带 VNDB 绑定的作品', 'error');
    loading(true, '读取女角色…', 'searching');
    const seen = new Set();
    const out = [];
    try {
      for (let i = 0; i < targets.length; i++) {
        const m = targets[i];
        $('#sf-load-hint').textContent = `${i + 1}/${targets.length} ${m.name}`;
        try {
          const chars = await API.invoke('vndb:primaryFemale', { vnId: m.vnId });
          (chars || []).forEach((c) => {
            if (seen.has(c.id)) return;
            seen.add(c.id);
            out.push({
              name: c.displayName || c.name || c.original,
              charId: c.id,
              vnId: m.vnId,
              img: c.img || null,
              va: c.va || [],
            });
          });
        } catch (_) { /* 单个作品失败不影响其它 */ }
      }
    } finally {
      loading(false);
      $('#sf-load-hint').textContent = '';
    }
    dynamic = out;
    loaded = true;
    drawDyn();
  });

  $('#sf-ok').addEventListener('click', () => {
    const all = [];
    const push = (c) => { if (!all.some((x) => sameFav(x, c))) all.push(c); };
    // 之前选中、但既不在表 2 也不在动态列表里的（比如未入库作品的女主）要保留
    sel.forEach((f) => {
      const key = f.charId ? f.charId : 'n:' + f.name;
      if (chosen.has(key)) push(f);
    });
    (S.model.favorites || []).forEach((f) => {
      const key = f.charId ? f.charId : 'n:' + (f.displayName || f.charName);
      if (chosen.has(key)) push({ name: f.displayName || f.charName, charId: f.charId || '', vnId: f.vnId || '', img: f.img || null, va: f.va || [] });
    });
    dynamic.forEach((c) => {
      const key = c.charId ? c.charId : 'n:' + c.name;
      if (chosen.has(key)) push(c);
    });
    closeSubModal();
    onDone(all);
  });
}
