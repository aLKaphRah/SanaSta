'use strict';
const path = require('path');
const fs = require('fs');
const electron = require('electron');
const { app, BrowserWindow, ipcMain, dialog, shell, protocol, Menu } = electron;
// 固定数据目录名（不受 package name / productName 影响）
app.setPath('userData', path.join(app.getPath('appData'), 'SanaSta'));
// 旧版(GalStats)数据目录迁移：把配置/缓存/映射/备份/图片搬过来
(function migrateOldData() {
  try {
    const legacy = path.join(app.getPath('appData'), 'GalStats');
    const fresh = app.getPath('userData');
    if (!fs.existsSync(legacy) || legacy === fresh) return;
    const freshHasData = fs.existsSync(path.join(fresh, 'mapping.json'));
    if (freshHasData) return;
    fs.mkdirSync(fresh, { recursive: true });
    for (const item of ['config.json', 'cache.json', 'mapping.json', 'backups', 'images']) {
      const src = path.join(legacy, item);
      if (fs.existsSync(src)) fs.cpSync(src, path.join(fresh, item), { recursive: true, force: false });
    }
    fs.writeFileSync(path.join(fresh, '.migrated-from-GalStats'), new Date().toISOString());
    console.log('[migrate] 已从旧 GalStats 目录迁移数据');
  } catch (e) { console.error('[migrate] 失败:', e.message); }
})();
// Chromium 自身的缓存/配置也放进 chromium 子目录，避免和业务数据混在一起
try { app.setPath('sessionData', path.join(app.getPath('userData'), 'chromium')); } catch (e) { console.error('[sessionData]', e.message); }
const { Store } = require('./store');
const { Vndb, hairColorOf, detectExt } = require('./vndb');
const { readXlsx, parseGames, parseFavorites, parseWall, collectCellImages, computeTotal, WEIGHTS, HAIR_ROWS,
  DIMS, DEFAULT_WEIGHTS, DEFAULT_SCALES, weightMeta } = require('./model');
const { Patcher } = require('./patcher');
const { buildStats, isMainFemale } = require('./stats');
const { imageSize } = require('./xlsx');

protocol.registerSchemesAsPrivileged([
  { scheme: 'galimg', privileges: { standard: true, secure: true, supportFetchAPI: true, bypassCSP: true } },
]);

let win = null;
let store = null;
let vndb = null;
let lastModel = null;
let lastWriteAt = 0;
let watcher = null;
let watcherTimer = null;
let refreshing = false;
const MIME = { jpg: 'image/jpeg', jpeg: 'image/jpeg', png: 'image/png', webp: 'image/webp', gif: 'image/gif' };

/* ------------------------------------------------------------------ */
/* 模型加载                                                            */
/* ------------------------------------------------------------------ */
function xlsxPath() { return store.config.xlsxPath; }
function lockPath() {
  const p = xlsxPath();
  return path.join(path.dirname(p), '~$' + path.basename(p));
}
let _procCache = { at: 0, running: false };
/** 是否有 WPS / Excel 进程在跑（用于区分"真占用"和"残留锁文件"） */
function officeRunning() {
  if (Date.now() - _procCache.at < 5000) return _procCache.running;
  let running = false;
  try {
    const out = require('child_process').execSync('tasklist /NH', {
      encoding: 'latin1', windowsHide: true, timeout: 5000,
    }).toLowerCase();
    running = /(^|\s)(wps|et|wpp|excel)\.exe/.test(out);
  } catch (_) { running = true; }
  _procCache = { at: Date.now(), running };
  return running;
}
/**
 * 表格是否被占用：锁文件存在 + 确实有 Office 进程 + 锁文件不算太旧（4 小时内）
 * 太旧的锁文件是 WPS 崩溃残留，不应阻挡写入。
 */
function isLocked() {
  try {
    const lp = lockPath();
    if (!fs.existsSync(lp)) return false;
    if (!officeRunning()) return false;
    const age = Date.now() - fs.statSync(lp).mtimeMs;
    return age < 4 * 3600 * 1000;
  } catch (_) { return false; }
}

