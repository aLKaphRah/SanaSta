'use strict';
/** 配置 / 缓存 / 映射 / 备份 的持久化层（全部 JSON，放在 userData 下） */
const fs = require('fs');
const path = require('path');
const { app } = require('electron');

const DATA_DIR = path.join(app.getPath('userData'));
const DEFAULTS = {
  xlsxPath: 'F:\\Game\\评分表.xlsx',
  backupKeep: 30,
  pageSize: 12,
  sheetNames: { games: '评分表', favorites: '最喜爱女主', wall: '女主统计' },
  vaCountAll: true, // 同一角色多声优时是否全部计入统计
  // 权重（百分比，催眠为负）与分制（5 / 10）。系数 = 权重% / (10 × 分制)
  weights: { plot: 32, art: 17, character: 16, music: 15, voice: 10, sugar: 6, system: 4, sleep: -15 },
  scales: { plot: 10, art: 10, character: 5, music: 5, voice: 5, sugar: 5, system: 5, sleep: 5 },
};

function ensureDir(p) { fs.mkdirSync(p, { recursive: true }); }

class Store {
  constructor() {
    ensureDir(DATA_DIR);
    this.dir = DATA_DIR;
    this.backupDir = path.join(DATA_DIR, 'backups');
    // 图片缓存单独放在 cache/images 子目录，便于查看/清理体积
    this.imageDir = path.join(DATA_DIR, 'cache', 'images');
    this.exportDir = path.join(DATA_DIR, 'exports');
    ensureDir(this.backupDir);
    ensureDir(this.imageDir);
    // 旧位置 %APPDATA%\SanaSta\images 迁移
    try {
      const legacyImg = path.join(DATA_DIR, 'images');
      if (fs.existsSync(legacyImg)) {
        for (const f of fs.readdirSync(legacyImg)) {
          const dst = path.join(this.imageDir, f);
          if (!fs.existsSync(dst)) fs.copyFileSync(path.join(legacyImg, f), dst);
        }
        fs.rmSync(legacyImg, { recursive: true, force: true });
        console.log('[migrate] 图片缓存已移动到 cache/images');
      }
    } catch (e) { console.error('[migrate images]', e.message); }
    this.config = this._load('config.json', DEFAULTS, /*merge*/ true);
    this.cache = this._load('cache.json', { vns: {}, updatedAt: null }, true);
    this.mapping = this._load('mapping.json', { version: 1, games: {}, favorites: {} }, true);
    this._seedOnce();
  }

  /** 首次运行：把随包附带的 VNDB 缓存与名称映射灌进来，避免首次启动就要抓 51 部作品 */
  _seedOnce() {
    const seedDir = path.join(app.getAppPath(), 'seed');
    try {
      if (!Object.keys(this.cache.vns || {}).length) {
        const p = path.join(seedDir, 'cache.json');
        if (fs.existsSync(p)) {
          const seed = JSON.parse(fs.readFileSync(p, 'utf8'));
          if (seed && seed.vns) {
            this.cache = seed;
            this.saveCache();
            console.log('[seed] 导入 VNDB 缓存', Object.keys(seed.vns).length, '部');
          }
        }
      }
    } catch (e) { console.error('seed cache fail', e.message); }
    try {
      const empty = !Object.keys(this.mapping.games || {}).length && !Object.keys(this.mapping.favorites || {}).length;
      if (empty) {
        const p = path.join(seedDir, 'mapping.json');
        if (fs.existsSync(p)) {
          const seed = JSON.parse(fs.readFileSync(p, 'utf8'));
          if (seed && seed.games) {
            this.mapping = seed;
            this.saveMapping();
            console.log('[seed] 导入名称映射', Object.keys(seed.games).length, '作 /', Object.keys(seed.favorites || {}).length, '女主');
          }
        }
      }
    } catch (e) { console.error('seed mapping fail', e.message); }
  }

