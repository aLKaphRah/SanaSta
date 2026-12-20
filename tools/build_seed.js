'use strict';
/**
 * 生成 seed/cache.json 与 seed/mapping.json
 * 用法: node tools/build_seed.js
 * 数据来源: 本目录 __seed.json（VNDB 抓取结果）+ F:\Game\评分表.xlsx（顺序对齐）
 */
const fs = require('fs');
const path = require('path');
const { readXlsx, parseGames, parseFavorites } = require('../main/model');
const { hairColorOf } = require('../main/vndb');

const ROOT = path.join(__dirname, '..');
const XLSX = 'F:\\Game\\评分表.xlsx';
const RAW = path.join(__dirname, 'raw', 'seed_raw.json');

// 与表1 顺序一致
const GAME_VNS = [
  'v19073', 'v16044', 'v27448', 'v26414', 'v22230', 'v40520', 'v20424', 'v1286',
  'v19829', 'v21668', 'v23740', 'v26523', 'v28297', 'v29724', 'v18148', 'v27449',
  'v33205', 'v22899', 'v53590', 'v23741', 'v29443', 'v56650', 'v16560', 'v22303',
  'v50789', 'v19841', 'v21852', 'v18907', 'v24717', 'v13774', 'v10680', 'v8213',
  'v12246', 'v18130', 'v29005', 'v34848', 'v47937', 'v15293', 'v20623', 'v21501',
  'v60663', 'v1552', 'v37651', 'v52407', 'v3770', 'v60331', 'v12849', 'v20228',
  'v21438', 'v12984', 'v19294',
];
// 与表2 卡片顺序一致
const FAV = [
  ['v19073', 'c44768'], ['v16044', 'c26597'], ['v27448', 'c87815'], ['v26414', 'c85052'],
  ['v22230', 'c66158'], ['v40520', 'c120149'], ['v20424', 'c55093'], ['v1286', 'c1538'],
  ['v26523', 'c51033'], ['v28297', 'c91361'], ['v18148', 'c40407'], ['v27449', 'c87838'],
  ['v22899', 'c71536'], ['v23741', 'c71532'], ['v29443', 'c99957'], ['v56650', 'c153624'],
  ['v16560', 'c35176'], ['v19841', 'c40412'], ['v21852', 'c64305'], ['v24717', 'c64309'],
  ['v13774', 'c16858'], ['v10680', 'c9482'], ['v8213', 'c5028'], ['v12246', 'c9490'],
  ['v34848', 'c107336'], ['v47937', 'c133787'], ['v15293', 'c18123'], ['v60663', 'c161703'],
  ['v1552', 'c5090'], ['v37651', 'c5103'], ['v52407', 'c162097'], ['v3770', 'c520'],
  ['v60331', 'c171893'], ['v12849', 'c22767'], ['v21438', 'c22768'], ['v12984', 'c17038'],
  ['v19294', 'c17042'],
];

function main() {
  const raw = JSON.parse(fs.readFileSync(RAW, 'utf8'));
  const cache = { vns: {}, updatedAt: new Date().toISOString(), seed: true };
  for (const [vnId, v] of Object.entries(raw.vns)) {
    cache.vns[vnId] = {
      id: v.id,
      title: v.title,
      alttitle: v.alttitle || null,
      titles: v.titles || [],
      released: v.released || null,
      rating: v.rating != null ? v.rating : null,
      votecount: v.votecount != null ? v.votecount : null,
      length: v.length != null ? v.length : null,
      image: v.image || null,
      thumb: v.thumb || v.image || null,
      developers: v.developers || [],
      description: v.description || null,
      va: v.va || {},
      characters: (v.characters || []).map((c) => {
        const hair = (c.traits || []).filter((t) => t.g === 'Hair').map((t) => t.n);
        const sex = Array.isArray(c.sex) ? c.sex[0] : c.sex;
        return {
          id: c.id, name: c.name || '', original: c.original || '', aliases: c.aliases || [],
          sex, image: c.image || null, traits: c.traits || [], hair,
          hairColor: hairColorOf(hair),
          rel: c.rel || [],
        };
      }),
      _at: Date.parse('2026-11-22T14:00:00Z'),
    };
  }

  const x = readXlsx(XLSX);
  const games = parseGames(x, '评分表');
  const favs = parseFavorites(x, '最喜爱女主');
  if (games.length !== GAME_VNS.length) throw new Error(`作品数不一致: 表内 ${games.length} vs 映射 ${GAME_VNS.length}`);
  if (favs.length !== FAV.length) throw new Error(`女主数不一致: 表内 ${favs.length} vs 映射 ${FAV.length}`);

  const mapping = { version: 1, games: {}, favorites: {} };
  games.forEach((g, i) => {
    mapping.games[g.name] = { vnId: GAME_VNS[i], source: 'seed', at: Date.now() };
  });
  const problems = [];
  favs.forEach((c, i) => {
    const [vnId, charId] = FAV[i];
    const vn = cache.vns[vnId];
    const ch = vn && (vn.characters || []).find((z) => z.id === charId);
    if (!ch) problems.push(`卡片 ${i} ${c.title}/${c.charName} → ${vnId}/${charId} 找不到角色`);
    mapping.favorites[`${c.title}||${c.charName}`] = {
      vnId, charId, displayName: c.charName, source: 'seed', at: Date.now(),
    };
  });

  fs.mkdirSync(path.join(ROOT, 'seed'), { recursive: true });
  fs.writeFileSync(path.join(ROOT, 'seed', 'cache.json'), JSON.stringify(cache));
  fs.writeFileSync(path.join(ROOT, 'seed', 'mapping.json'), JSON.stringify(mapping, null, 2));

  console.log('VNs:', Object.keys(cache.vns).length,
    'chars:', Object.values(cache.vns).reduce((a, v) => a + v.characters.length, 0));
  console.log('games mapped:', Object.keys(mapping.games).length,
    'favorites mapped:', Object.keys(mapping.favorites).length);
  // 覆盖率自检
  const withMain = games.filter((g) => {
    const vn = cache.vns[GAME_VNS[games.indexOf(g)]];
    return vn && vn.characters.some((c) => (c.rel || []).some((r) => r.vn === vn.id && ['main', 'primary'].includes(r.role)));
  }).length;
  console.log('作品中有 main/primary 女角色的数量:', withMain, '/', games.length);
  const noHair = Object.values(cache.vns).reduce((a, v) => a + v.characters.filter((c) => !c.hairColor).length, 0);
  console.log('无发色标签的女性角色:', noHair);
  if (problems.length) { console.log('PROBLEMS:'); problems.forEach((p) => console.log(' ', p)); }
  else console.log('映射自检通过');
}
main();
