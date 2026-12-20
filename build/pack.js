'use strict';
/**
 * 打包成 exe
 * 注意：Electron 在本机无法从含中文的路径启动（已验证），所以输出必须落在纯英文路径。
 * 输出：C:\dsh\SanaSta\SanaSta.exe
 */
const path = require('path');
const fs = require('fs');
const packager = require('@electron/packager');

const ROOT = path.join(__dirname, '..');
const OUT = 'C:\\dsh';
const NAME = 'SanaSta';

(async () => {
  console.log('[pack] 清理临时文件…');
  for (const f of fs.readdirSync(ROOT)) {
    if (/^__/.test(f)) {
      const p = path.join(ROOT, f);
      try { fs.rmSync(p, { recursive: true, force: true }); } catch (_) {}
    }
  }

  console.log('[pack] 开始打包…');
  const t0 = Date.now();
  const paths = await packager({
    dir: ROOT,
    out: OUT,
    name: NAME,
    platform: 'win32',
    arch: 'x64',
    asar: true,
    overwrite: true,
    prune: true,
    icon: path.join(__dirname, 'sanasta.ico'),
    appVersion: '1.0.0',
    buildVersion: '1.0.0',
    appCopyright: 'VNDB data © VNDB contributors',
    ignore: [
      /^\/__/,
      /^\/tools/,
      /^\/build\/(?!icon)/,
      /^\/dist/,
      /^\/\.git/,
      /^\/\.dsh/,
      /^\/package-lock\.json$/,
      /^\/node_modules\/(echarts|zrender)/,
    ],
    win32metadata: {
      CompanyName: 'SanaSta',
      FileDescription: 'SanaSta - Galgame 游玩数据统计',
      ProductName: 'SanaSta',
      InternalName: 'SanaSta',
      OriginalFilename: 'SanaSta.exe',
    },
  });

  const built = paths[0];
  const target = path.join(OUT, NAME);
  if (built !== target) {
    console.log('[pack] 重命名为', target);
    fs.rmSync(target, { recursive: true, force: true });
    fs.renameSync(built, target);
  }
  // 把 ico 放到程序目录，供快捷方式直接引用（避免图标缓存不刷新）
  fs.copyFileSync(path.join(__dirname, 'sanasta.ico'), path.join(target, NAME + '.ico'));
  // 只保留中英文语言包（其余 ~45MB 用不到）
  try {
    const locDir = path.join(target, 'locales');
    const keep = new Set(['zh-CN.pak', 'en-US.pak']);
    for (const f of fs.readdirSync(locDir)) if (!keep.has(f)) fs.unlinkSync(path.join(locDir, f));
  } catch (e) { console.warn('[pack] locale 裁剪失败', e.message); }

  const exe = path.join(target, NAME + '.exe');
  const size = fs.statSync(exe).size;
  console.log('[pack] 完成', exe, (size / 1024 / 1024).toFixed(1) + ' MB', '用时', ((Date.now() - t0) / 1000).toFixed(0) + 's');
})();
