'use strict';
/**
 * XLSX 读写核心
 *  - 读：解压 zip → 解析 workbook/sharedStrings/sheetN 为结构化单元格
 *  - 写：对目标 sheet 的 XML 做"手术式"字符串替换 + 追加行/单元格/单元格图片，
 *        其余全部部件原样保留（WPS 的 xl/cellimages.xml、媒体图片、样式、主题均不重排）
 *  这样保存后 WPS 打开不会丢图、不会提示修复。
 */
const { unzipSync, zipSync, strFromU8, strToU8 } = require('fflate');
const { XMLParser } = require('fast-xml-parser');

const parser = new XMLParser({
  ignoreAttributes: false,
  attributeNamePrefix: '@_',
  textNodeName: '#text',
  parseTagValue: false,
  parseAttributeValue: false,
  trimValues: false,
  isArray: (name) => ['row', 'c', 'si', 'r', 'sheet', 'Relationship', 'Default', 'Override', 'etc:cellImage'].includes(name),
});

function esc(s) {
  return String(s == null ? '' : s)
    .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;').replace(/\r?\n/g, '&#10;');
}
function unesc(s) {
  if (s == null) return '';
  return String(s)
    .replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'").replace(/&#10;/g, '\n').replace(/&#13;/g, '\r')
    .replace(/&amp;/g, '&');
}

function colToIdx(ref) {
  const m = /^([A-Z]+)(\d+)$/.exec(ref);
  if (!m) return null;
  let n = 0;
  for (const ch of m[1]) n = n * 26 + (ch.charCodeAt(0) - 64);
  return { col: n, row: parseInt(m[2], 10), colLabel: m[1] };
}
function idxToCol(n) {
  let s = '';
  while (n > 0) { const r = (n - 1) % 26; s = String.fromCharCode(65 + r) + s; n = Math.floor((n - 1) / 26); }
  return s;
}

/** 从 fast-xml-parser 的 si/r 结构里取出纯文本 */
function richText(node) {
  if (node == null) return '';
  if (typeof node === 'string') return unesc(node);
  if (Array.isArray(node)) return node.map(richText).join('');
  let out = '';
  if (node['#text'] != null) out += unesc(node['#text']);
  if (node.t != null) {
    if (typeof node.t === 'string') out += unesc(node.t);
    else if (Array.isArray(node.t)) out += node.t.map((x) => (typeof x === 'string' ? unesc(x) : unesc(x && x['#text']))).join('');
    else out += unesc(node.t['#text']);
  }
  if (node.r != null) out += richText(node.r);
  return out;
}

