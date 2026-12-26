# SanaSta · 开发交接文档

> 写给接手维护的人（或未来的自己）。目标：**能在 30 分钟内知道「要改的东西在哪、怎么验证、怎么发版」。**
> 代码位置：`C:\dsh\gal统计\galstats\` · 线上版本 v2.7.6 · 仓库 `github.com/aLKaphRah/SanaSta`

---

## 0. 一分钟概览

| 项 | 值 |
| --- | --- |
| 架构 | Tauri 2（Rust 后端 + 系统 WebView2 前端），无 Electron、无 Node 运行时 |
| 前端 | 纯静态：HTML + 原生 JS + ECharts（`renderer/`，**唯一界面来源**） |
| 后端 | Rust：xlsx 的 XML 手术、模型构建、统计、VNDB 抓取、写回 |
| 打包产物 | `SanaSta.exe`（8.4 MB）+ Inno Setup 安装包（6.67 MB） |
| 程序安装位 | `C:\Apps\SanaSta\`（**千万别放 `C:\dsh` 下**） |
| 用户数据 | `%APPDATA%\SanaSta\`（与程序分离，覆盖安装不丢） |
| 表格 | 用户自己的 `评分表.xlsx`，四张工作表（第 4 张「系列」v2.6 起按需自动创建） |

**核心设计理念**：①界面代码只有一份（`renderer/`），通过脚本同步进外壳；②对用户表格只做**最小改动**（XML 级单元格补丁），绝不整本重存；③所有写操作统一走 `commit()` 管线（备份 → 改内存 → 自检 → 原子替换）。

---

## 1. 架构分层

```
┌────────────────────────── renderer/ （唯一界面来源） ──────────────────────────┐
│ index.html  styles.css  js/{core, pages, pages2, series, achievements, modals, charts, settings-extra, app}.js
│ assets/  icon.png  sidebar.png  background.jpg  loading.png  writing.png（界面装饰图，v2.7.3） │
└───────────────────────────────────┬────────────────────────────────────────────┘
                                    │ node tauri/sync-ui.js  （复制到 tauri/ui/ 并注入 shim）
┌───────────────────────────────────▼────────────────────────────────────────────┐
│ tauri/ui/  ← 编译时被内嵌进 exe（tauri.conf.json 的 frontendDist = ../ui）        │
│ tauri/ui/js/tauri-shim.js  ← 把 window.api.invoke 映射成 Tauri IPC（含命令名转换）│
└───────────────────────────────────┬────────────────────────────────────────────┘
                                    │ window.api.invoke('game:save', {...})
┌───────────────────────────────────▼────────────────────────────────────────────┐
│ src-tauri/src/commands.rs  ← 40 个 IPC 命令；全部写操作经 commit() 管线            │
│   model.rs   解析三个表 → JSON 模型（列布局检测、维度定义）                        │
│   patcher.rs 业务写操作（改分/新建/删除/重命名/卡片/图墙/迁移/自愈）                 │
│   zipxlsx.rs xlsx 的 zip + XML 读写（单元格补丁、图片、结构校验）                   │
│   store.rs   配置/缓存/映射/个人资料/备份/图片缓存                                 │
│   stats.rs   统计聚合（厂商、声优、发色、评分分布）                                 │
│   vndb.rs    VNDB API（搜索、作品、角色、图片下载，含限流）                          │
│   template.rs 生成标准空白表格                                                     │
└───────────────────────────────────┬────────────────────────────────────────────┘
                                    │
                        用户的 评分表.xlsx（写回，写前备份）
