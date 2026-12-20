'use strict';
/** 领域写操作：把界面上的修改落回 xlsx（只改必要单元格，其余部件原样保留） */
const fs = require('fs');
const { XlsxFile, colToIdx, idxToCol } = require('./xlsx');
const { WEIGHTS, computeTotal, formulaFor, headerFor, weightMeta, HAIR_ROWS } = require('./model');

const SHEET_GAMES = '评分表';
const SHEET_FAV = '最喜爱女主';
const SHEET_WALL = '女主统计';

const STYLE_GAMES = { seq: '14', name: '11', score: '13', tail: '15' };
const FAV_IMG_ROW_H = 129;
const WALL_COL_W = 20.7777777777778;

class Patcher {
  constructor(filePath, cfg) {
    this.filePath = filePath;
    this.cfg = cfg || null; // { weights, scales }
    this.x = new XlsxFile(fs.readFileSync(filePath));
  }

  /* ---------------- 作品表 ---------------- */
  /** 更新某行评分（C..J）、主观调整（K）、总评缓存值（L） */
  setGameScores(game, scores, adjust) {
    const row = game.row;
    const sheet = SHEET_GAMES;
    for (const w of WEIGHTS) {
      const v = Number(scores[w.key]);
      this.x.setCell(sheet, `${w.col}${row}`, Number.isFinite(v) ? { type: 'n', value: v } : { type: 'blank' });
    }
    const adj = Number(adjust);
    this.x.setCell(sheet, `K${row}`,
      Number.isFinite(adj) && adj !== 0 ? { type: 'n', value: adj } : { type: 'blank' });
    const total = computeTotal(scores, adjust, this.cfg);
    this.x.setCellCachedValue(sheet, `L${row}`, total);
    return total;
  }

  /** 追加一部作品，返回 {row, seq} */
  appendGame(name, scores, adjust) {
    const { rows } = this.x.readSheet(SHEET_GAMES);
    const dataRows = rows.filter((r) => r.r > 1);
    const lastRow = dataRows.length ? dataRows[dataRows.length - 1].r : 1;
    const lastSeqCell = dataRows.length ? dataRows[dataRows.length - 1].cells.get(1) : null;
    const seq = (lastSeqCell && Number(lastSeqCell.v) ? Number(lastSeqCell.v) : dataRows.length) + 1;
    const row = lastRow + 1;
    const cells = {
      A: { type: 'n', value: seq, style: STYLE_GAMES.seq },
      B: { type: 'inline', value: name, style: STYLE_GAMES.name },
    };
    for (const w of WEIGHTS) {
      const v = Number(scores[w.key]);
      cells[w.col] = Number.isFinite(v) ? { type: 'n', value: v, style: STYLE_GAMES.score } : { type: 'blank', style: STYLE_GAMES.score };
    }
    const adj = Number(adjust);
    cells.K = Number.isFinite(adj) && adj !== 0
      ? { type: 'n', value: adj, style: STYLE_GAMES.tail }
      : { type: 'blank', style: STYLE_GAMES.tail };
    const total = computeTotal(scores, adjust, this.cfg);
    const formula = formulaFor(row, this.cfg);
    cells.L = { type: 'formula', formula, value: total, style: STYLE_GAMES.tail };
    this.x.setRow(SHEET_GAMES, row, cells);
    return { row, seq, total };
  }

  /**
   * 把「权重/分制」写进表格：重写表头(第 1 行) 与 L 列公式，并刷新所有缓存值。
   * 共享公式只改主表（L2 的 ref 覆盖其余行），从属行只更新缓存值。
   */
  applyWeightConfig() {
    const sheet = SHEET_GAMES;
    const meta = weightMeta(this.cfg);
    // 表头
    for (const d of meta) this.x.setCell(sheet, `${d.col}1`, { type: 'inline', value: headerFor(d) });
    // 每行公式 + 缓存值
    const { rows } = this.x.readSheet(sheet);
    let written = 0, cached = 0;
    for (const row of rows) {
      if (row.r === 1) continue;
      const lCell = row.cells.get(12);
      if (!lCell) continue;
      const scores = {};
      for (const d of meta) {
        const c = row.cells.get(colToIdx(d.col + '1').col);
        scores[d.key] = c ? Number(c.v) : null;
      }
      const kCell = row.cells.get(11);
      const adj = kCell ? Number(kCell.v) || 0 : 0;
      const total = computeTotal(scores, adj, this.cfg);
      if (lCell.formula && lCell.formula.length && this.x.setFormulaText(sheet, `L${row.r}`, formulaFor(row.r, this.cfg))) written++;
      this.x.setCellCachedValue(sheet, `L${row.r}`, total);
      cached++;
    }
    return { written, cached };
  }

  /** 改用 inline 字符串写作品名（重命名用） */
  setGameName(game, name) {
    this.x.setCell(SHEET_GAMES, `B${game.row}`, { type: 'inline', value: name });
  }

  /* ---------------- 最喜爱女主 ---------------- */
  setFavoriteName(card, name) {
    this.x.setCell(SHEET_FAV, `${idxToCol(card.nameCol)}${card.imageRow}`, { type: 'inline', value: name });
  }
  setFavoriteTitle(card, title) {
    this.x.setCell(SHEET_FAV, `${idxToCol(card.titleCol)}${card.titleRow}`, { type: 'inline', value: title });
  }

  /** 找到第一个空的卡片位置 → {titleRow, titleCol} */
  findFreeFavoriteSlot() {
    const { rows } = this.x.readSheet(SHEET_FAV);
    const byRow = new Map(rows.map((r) => [r.r, r]));
    for (let r = 1; r <= 61; r += 2) {
      for (const col of [1, 3, 5, 7, 9]) {
        const rowT = byRow.get(r);
        const tc = rowT ? rowT.cells.get(col) : null;
        if (!tc || tc.v == null || String(tc.v).trim() === '') return { titleRow: r, titleCol: col };
      }
    }
    return null;
  }