class XlsxFile {
  constructor(buffer, opts = {}) {
    this.buffer = buffer;
    const uzOpts = opts.skipMedia ? { filter: (f) => !/^xl\/media\//i.test(f.name) } : undefined;
    this.entries = unzipSync(new Uint8Array(buffer), uzOpts); // { name: Uint8Array }
    this.skipMedia = !!opts.skipMedia;
    this._text = new Map();
    this._dirty = new Set();
    this._readWorkbook();
    this._readSharedStrings();
  }

  /* ---------------- 基础 ---------------- */
  _getText(name) {
    if (this._text.has(name)) return this._text.get(name);
    const u8 = this.entries[name];
    if (!u8) return null;
    const t = strFromU8(u8);
    this._text.set(name, t);
    return t;
  }
  _setText(name, t) {
    this._text.set(name, t);
    this.entries[name] = strToU8(t);
    this._dirty.add(name);
  }
  has(name) { return !!this.entries[name]; }

  _readWorkbook() {
    const wbXml = this._getText('xl/workbook.xml');
    const wb = parser.parse(wbXml).workbook || {};
    const relXml = this._getText('xl/_rels/workbook.xml.rels');
    const rels = parser.parse(relXml).Relationships;
    const relList = rels.Relationship || [];
    const relMap = new Map();
    for (const r of relList) relMap.set(r['@_Id'], r['@_Target']);
    const sheets = (wb.sheets && wb.sheets.sheet) || [];
    this.sheets = sheets.map((s, i) => {
      const rid = s['@_r:id'];
      let target = relMap.get(rid) || '';
      if (target.startsWith('/')) target = target.slice(1);
      else if (!target.startsWith('xl/')) target = 'xl/' + target.replace(/^\.\//, '');
      return { index: i, name: unesc(s['@_name']), sheetId: s['@_sheetId'], rid, part: target };
    });
    this.workbookXml = wbXml;
  }

  _readSharedStrings() {
    this.sharedStrings = [];
    const t = this._getText('xl/sharedStrings.xml');
    if (!t) return;
    const sst = parser.parse(t).sst || {};
    for (const si of (sst.si || [])) this.sharedStrings.push(richText(si));
  }

  getSheet(nameOrIndex) {
    if (typeof nameOrIndex === 'number') return this.sheets[nameOrIndex];
    return this.sheets.find((s) => s.name === nameOrIndex);
  }
  sheetByName(name) { return this.sheets.find((s) => s.name === name); }

  /* ---------------- 读单元格 ---------------- */
  /** 解析一个 sheet 为 { rows: [{r, ht, cells: Map<colIdx, cell>}] } */
  readSheet(nameOrIndex) {
    const sheet = this.getSheet(nameOrIndex);
    if (!sheet) throw new Error('sheet not found: ' + nameOrIndex);
    const xml = this._getText(sheet.part);
    const doc = parser.parse(xml).worksheet || {};
    const rows = [];
    const rawRows = (doc.sheetData && doc.sheetData.row) || [];
    for (const r of rawRows) {
      const rn = parseInt(r['@_r'], 10);
      const row = { r: rn, ht: r['@_ht'] != null ? parseFloat(r['@_ht']) : null, cells: new Map() };
      for (const c of (r.c || [])) {
        const ref = c['@_r'];
        if (!ref) continue;
        const p = colToIdx(ref);
        if (!p) continue;
        row.cells.set(p.col, this._cellValue(c, ref));
      }
      rows.push(row);
    }
    rows.sort((a, b) => a.r - b.r);
    return { sheet, rows };
  }

  _cellValue(c, ref) {
    const t = c['@_t'] || 'n';
    const s = c['@_s'];
    let formula = null;
    if (c.f != null) {
      formula = typeof c.f === 'string' ? unesc(c.f) : (c.f['#text'] != null ? unesc(c.f['#text']) : '');
    }
    let v = null;
    if (t === 's') {
      const idx = parseInt(c.v, 10);
      v = Number.isFinite(idx) ? this.sharedStrings[idx] : null;
    } else if (t === 'inlineStr') {
      v = richText(c.is);
    } else if (t === 'str') {
      v = c.v != null ? unesc(c.v) : null;
    } else if (t === 'b') {
      v = c.v === '1' || c.v === 1;
    } else if (t === 'e') {
      v = { error: unesc(c.v) };
    } else {
      if (c.v == null) v = null;
      else { const n = parseFloat(c.v); v = Number.isFinite(n) ? n : unesc(c.v); }
    }
    return { ref, t, s, v, formula };
  }

  /* ---------------- 写：单元格 ---------------- */
  _buildCell(ref, spec) {
    const st = spec.style != null ? ` s="${spec.style}"` : '';
    switch (spec.type) {
      case 'n': {
        const n = Number(spec.value);
        if (!Number.isFinite(n)) return `<c r="${ref}"${st}/>`;
        const txt = spec.value != null ? String(spec.value) : String(n);
        return `<c r="${ref}"${st}><v>${txt}</v></c>`;
      }
      case 'blank':
        return `<c r="${ref}"${st}/>`;
      case 'inline':
        return `<c r="${ref}"${st} t="inlineStr"><is><t xml:space="preserve">${esc(spec.value)}</t></is></c>`;
      case 'dispimg': {
        const f = `_xlfn.DISPIMG(&quot;${spec.imageId}&quot;,1)`;
        return `<c r="${ref}"${st} t="str"><f>${f}</f><v>=DISPIMG(&quot;${spec.imageId}&quot;,1)</v></c>`;
      }
      case 'formula': {
        const n = spec.value == null ? '' : `<v>${spec.value}</v>`;
        return `<c r="${ref}"${st}><f>${esc(spec.formula)}</f>${n}</c>`;
      }
      default:
        throw new Error('unknown cell type ' + spec.type);
    }
  }

  _findRowXmlRange(xml, rowNum) {
    const re = new RegExp(`<row\\b(?=[^>]*\\br="${rowNum}")[^>]*?(?:/>|>[\\s\\S]*?</row>)`);
    const m = re.exec(xml);
    if (!m) return null;
    return { start: m.index, end: m.index + m[0].length, text: m[0], selfClosing: m[0].trimEnd().endsWith('/>') };
  }

  setCell(sheetName, ref, spec) {
    const sheet = this.getSheet(sheetName);
    if (!sheet) throw new Error('no sheet ' + sheetName);
    const pos = colToIdx(ref);
    if (!pos) throw new Error('bad ref ' + ref);
    let xml = this._getText(sheet.part);
    // 默认沿用原单元格样式，避免丢格式
    if (spec.style === undefined) {
      const probe = new RegExp(`<c\\b(?=[^>]*\\br="${ref}")(?:[^>]*?)(?:/>|>[\\s\\S]*?</c>)`).exec(xml);
      if (probe) {
        const sm = /\bs="(\d+)"/.exec(probe[0]);
        if (sm) spec = Object.assign({}, spec, { style: sm[1] });
      }
    }
    const cellXml = this._buildCell(ref, spec);

    const cellRe = new RegExp(`<c\\b(?=[^>]*\\br="${ref}")(?:[^>]*?)(?:/>|>[\\s\\S]*?</c>)`);
    const cm = cellRe.exec(xml);
    if (cm) {
      xml = xml.slice(0, cm.index) + cellXml + xml.slice(cm.index + cm[0].length);
      this._setText(sheet.part, xml);
      return;
    }

    // 行不存在 → 新建行
    let range = this._findRowXmlRange(xml, pos.row);
    if (!range) {
      const newRow = `<row r="${pos.row}" spans="1:${pos.col}">${cellXml}</row>`;
      xml = insertRowOrdered(xml, newRow, pos.row);
      this._setText(sheet.part, xml);
      return;
    }
    let rowText = range.text;
    const inner = range.selfClosing ? '' : rowText.slice(rowText.indexOf('>') + 1, rowText.lastIndexOf('</row>'));
    // 计算插入点
    let insertAt = inner.length;
    const innerStartInRow = range.selfClosing ? -1 : rowText.indexOf('>') + 1;
    let inserted = false;
    const cre = /<c\b[^>]*\br="([A-Z]+)\d+"[^>]*?(?:\/>|>[\s\S]*?<\/c>)/g;
    let mm;
    while ((mm = cre.exec(inner))) {
      const ci = colToIdx(mm[1] + '1');
      if (ci && ci.col > pos.col) { insertAt = mm.index; inserted = true; break; }
    }
    let newRowText, newInner;
    if (range.selfClosing) {
      const openTag = rowText.replace(/\s*\/>\s*$/, '>');
      newRowText = openTag + cellXml + '</row>';
    } else {
      newInner = inner.slice(0, insertAt) + cellXml + inner.slice(insertAt);
      const openEnd = innerStartInRow;
      newRowText = rowText.slice(0, openEnd) + newInner + rowText.slice(rowText.lastIndexOf('</row>'));
    }
    xml = xml.slice(0, range.start) + newRowText + xml.slice(range.end);
    this._setText(sheet.part, xml);
  }

  /** 整行写入：{ row: 53, attrs: ' spans="1:13"', cells: { 'A': spec, ... } } */
  setRow(sheetName, rowNum, cellSpecs, attrs = '') {
    const sheet = this.getSheet(sheetName);
    const cols = Object.keys(cellSpecs).map((c) => ({ c, idx: colToIdx(c + '1').col })).sort((a, b) => a.idx - b.idx);
    const inner = cols.map(({ c }) => this._buildCell(c + rowNum, cellSpecs[c])).join('');
    const spans = `spans="1:${Math.max(...cols.map((x) => x.idx))}"`;
    const rowXml = `<row r="${rowNum}"${attrs || ' ' + spans}>${inner}</row>`;
    let xml = this._getText(sheet.part);
    const range = this._findRowXmlRange(xml, rowNum);
    if (range) {
      xml = xml.slice(0, range.start) + rowXml + xml.slice(range.end);
    } else {
      xml = insertRowOrdered(xml, rowXml, rowNum);
    }
    this._setText(sheet.part, xml);
    this._extendDimension(sheet.part, rowNum, Math.max(...cols.map((x) => x.idx)));
  }

  /** 行属性（如 ht） */
  setRowAttr(sheetName, rowNum, attrString) {
    const sheet = this.getSheet(sheetName);
    let xml = this._getText(sheet.part);
    const range = this._findRowXmlRange(xml, rowNum);
    if (!range) return;
    let t = range.text;
    if (!/^<row\b[^>]*\bht="/.test(t)) {
      const patched = t.replace(/^<row\b/, `<row ${attrString}`);
      xml = xml.slice(0, range.start) + patched + xml.slice(range.end);
      this._setText(sheet.part, xml);
    }
  }

  _extendDimension(part, row, col) {
    let xml = this._getText(part);
    const m = /<dimension\s+ref="([^"]+)"\s*\/>/.exec(xml);
    const ext = `${idxToCol(col)}${row}`;
    if (m) {
      const cur = m[1];
      const mm = /^([A-Z]+)(\d+):([A-Z]+)(\d+)$/.exec(cur);
      if (mm) {
        const maxRow = Math.max(parseInt(mm[4], 10), row);
        const maxCol = Math.max(colToIdx(mm[3] + '1').col, col);
        const ref = `${mm[1]}${mm[2]}:${idxToCol(maxCol)}${maxRow}`;
        xml = xml.slice(0, m.index) + `<dimension ref="${ref}"/>` + xml.slice(m.index + m[0].length);
      }
    } else {
      xml = xml.replace(/(<worksheet\b[^>]*>)/, `$1<dimension ref="A1:${ext}"/>`);
    }
    this._setText(part, xml);
  }

