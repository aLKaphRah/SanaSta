'use strict';
/* ============ ECharts 图表 ============ */
const PALETTE = ['#6f5ce6', '#ff6b9a', '#38bdf8', '#f59e0b', '#10b981', '#a78bfa', '#fb7185', '#22d3ee', '#84cc16', '#f472b6', '#818cf8', '#fbbf24'];
const AXIS_LABEL = { color: '#8d93a8', fontSize: 11 };
const SPLIT_LINE = { lineStyle: { color: '#eef0f6', type: 'dashed' } };

function disposeCharts() {
  Object.values(S.charts).forEach((c) => { try { c.dispose(); } catch (_) {} });
  S.charts = {};
}

function mkChart(id, option) {
  const el = document.getElementById(id);
  if (!el) return null;
  const c = echarts.init(el, null, { renderer: 'canvas' });
  c.setOption(option);
  S.charts[id] = c;
  return c;
}

/** 估算标签宽度（CJK 算 12px、其它 6.4px），给左侧标签留足空间（v2.7.3） */
function estTextWidth(s) {
  let w = 0;
  for (const ch of String(s)) {
    w += /[\u1100-\u11ff\u2e80-\u9fff\u3040-\u30ff\uff00-\uffef]/.test(ch) ? 12 : 6.4;
  }
  return w;
}

/** 横排柱状图（数量 + 占比） */
function hBarOption(items, opts = {}) {
  const maxRows = opts.maxRows || 18;
  let list = items.slice();
  const restLabel = opts.restLabel || '其他';
  let restCount = 0, restShare = 0;
  let restList = [];
  if (list.length > maxRows) {
    restList = list.slice(maxRows);
    restCount = restList.reduce((a, b) => a + b.count, 0);
    restShare = restList.reduce((a, b) => a + (b.share || 0), 0);
    list = list.slice(0, maxRows);
  }
  const names = list.map((x) => x.name);
  const values = list.map((x) => x.count);
  const shares = list.map((x) => x.share);
  const showRest = opts.showRest !== false;
  const restInfo = restCount > 0 ? { n: restList.length, count: restCount, share: restShare } : null;
  if (restCount > 0 && showRest) { names.push(restLabel); values.push(restCount); shares.push(restShare); }
  const labelW = Math.min(260, Math.max(70, Math.ceil(Math.max(40, ...names.map(estTextWidth)) + 10)));
  const height = Math.max(160, names.length * 26 + 40);
  return {
    _rest: restInfo,
    _labelWidth: labelW,
    animationDuration: 500,
    grid: { left: labelW + 12, right: 110, top: 6, bottom: 6 },
    tooltip: {
      trigger: 'axis', axisPointer: { type: 'shadow' },
      backgroundColor: 'rgba(30,32,51,.94)', borderWidth: 0, textStyle: { color: '#fff', fontSize: 12 },
      formatter: (ps) => { const p = ps[0]; return `${p.name}<br/>${p.value} 项 · 占 ${Number(shares[p.dataIndex]).toFixed(1)}%`; },
    },
    xAxis: { type: 'value', splitLine: SPLIT_LINE, axisLabel: AXIS_LABEL, axisLine: { show: false } },
    yAxis: {
      type: 'category', inverse: true, data: names,
      axisLine: { show: false }, axisTick: { show: false },
      axisLabel: { color: '#5c6076', fontSize: 11.5, width: labelW - 4, overflow: 'truncate' },
    },
    series: [{
      type: 'bar', barWidth: '60%',
      data: values.map((v, i) => ({ value: v, itemStyle: { color: i < list.length ? PALETTE[i % PALETTE.length] : '#c9cdd9' } })),
      itemStyle: { borderRadius: [0, 6, 6, 0] },
      label: {
        show: true, position: 'right', color: '#5c6076', fontSize: 11,
        formatter: (p) => `${p.value}  (${Number(shares[p.dataIndex]).toFixed(1)}%)`,
      },
      emphasis: { itemStyle: { shadowBlur: 10, shadowColor: 'rgba(111,92,230,.35)' } },
    }],
    _height: height,
  };
}

