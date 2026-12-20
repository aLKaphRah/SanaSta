'use strict';
/**
 * 补抓声优日文原名（va.staff.original）并写回 seed/cache.json 与本地运行缓存
 * 用法: node tools/refresh_va.js
 */
const fs = require('fs');
const path = require('path');
const os = require('os');

const SEED = path.join(__dirname, '..', 'seed', 'cache.json');
const LIVE = path.join(process.env.APPDATA || path.join(os.homedir(), 'AppData', 'Roaming'), 'GalStats', 'cache.json');
const UA = { 'Content-Type': 'application/json', 'User-Agent': 'GalStats/1.0 (1019791758@qq.com)' };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function post(endpoint, payload, retry = 0) {
  try {
    const res = await fetch('https://api.vndb.org/kana/' + endpoint, {
      method: 'POST', headers: UA, body: JSON.stringify(payload), signal: AbortSignal.timeout(25000),
    });
    if (res.status === 429) { if (retry < 4) { await sleep(6000); return post(endpoint, payload, retry + 1); } throw new Error('429'); }
    if (!res.ok) throw new Error(res.status + ' ' + (await res.text()).slice(0, 120));
    return (await res.json()).results || [];
  } catch (e) {
    if (retry < 3) { await sleep(1500); return post(endpoint, payload, retry + 1); }
    throw e;
  }
}

(async () => {
  const cache = JSON.parse(fs.readFileSync(SEED, 'utf8'));
  const ids = Object.keys(cache.vns);
  console.log('待更新:', ids.length, '部');
  let done = 0, vaCount = 0, jaCount = 0;
  for (const id of ids) {
    const rows = await post('vn', {
      filters: ['id', '=', id],
      fields: 'id,va.character.id,va.staff.id,va.staff.name,va.staff.original',
      results: 1,
    });
    const vn = rows[0];
    if (vn) {
      const va = {};
      for (const e of vn.va || []) {
        const cid = e.character && e.character.id;
        const sid = e.staff && e.staff.id;
        if (!cid || !sid) continue;
        (va[cid] = va[cid] || []).push({ id: sid, name: e.staff.name, original: e.staff.original || null });
      }
      cache.vns[id].va = va;
      for (const list of Object.values(va)) for (const s of list) { vaCount++; if (s.original) jaCount++; }
    }
    done++;
    if (done % 10 === 0) console.log(' ', done, '/', ids.length);
    await sleep(320);
  }
  cache.vaLang = 'ja';
  cache.updatedAt = new Date().toISOString();
  fs.writeFileSync(SEED, JSON.stringify(cache));
  console.log('seed 已更新, 声优条目', vaCount, '其中日文名', jaCount);
  if (fs.existsSync(path.dirname(LIVE))) {
    fs.writeFileSync(LIVE, JSON.stringify(cache));
    console.log('本地运行缓存已同步:', LIVE);
  } else {
    console.log('本地运行缓存目录不存在（首次启动会从 seed 导入）');
  }
  // 抽样验证
  const sample = cache.vns.v19073.va.c44768;
  console.log('抽样 千恋*万花/朝武芳乃 的声优:', JSON.stringify(sample));
})();