  /* ---------------- 写：单元格图片 ---------------- */
  /**
   * 在指定单元格放一张 WPS 单元格图片（DISPIMG）
   * @returns {string} imageId
   */
  addCellImage(sheetName, ref, bytes, opts = {}) {
    const sheet = this.getSheet(sheetName);
    const buf = Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes);
    const kind = detectImage(buf); // 'jpeg' | 'png' | 'gif' | null
    if (!kind) throw new Error('不支持的图片格式');
    this._ensureContentType(kind);

    // 1) 媒体文件
    let maxMedia = 0;
    for (const name of Object.keys(this.entries)) {
      const m = /^xl\/media\/image(\d+)\./i.exec(name);
      if (m) maxMedia = Math.max(maxMedia, parseInt(m[1], 10));
    }
    const mediaName = `xl/media/image${maxMedia + 1}.${kind === 'jpeg' ? 'jpeg' : kind}`;
    this.entries[mediaName] = new Uint8Array(buf);

    // 2) cellimages.xml.rels
    const relPart = 'xl/_rels/cellimages.xml.rels';
    let relXml = this._getText(relPart);
    if (!relXml) throw new Error('缺少 xl/_rels/cellimages.xml.rels，该文件不是 WPS 单元格图片格式');
    let maxRid = 0;
    for (const m of relXml.matchAll(/Id="rId(\d+)"/g)) maxRid = Math.max(maxRid, parseInt(m[1], 10));
    const rid = 'rId' + (maxRid + 1);
    relXml = relXml.replace(/<\/Relationships>\s*$/,
      `<Relationship Id="${rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/${mediaName.split('/').pop()}"/></Relationships>`);
    this._setText(relPart, relXml);