  /**
   * 追加一张「最喜爱女主」卡片
   * @returns {{titleRow,titleCol,nameCol,imageRow}}
   */
  appendFavoriteCard({ title, charName, imageBuf, imageDesc, widthPx, heightPx }) {
    const slot = this.findFreeFavoriteSlot();
    if (!slot) throw new Error('女主卡片位已满（每行 5 组 × 30 行），请先在表格里扩展布局');
    const { titleRow, titleCol } = slot;
    const imageRow = titleRow + 1;
    // 列宽（超过第 10 列时补定义）
    if (titleCol > 9) {
      this.x.ensureColWidth(SHEET_FAV, titleCol, 27.44);
      this.x.ensureColWidth(SHEET_FAV, titleCol + 1, 11.77);
    }
    this.x.setCell(SHEET_FAV, `${idxToCol(titleCol)}${titleRow}`, { type: 'inline', value: title });
    this.x.ensureRowHeight(SHEET_FAV, imageRow, FAV_IMG_ROW_H);
    if (imageBuf) {
      this.x.addCellImage(SHEET_FAV, `${idxToCol(titleCol)}${imageRow}`, imageBuf, {
        descr: imageDesc || charName || '', widthPx, heightPx,
      });
    }
    if (charName) {
      this.x.setCell(SHEET_FAV, `${idxToCol(titleCol + 1)}${imageRow}`, { type: 'inline', value: charName });
    }
    return { titleRow, titleCol, imageRow, nameCol: titleCol + 1 };
  }

  /* ---------------- 发色图墙 ---------------- */
  /** 在指定发色行末尾追加图片，返回追加到的单元格引用 */
  appendWallImages(label, images) {
    const idx = HAIR_ROWS.findIndex((h) => h.replace(/\s/g, '') === String(label).replace(/\s/g, ''));
    if (idx < 0) throw new Error('未知发色行: ' + label);
    const rowNum = idx + 1;
    const { rows } = this.x.readSheet(SHEET_WALL);
    const row = rows.find((r) => r.r === rowNum);
    let maxCol = 1;
    if (row) for (const [c, cell] of row.cells) if (cell.formula || cell.value) maxCol = Math.max(maxCol, c);
    const added = [];
    let col = maxCol + 1;
    for (const img of images) {
      if (!img || !img.buffer) continue;
      this.x.ensureColWidth(SHEET_WALL, col, WALL_COL_W, true);
      const ref = `${idxToCol(col)}${rowNum}`;
      this.x.addCellImage(SHEET_WALL, ref, img.buffer, {
        descr: img.desc || '', widthPx: img.widthPx, heightPx: img.heightPx,
      });
      added.push({ ref, col });
      col++;
    }
    return added;
  }

  /**
   * 把图墙里的某张图移到另一个发色分区（保持源行不留空洞，自动左移补位）
   * @param {string} imageId  DISPIMG 的 ID_xxx
   * @param {string} toLabel  目标发色，如 '红' / '灰/棕'
   */
  moveWallImage(imageId, toLabel) {
    const { rows } = this.x.readSheet(SHEET_WALL);
    const toIdx = HAIR_ROWS.findIndex((h) => h.replace(/\s/g, '') === String(toLabel).replace(/\s/g, ''));
    if (toIdx < 0) throw new Error('未知发色分区: ' + toLabel);
    const toRow = toIdx + 1;

    let src = null;
    for (const r of rows) {
      for (const [c, cell] of r.cells) {
        if (cell.formula && cell.formula.includes(imageId)) src = { row: r.r, col: c };
      }
    }
    if (!src) throw new Error('图墙里找不到这张图（可能刚被移动过）');
    if (src.row === toRow) return { from: src, to: src, moved: false };

    // 源行：取出这一格右侧的所有图，整体左移一格补齐空洞
    const srcRow = rows.find((r) => r.r === src.row);
    const tail = [...srcRow.cells.entries()]
      .filter(([c, cell]) => c > src.col && cell.formula && /DISPIMG/.test(cell.formula))
      .sort((a, b) => a[0] - b[0]);
    const ids = tail.map(([, cell]) => (/DISPIMG\("([^"]+)"/.exec(cell.formula) || [])[1]).filter(Boolean);
    for (const [c] of tail) this.x.setCell(SHEET_WALL, `${idxToCol(c)}${src.row}`, { type: 'blank' });
    this.x.setCell(SHEET_WALL, `${idxToCol(src.col)}${src.row}`, { type: 'blank' });
    let c2 = src.col;
    for (const id of ids) {
      this.x.setCell(SHEET_WALL, `${idxToCol(c2)}${src.row}`, { type: 'dispimg', imageId: id });
      c2++;
    }

    // 目标行：追加到末尾
    const tRow = rows.find((r) => r.r === toRow);
    let maxCol = 1;
    if (tRow) for (const [c, cell] of tRow.cells) if (cell.formula) maxCol = Math.max(maxCol, c);
    const dstCol = maxCol + 1;
    this.x.ensureColWidth(SHEET_WALL, dstCol, WALL_COL_W, true);
    this.x.setCell(SHEET_WALL, `${idxToCol(dstCol)}${toRow}`, { type: 'dispimg', imageId });
    return { from: src, to: { row: toRow, col: dstCol }, moved: true };
  }

  save(targetPath) {
    const out = targetPath || this.filePath;
    return this.x.save(out);
  }
}

module.exports = { Patcher, SHEET_GAMES, SHEET_FAV, SHEET_WALL };
