'use strict';
/** 统计聚合：厂商 / 声优 / 评分分布 / 发色 等 */

const ROLE_MAIN = new Set(['main', 'primary']);

function roleInVN(char, vnId) {
  const rel = (char.rel || []).filter((r) => !r.vn || r.vn === vnId);
  if (!rel.length) return null;
  // 取最高优先级的角色（main > primary > side > appears）
  const order = { main: 3, primary: 2, side: 1, appears: 0 };
  let best = null;
  for (const r of rel) {
    if (!best || (order[r.role] ?? -1) > (order[best.role] ?? -1)) best = r;
  }
  return best ? best.role : null;
}

function isMainFemale(char, vnId) {
  const sex = Array.isArray(char.sex) ? char.sex[0] : char.sex;
  if (sex !== 'f') return false;
  const role = roleInVN(char, vnId);
  return role ? ROLE_MAIN.has(role) : false;
}

function pct(n, total) { return total > 0 ? (n / total) * 100 : 0; }

/**
 * @param {object} p
 * @param {Array} p.games        解析出的作品行
 * @param {Map}   p.vnById       vnId -> vn 对象（含 characters/va/developers）
 * @param {Array} p.favorites    解析出的卡片 + mapping 绑定
 * @param {function} p.favChar   (card) -> {charId, vnId} | null
 * @param {boolean} p.vaCountAll 同一角色多声优是否全部计入
 */