function loadModel() {
  const p = xlsxPath();
  if (!fs.existsSync(p)) throw new Error('找不到表格文件：' + p);
  const t0 = Date.now();
  const x = readXlsx(p, { skipMedia: true });
  const names = [store.config.sheetNames.games, store.config.sheetNames.favorites, store.config.sheetNames.wall];
  const rawGames = parseGames(x, names[0], store.config);
  const rawFavs = parseFavorites(x, names[1]);
  const rawWall = parseWall(x, names[2]);

  // 单元格图片：只解压缓存里缺失的那些
  const needed = new Set();
  for (const f of rawFavs) if (f.imageId) needed.add(f.imageId);
  for (const r of rawWall.rows) for (const it of r.items) if (it.imageId) needed.add(it.imageId);
  const missing = [...needed].filter((id) => !store.findImage('cell_' + id));
  if (missing.length) {
    const xf = readXlsx(p);
    const imgs = collectCellImages(xf, new Set(missing));
    for (const [id, buf] of imgs) {
      store.saveImage('cell_' + id, buf, detectExt(buf) || 'jpg');
    }
  }

  // 绑定 VNDB
  const games = rawGames.map((g) => {
    const m = store.gameVn(g.name);
    const vn = m ? store.cachedVN(m.vnId) : null;
    return Object.assign(g, {
      vnId: m ? m.vnId : null,
      vnSource: m ? m.source : null,
      vn: vn ? vnSummary(vn) : null,
      vnPending: !!m && !vn,
      cover: m && vn && vn.thumb ? 'galimg://i/vn_' + m.vnId : null,
    });
  });

  const favorites = rawFavs.map((c) => {
    const m = store.favorite(c.title, c.charName);
    const vn = m && m.vnId ? store.cachedVN(m.vnId) : null;
    let ch = null;
    if (vn && m.charId) ch = (vn.characters || []).find((x2) => x2.id === m.charId) || null;
    return Object.assign(c, {
      charId: m ? m.charId : null,
      vnId: m ? m.vnId : null,
      vnSource: m ? m.source : null,
      displayName: m ? (m.displayName || c.charName) : c.charName,
      vnTitle: vn ? vn.title : null,
      va: ch && vn && vn.va && vn.va[ch.id] ? vn.va[ch.id] : [],
      chObj: ch,
      img: c.imageId ? 'galimg://i/cell_' + c.imageId : (ch && ch.image ? 'galimg://i/char_' + ch.id : null),
    });
  });

  const wall = {
    rows: rawWall.rows.map((r) => ({
      row: r.row, label: r.label,
      items: r.items.map((it) => ({ col: it.col, colLabel: it.colLabel, imageId: it.imageId, img: 'galimg://i/cell_' + it.imageId })),
    })),
  };

  const vnById = new Map();
  for (const [id, vn] of Object.entries(store.cache.vns)) vnById.set(id, vn);

  const stats = buildStats({
    games,
    vnById,
    favorites,
    favChar: (c) => (c.charId && c.vnId ? { vnId: c.vnId, charId: c.charId, displayName: c.displayName } : null),
    vaCountAll: store.config.vaCountAll !== false,
  });

  const pending = [...new Set(games.filter((g) => g.vnPending).map((g) => g.vnId))];
  const model = {
    meta: {
      xlsxPath: p, loadedAt: Date.now(), elapsedMs: Date.now() - t0,
      sheetNames: names, pendingVns: pending.length, isLocked: isLocked(),
      imagesNeeded: needed.size, imagesMissing: missing.length,
      backupCount: store.listBackups().length,
    },
    weights: weightMeta(store.config),
    scales: Object.assign({}, DEFAULT_SCALES, store.config.scales || {}),
    weightSum: weightMeta(store.config).filter((d) => d.weight > 0).reduce((a, d) => a + d.weight, 0),
    games, favorites, wall, stats,
    hairColors: HAIR_ROWS,
    favSlots: (() => { const used = new Set(favorites.map((f) => f.titleRow + ':' + f.titleCol)); return 40 - used.size; })(),
  };
  lastModel = model;
  return model;
}