```

---

## 2. 目录树与文件职责

```
C:\dsh\gal统计\galstats\
├─ renderer\                    ★ 界面唯一来源（改界面只改这里）
│  ├─ index.html            78  外壳：侧栏 + 内容区 + 模态/抽屉容器
│  ├─ styles.css           427  全部样式
│  └─ js\
│     ├─ core.js           350  全局状态 S、页面路由 go()、applyModel、偏好应用、通用工具
│     ├─ pages.js          811  作品库/女主/统计/图墙/匹配 五页渲染 + 卡片/抽屉/导出总表/作品卡片
│     ├─ pages2.js         550  设置页（含偏好项、备份、缓存、数据路径、评分项入口、图墙去重）
│     ├─ series.js         711  系列管理页 + 系列编辑器 + 多选名单/女主选择器 + 共用女主同步
│     ├─ modals.js         480  各类弹窗：新建作品、批量导入、匹配、改绑、图墙追加/移动、更新提示
│     ├─ charts.js         381  ECharts 六张图 + 导出（withTitle） + 双环图圆心浮层
│     ├─ settings-extra.js 177  评分项编辑器（改名/拖动排序/权重/分制/增删）
│     └─ app.js             55  启动引导 boot()（含视图状态还原）
│
├─ tauri\                      外壳
│  ├─ sync-ui.js               把 renderer/ 同步到 tauri/ui/ 并生成 tauri-shim.js ★构建必跑
│  └─ src-tauri\
│     ├─ src\
│     │  ├─ main.rs        500  窗口/托盘/文件监听/事件循环 + IPC 注册 + 窗口尺寸收进工作区
│     │  ├─ commands.rs   2800  44 个 IPC 命令 + commit() 写回管线 + build_model + 系列/成就聚合
│     │  ├─ patcher.rs    1098  业务写操作（全部通过 Xlsx 的单元格/行接口）+ 系列表写入
│     │  ├─ zipxlsx.rs    1475  zip/XML 底层（读 sheet、写单元格、图片、结构校验、按需新建工作表）
│     │  ├─ model.rs       560  列布局常量与检测、DimDef/dim_list、parse_games、parse_series 等解析
│     │  ├─ store.rs       590  Config、缓存、映射（含系列女主绑定）、profile、备份、图片缓存、数据目录
│     │  ├─ vndb.rs        376  VNDB API 客户端（搜索/作品/角色/图片，限流与重试）
│     │  ├─ stats.rs       380  统计聚合（v2.6 起按 VNDB 角色 ID 去重）
│     │  ├─ template.rs    170  生成标准空白表格（含四张表、cellimages 骨架）
│     │  ├─ achievements.rs 900  成就目录/判定/只增不减状态（v2.7，含作品类）
│     │  └─ lib.rs           9  模块导出
│     ├─ assets\works_achievements.json  作品类成就目录（标题/VNDB ID/会社/女主，可编辑）
│     └─ src\bin\              22 个验证/调试程序（见第 11 节）
│
├─ build\installer.iss          Inno Setup 脚本（版本号在这里也有一处）
├─ dist\SanaSta.exe             打包进安装包的 exe（构建产物）
├─ output\SanaSta-<ver>-Setup.exe  安装包产物
├─ docs\*.png                   仓库用截图
├─ seed\                        随包种子数据
├─ tools\                       造数据脚本
└─ main\                        已退役的 Electron 后端（只读参考，别改）
```

> `C:\Apps\SanaSta-repo\` 是给 GitHub 用的干净副本（README / LICENSE / docs / 使用说明），`dist` 不进 git。

---

## 3. 前端：改哪一页去哪个文件

| 想改的内容 | 文件 | 入口函数 |
| --- | --- | --- |
| 页面路由、全局状态、每页标题 | `core.js` | `PAGE_META`、`go(page)`、`render()`、`S` |
| 模型落地到界面（统一入口） | `core.js` | `applyModel(m)` / `applyModelKeepingView(m)` |
| 作品库卡片、分页 | `pages.js` | `renderLibrary`、`gameCard`、`pagerBar` |
| 作品抽屉（改分/备注/删除/重命名/导出卡片） | `pages.js` | `openGameDrawer`、`exportGameCard` |
| 最喜爱女主页 | `pages.js` | `renderFavorites`、`favCard` |
| 系列管理页 | `series.js` | `renderSeries`、`seriesBar`、`openSeriesEditor` |
| 系列编辑器 / 多选名单 | `series.js` | `openSeriesLibraryPicker`、`openSeriesVnPicker`、`openSeriesFavPicker` |
| 卡片/抽屉上的系列胶囊 | `series.js` | `seriesChipRow`（关闭系列功能时自动隐藏） |
| 新建作品后并入系列（共用女主） | `series.js` | `attachGameToSeries`、`updateSeriesFavs` |
| 最喜爱女主改名 | `pages.js` | `openFavRenameModal` + `favorite_rename`（迁移 mapping 键、同步 seriesFav 与系列表 B 列） |
| 最喜爱女主换绑 | `modals.js` + `favorite_rebind` + `patcher.set_favorite_image` | 必须走 rebind（写名字+换表 2 立绘+带成就事件）；`mapping:bindFavorite` 只改映射不写表（v2.7.1 前换绑 bug 来源） |
| 导出命名/总表布局 | `pages.js`(exportAllGames) + `charts.js`(downloadChart/downloadAllCharts) + `core.js`(exportStamp) | 文件名带排序方式与时分（Windows 不能带冒号），避免覆盖；双列时斑马底色必须每行只填一次（v2.7.2 修过左栏丢行） |
| 统计总览页（统计卡 + 六图） | `pages.js`/`charts.js` | `renderStats` → `renderStatsCharts`、各 `*Option` |
| 立绘图墙 | `pages.js` | `renderWall` |
| 匹配管理页 | `pages.js`/`modals.js` | `renderMatching`、`openGameMatcher`、`openFavoriteMatcher` |
| 设置页（偏好/备份/缓存/路径） | `pages2.js` | `renderSettings` |
| 评分项编辑器 | `settings-extra.js` | 该文件顶部的渲染与事件绑定 |
| 新建作品/批量导入/改绑/图墙操作弹窗 | `modals.js` | `openCreateGameModal`、`openBatchImportModal`、`openWallAddModal`、`openWallMoveModal` |
| 图表与图表导出 | `charts.js` | `mkChart`、`donutOption`、`hairDonutOption`、`downloadChart`、`downloadAllCharts`、`withTitle` |
| 导出总表 | `pages.js`/`modals.js` | `openExportAllModal` → `exportAllGames` |
| 启动流程、视图记忆 | `app.js` | `boot()`、`restoreViewState()`（**必须在 loadModel 前调用**） |

**前端五个必须知道的机制**
1. **命令名映射**：`window.api.invoke('game:save')` → shim 转成 `game_save`。
   规则：`cmd.replace(/[.:]/g,'_').replace(/[A-Z]/g, c => '_' + c.toLowerCase())`。
   **新增 IPC 时，Rust 侧函数名必须等于转换后的字符串**，否则报 `command not found`。
2. **自动刷新**：`API.invoke` 被包装过一次（`API._modelWrapped`）——只要返回值里带 `model`，就自动 `applyModelKeepingView`（保留页码与滚动）。**偏好类命令（`config:`/`profile:`）只回填模型、不重渲染**（否则会把你刚点的开关画回旧值）。
3. **维度常量**：`DIM_ORDER` / `DIM_LABEL` / `DIM_MAX` 定义在 `core.js`，由 `syncDims()` 从 `S.model.dims` **原地**同步；必须写在 `applyModel` 里 `S.model = m` **之后**。
4. **系列相关**：`model.series`（系列名 / 女主 / 成员）与 `games[].series`（该作所属系列名）来自后端聚合；`seriesEnabled` 关闭时 `seriesChipRow()` 返回空、`syncSeriesNav()` 给入口加 `.disabled`（`go('series')` 会被拦住）。偏好类命令只回填模型，改完要 `applyModel(r.model)` 才会刷新侧边栏置灰状态。
5. **女主查找**：`favoriteOfGame(g)`（core.js）**先按表格内作品名、再按 vnId**——系列共用女主时卡片上的 vnId 是「女主的作品」，不是这部作品的 VN。

---

## 4. 后端：每个模块管什么

### `zipxlsx.rs`（最底层，改之前先读第 8 节）
- `Xlsx::open / save`：zip 读写；`sheet_part(name)` 按名称解析工作表部件。
- 读：`read_sheet(name)` → `parse_sheet_xml`（**同列重复时保留第一份**）。
- 写：`set_cell / set_cell_opt`（替换或插入单元格）、`set_row_styled`（整行重写）、`set_cell_cached_value`（只改公式缓存值 `<v>`）、`set_formula_text`（只改 `<f>` 文本）。
- 定位：`scan_rows`（手写扫描所有行）、`find_row_range`、`find_cell_span`（**只在同号行内找**）、`find_cell_in`。
- 结构校验：`fix_misplaced_cells`（错位单元格搬回/丢弃）、
ormalize_rows`（重复行/单元格收敛）。
- 图片：`cell_image_bytes`、`append_cell_image`（WPS DISPIMG 全套部件）、`image_size`、`ensure_cellimages`。
- **按需新建工作表**：`ensure_sheet(name)`（v2.6，给「系列」表用）——同步改四处：`xl/workbook.xml` 的 `<sheets>`、`xl/_rels/workbook.xml.rels`、`[Content_Types].xml`、新 sheet 部件本身；`rId` 取现有最大编号 +1。