function scoreDistOption(bins, summary) {
  const labels = bins.map((b) => b.label);
  const values = bins.map((b) => b.count);
  const maxIdx = values.indexOf(Math.max(...values));
  return {
    animationDuration: 500,
    grid: { left: 8, right: 16, top: 30, bottom: 8, containLabel: true },
    tooltip: {
      trigger: 'axis', axisPointer: { type: 'shadow' },
      backgroundColor: 'rgba(30,32,51,.94)', borderWidth: 0, textStyle: { color: '#fff', fontSize: 12 },
      formatter: (ps) => {
        const i = ps[0].dataIndex;
        const g = bins[i].games.slice(0, 12).join('、');
        return `${bins[i].label} 分<br/>${bins[i].count} 部${g ? '<br/><span style="color:#b9bed0">' + g + (bins[i].games.length > 12 ? ' …' : '') + '</span>' : ''}`;
      },
    },
    xAxis: {
      type: 'category', data: labels, axisLine: { lineStyle: { color: '#e3e5ef' } },
      axisLabel: { ...AXIS_LABEL, rotate: labels.length > 10 ? 40 : 0, fontSize: 10.5 },
      axisTick: { show: false },
    },
    yAxis: { type: 'value', splitLine: SPLIT_LINE, axisLabel: AXIS_LABEL, minInterval: 1 },
    series: [{
      type: 'bar', barWidth: '58%',
      data: values.map((v, i) => ({
        value: v,
        itemStyle: { color: v === 0 ? '#f0f1f6' : (i === maxIdx ? '#6f5ce6' : '#b3aaf5') },
      })),
      itemStyle: { borderRadius: [6, 6, 0, 0] },
      label: { show: true, position: 'top', color: '#5c6076', fontSize: 11, formatter: (p) => (p.value ? p.value : '') },
    }],
  };
}

function donutOption(items, opts = {}) {
  const data = items.map((x, i) => ({
    name: x.name, value: x.count, share: x.share,
    itemStyle: { color: opts.colors ? opts.colors[i % opts.colors.length] : PALETTE[i % PALETTE.length] },
  }));
  return {
    animationDuration: 500,
    tooltip: {
      trigger: 'item', backgroundColor: 'rgba(30,32,51,.94)', borderWidth: 0, textStyle: { color: '#fff', fontSize: 12 },
      formatter: (p) => `${p.name}<br/>${p.value} 位 · 占 ${Number(p.data.share).toFixed(1)}%`,
    },
    legend: { type: 'scroll', orient: 'vertical', right: 6, top: 'center', itemWidth: 9, itemHeight: 9, textStyle: { color: '#5c6076', fontSize: 11.5 } },
    series: [{
      type: 'pie', radius: ['48%', '74%'], center: ['36%', '50%'],
      avoidLabelOverlap: true, padAngle: 2,
      itemStyle: { borderRadius: 5, borderColor: '#fff', borderWidth: 2 },
      label: { show: false },
      emphasis: { label: { show: true, fontSize: 13, fontWeight: 700, formatter: '{b}\n{c}' }, scaleSize: 6 },
      data,
    }],
  };
}

/* 发色分布：外圈 = 全部女主，内圈细环 = 我最爱女主；圆心浮层显示悬停项 */
function hairColorOf(name) {
  const k = String(name || '').replace(/[/／]/g, '');
  return HAIR_CSS[name] || HAIR_CSS[k] || '#c9cdd9';
}