function vnSummary(vn) {
  return {
    id: vn.id, title: vn.title, alttitle: vn.alttitle, released: vn.released,
    rating: vn.rating, votecount: vn.votecount, length: vn.length,
    developers: (vn.developers || []).map((d) => d.name),
    devIds: (vn.developers || []).map((d) => d.id),
  };
}

/* ------------------------------------------------------------------ */
/* 后台补齐 VNDB 数据 + 封面图                                          */
/* ------------------------------------------------------------------ */
async function ensureData(model) {
  if (refreshing) return;
  refreshing = true;
  try {
    const missingVn = [];
    for (const g of model.games) {
      if (g.vnId && !store.cachedVN(g.vnId)) missingVn.push(g.vnId);
    }
    for (const id of [...new Set(missingVn)]) {
      try {
        await vndb.getVN(id);
        send('push:progress', { phase: 'vn', id, left: missingVn.length });
      } catch (e) { console.error('fetch vn fail', id, e.message); }
    }
    // 封面
    const coverJobs = [];
    for (const g of model.games) {
      const vn = g.vnId ? store.cachedVN(g.vnId) : null;
      if (vn && vn.thumb && !store.findImage('vn_' + vn.id)) coverJobs.push(vn);
    }
    for (const vn of coverJobs) {
      try { await vndb.image(vn.thumb, 'vn_' + vn.id); } catch (_) {}
    }
    if (missingVn.length || coverJobs.length) send('push:refresh', { vn: missingVn.length, covers: coverJobs.length });
  } finally { refreshing = false; }
}

/* ------------------------------------------------------------------ */
/* 写回：备份 → 补丁 → 原子替换                                         */
/* ------------------------------------------------------------------ */
function commit(mutator) {
  const p = xlsxPath();
  if (!fs.existsSync(p)) throw new Error('找不到表格文件：' + p);
  if (isLocked()) throw new Error('表格正在 WPS/Excel 中打开，请先保存并关闭后再试（检测到临时锁文件 ' + path.basename(lockPath()) + '）');
  const backup = store.backup(p);
  const patcher = new Patcher(p, store.config);
  const result = mutator(patcher);
  const tmp = p + '.galstats-tmp';
  patcher.save(tmp);
  // 自检：能被重新解析
  try {
    const check = new Patcher(tmp, store.config);
    check.x.readSheet(store.config.sheetNames.games);
  } catch (e) {
    try { fs.unlinkSync(tmp); } catch (_) {}
    throw new Error('写回自检失败，已放弃修改：' + e.message);
  }
  try {
    fs.copyFileSync(tmp, p);
  } catch (e) {
    try { fs.unlinkSync(tmp); } catch (_) {}
    const msg = String(e.code || '') + ' ' + String(e.message || '');
    if (/EBUSY|EPERM|EACCES|EEXIST/i.test(msg)) {
      throw new Error('表格写入失败：文件正被其他程序占用。请在 WPS 中保存并关闭「' + path.basename(p) +
        '」后重试；若确认已关闭，可删除同目录下的 ~$' + path.basename(p) + ' 再试。');
    }
    throw new Error('表格写入失败：' + e.message);
  }
  try { fs.unlinkSync(tmp); } catch (_) {}
  lastWriteAt = Date.now();
  const model = loadModel();
  send('push:model', model);
  return { ok: true, backup, result, model };
}

/* ------------------------------------------------------------------ */
/* IPC                                                                 */
/* ------------------------------------------------------------------ */
function send(channel, payload) {
  if (win && !win.isDestroyed()) win.webContents.send(channel, payload);
}

