'use strict';
/**
 * 把 renderer/ 同步到 tauri/ui/ ，并注入 Tauri 的 API 适配层（window.api）
 * 这样界面代码只有一份来源，Electron 和 Tauri 共用。
 * 用法: node tauri/sync-ui.js
 */
const fs = require('fs');
const path = require('path');

const SRC = path.join(__dirname, '..', 'renderer');
const DST = path.join(__dirname, 'ui');

function rmrf(p) { fs.rmSync(p, { recursive: true, force: true }); }
function copyDir(a, b) {
  fs.mkdirSync(b, { recursive: true });
  for (const e of fs.readdirSync(a, { withFileTypes: true })) {
    const s = path.join(a, e.name);
    const d = path.join(b, e.name);
    if (e.isDirectory()) copyDir(s, d);
    else fs.copyFileSync(s, d);
  }
}

rmrf(DST);
copyDir(SRC, DST);

const shim = `'use strict';
/* Tauri 适配层：把原来 Electron preload 暴露的 window.api 映射到 Tauri */
(function () {
  const T = window.__TAURI__;
  if (!T) { console.error('[shim] __TAURI__ 不可用，检查 tauri.conf.json 的 withGlobalTauri'); return; }
  const mapCmd = (cmd) => String(cmd).replace(/[.:]/g, '_').replace(/[A-Z]/g, (c) => '_' + c.toLowerCase());
  window.api = {
    invoke: (cmd, payload) => T.core.invoke(mapCmd(cmd), payload || {}),
    onModel: (cb) => T.event.listen('push_model', (e) => cb(e.payload)),
    onProgress: (cb) => T.event.listen('push_progress', (e) => cb(e.payload)),
    onRefresh: (cb) => T.event.listen('push_refresh', (e) => cb(e.payload)),
    onExternal: (cb) => T.event.listen('push_external', (e) => cb(e.payload)),
  };
  // 图片协议在 Windows 上由 Tauri 映射成 http://galimg.localhost/...
  window.__IMG_BASE__ = 'http://galimg.localhost/i/';
})();
`;
fs.writeFileSync(path.join(DST, 'js', 'tauri-shim.js'), shim);

// 在 vendor/echarts 之前注入 shim
const idx = path.join(DST, 'index.html');
let html = fs.readFileSync(idx, 'utf8');
if (!html.includes('tauri-shim.js')) {
  html = html.replace('<script src="vendor/echarts.min.js"></script>',
    '<script src="js/tauri-shim.js"></script>\n<script src="vendor/echarts.min.js"></script>');
  fs.writeFileSync(idx, html);
}
console.log('ui synced ->', DST);
console.log('files:', fs.readdirSync(path.join(DST, 'js')).length, 'js,', fs.readdirSync(DST).length, 'root entries');