function hairDonutOption(all, fav) {
  const outer = all.map((x) => ({
    name: x.name, value: x.count, share: x.share,
    itemStyle: { color: hairColorOf(x.name) },
  }));
  const favTotal = fav.reduce((a, x) => a + x.count, 0);
  const inner = fav.filter((x) => x.count > 0).map((x) => ({
    name: x.name, value: x.count,
    share: favTotal ? (x.count / favTotal) * 100 : 0,
    itemStyle: { color: hairColorOf(x.name) },
  }));
  const tip = (p) => {
    const tag = p.seriesName === '最爱' ? '最喜爱女主 · ' : '';
    const share = Number(p.data && p.data.share) || 0;
    return `${esc(tag + p.name)}<br/>${p.value} 位 · 占 ${share.toFixed(1)}%`;
  };
  return {
    animationDuration: 500,
    tooltip: {
      trigger: 'item', backgroundColor: 'rgba(30,32,51,.94)', borderWidth: 0,
      textStyle: { color: '#fff', fontSize: 12 }, formatter: tip,
    },
    legend: { type: 'scroll', orient: 'vertical', right: 6, top: 'center', itemWidth: 9, itemHeight: 9, textStyle: { color: '#5c6076', fontSize: 11.5 } },
    series: [
      {
        name: '全部', type: 'pie', radius: ['58%', '80%'], center: ['36%', '50%'],
        avoidLabelOverlap: true, padAngle: 1.5,
        itemStyle: { borderRadius: 4, borderColor: '#fff', borderWidth: 2 },
        label: { show: false }, emphasis: { scaleSize: 5 },
        data: outer,
      },
      {
        name: '最爱', type: 'pie', radius: ['38%', '50%'], center: ['36%', '50%'],
        avoidLabelOverlap: true, padAngle: 1,
        itemStyle: { borderRadius: 3, borderColor: '#fff', borderWidth: 1.5 },
        label: { show: false }, emphasis: { scaleSize: 3 },
        data: inner,
      },
    ],
  };
}

/** 在环图圆心挂一个浮层：默认显示总数，悬停显示该段的数量/颜色/占比 */
function wireHairCenter(inst, all, fav) {
  if (!inst) return;
  const box = inst.getDom();
  if (!box) return;
  box.classList.add('donut-host');
  let el = box.querySelector('.donut-center');
  if (!el) {
    el = document.createElement('div');
    el.className = 'donut-center';
    el.innerHTML = '<div class="dc-name"></div><div class="dc-val"></div>';
    box.appendChild(el);
  }
  const nameEl = el.querySelector('.dc-name');
  const valEl = el.querySelector('.dc-val');
  const allTotal = all.reduce((a, x) => a + x.count, 0);
  const favTotal = fav.reduce((a, x) => a + x.count, 0);
  const reset = () => {
    nameEl.textContent = '全部 ' + allTotal + ' 位';
    valEl.innerHTML = '最喜爱 ' + favTotal + ' 位';
  };
  reset();
  inst.on('mouseover', (p) => {
    if (!p || !p.name) return;
    const share = Number(p.data && p.data.share) || 0;
    nameEl.innerHTML = '<i class="dc-dot" style="background:' + (p.color || '#c9cdd9') + '"></i>' + esc(p.name);
    valEl.textContent = p.value + ' 位 · ' + share.toFixed(1) + '%' + (p.seriesName === '最爱' ? ' · 最爱' : '');
  });
  inst.on('globalout', reset);
  inst.on('mouseout', reset);
}