    // 3) cellimages.xml 追加记录
    const ciPart = 'xl/cellimages.xml';
    let ciXml = this._getText(ciPart);
    if (!ciXml) throw new Error('缺少 xl/cellimages.xml');
    let maxPicId = 1;
    for (const m of ciXml.matchAll(/<xdr:cNvPr\b[^>]*\bid="(\d+)"/g)) maxPicId = Math.max(maxPicId, parseInt(m[1], 10));
    const imageId = 'ID_' + randomHex(32).toUpperCase();
    const w = Math.max(1, Math.round(opts.widthPx || 320));
    const h = Math.max(1, Math.round(opts.heightPx || 320));
    const cx = Math.round(w * 9525), cy = Math.round(h * 9525);
    const entry = `<etc:cellImage><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="${maxPicId + 1}" name="${imageId}" descr="${esc(opts.descr || '')}"/><xdr:cNvPicPr/></xdr:nvPicPr>` +
      `<xdr:blipFill><a:blip r:embed="${rid}"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>` +
      `<xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="${cx}" cy="${cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr>` +
      `</xdr:pic></etc:cellImage>`;
    ciXml = ciXml.replace(/<\/etc:cellImages>\s*$/, entry + '</etc:cellImages>');
    this._setText(ciPart, ciXml);