### `model.rs`
- 列常量：`DIM_COLS`(C..L)、`ADJ_COL`(M)、`TOTAL_COL`(N)、`NOTE_COL`(O)；老布局兼容 `detect_layout_v2`（看 N1 表头）。
- 维度：`DimDef{key,label,col}`、`default_dims()`、`dim_list()`（保留已存列、给新项分配空列）。
- 计算：`compute_total`、`formula_for`、`weight_meta`。
- 解析：`parse_games` / `parse_favorites` / `parse_wall`；v2.6 起还有 `parse_series` / `parse_series_member_line` / `format_series_member` / `split_names`（系列表第 4 张）。

### `patcher.rs`（业务写操作）
`append_game`、`set_game_scores`、`set_game_note`、`set_game_name_by_row`、`game_delete`、`rename_favorite_title`、`append_favorite_card`、`append_wall_images`（**插入时按图片哈希去重**）、`move_wall_image`、`migrate_layout`、`apply_weight_config`、`repair_tail_columns`、`save_clean`（**四处写盘都走它**）。
v2.6 新增：`write_series`（整表重写第 4 张表）、`append_series_member`、`remove_series_member`、`rename_series_member`、`set_favorite_card_char`（换女主卡的名字+立绘）、`dedupe_wall`（启动时清理重复立绘）。

### `commands.rs`（IPC + 写回管线）
- 模型：`build_model` / `build_model_with(&Xlsx)`（延迟写入时用内存表）。
- 写回：`commit(state, mutator)` ← **所有写命令的唯一入口**（详见第 7 节）。
- 其它：`config_set`、`dims_set`、`flush_pending`、`export_save_png`、`update_check/install`、`game_create(_batch)`、各种 `vndb_*`。

### `store.rs`
`Config`（全部偏好）、`cache`（VNDB 数据）、`mapping`（名字→VNDB 绑定）、`profile`（用户名/头像）、`backup()`、图片缓存（`cache/images`）、数据目录写探针与便携回退。

### `vndb.rs`
`search_vn`、`fetch_vn_full`、`search_character`、`fetch_character`、`download_image`。
**两套限流**：API 走 340ms 全局节流；图片走独立闸门（并发 4 + 60ms 间隔 + 429/403/5xx 退避重试）。

### `main.rs`
建档窗口（`--data-dir` 支持、测试实例标题）、**托盘**（`tray-icon` feature）、关闭行为（`closeAction=exit|tray`）、`spawn_watcher`（文件变化 → 重建模型 → `push_model` 事件，自己的写入 2.5s 内跳过）、退出时 `flush_pending`。

---

## 5. IPC 命令清单（44 个）

> 前端调用名 → 后端函数名（驼峰/冒号被转换）。下表给后端名。