function devAvgOption(devAvg, full = false) {
  const list = full ? devAvg.slice() : devAvg.slice(0, 15);
  const labelW = Math.min(260, Math.max(70, Math.ceil(Math.max(40, ...list.map((x) => estTextWidth(x.name))) + 10)));
  return {
    _labelWidth: labelW,
    _height: Math.max(160, list.length * 26 + 40),
    animationDuration: 500,
    grid: { left: labelW + 12, right: 70, top: 6, bottom: 6 },
    tooltip: {
      trigger: 'axis', axisPointer: { type: 'shadow' },
      backgroundColor: 'rgba(30,32,51,.94)', borderWidth: 0, textStyle: { color: '#fff', fontSize: 12 },
      formatter: (ps) => { const i = ps[0].dataIndex; return `${list[i].name}<br/>均分 ${list[i].avg} · ${list[i].n} 部`; },
    },
    xAxis: { type: 'value', min: (v) => Math.max(0, Math.floor(v.min - 1)), splitLine: SPLIT_LINE, axisLabel: AXIS_LABEL },
    yAxis: {
      type: 'category', inverse: true, data: list.map((x) => x.name),
      axisLine: { show: false }, axisTick: { show: false },
      axisLabel: { color: '#5c6076', fontSize: 11.5, width: labelW - 4, overflow: 'truncate' },
    },
    series: [{
      type: 'bar', barWidth: '58%',
      data: list.map((x) => ({ value: x.avg, itemStyle: { color: scoreColor(x.avg) } })),
      itemStyle: { borderRadius: [0, 6, 6, 0] },
      label: { show: true, position: 'right', color: '#5c6076', fontSize: 11, formatter: (p) => `${p.value}` },
    }],
  };
}

/** 发售年份 × 作品数（v2.7） */
function releaseYearOption(years) {
  const list = (years || []).slice().sort((a, b) => a.year - b.year);
  return {
    animationDuration: 500,
    grid: { left: 48, right: 20, top: 30, bottom: 46 },
    tooltip: {
      trigger: 'axis', axisPointer: { type: 'shadow' },
      backgroundColor: 'rgba(30,32,51,.94)', borderWidth: 0, textStyle: { color: '#fff', fontSize: 12 },
      formatter: (ps) => {
        const i = ps[0].dataIndex;
        const d = list[i] || {};
        return `${d.year} 年<br/>作品数 ${d.count} 部${d.avg != null ? `<br/>平均总评 ${d.avg}` : ''}`;
      },
    },
    xAxis: {
      type: 'category',
      data: list.map((x) => String(x.year)),
      axisLabel: { color: '#5c6076', fontSize: 11, interval: 'auto', rotate: list.length > 14 ? 35 : 0 },
      axisTick: { show: false },
      axisLine: { lineStyle: { color: '#e6e8f0' } },
    },
    yAxis: { type: 'value', minInterval: 1, splitLine: SPLIT_LINE, axisLabel: AXIS_LABEL },
    series: [{
      type: 'bar',
      data: list.map((x) => x.count),
      barMaxWidth: 34,
      itemStyle: { color: '#7c5cff', borderRadius: [4, 4, 0, 0] },
      label: { show: list.length <= 22, position: 'top', color: '#5b6076', fontSize: 10 },
    }],
  };
}

/** 雷达图（单作品 8 维） */
function radarOption(game) {
  // 各维度分制不同（剧情/画风十分制，其余五分制），按各自满分归一化到 10 分以便比较形状
  const vals = DIM_ORDER.map((k) => Math.round(((Number(game.scores[k]) || 0) / (DIM_MAX[k] || 5)) * 100) / 10);
  return {
    animationDuration: 400,
    tooltip: { backgroundColor: 'rgba(30,32,51,.94)', borderWidth: 0, textStyle: { color: '#fff', fontSize: 12 } },
    radar: {
      radius: '66%', center: ['50%', '54%'],
      indicator: DIM_ORDER.map((k) => ({ name: DIM_LABEL[k] + (DIM_MAX[k] === 10 ? '' : ''), max: 10 })),
      axisLabel: { show: false },
      axisName: { color: '#5c6076', fontSize: 11 },
      splitLine: { lineStyle: { color: '#e9eaf3' } },
      splitArea: { areaStyle: { color: ['rgba(250,250,253,.6)', 'rgba(255,255,255,0)'] } },
      axisLine: { lineStyle: { color: '#e9eaf3' } },
    },
    series: [{
      type: 'radar', symbolSize: 4,
      data: [{ value: vals, name: game.name }],
      areaStyle: { color: 'rgba(111,92,230,.22)' },
      lineStyle: { color: '#6f5ce6', width: 2 },
      itemStyle: { color: '#6f5ce6' },
    }],
  };
}