    // 4) 单元格写 DISPIMG
    this.setCell(sheetName, ref, { type: 'dispimg', imageId });
    this._extendDimension(sheet.part, colToIdx(ref).row, colToIdx(ref).col);
    return imageId;
  }

  _ensureContentType(kind) {
    const ctPart = '[Content_Types].xml';
    let xml = this._getText(ctPart);
    if (!xml) return;
    const ext = kind === 'jpeg' ? 'jpeg' : kind;
    const re = new RegExp(`<Default\\s+Extension="${ext}"`, 'i');
    if (re.test(xml)) return;
    xml = xml.replace('</Types>',
      `<Default Extension="${ext}" ContentType="image/${kind === 'jpeg' ? 'jpeg' : kind}"/></Types>`);
    this._setText(ctPart, xml);
  }

  /**
   * 只改单元格的缓存值 <v>，保留原有 <f>（含共享公式引用 si）
   * 用于 L 列总评：sheet1 里 L2 是共享公式主表，L3..L52 是 si 引用，
   * 若整格重写会破坏共享公式组，所以必须只动 <v>。
   */
  setCellCachedValue(sheetName, ref, value) {
    const sheet = this.getSheet(sheetName);
    const xml = this._getText(sheet.part);
    const cellRe = new RegExp(`<c\\b(?=[^>]*\\br="${ref}")(?:[^>]*?)(?:/>|>[\\s\\S]*?</c>)`);
    const m = cellRe.exec(xml);
    if (!m) { this.setCell(sheetName, ref, { type: 'n', value }); return; }
    let cellText = m[0];
    if (cellText.trimEnd().endsWith('/>') || !/<f\b/.test(cellText)) {
      // 没有公式 → 退化为普通数值单元格
      this.setCell(sheetName, ref, { type: 'n', value });
      return;
    }
    const v = Number.isFinite(Number(value)) ? String(value) : esc(value);
    if (/<v>[\s\S]*?<\/v>/.test(cellText)) cellText = cellText.replace(/<v>[\s\S]*?<\/v>/, `<v>${v}</v>`);
    else cellText = cellText.replace('</c>', `<v>${v}</v></c>`);
    const out = xml.slice(0, m.index) + cellText + xml.slice(m.index + m[0].length);
    this._setText(sheet.part, out);
  }

  /** 只替换公式文本，保留 <f> 上的 shared/si 等属性（用于改权重后重写主公式） */
  setFormulaText(sheetName, ref, text) {
    const sheet = this.getSheet(sheetName);
    let xml = this._getText(sheet.part);
    const cellRe = new RegExp(`<c\\b(?=[^>]*\\br="${ref}")(?:[^>]*?)(?:/>|>[\\s\\S]*?</c>)`);
    const m = cellRe.exec(xml);
    if (!m) return false;
    let cellText = m[0];
    if (!/<f\b[^>]*>[\s\S]*?<\/f>/.test(cellText)) return false;
    cellText = cellText.replace(/(<f\b[^>]*>)[\s\S]*?(<\/f>)/, (mm, a, b) => a + esc(text) + b);
    xml = xml.slice(0, m.index) + cellText + xml.slice(m.index + m[0].length);
    this._setText(sheet.part, xml);
    return true;
  }

  /** 确保某列有列宽定义；extendLast=true 时优先扩展以该列前一格结尾的 col 区间 */
  ensureColWidth(sheetName, colIdx, width, extendLast = false) {
    const sheet = this.getSheet(sheetName);
    let xml = this._getText(sheet.part);
    const colsM = /<cols>([\s\S]*?)<\/cols>/.exec(xml);
    if (!colsM) return;
    const items = [...colsM[1].matchAll(/<col\b[^>]*>/g)].map((x) => ({ text: x[0], index: x.index }));
    for (const it of items) {
      const min = parseInt((/min="(\d+)"/.exec(it.text) || [])[1], 10);
      const max = parseInt((/max="(\d+)"/.exec(it.text) || [])[1], 10);
      if (colIdx >= min && colIdx <= max) return; // 已有
      if (extendLast && max === colIdx - 1) {
        const newText = it.text.replace(/max="\d+"/, `max="${colIdx}"`);
        const inner = colsM[1].slice(0, it.index) + newText + colsM[1].slice(it.index + it.text.length);
        xml = xml.slice(0, colsM.index) + `<cols>${inner}</cols>` + xml.slice(colsM.index + colsM[0].length);
        this._setText(sheet.part, xml);
        return;
      }
    }
    // 追加新定义
    const add = `<col min="${colIdx}" max="${colIdx}" width="${width}" customWidth="1"/>`;
    xml = xml.slice(0, colsM.index + 6) + colsM[1] + add + '</cols>' + xml.slice(colsM.index + colsM[0].length);
    this._setText(sheet.part, xml);
  }

  /** 行不存在或没有自定义高度时补上 */
  ensureRowHeight(sheetName, rowNum, ht) {
    const sheet = this.getSheet(sheetName);
    let xml = this._getText(sheet.part);
    const range = this._findRowXmlRange(xml, rowNum);
    if (!range) {
      xml = insertRowOrdered(xml, `<row r="${rowNum}" ht="${ht}" customHeight="1"/>`, rowNum);
      this._setText(sheet.part, xml);
      return;
    }
    if (/\bht="/.test(range.text.split('>')[0])) return;
    const patched = range.text.replace(/^<row\b/, `<row ht="${ht}" customHeight="1"`);
    xml = xml.slice(0, range.start) + patched + xml.slice(range.end);
    this._setText(sheet.part, xml);
  }

  /* ---------------- 保存 ---------------- */
  save(targetPath) {
    const out = {};
    for (const [name, data] of Object.entries(this.entries)) {
      if (!data) continue;
      out[name] = data instanceof Uint8Array ? data : strToU8(String(data));
    }
    // 内容类型部件必须在最前（zip 顺序对某些解析器敏感）
    const ordered = {};
    for (const k of Object.keys(out)) if (k === '[Content_Types].xml') ordered[k] = out[k];
    for (const k of Object.keys(out)) if (k !== '[Content_Types].xml') ordered[k] = out[k];
    const zipped = zipSync(ordered, { level: 6 });
    require('fs').writeFileSync(targetPath, zipped);
    return zipped.length;
  }
}