| 分类 | 命令 |
| --- | --- |
| 启动/模型 | `app_bootstrap`、`model_load`、`model_ensure` |
| 配置/偏好 | `config_set`、`config_weights`、`dims_set`、`profile_set` |
| 作品写操作 | `game_save`、`game_note`、`game_delete`、`game_rename`、`game_create`、`game_create_batch` |
| 女主/图墙 | `favorite_create`、`favorite_rename`、`favorite_rebind`、`wall_move`、`wall_append_for_game`、`wall_dedupe`（清理重复立绘） |
| 系列 | `series_save`（全量保存/删除）、`series_apply_single_favorite`（把多部作品女主统一成系列女主） |
| 成就 | `achievements_reset`（清空并立即按当前数据重算） |
| 映射 | `mapping_bind_game`、`mapping_bind_favorite` |
| VNDB | `vndb_search`、`vndb_vn`、`vndb_primary_female`、`vndb_search_character`、`vndb_character` |
| 图片 | `img_ensure` |
| 延迟写入 | `flush_writes` |
| 备份/缓存/目录 | `backup_list`、`backup_restore`、`cache_clear`、`dir_open`、`file_open_xlsx`、`dialog_pick_xlsx`、`dialog_pick_export_dir` |
| 导出 | `export_save_png` |
| 更新 | `update_check`、`update_install` |
| 调试 | `debug_report`、`diag_write`、`debug_emit` |

---

## 6. 数据模型

### 6.1 配置（`%APPDATA%\SanaSta\config.json`，camelCase）
`xlsxPath`、`backupKeep`、`pageSize`、`sheetNames{games,favorites,wall,series}`、`vaCountAll`、`weights`、`scales`、`dims[]`、
amePrefer`(original|romaji)、`titleFrom`(input|original)、`clickOutsideClose`、`closeAction`(exit|tray)、`autoWrite`、`openExportDir`、`exportDir`、**`seriesEnabled`（默认 true）**、**`seriesFavMulti`（默认 false=单个女主）**、**`achievementsEnabled`（默认 true）**、**`achievementToast`（off/3s/5s/10s/manual，默认 5s）**、**`chartExportFull`（默认 false=折叠导出）**、**`sumSheetColumns`（"1"/"2"，默认 "1"）**、**`uiBeautify`（默认 true，界面美化）**、**`backupKeep`（0=不备份 / 10 / 20 / 30 / 32767=无上限，默认 10）与 `backupKeepCustom`（是否主动改过，老默认 30 自动迁到 10）**。
> Rust 侧 `#[serde(rename_all="camelCase")]`，**新增字段一律加 `#[serde(default)]`**，否则老配置解析失败会静默回落默认值。`SheetNames` 已加容器级 `#[serde(default)]`，老 config 缺 `series` 时自动补 "系列"。

### 6.2 表格列布局（v2.5 起）
A 序号 · B 游戏名 · **C～L 评分项（最多 10）** · **M 主观调整 · N 总评（公式） · O 备注**
老布局（K 调整 / L 总评 / M 备注）由 `detect_layout_v2`（看 N1 是否有表头）自动识别，运行时生效、不落盘。

### 6.2.1 第 4 张表「系列」（v2.6 新增，程序自己维护）
| 列 | 内容 |
| --- | --- |
| A 系列名称 | 用户自定义名字 |
| B 最喜爱女主 | 多个用「、」分隔（显示名；角色 ID 存在 `mapping.json` 的 `seriesFav`） |
| C 成员 | **一行一个**：库内作品写 `名称 (v12345)`，未入库作品用其 VNDB ID，没有 ID 就只写名字 |

> 这张表**没有公式、没有图片**，所以 `write_series` 直接整表重写（安全性由 `commit()` 的临时文件 + 自检保证）；其余三张表仍然只做最小单元格补丁。
> 老表格没有这张表属正常：`ensure_sheet` 自动补出来；不启用系列功能则不建。
> B 列只存显示名：`favorite_rename` 改女主名时会按 `charId` 找到 `mapping.seriesFav` 里的显示名，再用 `rename_series_favorite_name` 同步改写这里的 B 列，避免改名后系列认不到人。

### 6.3 其它文件
`cache.json`（VNDB 数据）· `mapping.json`（名字↔VNDB；v2.6 起还有 `seriesFav: {系列名: [{vnId,charId,displayName}]}`）· `profile.json`（用户名/头像）· `achievements.json`（成就状态，v2.7；含 `work_progress` 作品类进度）· `backups\评分表_<时间戳>.xlsx` · `cache\images\`（`vn_*`、`cell_*`、`fav_*`、`char_*`）。

---

## 7. 写回管线 `commit()`（改数据相关必读）

```
commit(state, mutator):
  1) 若 config.autoWrite == false → 【延迟分支】
       取/建常驻内存 Patcher（AppState.pending）→ mutator 改内存
       → pending_edits += 1（必须在建模型之前）→ build_model_with(内存表) → 返回，不落盘
  2) 正常分支：
       is_locked / file_writable 检查 → 备份（backups\）
       Patcher::open → mutator(&mut patcher)
       save_clean(同目录临时文件)；不可写则退到数据目录
       自检：重新打开临时文件并 parse_games；若存在「系列」表还要能 read_sheet，任何一步失败就放弃修改
       原子替换：copy → rename → 删后重写（三次尝试）
       失败：另存 数据目录\评分表.已修改.xlsx + 写 last-write-error.txt，返回明确错误
       state.last_write_at = now()   ← watcher 靠它跳过自身写入
       build_model(state) → 返回给前端（前端自动刷新）
