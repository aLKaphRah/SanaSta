'use strict';
/** 把 xlsx 解析成应用模型（作品 / 最喜爱女主 / 发色图墙） */
const path = require('path');
const { XlsxFile, colToIdx, idxToCol } = require('./xlsx');

/** 维度元信息（列固定，权重/分制可变） */
const DIMS = [
  { key: 'plot', label: '剧情', col: 'C' },
  { key: 'art', label: '画风', col: 'D' },
  { key: 'character', label: '人设', col: 'E' },
  { key: 'music', label: '音乐', col: 'F' },
  { key: 'voice', label: '配音', col: 'G' },
  { key: 'sugar', label: '糖分', col: 'H' },
  { key: 'system', label: '系统', col: 'I' },
  { key: 'sleep', label: '催眠', col: 'J' },
];
/** 默认权重（百分比，催眠为负）；剧情/画风十分制，其余五分制。
 *  折算系数 = 权重% / (10 × 分制)，所以五分制维度的系数是权重的两倍，
 *  这样 0.32/0.17/0.32/0.30/0.20/0.12/0.08/-0.30 与表格原公式完全一致。 */
const DEFAULT_WEIGHTS = { plot: 32, art: 17, character: 16, music: 15, voice: 10, sugar: 6, system: 4, sleep: -15 };
const DEFAULT_SCALES = { plot: 10, art: 10, character: 5, music: 5, voice: 5, sugar: 5, system: 5, sleep: 5 };
/** 兼容旧代码：默认权重下的系数列表 */
const WEIGHTS = DIMS.map((d) => Object.assign({}, d, {
  w: Math.round((DEFAULT_WEIGHTS[d.key] / (10 * DEFAULT_SCALES[d.key])) * 10000) / 10000,
}));
const HAIR_ROWS = ['白', '黑', '红', '橙', '黄', '绿', '蓝', '紫', '灰/棕'];
const HAIR_ROW_KEYS = ['白', '黑', '红', '橙', '黄', '绿', '蓝', '紫', '灰棕'];

function coefOf(weightPct, scale) {
  const w = Number(weightPct), s = Number(scale) || 5;
  return Math.round((w / (10 * s)) * 10000) / 10000;
}
/** 结合配置得到 8 个维度的 {key,label,col,weight,scale,coef} */
function weightMeta(cfg) {
  const w = Object.assign({}, DEFAULT_WEIGHTS, (cfg && cfg.weights) || {});
  const s = Object.assign({}, DEFAULT_SCALES, (cfg && cfg.scales) || {});
  return DIMS.map((d) => {
    const weight = Number.isFinite(Number(w[d.key])) ? Number(w[d.key]) : DEFAULT_WEIGHTS[d.key];
    const scale = Number(s[d.key]) === 10 ? 10 : 5;
    return Object.assign({}, d, { weight, scale, coef: coefOf(weight, scale) });
  });
}
function computeTotal(scores, adjust, cfg) {
  let t = 0;
  for (const d of weightMeta(cfg)) {
    const v = Number(scores[d.key]);
    if (Number.isFinite(v)) t += d.coef * v;
  }
  const a = Number(adjust);
  if (Number.isFinite(a)) t += a;
  return Math.round(t * 1e6) / 1e6;
}
/** 生成 L 列公式文本（相对某一行） */
function formulaFor(row, cfg) {
  const meta = weightMeta(cfg);
  let out = '';
  for (const d of meta) {
    if (!d.coef) continue;
    const term = `${Math.abs(d.coef)}*${d.col}${row}`;
    out += out === '' ? (d.coef < 0 ? '-' + term : term) : (d.coef < 0 ? '-' : '+') + term;
  }
  return out + `+K${row}`;
}
/** 表头文字，如 剧情(*0.32) / 催眠(-*0.15) */
function headerFor(d) {
  const pct = Math.round(Math.abs(d.weight));
  return `${d.label}(${d.weight < 0 ? '-*' : '*'}${(pct / 100).toFixed(2)})`;
}

function num(v, def = null) {
  if (v == null || v === '') return def;
  const n = Number(v);
  return Number.isFinite(n) ? n : def;
}

/** 读作品表 */
function parseGames(xlsx, sheetName, cfg) {
  const sheet = xlsx.getSheet(sheetName);
  if (!sheet) throw new Error(`找不到工作表「${sheetName}」`);
  const { rows } = xlsx.readSheet(sheetName);
  const out = [];
  for (const row of rows) {
    if (row.r === 1) continue;
    const get = (col) => { const c = row.cells.get(col); return c ? c.v : null; };
    const name = get(2);
    if (!name || typeof name !== 'string' || !name.trim()) continue;
    const scores = {};
    for (const w of WEIGHTS) scores[w.key] = num(get(colToIdx(w.col + '1').col));
    const adjust = num(get(11), 0);
    const total = num(get(12));
    const seq = num(get(1));
    const lCell = row.cells.get(12);
    out.push({
      row: row.r,
      seq: seq != null ? seq : out.length + 1,
      name: String(name).trim(),
      scores,
      adjust: adjust || 0,
      total,
      totalCalc: computeTotal(scores, adjust, cfg),
      formula: lCell && lCell.formula ? lCell.formula : null,
    });
  }
  return out;
}

