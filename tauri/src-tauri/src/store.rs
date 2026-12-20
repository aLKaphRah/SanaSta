//! 配置 / VNDB 缓存 / 名称映射 / 备份 / 图片缓存（Electron 版 main/store.js 的移植）
use crate::model::WeightsCfg;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const SEED_CACHE: &str = include_str!("../../../seed/cache.json");
pub const SEED_MAPPING: &str = include_str!("../../../seed/mapping.json");

/* ---------------- 配置 ---------------- */

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SheetNames {
    pub games: String,
    pub favorites: String,
    pub wall: String,
    /// 「系列」表（v2.6 新增）：老表格里没有，首次用到时才建
    pub series: String,
}
impl Default for SheetNames {
    fn default() -> Self {
        Self {
            games: "评分表".into(),
            favorites: "最喜爱女主".into(),
            wall: "女主统计".into(),
            series: "系列".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub xlsx_path: String,
    pub backup_keep: u32,
    /// 用户是否主动改过备份份数（迁移用：老默认 30 视为未改过 → 迁到 10）
    #[serde(default)]
    pub backup_keep_custom: bool,
    pub page_size: u32,
    pub sheet_names: SheetNames,
    pub va_count_all: bool,
    pub weights: HashMap<String, f64>,
    pub scales: HashMap<String, f64>,
    /// 名字显示偏好：original（日文原名，默认） / romaji（罗马音）
    /// 评分项列表（顺序 = 列顺序）
    #[serde(default = "crate::model::default_dims")]
    pub dims: Vec<crate::model::DimDef>,
    #[serde(default = "default_name_prefer")]
    pub name_prefer: String,
    /// 新建作品时"表格内名称"的默认来源：input（输入的搜索名，默认） / original（VNDB 原名）
    #[serde(default = "default_title_from")]
    pub title_from: String,
    /// 点击界面外（遮罩）是否关闭当前弹窗/抽屉，默认 true
    #[serde(default = "default_true")]
    pub click_outside_close: bool,
    /// 关闭窗口时的行为：exit=直接退出（默认，会触发退出落盘）/ tray=最小化到托盘
    #[serde(default = "default_close_action")]
    pub close_action: String,
    /// 是否每次改动都自动写回表格；false = 只在点"写入本地"或退出程序时落盘
    #[serde(default = "default_true")]
    pub auto_write: bool,
    /// 导出后是否自动打开导出文件夹，默认 true
    #[serde(default = "default_true")]
    pub open_export_dir: bool,
    /// 导出目录；空则用「程序目录\output」
    #[serde(default)]
    pub export_dir: Option<String>,
    /// 是否启用「系列」功能（侧边栏系列管理 / 卡片系列胶囊），默认开
    #[serde(default = "default_true")]
    pub series_enabled: bool,
    /// 同一系列的最喜爱女主是否允许多个；false = 默认单个
    #[serde(default)]
    pub series_fav_multi: bool,
    /// 是否启用「成就」功能，默认开
    #[serde(default = "default_true")]
    pub achievements_enabled: bool,
    /// 界面美化（侧边栏/页面背景叠加装饰图），默认开
    #[serde(default = "default_true")]
    pub ui_beautify: bool,
    /// 统计图表导出时是否展开全部数据（软件内显示仍折叠），默认 false
    #[serde(default)]
    pub chart_export_full: bool,
    /// 导出总表布局：1=单列（默认） / 2=双列
    #[serde(default = "default_sum_cols")]
    pub sum_sheet_columns: String,
    /// 成就提示持续时间：off / 3s / 5s / 10s / manual
    #[serde(default = "default_ach_toast")]
    pub achievement_toast: String,
}

fn default_sum_cols() -> String {
    "1".into()
}

fn default_ach_toast() -> String {
    "5s".into()
}

fn default_name_prefer() -> String {
    "original".into()
}
fn default_close_action() -> String {
    "exit".into()
}
fn default_true() -> bool {
    true
}
fn default_title_from() -> String {
    "input".into()
}

impl Default for Config {
    fn default() -> Self {
        let w = WeightsCfg::default();
        Self {
            xlsx_path: r"F:\Game\评分表.xlsx".into(),
            backup_keep: 10,
            backup_keep_custom: false,
            page_size: 12,
            sheet_names: SheetNames::default(),
            va_count_all: true,
            weights: w.weights,
            scales: w.scales,
            dims: crate::model::default_dims(),
            name_prefer: default_name_prefer(),
            title_from: default_title_from(),
            click_outside_close: true,
            close_action: default_close_action(),
            auto_write: true,
            open_export_dir: true,
            export_dir: None,
            series_enabled: true,
            series_fav_multi: false,
            achievements_enabled: true,
            ui_beautify: true,
            achievement_toast: default_ach_toast(),
            chart_export_full: false,
            sum_sheet_columns: default_sum_cols(),
        }
    }
}

impl Config {
    pub fn weights_cfg(&self) -> WeightsCfg {
        WeightsCfg {
            weights: self.weights.clone(),
            scales: self.scales.clone(),
            dims: if self.dims.is_empty() { crate::model::default_dims() } else { self.dims.clone() },
            layout_v2: false,
        }
    }
}

/* ---------------- VNDB 缓存 ---------------- */

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Dev {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Va {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub original: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Trait {
    #[serde(default)]
    pub n: Option<String>,
    #[serde(default)]
    pub g: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Rel {
    #[serde(default)]
    pub vn: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub spoiler: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Char {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub original: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub sex: serde_json::Value,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub traits: Vec<Trait>,
    #[serde(default)]
    pub hair: Vec<String>,
    #[serde(default)]
    pub hair_color: Option<String>,
    #[serde(default)]
    pub rel: Vec<Rel>,
}

impl Char {
    pub fn sex_str(&self) -> String {
        match &self.sex {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Array(a) => a.first().and_then(|v| v.as_str()).unwrap_or("").to_string(),
            _ => String::new(),
        }
    }
    /// 显示名：优先日文原名（与表格里「朝武芳乃」这类写法一致），其次英文名
    pub fn display_name(&self) -> String {
        self.original
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.name.clone())
            .unwrap_or_else(|| self.id.clone())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Vn {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub alttitle: Option<String>,
    #[serde(default)]
    pub released: Option<String>,
    #[serde(default)]
    pub rating: Option<f64>,
    #[serde(default)]
    pub votecount: Option<f64>,
    #[serde(default)]
    pub length: Option<f64>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub thumb: Option<String>,
    #[serde(default)]
    pub developers: Vec<Dev>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub va: HashMap<String, Vec<Va>>,
    #[serde(default)]
    pub characters: Vec<Char>,
    #[serde(default, rename = "_at")]
    pub at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Cache {
    #[serde(default)]
    pub vns: HashMap<String, Vn>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub va_lang: Option<String>,
}

/* ---------------- 名称映射 ---------------- */

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GameBind {
    #[serde(rename = "vnId")]
    pub vn_id: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FavBind {
    #[serde(rename = "vnId")]
    pub vn_id: String,
    #[serde(rename = "charId")]
    pub char_id: String,
    #[serde(default, rename = "displayName")]
    pub display_name: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SeriesFavBind {
    #[serde(rename = "vnId")]
    pub vn_id: String,
    #[serde(rename = "charId")]
    pub char_id: String,
    #[serde(default, rename = "displayName")]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Mapping {
    pub version: u32,
    pub games: HashMap<String, GameBind>,
    pub favorites: HashMap<String, FavBind>,
    /// 系列名 → 该系列最喜爱女主的 VNDB 绑定。
    /// 系列表里只存人看得懂的名字，角色 ID / 作品 ID 存在这里，
    /// 这样即使表里的名字被改过、或同名角色出现在多部作品里，也能正确认人。
    #[serde(default)]
    pub series_fav: HashMap<String, Vec<SeriesFavBind>>,
    /// 图墙里被本地上传替换过的立绘：新 image_id → 原图信息（用于"还原默认"）
    #[serde(default)]
    pub wall_custom: HashMap<String, WallCustom>,
}

/// 图墙自定义立绘的还原信息：优先按角色从 VNDB 重新取图，取不到就还原成原 image_id
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WallCustom {
    #[serde(default)]
    pub old_image_id: String,
    #[serde(default)]
    pub char_id: String,
    #[serde(default)]
    pub vn_id: String,
}

/* ---------------- 用户档案（伪登录：用户名 + 头像） ---------------- */

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub avatar: Option<String>,
}

impl Default for Profile {
    fn default() -> Self {
        Self { name: "Sana".into(), avatar: None }
    }
}

/* ---------------- Store ---------------- */

pub struct Store {
    pub dir: PathBuf,
    pub backup_dir: PathBuf,
    pub image_dir: PathBuf,
    pub config: Config,
    pub cache: Cache,
    pub mapping: Mapping,
    pub profile: Profile,
    /// 成就状态（v2.7.0，独立于表格）
    pub achievements: crate::achievements::AchState,
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<T>(&s).ok())
        .unwrap_or_default()
}

impl Store {
    pub fn open(data_root: &Path) -> Result<Store, String> {
        let dir = data_root.to_path_buf();
        let backup_dir = dir.join("backups");
        let image_dir = dir.join("cache").join("images");
        fs::create_dir_all(&backup_dir).map_err(|e| format!("创建备份目录失败: {e}"))?;
        fs::create_dir_all(&image_dir).map_err(|e| format!("创建图片目录失败: {e}"))?;

        // 旧位置的 images 目录迁移
        let legacy_img = dir.join("images");
        if legacy_img.is_dir() {
            if let Ok(rd) = fs::read_dir(&legacy_img) {
                for e in rd.flatten() {
                    let dst = image_dir.join(e.file_name());
                    if !dst.exists() {
                        let _ = fs::copy(e.path(), &dst);
                    }
                }
            }
            let _ = fs::remove_dir_all(&legacy_img);
        }

        let config: Config = {
            let p = dir.join("config.json");
            if p.exists() {
                let mut c: Config = read_json(&p);
                // 补齐缺省字段（老配置可能没有 weights/scales）
                let def = Config::default();
                if c.weights.is_empty() {
                    c.weights = def.weights;
                }
                if c.scales.is_empty() {
                    c.scales = def.scales;
                }
                if !c.backup_keep_custom && c.backup_keep == 30 {
                    c.backup_keep = 10;
                }
                if c.backup_keep >= 1_000_000 {
                    c.backup_keep = 32767; // 旧版"无上限"哨兵值迁移
                }
                if c.page_size == 0 {
                    c.page_size = def.page_size;
                }
                c
            } else {
                Config::default()
            }
        };
        let mut cache: Cache = read_json(&dir.join("cache.json"));
        let mut mapping: Mapping = read_json(&dir.join("mapping.json"));
        if mapping.version == 0 {
            mapping.version = 1;
        }

        let mut store = Store {
            dir: dir.clone(),
            backup_dir,
            image_dir,
            config,
            cache: Cache::default(),
            mapping: Mapping::default(),
            profile: read_json(&dir.join("profile.json")),
            achievements: read_json(&dir.join("achievements.json")),
        };
        // 首次运行：导入随包种子的 VNDB 缓存与映射
        if cache.vns.is_empty() {
            if let Ok(seed) = serde_json::from_str::<Cache>(SEED_CACHE) {
                cache = seed;
                store.cache = cache.clone();
                store.save_cache();
            }
        } else {
            store.cache = cache;
        }
        if mapping.games.is_empty() && mapping.favorites.is_empty() {
            if let Ok(seed) = serde_json::from_str::<Mapping>(SEED_MAPPING) {
                store.mapping = seed;
                store.save_mapping();
            }
        } else {
            store.mapping = mapping;
        }
        Ok(store)
    }

    pub fn save_config(&self) {
        if let Ok(s) = serde_json::to_string_pretty(&self.config) {
            let _ = fs::write(self.dir.join("config.json"), s);
        }
    }
    pub fn save_cache(&self) {
        if let Ok(s) = serde_json::to_string(&self.cache) {
            let _ = fs::write(self.dir.join("cache.json"), s);
        }
    }
    pub fn save_profile(&self) {
        if let Ok(s) = serde_json::to_string_pretty(&self.profile) {
            let _ = fs::write(self.dir.join("profile.json"), s);
        }
    }
    pub fn save_mapping(&self) {
        if let Ok(s) = serde_json::to_string_pretty(&self.mapping) {
            let _ = fs::write(self.dir.join("mapping.json"), s);
        }
    }
    pub fn save_achievements(&self) {
        if let Ok(s) = serde_json::to_string_pretty(&self.achievements) {
            let _ = fs::write(self.dir.join("achievements.json"), s);
        }
    }

    /* ---------- 映射 ---------- */
    pub fn game_vn(&self, name: &str) -> Option<&GameBind> {
        self.mapping.games.get(name).filter(|b| !b.vn_id.is_empty())
    }
    pub fn set_game_vn(&mut self, name: &str, vn_id: &str, source: &str) {
        self.mapping.games.insert(
            name.to_string(),
            GameBind { vn_id: vn_id.to_string(), source: Some(source.to_string()), at: Some(now_ms()) },
        );
        self.save_mapping();
    }
    pub fn fav_key(title: &str, char_name: &str) -> String {
        format!("{title}||{char_name}")
    }
    pub fn favorite(&self, title: &str, char_name: &str) -> Option<&FavBind> {
        self.mapping.favorites.get(&Self::fav_key(title, char_name)).filter(|b| !b.char_id.is_empty())
    }
    pub fn set_favorite(&mut self, title: &str, char_name: &str, vn_id: &str, char_id: &str, display: &str, source: &str) {
        self.mapping.favorites.insert(
            Self::fav_key(title, char_name),
            FavBind {
                vn_id: vn_id.to_string(),
                char_id: char_id.to_string(),
                display_name: Some(display.to_string()),
                source: Some(source.to_string()),
                at: Some(now_ms()),
            },
        );
        self.save_mapping();
    }

    /* ---------- 系列最喜爱女主绑定 ---------- */
    pub fn series_favorites(&self, series: &str) -> &[SeriesFavBind] {
        self.mapping
            .series_fav
            .get(series)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }
    /// 整组替换某个系列的女主绑定（空列表 = 清空）
    pub fn set_series_favorites(&mut self, series: &str, items: Vec<SeriesFavBind>) {
        if items.is_empty() {
            self.mapping.series_fav.remove(series);
        } else {
            self.mapping.series_fav.insert(series.to_string(), items);
        }
        self.save_mapping();
    }
    /// 只保留这些系列名对应的绑定（系列被删除 / 改名后清理脏数据）
    pub fn retain_series_favorites(&mut self, names: &[String]) {
        let before = self.mapping.series_fav.len();
        self.mapping.series_fav.retain(|k, _| names.iter().any(|n| n == k));
        if self.mapping.series_fav.len() != before {
            self.save_mapping();
        }
    }

    /* ---------- 缓存 ---------- */
    pub fn cached_vn(&self, vn_id: &str) -> Option<&Vn> {
        self.cache.vns.get(vn_id)
    }
    pub fn put_vn(&mut self, vn: Vn) {
        let mut vn = vn;
        vn.at = Some(now_ms());
        self.cache.vns.insert(vn.id.clone(), vn);
        self.cache.updated_at = Some(chrono::Local::now().to_rfc3339());
        self.save_cache();
    }
    pub fn clear_cache(&mut self) {
        self.cache = Cache::default();
        self.save_cache();
    }

    /* ---------- 图片 ---------- */
    pub fn find_image(&self, key: &str) -> Option<PathBuf> {
        for ext in ["jpg", "jpeg", "png", "webp", "gif"] {
            let p = self.image_dir.join(format!("{key}.{ext}"));
            if p.exists() {
                return Some(p);
            }
        }
        None
    }
    /// 删除同一 key 的所有扩展名图片（换封面/还原时避免新旧文件共存、取到旧图）
    pub fn remove_image(&self, key: &str) {
        for ext in ["png", "jpg", "jpeg", "webp", "gif", "bmp"] {
            let _ = fs::remove_file(self.image_dir.join(format!("{key}.{ext}")));
        }
    }

    pub fn save_image(&self, key: &str, buf: &[u8]) -> Result<PathBuf, String> {
        let ext = match crate::zipxlsx::detect_image(buf) {
            Some("jpeg") => "jpg",
            Some(k) => k,
            None => {
                // webp / 其他：按魔数兜底
                if buf.len() > 12 && &buf[0..4] == b"RIFF" && &buf[8..12] == b"WEBP" {
                    "webp"
                } else {
                    return Err("未知图片格式".into());
                }
            }
        };
        let p = self.image_dir.join(format!("{key}.{ext}"));
        fs::write(&p, buf).map_err(|e| format!("写图片失败: {e}"))?;
        Ok(p)
    }

    /* ---------- 备份 ---------- */
    pub fn backup(&self, file: &Path) -> Option<PathBuf> {
        // backup_keep = 0 表示"不备份"：直接跳过（写回前仍由调用方保证原子替换）
        if self.config.backup_keep == 0 {
            return None;
        }
        if !file.exists() {
            return None;
        }
        let stamp = chrono::Local::now().format("%Y%m%d%H%M%S").to_string();
        let base = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "backup".into());
        let ext = file.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "xlsx".into());
        let dest = self.backup_dir.join(format!("{base}_{stamp}.{ext}"));
        fs::copy(file, &dest).ok()?;
        self.prune_backups(&base);
        Some(dest)
    }

    pub fn prune_backups(&self, base: &str) {
        let k = self.config.backup_keep;
        if k == 0 || k >= 32767 {
            return; // 不备份 / 无上限：都不清理
        }
        let keep = k.max(1) as usize;
        let mut items: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
        if let Ok(rd) = fs::read_dir(&self.backup_dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with(&format!("{base}_")) && name.ends_with(".xlsx") {
                    if let Ok(md) = e.metadata() {
                        if let Ok(t) = md.modified() {
                            items.push((e.path(), t));
                        }
                    }
                }
            }
        }
        items.sort_by(|a, b| b.1.cmp(&a.1));
        for (p, _) in items.into_iter().skip(keep) {
            let _ = fs::remove_file(p);
        }
    }

    pub fn list_backups(&self) -> Vec<serde_json::Value> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(&self.backup_dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if !name.ends_with(".xlsx") {
                    continue;
                }
                let md = e.metadata().ok();
                let mtime = md
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                out.push(serde_json::json!({
                    "name": name,
                    "size": md.map(|m| m.len()).unwrap_or(0),
                    "mtime": mtime,
                }));
            }
        }
        out.sort_by(|a, b| b["mtime"].as_i64().cmp(&a["mtime"].as_i64()));
        out
    }
}

pub fn now_ms() -> i64 {
    chrono::Local::now().timestamp_millis()
}