```

延迟写入的落盘时机：设置页「立即写入本地」（`flush:writes`）与 **`RunEvent::ExitRequested`**（退出时同步落盘）。收进托盘**不算**退出，不落盘。

---

## 8. ★ 写回层的结构安全约定（踩过大坑，务必遵守）

历史事故：写回层把同一单元格写成两份（甚至写进错误的行），写入改第一份、解析读后面那份 → **界面永远显示旧值**（`v2.5.5` 才修好）。现在的约定：

1. **`find_cell_span` 只在「行号与引用一致」的行内查找**，找不到返回 `None`，**绝不全表乱找**。
2. `find_row_range` / `find_cell_span` 用**手写字节扫描**（`scan_rows`），不要改回正则——正则对 `<rowBreaks>`、属性顺序、自闭合、重复结构都不可靠。
3. 所有写盘走 `Patcher::save_clean`：先 `fix_misplaced_cells`（错位单元格：目标行已有同引用就丢弃错位那份）+ 
ormalize_rows`（重复行/重复单元格收敛，保留第一份），再 `save`。
4. 解析侧 `parse_sheet_xml` 对同列重复**保留第一份**，与写入侧语义一致。
5. **`set_cell` / `set_row_styled` 的"补插单元格"分支仍是老实现**：涉及"新增/追加单元格"的场景，改完必须用 `rowdbg` 验证写出来的行结构是干净的（见第 11 节）。
6. **`ensure_sheet`（v2.6）只给程序自己维护的「系列」表用**：它要同步改 workbook / rels / content-types 三处 XML，任何一个写错都会让整个文件打不开。改这里之后必须跑 `seriestest`（含 XML 三处断言）+ 用真实表格副本启动一次 GUI；`commit()` 的自检也要保留"能 read_sheet 系列表"这一条。
7. **图墙去重只按「图片内容哈希 / 已知角色 ID」**：VNDB 的角色图是每个角色一张，所以哈希相同即同一角色；`append_wall_images` 从源头跳过已存在的图，`dedupe_wall` 只清表格里已有的重复，两者不要混用其它判据（曾按名字/位置去重导致误删）。

---

## 9. 常见改动「去哪改」

| 我要做的事 | 改哪里 | 别忘了 |
| --- | --- | --- |
| 加一个偏好开关 | `store.rs`(Config 字段) + `commands.rs`(`config_set` 参数) + `pages2.js`(渲染与事件) | 前端偏好类命令不重渲染；`#[serde(default)]` |
| 改卡片外观 | `pages.js` 的 `gameCard` + `styles.css` | 卡片评分条要遍历 `DIM_ORDER`，不要硬编码 |
| 改导出卡片排版 | `pages.js` 的 `exportGameCard` | 高度必须由条目数推导（见 lesson：不能写死像素） |
| 加一张统计图 | `stats.rs`(聚合) + `model` 里塞进 model + `charts.js`(option) + `pages.js`(renderStatsCharts) | 导出图要自解释（标题/副标题/图例） |
| 改评分项相关 | `settings-extra.js`(编辑器) + `dims_set` + `patcher.apply_weight_config` | 拖动只改显示顺序，不动表格列 |
| 系列功能/系列表 | `model.rs`(parse_series) + `patcher.write_series` + `commands.rs`(series_save/build_model 聚合) + `series.js` | 改表结构要同步 `write_series`、`format_series_member`、`parse_series_member_line`、`seriestest` |
| 系列共用女主 | `commands.rs`(`series_apply_single_favorite`) + `patcher.set_favorite_card_char` + `series.js`(`attachGameToSeries`) | 女主查找一律用 `favoriteOfGame`（先名字后 vnId） |
| 图墙重复清理 | `patcher.append_wall_images`(插入拦截) + `patcher.dedupe_wall` + `commands.rs`(启动 `ensure_wall_deduped`) | 判据是图片内容哈希，别改回名字/位置 |
| 统计去重口径 | `stats.rs`(`char_seen` 按 `ch.id`) + `commands.rs` 图墙去重后传 `wall_counts` | 统计卡「已去重 N」来自 `summary.mainCharDuplicates/favDuplicates` |
| 默认窗口尺寸 | `main.rs`(`DEFAULT_WIN_W/H`、`fit_window_to_work_area`) | 屏幕放不下时要收进工作区，否则底部被任务栏挡住 |
| 成就判定/新增成就 | `achievements.rs`(目录+`evaluate`) + `commands.rs`(`build_model` 组装 `AchData`) + `achievements.js` | 状态只增不减；首次回溯只汇总；统计类按角色 ID 去重；新增一类要同步 `build_items` |
| 作品类成就 | `assets/works_achievements.json`(数据) + `achievements.rs`(`work_current`/`game_matches_target`) | 按 VNDB ID 匹配、名字兜底；进度存 `achievements.json` 的 `work_progress`（只增不减）；首次静默初始化 |
| 加统计图表 | `stats.rs`(聚合) + `charts.js`(option/导出) + `pages2.js`(renderStats) | 导出标题要自解释；`downloadAllCharts` 的 map 也要加 |
| 改列结构/迁移 | `model.rs`(列常量) + `patcher.migrate_layout` | 迁移前备份、双布局兼容、全库 grep 硬编码列号 |
| 加 VNDB 字段 | `vndb.rs` + `commands.rs` 的 `vn_json` + 前端展示 | 日文原名优先 |
| 加一个 IPC 命令 | `commands.rs` 写函数 + `main.rs` 注册 | 名字要匹配 shim 的转换规则 |
| 改托盘/关闭行为 | `main.rs`(`build_tray`、`CloseRequested`) + `store.rs`(`close_action`) | 收进托盘不写盘 |
| 改数据目录/便携逻辑 | `main.rs`(`data_root`、`EXPLICIT_DATA_DIR`) + `store.rs` | 测试实例必须强制改写到自己目录 |
| 发新版本 | 见第 10 节 | 四处版本号 + 发版前让用户验证 |