  _load(name, def, merge) {
    const p = path.join(DATA_DIR, name);
    try {
      if (fs.existsSync(p)) {
        const raw = JSON.parse(fs.readFileSync(p, 'utf8'));
        return merge ? Object.assign(structuredClone(def), raw) : raw;
      }
    } catch (e) {
      console.error('load fail', name, e.message);
    }
    return structuredClone(def);
  }
  saveConfig() { fs.writeFileSync(path.join(DATA_DIR, 'config.json'), JSON.stringify(this.config, null, 2)); }
  saveCache() { fs.writeFileSync(path.join(DATA_DIR, 'cache.json'), JSON.stringify(this.cache)); }
  saveMapping() { fs.writeFileSync(path.join(DATA_DIR, 'mapping.json'), JSON.stringify(this.mapping, null, 2)); }

  /* ---------- 映射 ---------- */
  gameVn(name) {
    const m = this.mapping.games[name];
    return m && m.vnId ? m : null;
  }
  setGameVn(name, vnId, source) {
    this.mapping.games[name] = { vnId, source: source || 'manual', at: Date.now() };
    this.saveMapping();
  }
  favoriteKey(title, charName) { return `${title}||${charName}`; }
  favorite(title, charName) {
    const m = this.mapping.favorites[this.favoriteKey(title, charName)];
    return m && m.charId ? m : null;
  }
  setFavorite(title, charName, vnId, charId, displayName, source) {
    this.mapping.favorites[this.favoriteKey(title, charName)] = {
      vnId, charId, displayName: displayName || charName, source: source || 'manual', at: Date.now(),
    };
    this.saveMapping();
  }

  /* ---------- VNDB 缓存 ---------- */
  cachedVN(vnId) { return this.cache.vns[vnId] || null; }
  putVN(vn) {
    this.cache.vns[vn.id] = Object.assign({}, this.cache.vns[vn.id], vn, { _at: Date.now() });
    this.cache.updatedAt = new Date().toISOString();
  }

  /* ---------- 图片缓存 ---------- */
  imagePath(key, ext) { return path.join(this.imageDir, `${key}.${ext}`); }
  findImage(key) {
    for (const ext of ['jpg', 'jpeg', 'png', 'webp', 'gif']) {
      const p = this.imagePath(key, ext);
      if (fs.existsSync(p)) return p;
    }
    return null;
  }
  saveImage(key, buf, ext) {
    const p = this.imagePath(key, ext);
    fs.writeFileSync(p, buf);
    return p;
  }

  /* ---------- 备份 ---------- */
  backup(file) {
    if (!fs.existsSync(file)) return null;
    const stamp = new Date().toISOString().replace(/[-:T]/g, '').slice(0, 14);
    const base = path.basename(file, path.extname(file));
    const dest = path.join(this.backupDir, `${base}_${stamp}${path.extname(file)}`);
    fs.copyFileSync(file, dest);
    this._pruneBackups(base);
    return dest;
  }
  _pruneBackups(base) {
    const keep = Math.max(1, this.config.backupKeep || 30);
    const files = fs.readdirSync(this.backupDir)
      .filter((f) => f.startsWith(base + '_') && f.endsWith('.xlsx'))
      .map((f) => ({ f, t: fs.statSync(path.join(this.backupDir, f)).mtimeMs }))
      .sort((a, b) => b.t - a.t);
    for (const x of files.slice(keep)) {
      try { fs.unlinkSync(path.join(this.backupDir, x.f)); } catch (_) {}
    }
  }
  listBackups() {
    if (!fs.existsSync(this.backupDir)) return [];
    return fs.readdirSync(this.backupDir)
      .filter((f) => f.endsWith('.xlsx'))
      .map((f) => ({ name: f, size: fs.statSync(path.join(this.backupDir, f)).size, mtime: fs.statSync(path.join(this.backupDir, f)).mtimeMs }))
      .sort((a, b) => b.mtime - a.mtime);
  }
}

module.exports = { Store, DATA_DIR, DEFAULTS };