function buildStats({ games, vnById, favorites, favChar, vaCountAll = true, mainCharsByVN }) {
  /* ---------- 厂商 ---------- */
  const devCount = new Map();
  let gamesWithVN = 0, gamesNoVN = 0;
  for (const g of games) {
    const bind = g.vnId ? vnById.get(g.vnId) : null;
    if (!bind) { gamesNoVN++; continue; }
    gamesWithVN++;
    const seen = new Set();
    for (const d of bind.developers || []) {
      if (!d.name || seen.has(d.name)) continue;
      seen.add(d.name);
      devCount.set(d.name, (devCount.get(d.name) || 0) + 1);
    }
  }
  const devTotal = [...devCount.values()].reduce((a, b) => a + b, 0);
  const developers = [...devCount.entries()]
    .map(([name, count]) => ({ name, count, share: pct(count, devTotal) }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));

  /* ---------- 声优：全部主线女角色 ---------- */
  const vaAll = new Map(); // staffId -> {name, count, chars:[]}
  let unvoiced = 0;
  let mainCharCount = 0;
  const charSeen = new Set();
  for (const g of games) {
    const vn = g.vnId ? vnById.get(g.vnId) : null;
    if (!vn) continue;
    for (const ch of vn.characters || []) {
      if (!isMainFemale(ch, vn.id)) continue;
      if (charSeen.has(ch.id + '|' + vn.id)) continue;
      charSeen.add(ch.id + '|' + vn.id);
      mainCharCount++;
      let vas = (vn.va && vn.va[ch.id]) || [];
      if (!vaCountAll && vas.length > 1) vas = vas.slice(0, 1);
      if (!vas.length) { unvoiced++; continue; }
      const seenVa = new Set();
      for (const s of vas) {
        if (!s.id || seenVa.has(s.id)) continue;
        seenVa.add(s.id);
        const rec = vaAll.get(s.id) || { id: s.id, name: s.original || s.name || s.id, count: 0, chars: [] };
        rec.count++;
        rec.chars.push({ vnId: vn.id, vnTitle: vn.title, charId: ch.id, charName: ch.name || ch.original || ch.id });
        vaAll.set(s.id, rec);
      }
    }
  }
  const vaAllTotal = [...vaAll.values()].reduce((a, b) => a + b.count, 0);
  const seiyuuAll = [...vaAll.values()]
    .map((x) => ({ id: x.id, name: x.name, count: x.count, share: pct(x.count, vaAllTotal), chars: x.chars }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));

  /* ---------- 声优：我的最爱女主 ---------- */
  const vaFav = new Map();
  let favBound = 0, favUnbound = 0, favUnvoiced = 0;
  const favDetails = [];
  for (const c of favorites) {
    const bind = favChar(c);
    if (!bind) { favUnbound++; favDetails.push({ card: c, bound: false }); continue; }
    favBound++;
    const vn = vnById.get(bind.vnId);
    let vas = (vn && vn.va && vn.va[bind.charId]) || [];
    let chObj = null;
    if (vn) chObj = (vn.characters || []).find((x) => x.id === bind.charId) || null;
    if (!chObj && vn) {
      // 角色可能不在女性过滤结果里（极少），补一个最小对象
      chObj = { id: bind.charId, name: bind.displayName || c.charName, hair: [], hairColor: null };
    }
    if (!vas.length) { favUnvoiced++; favDetails.push({ card: c, bound: true, vn, ch: chObj, vas: [] }); continue; }
    const seenVa = new Set();
    for (const s of vas) {
      if (!s.id || seenVa.has(s.id)) continue;
      seenVa.add(s.id);
      const rec = vaFav.get(s.id) || { id: s.id, name: s.original || s.name || s.id, count: 0, chars: [] };
      rec.count++;
      rec.chars.push({ vnId: bind.vnId, vnTitle: vn ? vn.title : '', charName: chObj ? chObj.name : bind.displayName });
      vaFav.set(s.id, rec);
    }
    favDetails.push({ card: c, bound: true, vn, ch: chObj, vas });
  }
  const vaFavTotal = [...vaFav.values()].reduce((a, b) => a + b.count, 0);
  const seiyuuFav = [...vaFav.values()]
    .map((x) => ({ id: x.id, name: x.name, count: x.count, share: pct(x.count, vaFavTotal), chars: x.chars }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));

  /* ---------- 评分分布（0.5 分一档） ---------- */
  const scored = games.filter((g) => Number.isFinite(g.total));
  let bins = [];
  if (scored.length) {
    const totals = scored.map((g) => g.total);
    const min = Math.min(...totals), max = Math.max(...totals);
    const lo = Math.floor(min * 2) / 2, hi = Math.ceil(max * 2) / 2;
    for (let v = lo; v < hi + 1e-9; v += 0.5) {
      bins.push({ from: round1(v), to: round1(v + 0.5), label: `${fmt(v)}–${fmt(v + 0.5)}`, count: 0, games: [] });
    }
    for (const g of scored) {
      const i = Math.min(bins.length - 1, Math.max(0, Math.floor((g.total - lo) / 0.5)));
      bins[i].count++;
      bins[i].games.push(g.name);
    }
  }
  const maxGame = scored.slice().sort((a, b) => b.total - a.total)[0] || null;
  const minGame = scored.slice().sort((a, b) => a.total - b.total)[0] || null;
  const avg = scored.length ? scored.reduce((a, g) => a + g.total, 0) / scored.length : 0;

  /* ---------- 发色分布（主线女角色） ---------- */
  const hair = new Map();
  const hairOrder = ['白', '黑', '红', '橙', '黄', '绿', '蓝', '紫', '灰棕'];
  for (const g of games) {
    const vn = g.vnId ? vnById.get(g.vnId) : null;
    if (!vn) continue;
    for (const ch of vn.characters || []) {
      if (!isMainFemale(ch, vn.id)) continue;
      const h = ch.hairColor;
      if (!h) continue;
      hair.set(h, (hair.get(h) || 0) + 1);
    }
  }
  const hairTotal = [...hair.values()].reduce((a, b) => a + b, 0);
  const hairDist = hairOrder
    .filter((k) => hair.has(k))
    .map((k) => ({ name: k, count: hair.get(k), share: pct(hair.get(k), hairTotal) }))
    .sort((a, b) => b.count - a.count);

  /* ---------- 厂商平均分 ---------- */
  const devScore = new Map();
  for (const g of games) {
    const vn = g.vnId ? vnById.get(g.vnId) : null;
    if (!vn || !Number.isFinite(g.total)) continue;
    for (const d of vn.developers || []) {
      const rec = devScore.get(d.name) || { name: d.name, n: 0, sum: 0 };
      rec.n++; rec.sum += g.total;
      devScore.set(d.name, rec);
    }
  }
  const devAvg = [...devScore.values()]
    .filter((x) => x.n >= 2)
    .map((x) => ({ name: x.name, n: x.n, avg: Math.round((x.sum / x.n) * 100) / 100 }))
    .sort((a, b) => b.avg - a.avg);

  return {
    summary: {
      games: games.length, scored: scored.length, gamesWithVN, gamesNoVN,
      avg: Math.round(avg * 100) / 100,
      maxGame: maxGame ? { name: maxGame.name, total: maxGame.total } : null,
      minGame: minGame ? { name: minGame.name, total: minGame.total } : null,
      mainCharCount, unvoiced,
      favBound, favUnbound, favUnvoiced,
      devCount: devCount.size, vaCount: vaAll.size, vaFavCount: vaFav.size,
    },
    developers, seiyuuAll, seiyuuFav, scoreBins: bins, hairDist, devAvg,
    favorites: favDetails,
  };
}

function round1(x) { return Math.round(x * 10) / 10; }
function fmt(x) { return (Math.round(x * 10) / 10).toFixed(1); }

module.exports = { buildStats, isMainFemale, roleInVN };