/** 读最喜爱女主（5 列卡片网格） */
function parseFavorites(xlsx, sheetName, imageGetter = () => null) {
  const sheet = xlsx.getSheet(sheetName);
  if (!sheet) throw new Error(`找不到工作表「${sheetName}」`);
  const { rows } = xlsx.readSheet(sheetName);
  const byRow = new Map(rows.map((r) => [r.r, r]));
  const cards = [];
  const cols = [1, 3, 5, 7, 9];
  // 计算最大列，允许超过 5 组
  let maxCol = 9;
  for (const r of rows) for (const [c] of r.cells) maxCol = Math.max(maxCol, c);
  const allCols = [];
  for (let c = 1; c <= maxCol; c += 2) allCols.push(c);

  for (let r = 1; r <= 400; r += 2) {
    const rowT = byRow.get(r);
    if (!rowT) {
      if (r > 60) break;
      continue;
    }
    for (const col of allCols) {
      const tc = rowT.cells.get(col);
      if (!tc || tc.v == null || String(tc.v).trim() === '') continue;
      const rowI = byRow.get(r + 1);
      const imgCell = rowI ? rowI.cells.get(col) : null;
      const nameCell = rowI ? rowI.cells.get(col + 1) : null;
      const imageId = imgCell && imgCell.formula ? (/DISPIMG\("([^"]+)"/.exec(imgCell.formula) || [])[1] : null;
      cards.push({
        index: cards.length,
        titleRow: r,
        titleCol: col,
        title: String(tc.v).trim(),
        imageRow: r + 1,
        imageCol: col,
        nameCol: col + 1,
        charName: nameCell && nameCell.v != null ? String(nameCell.v).trim() : '',
        imageId: imageId || null,
        imageFile: imageId ? imageGetter(imageId) : null,
      });
    }
  }
  return cards;
}

/** 读女主统计（发色图墙） */
function parseWall(xlsx, sheetName, imageGetter = () => null) {
  const sheet = xlsx.getSheet(sheetName);
  if (!sheet) return { rows: [] };
  const { rows } = xlsx.readSheet(sheetName);
  const out = [];
  for (const row of rows) {
    const labelCell = row.cells.get(1);
    const label = labelCell && labelCell.v != null ? String(labelCell.v).replace(/\s+/g, '') : '';
    const items = [];
    for (let c = 2; c <= 60; c++) {
      const cell = row.cells.get(c);
      if (!cell) continue;
      const imageId = cell.formula ? (/DISPIMG\("([^"]+)"/.exec(cell.formula) || [])[1] : null;
      if (!imageId) continue;
      items.push({ col: c, colLabel: idxToCol(c), imageId, imageFile: imageGetter(imageId) });
    }
    if (!label && !items.length) continue;
    out.push({ row: row.r, label, items });
  }
  return { rows: out };
}

function readXlsx(filePath, opts = {}) {
  const fs = require('fs');
  const buf = fs.readFileSync(filePath);
  return new XlsxFile(buf, opts);
}

/** 从 xlsx 中取出所有 cellimage，返回 Map<imageId, Buffer> */
function collectCellImages(xlsx, imageIds) {
  const out = new Map();
  if (!imageIds.size) return out;
  const ciText = xlsx._getText('xl/cellimages.xml');
  const relText = xlsx._getText('xl/_rels/cellimages.xml.rels');
  if (!ciText || !relText) return out;
  const rels = new Map();
  for (const m of relText.matchAll(/<Relationship\b[^>]*Id="([^"]+)"[^>]*Target="([^"]+)"/g)) rels.set(m[1], m[2]);
  const re = /<etc:cellImage>[\s\S]*?<\/etc:cellImage>/g;
  let m;
  while ((m = re.exec(ciText))) {
    const block = m[0];
    const nameM = /<xdr:cNvPr\b[^>]*name="([^"]+)"/.exec(block);
    if (!nameM) continue;
    const imageId = nameM[1];
    if (!imageIds.has(imageId)) continue;
    const embedM = /r:embed="([^"]+)"/.exec(block);
    if (!embedM) continue;
    const target = rels.get(embedM[1]);
    if (!target) continue;
    const part = 'xl/' + target.replace(/^\.\//, '').replace(/^\/?xl\//, '');
    const data = xlsx.entries[part];
    if (data) out.set(imageId, Buffer.from(data));
  }
  return out;
}

module.exports = {
  DIMS, WEIGHTS, DEFAULT_WEIGHTS, DEFAULT_SCALES, HAIR_ROWS, HAIR_ROW_KEYS,
  coefOf, weightMeta, computeTotal, formulaFor, headerFor,
  parseGames, parseFavorites, parseWall, readXlsx, collectCellImages,
};
