'use strict';
/** VNDB Kana API 客户端：限速、重试、缓存、图片下载 */
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');

const BASE = 'https://api.vndb.org/kana';
const UA = 'SanaSta/1.0 (1019791758@qq.com)';

class Vndb {
  constructor(store) {
    this.store = store;
    this.queue = Promise.resolve();
    this.lastAt = 0;
    this.minGapMs = 360;
    this.stats = { requests: 0, cacheHits: 0 };
  }

  _throttle() {
    const now = Date.now();
    const wait = Math.max(0, this.lastAt + this.minGapMs - now);
    this.lastAt = Math.max(now, this.lastAt + this.minGapMs);
    return wait ? new Promise((r) => setTimeout(r, wait)) : Promise.resolve();
  }

  async _post(endpoint, payload, retry = 0) {
    await this._throttle();
    this.stats.requests++;
    let res;
    try {
      res = await fetch(`${BASE}/${endpoint}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json', 'User-Agent': UA },
        body: JSON.stringify(payload),
        signal: AbortSignal.timeout(25000),
      });
    } catch (e) {
      if (retry < 2) { await sleep(1200 * (retry + 1)); return this._post(endpoint, payload, retry + 1); }
      throw new Error('VNDB 连接失败: ' + e.message);
    }
    if (res.status === 429) {
      if (retry < 4) {
        const ra = parseInt(res.headers.get('retry-after') || '0', 10);
        await sleep(Math.max(3000, ra * 1000 || 6000));
        return this._post(endpoint, payload, retry + 1);
      }
      throw new Error('VNDB 请求过于频繁，请稍后再试');
    }
    if (!res.ok) {
      const body = await res.text().catch(() => '');
      throw new Error(`VNDB ${res.status}: ${body.slice(0, 300)}`);
    }
    const json = await res.json();
    return json.results || [];
  }

  /* ---------------- 搜索 ---------------- */
  async searchVN(query, limit = 12) {
    const q = String(query || '').trim();
    if (!q) return [];
    const fields = 'id,title,alttitle,titles.title,titles.lang,titles.main,released,rating,votecount,image.url,image.thumbnail,developers.name,length';
    let results = [];
    try {
      results = await this._post('vn', { filters: ['search', '=', q], fields, results: limit, sort: 'searchrank' });
    } catch (e) {
      // 搜索词含特殊字符时 VNDB 会 400，回退到去掉装饰后缀再试
      const fallback = q.replace(/[*！!~～]+$/g, '').trim();
      if (fallback && fallback !== q) {
        results = await this._post('vn', { filters: ['search', '=', fallback], fields, results: limit, sort: 'searchrank' });
      } else throw e;
    }
    return results.map(normalizeVN);
  }

  async getVN(vnId, opts = {}) {
    const id = normalizeId(vnId, 'v');
    if (!opts.force) {
      const c = this.store.cachedVN(id);
      if (c && c.characters && (!opts.maxAgeMs || Date.now() - (c._at || 0) < opts.maxAgeMs)) {
        this.stats.cacheHits++;
        return c;
      }
    }
    const vn = await this.fetchVNFull(id);
    this.store.putVN(vn);
    this.store.saveCache();
    return vn;
  }

  async fetchVNFull(vnId) {
    const fields = 'id,title,alttitle,titles.title,titles.lang,titles.main,released,rating,votecount,image.url,image.thumbnail,developers.id,developers.name,length,length_minutes,description,va.character.id,va.staff.id,va.staff.name,va.staff.original';
    const vnRes = await this._post('vn', { filters: ['id', '=', vnId], fields, results: 1 });
    if (!vnRes.length) throw new Error('VNDB 上找不到 ' + vnId);
    const vn = vnRes[0];
    const chars = await this.fetchCharacters(vnId);
    const va = {};
    for (const e of (vn.va || [])) {
      const cid = e.character && e.character.id;
      const sid = e.staff && e.staff.id;
      if (!cid || !sid) continue;
      (va[cid] = va[cid] || []).push({ id: sid, name: e.staff.name, original: e.staff.original || null });
    }
    return Object.assign(normalizeVN(vn), { va, characters: chars.map(normalizeChar), _at: Date.now() });
  }

  async fetchCharacters(vnId) {
    const fields = 'id,name,original,aliases,sex,image.url,traits.name,traits.group_name,vns.role,vns.spoiler,vns.id';
    const out = [];
    for (let page = 1; page <= 3; page++) {
      const r = await this._post('character', {
        filters: ['and', ['vn', '=', ['id', '=', vnId]], ['sex', '=', 'f']],
        fields, results: 100, page,
      });
      out.push(...r);
      if (r.length < 100) break;
    }
    return out;
  }

  /** 角色搜索（用于手动绑定女主） */
  async searchCharacter(query, limit = 12) {
    const q = String(query || '').trim();
    if (!q) return [];
    const fields = 'id,name,original,aliases,sex,image.url,vns.id,vns.title,vns.role';
    const results = await this._post('character', { filters: ['search', '=', q], fields, results: limit });
    return results.map((c) => ({
      id: c.id, name: c.name || '', original: c.original || '', aliases: c.aliases || [],
      sex: c.sex, image: c.image ? c.image.url : null,
      vns: (c.vns || []).map((v) => ({ id: v.id, title: v.title, role: v.role })),
    }));
  }

  async getCharacterVNs(charId) {
    const fields = 'id,name,original,aliases,sex,image.url,vns.id,vns.title,vns.role,vns.spoiler';
    const r = await this._post('character', { filters: ['id', '=', charId], fields, results: 1 });
    if (!r.length) throw new Error('VNDB 上找不到角色 ' + charId);
    const c = r[0];
    return {
      id: c.id, name: c.name || '', original: c.original || '', aliases: c.aliases || [],
      sex: c.sex, image: c.image ? c.image.url : null,
      vns: (c.vns || []).map((v) => ({ id: v.id, title: v.title, role: v.role, spoiler: v.spoiler })),
    };
  }

  /* ---------------- 图片 ---------------- */
  async image(srcUrl, cacheKey) {
    if (!srcUrl) return null;
    const key = cacheKey || crypto.createHash('sha1').update(srcUrl).digest('hex').slice(0, 16);
    const hit = this.store.findImage(key);
    if (hit) return hit;
    await this._throttle();
    for (let attempt = 0; attempt < 3; attempt++) {
      try {
        this.stats.requests++;
        const res = await fetch(srcUrl, {
          headers: { 'User-Agent': UA, Accept: 'image/jpeg,image/png,image/*;q=0.8' },
          signal: AbortSignal.timeout(25000),
        });
        if (!res.ok) throw new Error('HTTP ' + res.status);
        const buf = Buffer.from(await res.arrayBuffer());
        const ext = detectExt(buf, res.headers.get('content-type'));
        if (!ext) throw new Error('未知图片格式');
        return this.store.saveImage(key, buf, ext === 'jpeg' ? 'jpg' : ext);
      } catch (e) {
        if (attempt === 2) { console.error('image fail', srcUrl, e.message); return null; }
        await sleep(800);
      }
    }
    return null;
  }
}

function sleep(ms) { return new Promise((r) => setTimeout(r, ms)); }

function normalizeId(id, prefix) {
  const s = String(id || '').trim().toLowerCase();
  if (!s) throw new Error('空 ID');
  if (/^[a-z]\d+$/.test(s)) return s;
  if (/^\d+$/.test(s)) return prefix + s;
  throw new Error('ID 格式不对: ' + id);
}

function normalizeVN(v) {
  return {
    id: v.id,
    title: v.title || '',
    alttitle: v.alttitle || null,
    titles: (v.titles || []).map((t) => ({ lang: t.lang, title: t.title, main: t.main })),
    released: v.released || null,
    rating: v.rating != null ? v.rating : null,
    votecount: v.votecount != null ? v.votecount : null,
    length: v.length != null ? v.length : null,
    image: v.image ? v.image.url : null,
    thumb: v.image ? (v.image.thumbnail || v.image.url) : null,
    developers: (v.developers || []).map((d) => ({ id: d.id, name: d.name })),
    description: v.description || null,
  };
}

function normalizeChar(c) {
  const sex = Array.isArray(c.sex) ? c.sex[0] : c.sex;
  const traits = (c.traits || []).map((t) => ({ n: t.name, g: t.group_name }));
  const hairAll = traits.filter((t) => t.g === 'Hair').map((t) => t.n);
  return {
    id: c.id,
    name: c.name || '',
    original: c.original || '',
    aliases: c.aliases || [],
    sex,
    image: c.image ? c.image.url : null,
    traits,
    hair: hairAll,
    hairColor: hairColorOf(hairAll),
    rel: (c.vns || []).map((v) => ({ vn: v.id, role: v.role, spoiler: v.spoiler })),
  };
}

/* ---- 发色归类：白/黑/红/橙/黄/绿/蓝/紫/灰棕 ---- */
const HAIR_COLORS = ['White', 'Silver', 'Black', 'Red', 'Pink', 'Orange', 'Blond', 'Yellow', 'Green', 'Blue', 'Cyan', 'Teal', 'Aqua', 'Purple', 'Violet', 'Grey', 'Gray', 'Brown', 'Multicolored', 'Gradient Colored Hair', 'Rainbow'];
const COLOR_GROUPS = {
  白: ['White', 'Silver'],
  黑: ['Black'],
  红: ['Red', 'Pink', 'Crimson', 'Maroon'],
  橙: ['Orange'],
  黄: ['Blond', 'Yellow', 'Golden'],
  绿: ['Green'],
  蓝: ['Blue', 'Cyan', 'Teal', 'Aqua', 'Navy'],
  紫: ['Purple', 'Violet', 'Lavender'],
  灰棕: ['Grey', 'Gray', 'Brown'],
};
function hairColorOf(hairList) {
  if (!hairList || !hairList.length) return null;
  for (const h of hairList) {
    for (const [group, names] of Object.entries(COLOR_GROUPS)) {
      if (names.some((n) => n.toLowerCase() === String(h).toLowerCase())) return group;
    }
  }
  // 多色/渐变：取第一个可识别的颜色词
  return null;
}

function detectExt(buf, ctype) {
  if (buf.length > 3 && buf[0] === 0xff && buf[1] === 0xd8 && buf[2] === 0xff) return 'jpeg';
  if (buf.length > 8 && buf[0] === 0x89 && buf[1] === 0x50) return 'png';
  if (buf.length > 3 && buf[0] === 0x47 && buf[1] === 0x49) return 'gif';
  if (buf.length > 12 && buf.toString('ascii', 0, 4) === 'RIFF' && buf.toString('ascii', 8, 12) === 'WEBP') return 'webp';
  if (ctype && ctype.includes('jpeg')) return 'jpeg';
  if (ctype && ctype.includes('png')) return 'png';
  return null;
}

module.exports = { Vndb, HAIR_COLORS, COLOR_GROUPS, hairColorOf, normalizeId, detectExt };