function insertRowOrdered(xml, rowXml, rowNum) {
  const re = /<row\b[^>]*\br="(\d+)"[^>]*?(?:\/>|>[\s\S]*?<\/row>)/g;
  let lastEnd = -1, mm;
  while ((mm = re.exec(xml))) {
    const rn = parseInt(mm[1], 10);
    if (rn > rowNum) {
      return xml.slice(0, mm.index) + rowXml + xml.slice(mm.index);
    }
    lastEnd = mm.index + mm[0].length;
  }
  if (lastEnd >= 0) return xml.slice(0, lastEnd) + rowXml + xml.slice(lastEnd);
  return xml.replace('</sheetData>', rowXml + '</sheetData>');
}

function detectImage(buf) {
  if (buf.length > 3 && buf[0] === 0xff && buf[1] === 0xd8 && buf[2] === 0xff) return 'jpeg';
  if (buf.length > 8 && buf[0] === 0x89 && buf[1] === 0x50 && buf[2] === 0x4e && buf[3] === 0x47) return 'png';
  if (buf.length > 3 && buf[0] === 0x47 && buf[1] === 0x49 && buf[2] === 0x46) return 'gif';
  return null;
}

/** 读取 JPEG/PNG/GIF 像素尺寸 */
function imageSize(buf) {
  try {
    if (detectImage(buf) === 'png') {
      return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) };
    }
    if (detectImage(buf) === 'gif') {
      return { width: buf.readUInt16LE(6), height: buf.readUInt16LE(8) };
    }
    if (detectImage(buf) === 'jpeg') {
      let i = 2;
      while (i < buf.length) {
        if (buf[i] !== 0xff) { i++; continue; }
        const marker = buf[i + 1];
        if (marker === 0xd8 || marker === 0xd9 || (marker >= 0xd0 && marker <= 0xd7)) { i += 2; continue; }
        const len = buf.readUInt16BE(i + 2);
        if (marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc) {
          return { height: buf.readUInt16BE(i + 5), width: buf.readUInt16BE(i + 7) };
        }
        i += 2 + len;
      }
    }
  } catch (_) {}
  return { width: 320, height: 320 };
}

function randomHex(n) {
  const { randomBytes } = require('crypto');
  return randomBytes(Math.ceil(n / 2)).toString('hex').slice(0, n);
}

module.exports = { XlsxFile, colToIdx, idxToCol, esc, unesc, detectImage, imageSize, richText };