---

## 10. 构建与发布（**严格按顺序**）

```powershell
cd C:\dsh\gal统计\galstats
node tauri/sync-ui.js                     # ★ 改了 renderer 就必须先跑，否则界面改动不进包
cd tauri/src-tauri
$env:PATH="$env:USERPROFILE\.cargo\bin;$env:PATH"
cargo build --release                     # 首次约 8 分钟，增量 1–2 分钟
Copy-Item target\release\sanasta.exe 'C:\Apps\SanaSta\SanaSta.exe' -Force   # 先给用户/测试实例验证
```

**发版硬规则（用户明确要求）**：改完代码后**只**把新 exe 部署到 `C:\Apps\SanaSta`（正式版与测试版共用），清空/准备好测试实例 `C:\Apps\SanaStaDev`，然后用 `ask_user_question` 列出验证点请他实测；**通过后**才：

1. 四处同步版本号：`commands.rs` 的 `APP_VERSION`、`tauri.conf.json`、`build/installer.iss` 的 `MyAppVersion`、`package.json`；
2. **刷新 `dist\` 里的取件**（安装脚本从这里读文件，漏了就会打进旧东西）：
   ```powershell
   Copy-Item target\release\sanasta.exe dist\SanaSta.exe -Force
   Copy-Item 'C:\dsh\gal统计\SanaSta 使用说明.md' dist\使用说明.md -Force   # ★ 极易漏：曾导致安装包带 v2.1 的旧说明
   ```
3. `& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" build\installer.iss` → `output\SanaSta-<ver>-Setup.exe`
4. **安装包必须在 `C:\dsh` 之外运行**（否则退出码 1 且无日志）
5. 用凭据管理器的 `gho_` 令牌调 GitHub API 建 Release 并上传附件（`upload.github.com/.../assets?name=...`）
6. 更新使用说明（本地 + `C:\Apps\SanaSta-repo` + Contents API 推送）

---

## 11. 调试与验证工具

**环境变量钩子**（发布版仍可用，不影响正常启动）

| 变量 | 作用 |
| --- | --- |
| `SANASTA_DATA_DIR` | 指定数据目录（等价于 `--data-dir`，但优先级更低） |
| `SANASTA_PAGE` | 启动后自动切到某页（`library/favorites/series/stats/wall/matching/settings`） |
| `SANASTA_JS` | 启动 6 秒后注入一段 JS（自动化验证的主力） |
| `SANASTA_EXPORT_DIR` | 覆盖导出根目录（测导出不污染真实目录） |

**前端上报**：注入脚本里调 `window.api.invoke('debug_report', { text: 'XXX ' + JSON.stringify(obj) })`，结果会打在 exe 的 stderr（用 `Start-Process -RedirectStandardError` 接）。

**`src/bin/` 验证程序**（`cargo run --release --bin <name>`，**不经过 GUI**，几秒出结论）

| bin | 用途 |
| --- | --- |
| `rowdbg` | ★ 新建→改分的行结构验证（写完的行是否干净） |
| `flowdbg` | ★ 连续改分，验证读回的 total 是否跟随 |
| `savedbg` / `parsedbg` | 保存/解析行为验证 |
| `finddbg` | 检查 `find_cell_span` 命中位置（排查重复单元格） |
| `repairdbg` / `dedupedbg` | 结构修复与规范化 |
| `scoredbg` / `tendbg` / `setrow` | 评分写入、10 项配置、行写入 |
| `migtest` | 列迁移（K/L/M → M/N/O） |
| `perftest` | 性能（追加 N 部计时） |
| `probe` / `wprobe` | 数据目录写探针 |
| `ctest` / `citest` / `deltest` | commit / 单元格图片 / 删除 |
| `wtest` / `vndbtest` | xlsx 读写 / VNDB 接口 |
| `seriestest` | ★ v2.6：系列表建表/写入/解析/成员追加/女主换人/图墙去重 全链路（含 workbook、rels、content-types 三处 XML 断言） |
| `achdbg` | ★ v2.7：成就判定全类目（阶段/勋章/统计/其它/作品类）、只增不减、统计字段替换、回溯汇总、不重复弹、作品进度事件 |
| `achreal` | 用真实数据副本跑一遍 `build_model`，打印成就状态与发色/声优/会社/偏度分布（调参用） |