/* 最喜爱女主的发色：从图墙里带 isFav 标记的图按行聚合 */
function favHairData() {
  const rows = (S.model.wall && S.model.wall.rows) || [];
  const map = {};
  rows.forEach((r) => {
    (r.items || []).forEach((it) => {
      if (!it.isFav) return;
      map[r.label] = (map[r.label] || 0) + 1;
    });
  });
  return Object.keys(map).map((k) => ({ name: k, count: map[k] }));
}

/* 导出时是否展开完整数据（设置 → 导出）；软件内显示始终折叠 */
function chartExportFull() {
  const c = (S.bootstrap && S.bootstrap.config) || {};
  return c.chartExportFull === true;
}

/* 按图表 id 构造"完整数据"的 option（导出用） */
function fullChartOption(id) {
  const st = (S.model && S.model.stats) || {};
  switch (id) {
    case 'chart-dev': { const o = hBarOption(st.developers || [], { maxRows: 1e9 }); delete o._rest; return o; }
    case 'chart-va-all': { const o = hBarOption(st.seiyuuAll || [], { maxRows: 1e9, showRest: false }); delete o._rest; return o; }
    case 'chart-va-fav': { const o = hBarOption(st.seiyuuFav || [], { maxRows: 1e9, showRest: false }); delete o._rest; return o; }
    case 'chart-dev-avg': return devAvgOption(st.devAvg || [], true);
    case 'chart-year': return releaseYearOption(st.releaseYears || []);
    case 'chart-score': return scoreDistOption(st.scoreBins || [], st.summary);
    case 'chart-hair': return hairDonutOption(st.hairDist || [], favHairData());
    default: return null;
  }
}

/* ============ 统计页图表装配 ============ */
function renderStatsCharts(model) {
  const st = model.stats;
  disposeCharts();
  const ex = S.chartsExpanded || {};

  // 折叠的 4 张图支持"展开完整 / 收起"（v2.7.5）；展开时显示全部数据
  const devExp = ex['chart-dev'] === true;
  const dev = hBarOption(st.developers, devExp ? { maxRows: 1e9, labelWidth: 132 } : { maxRows: 15, restLabel: '其他厂商', labelWidth: 132 });
  const devRest = dev._rest; delete dev._rest;
  mkChart('chart-dev', dev);

  const vaAllExp = ex['chart-va-all'] === true;
  const vaAll = hBarOption(st.seiyuuAll, { maxRows: vaAllExp ? 1e9 : 18, labelWidth: 132, showRest: false });
  const vaAllRest = vaAll._rest; delete vaAll._rest;
  mkChart('chart-va-all', vaAll);

  const vaFavExp = ex['chart-va-fav'] === true;
  const vaFav = hBarOption(st.seiyuuFav, { maxRows: vaFavExp ? 1e9 : 16, labelWidth: 132, showRest: false });
  const vaFavRest = vaFav._rest; delete vaFav._rest;
  mkChart('chart-va-fav', vaFav);

  mkChart('chart-score', scoreDistOption(st.scoreBins, st.summary));
  {
    const inst = mkChart('chart-hair', hairDonutOption(st.hairDist, favHairData()));
    wireHairCenter(inst, st.hairDist, favHairData());
  }
  const devAvg = devAvgOption(st.devAvg, ex['chart-dev-avg'] === true);
  mkChart('chart-dev-avg', devAvg);
  mkChart('chart-year', releaseYearOption(st.releaseYears || []));
  setNote('note-year', (st.releaseYears || []).length ? '' : '还没有可统计的发售年份（需要作品已绑定 VNDB 且填有发售日）');

  // 让横向柱状图高度自适应（展开/收起都可逆）
  fitChartHeight('chart-dev', dev._height);
  fitChartHeight('chart-va-all', vaAll._height);
  fitChartHeight('chart-va-fav', vaFav._height);
  fitChartHeight('chart-dev-avg', devAvg._height);

  // 图注：未进图的余量（展开完整时为空）
  setNote('note-dev', devRest && `另有 ${devRest.n} 家厂商各 1 部，合计 ${devRest.count} 部（${devRest.share.toFixed(1)}%）`);
  setNote('note-va-all', vaAllRest && `另有 ${vaAllRest.n} 位声优，合计 ${vaAllRest.count} 次（${vaAllRest.share.toFixed(1)}%）`);
  setNote('note-va-fav', vaFavRest && `另有 ${vaFavRest.n} 位声优，合计 ${vaFavRest.count} 次（${vaFavRest.share.toFixed(1)}%）`);
}
function setNote(id, text) {
  const el = document.getElementById(id);
  if (!el) return;
  el.textContent = text || '';
  el.style.display = text ? 'block' : 'none';
}
function autoHeight(id, h) {
  const el = document.getElementById(id);
  const c = S.charts[id];
  if (el && c && h > el.clientHeight) { el.style.height = h + 'px'; c.resize(); }
}

