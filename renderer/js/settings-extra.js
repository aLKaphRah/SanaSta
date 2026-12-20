'use strict';
/* 设置页追加：评分项自定义（增删改名 + 拖动排序 + 权重/分制）+ 导出行为偏好
 *
 * 设计要点：
 *  1. 拖动只改「界面显示顺序」，列的归属跟着 key 走，绝不搬动表格列；
 *  2. 新增项默认权重 0、5 分制；最多 10 项（表格 C~L 就这么多列）；
 *  3. 应用时把整份列表交给后端，head 与总评公式一起重写。
 */
(function () {
  var base = window.renderSettings;
  var MAX_DIMS = 10;

  window.renderSettings = function (root) {
    base(root);
    var holder = document.createElement('div');
    holder.innerHTML = buildHtml();
    var titles = [].slice.call(root.querySelectorAll('.section-title'));
    var about = titles.filter(function (h) { return h.textContent.indexOf('关于') >= 0; })[0];
    if (about) root.insertBefore(holder, about); else root.appendChild(holder);
    bind(root, holder);
  };

  function modelDims() {
    var list = (S.model && S.model.dims) || [];
    if (list.length) return list;
    return ((S.model && S.model.weights) || []).map(function (d) {
      return { key: d.key, label: d.label, weight: d.weight, scale: d.scale, coef: d.coef, max: d.scale >= 10 ? 10 : 5 };
    });
  }

  function coefOf(weight, scale) {
    var w = Number(weight) || 0, s = Number(scale) || 5;
    return Math.round((w / (10 * s)) * 10000) / 10000;
  }

  function buildHtml() {
    var rows = modelDims().map(function (d, i) {
      return rowHtml({ key: d.key, label: d.label, weight: d.weight, scale: d.scale }, i);
    }).join('');

    return '<div class="section-title"><h2>评分项</h2>'
      + '<span class="hint">可增删改名与排序；拖动 ≡ 只改显示顺序，不会搬动表格列</span></div>'
      + '<div class="card" style="padding:14px 18px">'
      + '<div class="dims-head"><span class="h-col">顺序</span><span class="h-name">名称</span>'
      + '<span class="h-w">权重(%)</span><span class="h-s">分制</span><span class="h-c">系数</span><span class="h-x"></span></div>'
      + '<div id="dims-list">' + rows + '</div>'
      + '<p class="muted" style="font-size:11.5px;margin-top:10px;line-height:1.7">'
      + '系数 = 权重% ÷ (10 × 分制)；五分制维度的系数是权重的两倍（例：人设 16% ÷ 50 = 0.32），与表格公式一致。'
      + '「催眠」这类填负数表示扣分。<span id="d-sum"></span></p>'
      + '<div style="display:flex;gap:8px;align-items:center;margin-top:12px;flex-wrap:wrap">'
      + '<button class="btn" id="d-add">＋ 添加评分项</button>'
      + '<span class="muted" style="font-size:11.5px" id="d-count"></span>'
      + '<span style="flex:1"></span>'
      + '<button class="btn" id="d-reset">恢复默认</button>'
      + '<button class="btn primary" id="d-apply">应用到表格并重算</button>'
      + '</div></div>';
  }

  function rowHtml(d, i) {
    return '<div class="dim-row" data-i="' + i + '" data-key="' + esc(d.key || '') + '">'
      + '<span class="dim-grip" title="拖动调整显示顺序">≡</span>'
      + '<input class="input dim-name" value="' + esc(d.label) + '" maxlength="12" placeholder="名称">'
      + '<input class="input dim-weight" type="number" step="1" min="-100" max="100" value="' + (Number(d.weight) || 0) + '">'
      + '<select class="input dim-scale">'
      + '<option value="5"' + (Number(d.scale) === 5 ? ' selected' : '') + '>5 分制</option>'
      + '<option value="10"' + (Number(d.scale) === 10 ? ' selected' : '') + '>10 分制</option>'
      + '</select>'
      + '<span class="dim-coef mono">' + coefOf(d.weight, d.scale) + '</span>'
      + '<button class="icon-btn dim-del" title="删除这一项">×</button>'
      + '</div>';
  }

  function bind(root, holder) {
    var listEl = holder.querySelector('#dims-list');

    function readRows() {
      return [].slice.call(listEl.querySelectorAll('.dim-row')).map(function (el) {
        return {
          key: el.dataset.key || '',
          label: el.querySelector('.dim-name').value.trim(),
          weight: Number(el.querySelector('.dim-weight').value) || 0,
          scale: Number(el.querySelector('.dim-scale').value) || 5,
        };
      });
    }

    function rerender(rows) {
      listEl.innerHTML = rows.map(function (d, i) {
        return rowHtml({ key: d.key, label: d.label, weight: d.weight, scale: d.scale }, i);
      }).join('');
      // 重新绑定输入联动
      [].slice.call(listEl.querySelectorAll('.dim-row')).forEach(bindRow);
      refreshSummary();
    }

    function refreshSummary() {
      var rows = readRows();
      var sum = rows.reduce(function (a, d) { return a + (d.weight > 0 ? d.weight : 0); }, 0);
      var sumEl = holder.querySelector('#d-sum');
      if (sumEl) sumEl.textContent = '正权重合计 ' + Math.round(sum) + '%' + (Math.abs(sum - 100) > 0.01 ? '（建议 100%，否则总评满分不是 10）' : '');
      var cnt = holder.querySelector('#d-count');
      if (cnt) cnt.textContent = rows.length + ' / ' + MAX_DIMS + ' 项';
    }

    function bindRow(el) {
      var w = el.querySelector('.dim-weight');
      var s = el.querySelector('.dim-scale');
      var c = el.querySelector('.dim-coef');
      function sync() {
        c.textContent = coefOf(w.value, s.value);
        refreshSummary();
      }
      w.addEventListener('input', sync);
      s.addEventListener('change', sync);
      el.querySelector('.dim-del').addEventListener('click', function () {
        var rows = readRows();
        if (rows.length <= 1) return toast('至少保留一个评分项', 'error');
        rows.splice(Number(el.dataset.i), 1);
        rerender(rows);
      });
      // 用 pointer 事件自己实现拖动：Tauri 的窗口默认开着 dragDropEnabled，
      // 会拦掉 HTML5 drag&drop（表现为光标变成 grab 却拖不动），pointer 不受影响。
      var grip = el.querySelector('.dim-grip');
      if (grip) {
        grip.addEventListener('pointerdown', function (e) {
          e.preventDefault();
          var row = el;
          row.classList.add('dragging');
          try { grip.setPointerCapture(e.pointerId); } catch (_) {}
          var moved = false;
          function onMove(ev) {
            var under = document.elementFromPoint(ev.clientX, ev.clientY);
            var target = under && under.closest ? under.closest('.dim-row') : null;
            if (!target || target === row || target.parentNode !== listEl) return;
            var r = target.getBoundingClientRect();
            var before = ev.clientY < r.top + r.height / 2;
            listEl.insertBefore(row, before ? target : target.nextSibling);
            moved = true;
          }
          function onUp() {
            document.removeEventListener('pointermove', onMove);
            document.removeEventListener('pointerup', onUp);
            document.removeEventListener('pointercancel', onUp);
            row.classList.remove('dragging');
            if (moved) rerender(readRows());
          }
          document.addEventListener('pointermove', onMove);
          document.addEventListener('pointerup', onUp);
          document.addEventListener('pointercancel', onUp);
        });
      }
    }

    [].slice.call(listEl.querySelectorAll('.dim-row')).forEach(bindRow);
    refreshSummary();

    holder.querySelector('#d-add').addEventListener('click', function () {
      var rows = readRows();
      if (rows.length >= MAX_DIMS) return toast('最多 ' + MAX_DIMS + ' 个评分项', 'error');
      rows.push({ key: '', label: '新评分项', weight: 0, scale: 5 });
      rerender(rows);
    });

    holder.querySelector('#d-reset').addEventListener('click', function () {
      var d = [
        ['plot', '剧情', 32, 10], ['art', '画风', 17, 10], ['character', '人设', 16, 5],
        ['music', '音乐', 15, 5], ['voice', '配音', 10, 5], ['sugar', '糖分', 6, 5],
        ['system', '系统', 4, 5], ['sleep', '催眠', -15, 5],
      ].map(function (x) { return { key: x[0], label: x[1], weight: x[2], scale: x[3] }; });
      rerender(d);
      toast('已恢复默认八项，点「应用到表格并重算」才会写回', 'ok');
    });

    holder.querySelector('#d-apply').addEventListener('click', async function () {
      var rows = readRows();
      if (rows.some(function (d) { return !d.label; })) return toast('评分项名称不能为空', 'error');
      var btn = holder.querySelector('#d-apply');
      btn.disabled = true;
      loading(true, '写回表头与公式…');
      try {
        var r = await guard(function () { return API.invoke('dims:set', { dims: rows }); });
        if (r && r.ok) {
          if (r.model) applyModel(r.model);
          toast('已应用：表头与总评公式已重写（' + (r.written || 0) + ' 行公式、' + (r.cached || 0) + ' 行数值）', 'ok');
        }
      } finally {
        loading(false);
        if (btn) btn.disabled = false;
      }
    });
  }
})();