**GUI 自动化验证要点**：用 `Start-Process ... -RedirectStandardError 文件 -PassThru` 起程序（GUI 子进程会继承 stdout 导致工具挂死）；注入脚本等页面就绪要用 **300ms 短轮询**（不活跃窗口的长 `setTimeout` 会被 WebView 节流）；截图用 `PrintWindow`，但**它抓到的是旧帧**，需先 `SetWindowPos` 把窗口宽缩 1px 再复原强制重绘。

---

## 12. 环境与已知坑

- **`C:\dsh` 限制**：从该目录启动的程序只能写自己目录，其它位置一律 `os error 5`。所以程序装 `C:\Apps\SanaSta`，安装包也要在 `C:\dsh` 之外运行。
- **工具链**：Rust 1.100.0（`%USERPROFILE%\.cargo\bin`，不在 PATH）+ VS 2022 Build Tools + **Windows SDK 10.0.22621**（缺了报 `LNK1104 kernel32.lib`）+ WebView2 运行时。
- **托盘**：`Cargo.toml` 的 `tauri = { features = ["tray-icon"] }`，本机 cargo 缓存里有 `tray-icon-0.25.1`，可离线编译。
- **`std::sync::Mutex` 不可重入**：同一个命令里第二次 `state.lock()` 会**永久阻塞**（界面"冻住"、无任何报错）。取值后立刻离开作用域，或复用同一个 guard。
- **serde camelCase**：配置解析失败要报错，不静默 Default（历史上差点写到用户真实表格）。
- **`Shared` 不是 Arc**：跨 `await` 的后台任务拿不到 `state`，别想着"丢后台"就完事。
- **`await` 批量网络/磁盘操作不能放在用户等待的命令末尾**（曾导致"新建一部作品卡一分钟"）。
- **SmartScreen**：exe 未签名，首次运行会提示；自签名证书**不能**解决信誉判定，需要 OV/EV 或 Trusted Signing。
- **升级不丢配置的验证法**：安装前后各取一次 `config.json` / `profile.json` 的 `Get-FileHash` 比对。
- **屏幕缩放**：本机 1920×1080 @125% → 逻辑工作区只有 **1536×816**。Tauri 的 `inner_size` 是逻辑像素，1660×960 会被系统钳到任务栏外；`fit_window_to_work_area` 用 `SystemParametersInfoW(SPI_GETWORKAREA)` + 显示器 scale 再收一次，保证完整落在桌面内（大屏仍是 1660×960）。
- **成就事件只随第一次模型返回**：`commit` 内部已经 `build_model` 过一次；命令末尾不要再 `build_model` 一次，否则解锁事件在第一次就被消耗、返回给前端的是空 `unlocks`（`game:create` 曾因此"成就拿到了但不弹提示"，v2.7 修复为复用 commit 的模型）。
- **DSH 沙箱下不要指望 GUI 自动化**：受限沙箱里 WebView2 创建会失败（`HRESULT(0x8000FFFF)`，命名管道/COM 被拦）；需要在不限沙箱的普通进程里 `Start-Process` 起 exe。数据目录放在 `C:\dsh` 下同样会失败（WebView2 用户目录写不了），调试实例请放 `C:\Apps\...`。

---

## 13. 已知未完成 / 风险清单

| 项 | 说明 |
| --- | --- |
| `dialog:pickXlsx` | 还没有在真机上点过（选择表格对话框），建议优先实测一次 |
| `set_cell` 补插分支 | 仍是老实现，只在"新增单元格/整行追加"时触发；改这块前先用 `rowdbg` 验证 |
| 旧 Electron 备份 | `C:\dsh\SanaSta-electron`（316 MB）待用户确认后删除 |
| `dist\使用说明.md` 曾长期未刷新 | 2026-11-26 发现安装包一直带 v2.1 的旧说明；已修，并在第 10 节把它写成构建步骤 |
| 代码签名 | 未签名，需 OV/EV 证书或 Microsoft Trusted Signing |
| 2P 折叠检验等 | 与本项目无关（属于 astravarlc） |
| 系列表整表重写 | `write_series` 是整表重写（该表无公式/图片，安全）；但**不要**把它推广到前三张表 |
| 图墙去重的孤儿图片 | 去重只清单元格，被清掉的 DISPIMG 对应的 media 仍留在 zip 里（几十 KB 级）；如需彻底瘦身要另写媒体回收 |
| 共用女主会复制立绘 | 把多部作品的女主统一成系列女主时，每张卡片各嵌一张该角色立绘（同一张图多份，约 25KB/张）；属 WPS 单元格图片的正常写法 |

---

## 14. 变更记录的写法约定

- 每次发版在 `SanaSta 使用说明.md` 追加「## vX.Y.Z 更新（日期）」小节，分类写「修复 / 新增 / 改进」；
- Release 正文与之一致，并给出下载直链；
- 若某次改动触碰了**写回层 / 列结构 / 配置文件格式**，必须在这一节里显式说明，并在文档里同步更新第 6、8 节。




















---

## v2.7.4 维护要点（2026-12-11）