/** 可逆的图表高度：先恢复 CSS 默认高度，不够再撑高（展开时传完整数据的高度） */
function fitChartHeight(id, h) {
  const el = document.getElementById(id);
  const c = S.charts[id];
  if (!el || !c) return;
  el.style.height = '';
  const base = el.clientHeight || 320;
  const hh = Math.max(base, Number(h) || 0);
  if (hh > base) el.style.height = hh + 'px';
  c.resize();
}

function resizeCharts() {
  Object.values(S.charts).forEach((c) => { try { c.resize(); } catch (_) {} });
}


/** 让图表立即落到动画终态，保证导出/截图拿到完整画面 */
function settleChart(c) {
  if (!c) return;
  try {
    const o = c.getOption();
    c.setOption({ animation: false, animationDuration: 0, series: o.series }, false);
  } catch (_) {}
}

/* 在导出的 PNG 顶部画上标题，避免"不知道是哪张表" */
function withTitle(dataUrl, title, note) {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const pad = 30;
        const head = note ? 104 : 76;
        const W = img.width, H = img.height + head + pad;
        const cv = document.createElement('canvas');
        cv.width = W; cv.height = H;
        const ctx = cv.getContext('2d');
        ctx.fillStyle = '#ffffff'; ctx.fillRect(0, 0, W, H);
        ctx.textBaseline = 'middle';
        ctx.fillStyle = '#1f2333';
        ctx.font = '700 34px "Microsoft YaHei","PingFang SC",sans-serif';
        ctx.fillText(title, pad, 36);
        ctx.fillStyle = '#8b90a6';
        ctx.font = '17px "Microsoft YaHei","PingFang SC",sans-serif';
        ctx.fillText('SanaSta  Galgame 游玩数据统计', pad, 62);
        if (note) {
          ctx.fillStyle = '#5b6076';
          ctx.font = '600 18px "Microsoft YaHei","PingFang SC",sans-serif';
          ctx.fillText(note, pad, 88);
        }
        ctx.strokeStyle = '#e6e8f0'; ctx.lineWidth = 2;
        ctx.beginPath(); ctx.moveTo(pad, head - 4); ctx.lineTo(W - pad, head - 4); ctx.stroke();
        ctx.drawImage(img, 0, head);
        resolve(cv.toDataURL('image/png'));
      } catch (e) { resolve(dataUrl); }
    };
    img.onerror = () => resolve(dataUrl);
    img.src = dataUrl;
  });
}