function registerIpc() {
  ipcMain.handle('app:bootstrap', () => ({
    config: store.config,
    dataDir: store.dir,
    backupDir: store.backupDir,
    xlsxPath: xlsxPath(),
    xlsxExists: fs.existsSync(xlsxPath()),
    isLocked: isLocked(),
    version: app.getVersion(),
  }));

  ipcMain.handle('config:set', (_e, patch) => {
    Object.assign(store.config, patch || {});
    if (patch && patch.xlsxPath) lastModel = null;
    store.saveConfig();
    if (patch && patch.xlsxPath) {
      watchFile();
      return { ok: true, model: loadModel() };
    }
    if (patch && patch.xlsxPath === undefined) {
      // 仅改偏好（如 vaCountAll）→ 重算
      if (lastModel) return { ok: true, model: loadModel() };
    }
    return { ok: true };
  });

  ipcMain.handle('model:load', () => loadModel());

  ipcMain.handle('model:ensure', async () => {
    const model = lastModel || loadModel();
    await ensureData(model);
    return loadModel();
  });

  ipcMain.handle('vndb:search', async (_e, { query, limit }) => {
    return vndb.searchVN(query, limit || 12);
  });

  ipcMain.handle('vndb:vn', async (_e, { vnId, force }) => {
    const vn = await vndb.getVN(vnId, { force });
    return vn;
  });

  ipcMain.handle('vndb:primaryFemale', async (_e, { vnId }) => {
    const vn = await vndb.getVN(vnId);
    const list = (vn.characters || []).filter((c) => isMainFemale(c, vn.id));
    return list.map((c) => ({
      id: c.id, name: c.name, original: c.original, aliases: c.aliases,
      hair: c.hair, hairColor: c.hairColor,
      va: (vn.va && vn.va[c.id]) || [],
      image: c.image,
      img: c.image ? 'galimg://i/char_' + c.id : null,
      role: (c.rel || []).find((r) => r.vn === vn.id)?.role || null,
    }));
  });

  ipcMain.handle('vndb:searchCharacter', async (_e, { query }) => vndb.searchCharacter(query));

  ipcMain.handle('vndb:character', async (_e, { charId }) => vndb.getCharacterVNs(charId));

  ipcMain.handle('img:ensure', async (_e, { url, key }) => {
    if (!url) return null;
    const f = await vndb.image(url, key);
    return f ? 'galimg://i/' + key : null;
  });

  ipcMain.handle('mapping:bindGame', async (_e, { name, vnId }) => {
    const id = String(vnId).trim();
    await vndb.getVN(id); // 校验能取到
    store.setGameVn(name, id, 'manual');
    const model = loadModel();
    send('push:model', model);
    ensureData(model);
    return model;
  });

  ipcMain.handle('mapping:bindFavorite', async (_e, { title, charName, vnId, charId, displayName }) => {
    const cid = String(charId).trim();
    let v = vnId;
    if (!v) {
      const info = await vndb.getCharacterVNs(cid);
      const main = info.vns.find((x) => ['main', 'primary'].includes(x.role)) || info.vns[0];
      if (!main) throw new Error('该角色没有关联作品');
      v = main.id;
    }
    await vndb.getVN(v);
    store.setFavorite(title, charName, v, cid, displayName || charName, 'manual');
    const model = loadModel();
    send('push:model', model);
    return model;
  });

  ipcMain.handle('game:save', (_e, { row, scores, adjust }) => {
    const model = lastModel || loadModel();
    const g = model.games.find((x) => x.row === row);
    if (!g) throw new Error('找不到第 ' + row + ' 行');
    return commit((p) => {
      const total = p.setGameScores(g, scores, adjust);
      return { row, total };
    });
  });

  ipcMain.handle('game:create', async (_e, { name, scores, adjust, vnId, favoriteCharId, addWall }) => {
    const nm = String(name || '').trim();
    if (!nm) throw new Error('作品名不能为空');
    const vn = vnId ? await vndb.getVN(vnId) : null;

    // 预取：最爱女主立绘 + 该作所有主线女角色图（按发色分组）
    let favChar = null, favImg = null, favSize = null;
    if (favoriteCharId && vn) {
      favChar = (vn.characters || []).find((c) => c.id === favoriteCharId) || null;
      if (favChar && favChar.image) {
        favImg = await fetchBuffer(favChar.image);
        if (favImg) favSize = imageSize(favImg);
      }
    }
    const wallGroups = addWall && vn ? await collectWallImages(vn) : null;

    // 映射先登记，写回后的模型才能立刻绑定
    if (vn) store.setGameVn(nm, vn.id, 'manual');
    if (favChar) store.setFavorite(nm, favChar.name || favChar.original || '', vn.id, favChar.id, favChar.name || favChar.original || '', 'manual');

    const res = commit((p) => {
      const added = p.appendGame(nm, scores || {}, adjust || 0);
      let favSlot = null;
      if (favChar) {
        favSlot = p.appendFavoriteCard({
          title: nm, charName: favChar.name || favChar.original || '',
          imageBuf: favImg, imageDesc: favChar.name || '',
          widthPx: favSize && favSize.width, heightPx: favSize && favSize.height,
        });
      }
      let wallAdded = 0;
      if (wallGroups) {
        for (const [leaf, imgs] of wallGroups) wallAdded += p.appendWallImages(leaf, imgs).length;
      }
      return { added, favSlot, wallAdded };
    });
    // 立刻下载新作品的封面等图片，否则前台只能看到破图（重启后才补上）
    try {
      const fresh = loadModel();
      await ensureData(fresh);
      send('push:model', loadModel());
    } catch (e) { console.error('[create] 补齐图片失败', e.message); }
    return { ok: true, row: res.result.added.row, seq: res.result.added.seq, wallAdded: res.result.wallAdded, model: loadModel() };
  });

  ipcMain.handle('favorite:create', async (_e, { title, charName, vnId, charId }) => {
    let ch = null;
    if (charId) ch = await vndb.getCharacterVNs(charId);
    let v = vnId;
    if (!v && ch) {
      const main = ch.vns.find((x) => ['main', 'primary'].includes(x.role)) || ch.vns[0];
      v = main ? main.id : null;
    }
    if (v) await vndb.getVN(v);
    const dispName = ch ? (ch.name || ch.original) : charName;
    let img = null, size = null;
    if (ch && ch.image) { img = await fetchBuffer(ch.image); if (img) size = imageSize(img); }
    store.setFavorite(title, dispName, v, charId, dispName, 'manual');
    const res = commit((p) => p.appendFavoriteCard({
      title, charName: dispName, imageBuf: img, imageDesc: dispName,
      widthPx: size && size.width, heightPx: size && size.height,
    }));
    try {
      const fresh = loadModel();
      await ensureData(fresh);
      send('push:model', loadModel());
    } catch (e) { console.error('[fav-create] 补齐图片失败', e.message); }
    return { ok: true, slot: res.result, model: loadModel() };
  });

  ipcMain.handle('favorite:rename', (_e, { index, name }) => {
    const model = lastModel || loadModel();
    const card = model.favorites.find((c) => c.index === index);
    if (!card) throw new Error('找不到卡片');
    return commit((p) => { p.setFavoriteName(card, name); return { index }; });
  });

  ipcMain.handle('wall:appendForGame', async (_e, { vnId }) => {
    const vn = await vndb.getVN(vnId);
    const groups = await collectWallImages(vn);
    if (!groups.size) throw new Error('该作品没有可用的主线女角色立绘');
    let added = 0;
    const res = commit((p) => {
      for (const [leaf, imgs] of groups) added += p.appendWallImages(leaf, imgs).length;
      return { added };
    });
    return { ok: true, added, model: res.model };
  });

  ipcMain.handle('export:savePng', async (_e, { files, subdir }) => {
    // 自动化测试 / 批量导出时可绕过选择框
    let baseDir = process.env.GALSTATS_EXPORT_DIR || null;
    if (!baseDir) {
      const r = await dialog.showOpenDialog(win, {
        title: '选择图表保存文件夹',
        properties: ['openDirectory', 'createDirectory'],
      });
      if (r.canceled || !r.filePaths.length) return { canceled: true };
      baseDir = r.filePaths[0];
    }
    const dir = path.join(baseDir, subdir || 'SanaSta图表');
    fs.mkdirSync(dir, { recursive: true });
    const saved = [];
    for (const f of files) {
      const b64 = String(f.dataUrl).replace(/^data:image\/\w+;base64,/, '');
      const target = path.join(dir, f.name);
      fs.writeFileSync(target, Buffer.from(b64, 'base64'));
      saved.push(target);
    }
    shell.openPath(dir);
    return { ok: true, dir, saved };
  });

  ipcMain.handle('cache:clear', () => {
    store.cache = { vns: {}, updatedAt: null };
    store.saveCache();
    return { ok: true };
  });

  ipcMain.handle('backup:restore', (_e, { name }) => {
    const p = xlsxPath();
    const src = path.join(store.backupDir, path.basename(name));
    if (!fs.existsSync(src)) throw new Error('备份不存在：' + name);
    if (isLocked()) throw new Error('表格正在 WPS/Excel 中打开，请先关闭');
    store.backup(p);
    fs.copyFileSync(src, p);
    lastWriteAt = Date.now();
    const model = loadModel();
    send('push:model', model);
    return { ok: true, model };
  });

  ipcMain.handle('config:weights', (_e, { weights, scales }) => {
    const w = {}, s = {};
    for (const d of DIMS) {
      const v = Number(weights && weights[d.key]);
      w[d.key] = Number.isFinite(v) ? Math.round(v * 100) / 100 : DEFAULT_WEIGHTS[d.key];
      s[d.key] = Number(scales && scales[d.key]) === 10 ? 10 : 5;
    }
    const hadFile = fs.existsSync(xlsxPath());
    store.config.weights = w;
    store.config.scales = s;
    store.saveConfig();
    if (!hadFile) { const model = loadModel(); return { ok: true, model }; }
    const res = commit((p) => p.applyWeightConfig());
    return { ok: true, result: res.result, model: res.model };
  });

  ipcMain.handle('wall:move', (_e, { imageId, toLabel }) => {
    if (!imageId || !toLabel) throw new Error('参数不完整');
    const res = commit((p) => p.moveWallImage(imageId, toLabel));
    return { ok: true, moved: res.result.moved, model: res.model };
  });

  ipcMain.handle('backup:list', () => store.listBackups());
  ipcMain.handle('dir:open', (_e, { which }) => {
    const p = which === 'backup' ? store.backupDir : which === 'data' ? store.dir : path.dirname(xlsxPath());
    return shell.openPath(p);
  });
  ipcMain.handle('file:openXlsx', () => shell.openPath(xlsxPath()));
  ipcMain.handle('dialog:pickXlsx', async () => {
    const r = await dialog.showOpenDialog(win, {
      title: '选择评分表 xlsx',
      properties: ['openFile'],
      filters: [{ name: 'Excel 表格', extensions: ['xlsx'] }],
    });
    if (r.canceled || !r.filePaths.length) return { canceled: true };
    store.config.xlsxPath = r.filePaths[0];
    store.saveConfig();
    watchFile();
    return { ok: true, model: loadModel() };
  });
}

