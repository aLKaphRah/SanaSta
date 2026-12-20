'use strict';
(async function boot() {
  bindGlobal();
  loading(true, '启动中…');
  try {
    S.bootstrap = await API.invoke('app:bootstrap');
    // 必须先读出上次的视图状态：首次 render() 会调用 saveViewState()，
    // 如果晚于它就读取，读到的已经是被默认值(第 0 页)覆盖过的了。
    const savedView = restoreViewState();
    window.addEventListener('resize', debounce(() => { if (S.page === 'stats') resizeCharts(); }, 120));
    if (!S.bootstrap.xlsxExists) {
      renderMissingFile();
      return;
    }
    await loadModel();
    S.ready = true;
    // 还原上次停留的页面 / 作品库页码 / 滚动位置（刷新或重开程序不再回到第一页）
    {
      const view = savedView || {};
      if (view.libPage && S.libPage !== view.libPage) S.libPage = view.libPage;
      if (view.page && PAGE_META[view.page]) go(view.page);
      const pageEl = document.getElementById('page');
      if (pageEl && typeof view.scroll === 'number') {
        pageEl.scrollTop = view.scroll;
        requestAnimationFrame(() => { pageEl.scrollTop = view.scroll; });
      }
    }
    // 后台补齐未缓存的 VNDB 数据与封面
    // 注意：它的响应可能比启动后的第一次写操作更晚到达，若直接 applyModel 会把新数据盖回旧模型。
    // 只在它确实比当前模型更新时才落地。
    API.invoke('model:ensure').then((m) => {
      if (!m) return;
      const oldAt = (S.model && S.model.meta && S.model.meta.loadedAt) || 0;
      const newAt = (m.meta && m.meta.loadedAt) || 0;
      if (newAt >= oldAt) applyModel(m);
    }).catch(() => {});
  } catch (e) {
    console.error(e);
    $('#page').innerHTML = `<div class="empty"><h3>读取失败</h3><p>${esc(e.message || e)}</p>
      <button class="btn primary" onclick="location.reload()">重试</button></div>`;
  } finally {
    loading(false);
  }
})();

function renderMissingFile() {
  $('#page').innerHTML = `
    <div class="empty">
      <h3>找不到评分表</h3>
      <p>当前路径：<span class="mono">${esc(S.bootstrap.xlsxPath)}</span></p>
      <div style="margin-top:16px;display:flex;gap:8px;justify-content:center">
        <button class="btn primary" id="mf-pick">选择表格文件…</button>
        <button class="btn" id="mf-open">打开所在文件夹</button>
      </div>
    </div>`;
  $('#mf-pick').addEventListener('click', async () => {
    loading(true, '读取…');
    const r = await guard(() => API.invoke('dialog:pickXlsx'));
    loading(false);
    if (r && r.ok && r.model) { applyModel(r.model); S.ready = true; }
  });
  $('#mf-open').addEventListener('click', () => API.invoke('dir:open', { which: 'xlsx' }));
}
