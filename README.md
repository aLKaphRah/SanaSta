# SanaSta · Galgame 游玩数据统计

把本地 Excel 里记录的 galgame 评分表，变成一个能看、能改、能出图的桌面工具。

- 读你已有的表格（四张工作表：**评分表 / 最喜爱女主 / 女主统计 / 系列**），**双向同步**：在程序里改评分会写回原表
- 自动从 [VNDB](https://vndb.org) 抓封面、评分、厂商、主线女角色与声优（日文原名）
- 七张统计图（厂商分布、两张声优分布、评分区间、发售年份、发色双环图、厂商平均分），可**展开完整数据**、单张或一键全部导出 PNG
- 作品卡片可导出为分享图（含本作最喜爱女主、主观调整与备注），整库可导出成一张总表大图（单/双列、可选排序与升降序）
- 作品库支持**搜索 + 多条件筛选**（发售商 / 年份 / 评分整分档 / 有无备注 / 各细则 ≥ 分数 / 系列）与 **5 种排序 + 升降序**，作品库与女主页都可输入页码跳转
- 备注、删除作品（带二级确认与连带清理）、批量导入、伪登录（自定义头像与用户名）
- 封面与图墙立绘支持**本地上传替换 / 还原默认**；图墙可**删除女主**（联动最喜爱女主并自动补齐表格空缺）
- 成就系统：60 项普通成就 + 4 项隐藏成就（阶段 / 勋章 / 统计 / 其它 / 作品类）
- 写回直接改原表，但每次先自动备份（默认保留 10 份，可选 不备份 / 10 / 20 / 30 / 无上限）；只对目标单元格做 XML 补丁，**保留 WPS 的单元格图片与共享公式**
- 启动自动检测更新（也可手动检查），一键下载安装

Tauri 2 + Rust 重写，单文件约 10 MB（含界面装饰图），空闲内存约 36 MB（原 Electron 版 316 MB / 472 MB）。

## 下载安装

到 [Releases](https://github.com/aLKaphRah/SanaSta/releases) 下载最新 `SanaSta-x.y.z-Setup.exe`，双击安装即可；每个 Release 同时提供 `SanaSta-x.y.z-Source.zip` 源码包（仓库 main 分支也包含全部源码）。

- 安装到当前用户目录，**不需要管理员权限**
- 自动检测并安装 **WebView2 运行时**（Win10 1903+ / Win11 通常已自带）
- 已安装旧版时直接运行新安装包即完成升级，配置与数据保留
- 卸载从「设置 → 应用」或开始菜单里的卸载项；**不会删除你的数据**（数据在 `%APPDATA%\SanaSta`）

⚠️ **不要把程序放在 `C:\dsh` 目录下运行**（实测该目录会让程序无法写任何外部文件，包括表格所在目录），安装器默认位置已避开。

## 界面

| 页面 | 作用 |
|---|---|
| 作品库 | 封面、VNDB 评分、厂商、评分条与总评、全库排名；筛选 / 排序 / 跳页；点卡片打开抽屉改分、写备注、更换封面、选择本作最喜爱女主、导出分享卡 |
| 最喜爱女主 | 表 2 卡片视图（每页 20 位）：立绘、声优日文原名、角色 ID；可改绑、改名 |
| 系列管理 | 把同系列作品收成一组，设置系列最喜爱女主（单个 / 多个） |
| 成就 | 普通 60 项 + 隐藏 4 项；卡片展示进度、勋章、隐藏徽标 |
| 统计总览 | 七张图表，可展开完整数据，单张 / 全部导出 |
| 立绘图墙 | 按发色浏览立绘，最爱女主带浅绿描边；点图可改判发色、更换 / 还原 / 删除女主 |
| 匹配管理 | 表格名字 ↔ VNDB 条目绑定，支持候选选择与手动填 VNDB ID |
| 设置 | 表格路径、资料、备份策略、显示与命名偏好、导出选项、权重与分制、关于 |

## 数据放哪

| 位置 | 内容 |
|---|---|
| 你的 xlsx | 表格本体（可放在任意可写位置） |
| `%APPDATA%\SanaSta\config.json` | 表格路径、权重/分制、界面偏好、备份份数等 |
| `%APPDATA%\SanaSta\cache.json` | VNDB 数据缓存（离线可用） |
| `%APPDATA%\SanaSta\mapping.json` | 表格名字 ↔ VNDB ID 绑定（含图墙自定义立绘的还原信息） |
| `%APPDATA%\SanaSta\achievements.json` | 成就状态（只增不减） |
| `%APPDATA%\SanaSta\backups\` | 每次写回前的自动备份（默认保留 10 份） |
| `%APPDATA%\SanaSta\cache\images\` | 封面与立绘缓存（`--data-dir` / `SANASTA_DATA_DIR` 可换数据目录） |

首次运行若找不到表格，会在数据目录生成一份空的标准表（四张工作表 + 表头 + 总评公式）。

## 从源码构建

环境要求（Windows 10/11 x64）：

- Rust（stable，MSVC 工具链）与 Visual Studio Build Tools（C++ 生成工具）+ Windows SDK
- Node.js（只用它跑 `sync-ui.js` 和打包脚本，无 npm 依赖）
- Inno Setup 6（仅打包安装程序时需要）

```powershell
# 1. 把界面源码同步到 Tauri 外壳（会生成 tauri/ui 与 tauri-shim.js）
node tauri/sync-ui.js

# 2. 编译 release 可执行文件（首次 3~10 分钟）
cd tauri/src-tauri
cargo build --release
# 产物：tauri/src-tauri/target/release/sanasta.exe

# 3.（可选）打包安装程序 —— 请在 C:\dsh 之外的目录运行
cd ..\..
ISCC.exe build/installer.iss
# 产物：output/SanaSta-<version>-Setup.exe（会带上 dist\ 里的 exe 与使用说明）
```

调试钩子：`SANASTA_DATA_DIR` / `--data-dir=<目录>` 可指定隔离数据目录；`src-tauri/src/bin/` 有若干开发用验证小程序（`achdbg` / `achreal` / `seriestest` 等）。

## 目录结构

```
galstats/
  renderer/                界面唯一来源（HTML/CSS/JS + ECharts + 界面装饰图 assets/）
  tauri/
    sync-ui.js             把 renderer 同步到 tauri/ui 并注入 tauri-shim.js
    src-tauri/
      src/zipxlsx.rs       xlsx 解压 / XML 手术式补丁 / 重打包（含 WPS DISPIMG）
      src/model.rs         列布局、权重与公式、四张表解析
      src/patcher.rs       改分、新建/删除作品、女主卡片、图墙增删移
      src/stats.rs         厂商/声优/评分分布/发色聚合
      src/achievements.rs  成就判定与状态（含隐藏成就、作品类成就）
      src/store.rs         配置、缓存、映射、备份、图片
      src/vndb.rs          VNDB Kana API 客户端（限速 + 429 退避 + 发色归类）
      src/template.rs      首次运行生成空表
      src/commands.rs      全部 IPC 命令
      assets/works_achievements.json   作品类成就目录（可编辑）
  build/installer.iss       Inno Setup 脚本
  seed/                     预置映射与缓存（首次运行用）
  tools/                    数据整理辅助脚本
  docs/                     截图与文档资源
```

## 许可

MIT（见 [LICENSE](LICENSE)）