/* 预取某部作品所有主线女角色图，按发色分组（不写盘） */
async function collectWallImages(vn) {
  const chars = (vn.characters || []).filter((c) => isMainFemale(c, vn.id) && c.image);
  const byColor = new Map();
  for (const c of chars) {
    const color = c.hairColor;
    if (!color) continue;
    const buf = await fetchBuffer(c.image);
    if (!buf) continue;
    const size = imageSize(buf);
    const leaf = color === '灰棕' ? '灰/棕' : color;
    if (!byColor.has(leaf)) byColor.set(leaf, []);
    byColor.get(leaf).push({ buffer: buf, desc: c.name || c.original, widthPx: size.width, heightPx: size.height });
  }
  return byColor;
}

async function fetchBuffer(url) {
  try {
    const r = await fetch(url, {
      headers: { 'User-Agent': 'SanaSta/1.0', Accept: 'image/jpeg,image/png,image/*;q=0.8' },
      signal: AbortSignal.timeout(25000),
    });
    if (!r.ok) return null;
    return Buffer.from(await r.arrayBuffer());
  } catch (_) { return null; }
}

/* ------------------------------------------------------------------ */
/* 文件监听                                                            */
/* ------------------------------------------------------------------ */
function watchFile() {
  if (watcher) { try { watcher.close(); } catch (_) {} watcher = null; }
  const p = xlsxPath();
  const dir = path.dirname(p);
  const base = path.basename(p);
  try {
    watcher = fs.watch(dir, { persistent: true }, (_ev, filename) => {
      if (!filename) return;
      if (String(filename).toLowerCase() !== base.toLowerCase()) return;
      if (Date.now() - lastWriteAt < 2500) return; // 自己写的
      clearTimeout(watcherTimer);
      watcherTimer = setTimeout(() => {
        try {
          const model = loadModel();
          send('push:model', model);
          send('push:external', { at: Date.now() });
        } catch (e) { console.error('reload fail', e.message); }
      }, 700);
    });
  } catch (e) { console.error('watch fail', e.message); }
}