- **确认弹窗**：WebView2 里 `window.confirm` 会被静默跳过（表现为"还没点确认就执行了"），所有确认统一用 `askChoice(title, text, yes, no)`（叉号/Esc 返回 `null`=取消）。
- **封面替换**：`game_set_cover` / `game_reset_cover` 写 `vn_<id>.*`，写前必须 `store.remove_image(key)`（同一 key 可能已有 .jpg/.png 两种扩展名，`find_image` 会取到旧的）；模型里的封面 URL 带 `?v=<mtime>` 破浏览器缓存。
- **图墙换图**：新图用 `add_cell_image` 生成新 image_id，并把 `{old_image_id, char_id, vn_id}` 记进 `mapping.wall_custom`；还原时按 char 从缓存/VNDB 重取原图，否则回写 old image_id。
- **新建作品封面**：`game_create` 接受 `coverDataUrl`（前端搜索时已加载的图），失败则后端下缩略图，保证创建完立即有封面。
- **备份**：`backupKeep` 0=不备份 / 10 / 20 / 30 / 32767=无上限（旧版 1000000 兼容映射）；`backupKeepCustom` 标记用户是否主动改过，老默认 30 会自动迁到 10；新增 `backup_prune`（按上限清理）与 `backup_clear`（清空）。
- **排序/筛选**：前端状态 `S.libFilter`（dev/year/score/note/series/dims）、`S.libSort`+`S.libDir`；作品名用 `Intl.Collator('zh-Hans')` 排。
- **更新下载**：`update_install` 使用独立 reqwest 客户端（600s 超时、关闭压缩、octet-stream），失败统一提示"网络连接超时，请稍后再试或手动更新"。
- **外链打开**：`url_open` 用 `cmd /C start "" <url>`（explorer.exe 对带 `?query` 的 URL 会当本地路径）。

---

## v2.7.5 维护要点（2026-12-20）

- **成就目录** `src-tauri/assets/works_achievements.json`：新增可选字段 `hidden: true`（隐藏成就，未获得不显示/不计入统计）、`cases: [{targets, favorites}]` 配合 `type: "title_fav_any"`（多组"作品+最喜爱女主"任一命中）。`type: "all_others"` 为「全收集」：evaluate 里在其它成就算完后用 `all_others_done(st)` 判定，跳过隐藏项。隐藏成就解锁前不推送进度事件（`else if !def.hidden || cur >= total`）。
- **修改最喜爱女主**：`favorite_rebind` 新增 `keep_vn: Option<bool>`；前端 matcher 传 `keepVn: true`（保持卡片原 vnId，只换角色）。`favorite:rebind` 的 `keep_vn=false` 仍会按传入 vnId 改绑（作品抽屉的 picker 用）。改完 vnId 会通过 `fav_by_vn` 影响该 VN 作品的成就判定（`AchGame.fav_char_id`），所以不能随便改。
- **加载图**：`loading(on, text, kind)` 支持第三参 `'writing'|'searching'|'loading'` 显式指定；缺省按文字（含"写"→writing，含"搜索|VNDB"→searching）。写表/保存类调用都显式传 writing，VNDB 抓取传 searching。
- **图墙删除**：`wall_delete(imageId,row,col)`（commands.rs）→ `patcher.delete_wall_item`（同行左移）+ 若图片哈希匹配某张最喜爱女主卡则 `patcher.delete_favorite_card(index)`（按阅读顺序整体前移到 31×5 固定槽位）+ 清理 mapping.favorites / mapping.series_fav / wall_custom + `write_series` 重写表 4。表单 2 槽位：band r=1,3..61，cols 1/3/5/7/9，标题在 (r,col)、图在 (r+1,col)、名字在 (r+1,col+1)。
- **统计图展开**：前端 `S.chartsExpanded`（对象 id→bool），`renderStatsCharts` 按它选择 `maxRows`；`fitChartHeight` 可逆设置高度（先清空 style.height 再按需撑高）；切换页面时 `go()` 清空。可展开的 4 张：chart-dev / chart-va-all / chart-va-fav / chart-dev-avg（`EXPANDABLE_CHARTS`）。
- **新建作品备注**：`game_create` 新增 `note: Option<String>`，commit 内 `set_game_note(ng.row, note)`；前端 `#cg-note`。
- **源码发布**：git 直连 github 不通，用 GitHub REST Git Data API（blobs→tree→commit→update ref）推送源码；Release 同时附 `SanaSta-<ver>-Source.zip`。README 含"从源码构建"。

---

## v2.7.6 维护要点（2026-12-26）

- **闪退修复**：`stats.rs` 评分区间分箱抽出 `score_bin_bounds(min,max)` 与 `clamp_score(t)`：评分先夹紧到 0~10；当 min==max（尤其全 10.0）时 lo=9.5/hi=10.0 保证至少一档；分箱循环后再做一次空兜底；索引用 `min(len-1)` 兜底。单元测试 `stats::stats_bin_tests` 与 `stats::stats_build_tests`（含直接调用 `build_stats` 的全 10 分用例）。**注意用 `cargo test --release --lib stats_`（测试在 lib target；`--bin sanasta` 匹配 0 个）**。
- **加载遮罩最短显示**：`core.js` 的 `loading()`：`LOADING_MIN_MS = 380`，隐藏改为定时器（`__loadingHideTimer`，新 loading(true) 会清掉定时器），避免快速操作在绘制一帧前就被 `guard` 的 finally 隐藏；启动时用 `new Image()` 预加载 loading/writing/searching 三张图。