/* 取某张图表的 PNG（按设置决定是否展开完整数据）；找不到图表时返回 null */
async function chartPng(id, title, note) {
  if (chartExportFull()) {
    const opt = fullChartOption(id);
    if (opt) {
      const rows = Math.max(opt.yAxis && opt.yAxis.data ? opt.yAxis.data.length : 0, 1);
      const isBarH = !!(opt.yAxis && opt.yAxis.type === 'category');
      const labelW = Number(opt._labelWidth) || 0;
      let w = 1100;
      if (labelW) {
        const vals = ((opt.series && opt.series[0] && opt.series[0].data) || []).map((d) => (d && typeof d === 'object' ? Number(d.value) : Number(d)));
        const maxV = Math.max(1, ...vals.map((v) => (Number.isFinite(v) ? v : 0)));
        const plotW = Math.min(880, Math.max(380, maxV * 55 + 180));
        w = labelW + plotW;
      }
      const h = isBarH ? Math.min(4000, Math.max(560, rows * 26 + 80)) : 620;
      const box = document.createElement('div');
      box.style.cssText = `position:fixed;left:-10000px;top:0;width:${w}px;height:${h}px`;
      document.body.appendChild(box);
      const inst = echarts.init(box);
      inst.setOption(opt);
      await new Promise((r) => setTimeout(r, 320));
      settleChart(inst);
      const raw = inst.getDataURL({ type: 'png', pixelRatio: 3, backgroundColor: '#ffffff' });
      inst.dispose();
      box.remove();
      return await withTitle(raw, title, note || '');
    }
  }
  const c = S.charts[id];
  if (!c) return null;
  settleChart(c);
  const raw = c.getDataURL({ type: 'png', pixelRatio: 3, backgroundColor: '#ffffff' });
  return await withTitle(raw, title, note || '');
}

async function downloadChart(id, name) {
  const title = String(name).replace(/\.png$/, '');
  const note = id === 'chart-hair' ? '外圈 = 全部女主　·　内圈细环 = 我最喜爱的女主' : '';
  const dataUrl = await chartPng(id, title, note);
  if (!dataUrl) return;
  const fname = `${title}-${exportStamp()}.png`;
  const r = await guard(() => API.invoke('export:savePng', { files: [{ name: fname, dataUrl }], subdir: 'SanaSta图表' }));
  if (r && r.ok) toast('已保存：' + r.saved[0], 'ok');
}

async function downloadAllCharts() {
  const map = {
    'chart-dev': '厂商分布.png',
    'chart-va-all': '主线女角色声优分布.png',
    'chart-va-fav': '最爱女主声优分布.png',
    'chart-score': '评分区间分布.png',
    'chart-hair': '女主发色分布.png',
    'chart-dev-avg': '厂商平均分.png',
    'chart-year': '发售年份分布.png',
  };
  const titles = {
    'chart-dev': '厂商分布', 'chart-va-all': '主线女角色 声优分布',
    'chart-va-fav': '我最爱女主 声优分布', 'chart-score': '评分区间分布',
    'chart-hair': '女主发色分布', 'chart-dev-avg': '厂商平均分',
    'chart-year': '发售年份 · 作品数',
  };
  const files = [];
  for (const [id, name] of Object.entries(map)) {
    if (!S.charts[id] && !chartExportFull()) continue;
    const note = id === 'chart-hair' ? '外圈 = 全部女主　·　内圈细环 = 我最喜爱的女主' : '';
    const dataUrl = await chartPng(id, titles[id] || String(name).replace(/\.png$/, ''), note);
    if (dataUrl) files.push({ name: String(name).replace(/\.png$/, '') + '-' + exportStamp() + '.png', dataUrl });
  }
  if (!files.length) return toast('还没有可导出的图表', 'error');
  loading(true, '导出图表…');
  const r = await guard(() => API.invoke('export:savePng', { files, subdir: 'SanaSta图表' }));
  if (r && r.ok) toast(`已导出 ${files.length} 张图表到 ${r.dir}`, 'ok');
}