/* ------------------------------------------------------------------ */
/* 协议：图片                                                          */
/* ------------------------------------------------------------------ */
function registerProtocol() {
  protocol.handle('galimg', async (req) => {
    try {
      const u = new URL(req.url);
      const key = decodeURIComponent(u.pathname.replace(/^\//, ''));
      const p = store.findImage(key);
      if (!p) return new Response('404', { status: 404 });
      const ext = path.extname(p).slice(1).toLowerCase();
      const data = fs.readFileSync(p);
      return new Response(data, { headers: { 'Content-Type': MIME[ext] || 'application/octet-stream' } });
    } catch (e) {
      return new Response('err', { status: 500 });
    }
  });
}


/* ------------------------------------------------------------------ */
/* 开发自测（GALSTATS_SELFTEST=1 时执行，跑完即退出）                    */
/* ------------------------------------------------------------------ */
async function selfTest() {
  const out = (s) => console.log('[selftest]', s);
  const orig = store.config.xlsxPath;
  const tmp = 'C:\\dsh\\.tmp\\galstats_selftest.xlsx';
  const fsx = require('fs');
  fsx.mkdirSync(require('path').dirname(tmp), { recursive: true });
  fsx.copyFileSync(orig, tmp);
  store.config.xlsxPath = tmp;
  store.saveConfig();
  try {
    let model = loadModel();
    out('载入 ' + model.games.length + ' 部 / ' + model.favorites.length + ' 张卡片');
    const g0 = model.games[0];
    const r1 = commit((p) => ({ total: p.setGameScores(g0, Object.assign({}, g0.scores, { plot: 9 }), g0.adjust) }));
    out('改分 -> 总评 ' + r1.result.total + ' 备份=' + !!r1.backup);
    model = loadModel();
    if (Math.abs(model.games[0].total - r1.result.total) > 1e-6) throw new Error('改分后总评不一致');

    const r2 = commit((p) => p.appendGame('自测作品 A', { plot: 8, art: 9, character: 4, music: 4, voice: 5, sugar: 3, system: 4, sleep: 1 }, 0.15));
    out('新建作品 -> 行 ' + r2.result.row + ' 序号 ' + r2.result.seq + ' 总评 ' + r2.result.total);
    model = loadModel();
    if (model.games.length !== 52) throw new Error('新建后作品数应为 52，实际 ' + model.games.length);
    const last = model.games[model.games.length - 1];
    if (last.name !== '自测作品 A') throw new Error('新建作品名不对: ' + last.name);

    // 图墙：用缓存里的 v19073 追加立绘
    const vn = store.cachedVN('v19073');
    const groups = await collectWallImages(vn);
    let wallAdded = 0;
    const r3 = commit((p) => {
      for (const [leaf, imgs] of groups) wallAdded += p.appendWallImages(leaf, imgs).length;
      return { wallAdded };
    });
    out('图墙追加 ' + wallAdded + ' 张（分组 ' + groups.size + '）');
    model = loadModel();
    const wallTotal = model.wall.rows.reduce((a, r) => a + r.items.length, 0);
    out('图墙现有 ' + wallTotal + ' 张');

    // 女主卡片
    const r4 = commit((p) => p.appendFavoriteCard({ title: '自测作品 A', charName: '自测女主', imageBuf: null }));
    out('新建女主卡片 -> 第 ' + r4.result.titleRow + ' 行 / ' + r4.result.titleCol + ' 列');
    model = loadModel();
    if (model.favorites.length !== 38) throw new Error('女主卡片数应为 38，实际 ' + model.favorites.length);

    out('全部通过 ✓');
  } catch (e) {
    console.error('[selftest] 失败:', e.message);
    process.exitCode = 1;
  } finally {
    store.config.xlsxPath = orig;
    store.saveConfig();
  }
}

/* ------------------------------------------------------------------ */
/* 启动                                                               */
/* ------------------------------------------------------------------ */
function createWindow() {
  win = new BrowserWindow({
    width: Number(process.env.GALSTATS_WIN_W || 1440), height: Number(process.env.GALSTATS_WIN_H || 920), minWidth: 1120, minHeight: 720,
    backgroundColor: '#f6f7f9',
    title: 'SanaSta · Galgame 游玩数据统计',
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      spellcheck: false,
      backgroundThrottling: false,
    },
  });
  win.loadFile(path.join(__dirname, '..', 'renderer', 'index.html'));
  win.webContents.on('console-message', (...args) => {
    const ev = args[0] || {};
    const level = typeof ev.level !== 'undefined' ? ev.level : args[1];
    const message = typeof ev.message !== 'undefined' ? ev.message : args[2];
    console.log('[renderer:' + level + ']', message);
  });
  win.webContents.on('render-process-gone', (_e, d) => console.error('[renderer gone]', JSON.stringify(d)));
  win.webContents.on('did-fail-load', (_e, code, desc) => console.error('[did-fail-load]', code, desc));
  win.once('ready-to-show', () => {
    if (process.env.GALSTATS_SHOT) {
      // 截图模式：可见但透明，保证 Chromium 正常绘制
      win.showInactive();
      setTimeout(() => { try { win.setOpacity(0); } catch (_) {} }, 300);
    } else win.show();
  });
  if (process.env.GALSTATS_SHOT) {
    win.webContents.once('did-finish-load', () => {
      setTimeout(async () => {
        const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
        try {
          win.webContents.debugger.attach('1.3');
          const pages = (process.env.GALSTATS_PAGES || process.env.GALSTATS_PAGE || '')
            .split(',').map((s) => s.trim()).filter(Boolean);
          const base = process.env.GALSTATS_SHOT;
          if (!pages.length) pages.push('');
          for (const page of pages) {
            if (page) {
              const res = await win.webContents.executeJavaScript(
                "(()=>{const b=document.querySelector('.nav-item[data-page=\"" + page + "\"]');if(b)b.click();" +
                "return document.querySelector('.nav-item.active')?document.querySelector('.nav-item.active').dataset.page:'none'})()");
              console.log('[shot] nav ->', page, 'active=', res);
            }
            if (process.env.GALSTATS_SCROLL) {
              await win.webContents.executeJavaScript("(()=>{const p=document.getElementById('page');if(p){p.scrollTop=" + Number(process.env.GALSTATS_SCROLL) + ";}return 1})()");
              await sleep(600);
            }
            if (process.env.GALSTATS_JS) {
              const r = await win.webContents.executeJavaScript(process.env.GALSTATS_JS);
              console.log('[shot] js ->', String(r).slice(0, 120));
              await sleep(900);
            }
            await sleep(Number(process.env.GALSTATS_WAIT || 1200));
            const out = (page ? base.replace(/\.png$/i, '_' + page + '.png') : base).replace(/\.png$/i, (process.env.GALSTATS_SCROLL ? '_s' + process.env.GALSTATS_SCROLL : '') + '.png');
            const shot = await win.webContents.debugger.sendCommand('Page.captureScreenshot', {
              format: 'png', fromSurface: true, captureBeyondViewport: true,
            });
            fs.writeFileSync(out, Buffer.from(shot.data, 'base64'));
            console.log('[shot] saved', out);
          }
          win.webContents.debugger.detach();
        } catch (e) { console.error('[shot] fail', e.message); }
        app.quit();
      }, Number(process.env.GALSTATS_SHOT_DELAY || 8000));
    });
  }
  win.webContents.setWindowOpenHandler(({ url }) => { shell.openExternal(url); return { action: 'deny' }; });
}

app.whenReady().then(() => {
  store = new Store();
  vndb = new Vndb(store);
  registerProtocol();
  registerIpc();
  Menu.setApplicationMenu(null);
  createWindow();
  watchFile();
  if (process.env.GALSTATS_SELFTEST) setTimeout(() => selfTest().then(() => app.quit()), 2500);
  app.on('activate', () => { if (BrowserWindow.getAllWindows().length === 0) createWindow(); });
});

app.on('window-all-closed', () => { if (process.platform !== 'darwin') app.quit(); });
