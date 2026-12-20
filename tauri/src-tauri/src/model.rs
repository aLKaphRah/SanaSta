//! 数据模型与统计口径（Electron 版 main/model.js 的 Rust 移植）
use crate::zipxlsx::{col_to_idx, idx_to_col, Xlsx};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeightsCfg {
    #[serde(default)]
    pub weights: HashMap<String, f64>,
    #[serde(default)]
    pub scales: HashMap<String, f64>,
    /// 评分项列表（顺序即列顺序）；空则用默认八项
    #[serde(default)]
    pub dims: Vec<DimDef>,
    /// 表格是否已是新布局（K/L 空出、M/N/O 为调整/总评/备注）。
    /// 只在内存里按表头检测，不写进配置文件——表格被别人占用、迁移失败时要能回退到老布局。
    #[serde(skip)]
    pub layout_v2: bool,
}

impl WeightsCfg {
    pub fn adj_col(&self) -> &'static str {
        if self.layout_v2 { ADJ_COL } else { "K" }
    }
    pub fn total_col(&self) -> &'static str {
        if self.layout_v2 { TOTAL_COL } else { "L" }
    }
    pub fn note_col(&self) -> &'static str {
        if self.layout_v2 { NOTE_COL } else { "M" }
    }

    /// 生效的评分项列表（保证列与顺序合法）
    pub fn dim_list(&self) -> Vec<DimDef> {
        if self.dims.is_empty() {
            return default_dims();
        }
        // 关键：列的归属跟着 key 走（存在 d.col 里），不能按数组下标重新分配，
        // 否则用户在设置里拖动排序就会把整列数据"搬"到别的评分项上。
        let mut used: Vec<String> = Vec::new();
        let mut out = Vec::new();
        for d in self.dims.iter().take(DIM_COLS.len()) {
            let want = d.col.trim().to_uppercase();
            let col = if DIM_COLS.contains(&want.as_str()) && !used.iter().any(|u| u == &want) {
                want
            } else {
                DIM_COLS
                    .iter()
                    .map(|c| c.to_string())
                    .find(|c| !used.iter().any(|u| u == c))
                    .unwrap_or_else(|| "C".to_string())
            };
            used.push(col.clone());
            out.push(DimDef { key: d.key.clone(), label: d.label.clone(), col });
        }
        out
    }
}

impl Default for WeightsCfg {
    fn default() -> Self {
        let mut weights = HashMap::new();
        let mut scales = HashMap::new();
        for (k, w, s) in [
            ("plot", 32.0, 10.0),
            ("art", 17.0, 10.0),
            ("character", 16.0, 5.0),
            ("music", 15.0, 5.0),
            ("voice", 10.0, 5.0),
            ("sugar", 6.0, 5.0),
            ("system", 4.0, 5.0),
            ("sleep", -15.0, 5.0),
        ] {
            weights.insert(k.to_string(), w);
            scales.insert(k.to_string(), s);
        }
        Self { weights, scales, dims: default_dims(), layout_v2: false }
    }
}

/// 维度：key / 显示名 / 所在列
/// 尾部三列的列号（v2.5 起把原来的 K/L/M 整体右移到 M/N/O，
/// 腾出 K、L 给第 9、10 个评分项，所以评分项最多 C..L 共 10 个）
pub const ADJ_COL: &str = "M";
pub const TOTAL_COL: &str = "N";
pub const NOTE_COL: &str = "O";

/// 评分项定义（顺序 = 表格列顺序，最多 10 个）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DimDef {
    pub key: String,
    pub label: String,
    pub col: String,
}

impl DimDef {
    pub fn new(key: &str, label: &str, col: &str) -> Self {
        Self { key: key.into(), label: label.into(), col: col.into() }
    }
}

/// 默认八项（与既有表格一致）
pub fn default_dims() -> Vec<DimDef> {
    vec![
        DimDef::new("plot", "剧情", "C"),
        DimDef::new("art", "画风", "D"),
        DimDef::new("character", "人设", "E"),
        DimDef::new("music", "音乐", "F"),
        DimDef::new("voice", "配音", "G"),
        DimDef::new("sugar", "糖分", "H"),
        DimDef::new("system", "系统", "I"),
        DimDef::new("sleep", "催眠", "J"),
    ]
}

/// 第 1..10 个评分项的列（C..L）
pub const DIM_COLS: [&str; 10] = ["C", "D", "E", "F", "G", "H", "I", "J", "K", "L"];

pub const DIMS: [(&str, &str, &str); 8] = [
    ("plot", "剧情", "C"),
    ("art", "画风", "D"),
    ("character", "人设", "E"),
    ("music", "音乐", "F"),
    ("voice", "配音", "G"),
    ("sugar", "糖分", "H"),
    ("system", "系统", "I"),
    ("sleep", "催眠", "J"),
];

pub const HAIR_ROWS: [&str; 9] = ["白", "黑", "红", "橙", "黄", "绿", "蓝", "紫", "灰/棕"];

#[derive(Debug, Clone, Serialize)]
pub struct WeightMeta {
    pub key: String,
    pub label: String,
    pub col: String,
    pub weight: f64,
    pub scale: f64,
    pub coef: f64,
}

pub fn coef_of(weight_pct: f64, scale: f64) -> f64 {
    let s = if scale <= 0.0 { 5.0 } else { scale };
    ((weight_pct / (10.0 * s)) * 10000.0).round() / 10000.0
}


/// 判断表格是否为 v2 布局（K/L 空出、M/N/O 为调整/总评/备注）。
/// 依据：N1 有表头（"总评"）。表格被占用导致迁移推迟时，程序自动退回老布局读取。
pub fn detect_layout_v2(x: &Xlsx, sheet: &str) -> bool {
    let Ok(rows) = x.read_sheet(sheet) else { return false };
    let Some(header) = rows.iter().find(|r| r.r == 1) else { return false };
    let (ci, _) = match col_to_idx("N1") {
        Some(v) => v,
        None => return false,
    };
    header
        .cells
        .get(&ci)
        .and_then(|c| c.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

pub fn weight_meta(cfg: &WeightsCfg) -> Vec<WeightMeta> {
    cfg.dim_list()
        .into_iter()
        .map(|d| {
            let key = d.key.as_str();
            let label = d.label.as_str();
            let col = d.col.as_str();
            let weight = *cfg.weights.get(key).unwrap_or(&0.0);
            let scale = match cfg.scales.get(key) {
                Some(s) if *s == 10.0 => 10.0,
                _ => 5.0,
            };
            WeightMeta {
                key: key.to_string(),
                label: label.to_string(),
                col: col.to_string(),
                weight,
                scale,
                coef: coef_of(weight, scale),
            }
        })
        .collect()
}

pub fn compute_total(scores: &HashMap<String, f64>, adjust: f64, cfg: &WeightsCfg) -> f64 {
    let mut t = 0.0;
    for d in weight_meta(cfg) {
        if let Some(v) = scores.get(&d.key) {
            if v.is_finite() {
                t += d.coef * v;
            }
        }
    }
    if adjust.is_finite() {
        t += adjust;
    }
    (t * 1e6).round() / 1e6
}

/// L 列公式（相对某一行）
pub fn formula_for(row: u32, cfg: &WeightsCfg) -> String {
    let mut out = String::new();
    for d in weight_meta(cfg) {
        if d.coef == 0.0 {
            continue;
        }
        let term = format!("{}*{}{}", d.coef.abs(), d.col, row);
        if out.is_empty() {
            out.push_str(if d.coef < 0.0 { "-" } else { "" });
            out.push_str(&term);
        } else {
            out.push_str(if d.coef < 0.0 { "-" } else { "+" });
            out.push_str(&term);
        }
    }
    out.push_str(&format!("+{}{row}", cfg.adj_col()));
    out
}

/// 表头文字，如 剧情(*0.32) / 催眠(-*0.15)
pub fn header_for(d: &WeightMeta) -> String {
    let pct = d.weight.abs().round() as i64;
    let sign = if d.weight < 0.0 { "-*" } else { "*" };
    format!("{}({}{:.2})", d.label, sign, pct as f64 / 100.0)
}

/* ------------------------------------------------------------------ */
/* 三个表                                                              */
/* ------------------------------------------------------------------ */

#[derive(Debug, Clone, Serialize)]
pub struct Game {
    pub row: u32,
    pub seq: f64,
    pub name: String,
    #[serde(default)]
    pub note: Option<String>,
    pub scores: HashMap<String, f64>,
    pub adjust: f64,
    pub total: Option<f64>,
    pub total_calc: f64,
    pub formula: Option<String>,
}

pub fn parse_games(x: &Xlsx, sheet: &str, cfg: &WeightsCfg) -> Result<Vec<Game>, String> {
    let rows = x.read_sheet(sheet)?;
    let mut out = Vec::new();
    for row in rows {
        if row.r == 1 {
            continue;
        }
        let name = row
            .cells
            .get(&2)
            .and_then(|c| c.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let mut scores: HashMap<String, f64> = HashMap::new();
        for d in cfg.dim_list() {
            let ci = col_to_idx(&format!("{}1", d.col)).map(|(c, _)| c).unwrap_or(0);
            let v = row.cells.get(&ci).and_then(|c| c.as_f64());
            if let Some(v) = v {
                scores.insert(d.key.clone(), v);
            }
        }
        let adj_ci = col_to_idx(&format!("{}1", cfg.adj_col())).map(|(c, _)| c).unwrap_or(11);
        let tot_ci = col_to_idx(&format!("{}1", cfg.total_col())).map(|(c, _)| c).unwrap_or(12);
        let note_ci = col_to_idx(&format!("{}1", cfg.note_col())).map(|(c, _)| c).unwrap_or(13);
        let adjust = row.cells.get(&adj_ci).and_then(|c| c.as_f64()).unwrap_or(0.0);
        let total = row.cells.get(&tot_ci).and_then(|c| c.as_f64());
        let formula = row.cells.get(&tot_ci).and_then(|c| c.formula.clone());
        let note = row
            .cells
            .get(&note_ci)
            .and_then(|c| c.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let seq = row
            .cells
            .get(&1)
            .and_then(|c| c.as_f64())
            .unwrap_or((out.len() + 1) as f64);
        out.push(Game {
            row: row.r,
            seq,
            name,
            note,
            total_calc: compute_total(&scores, adjust, cfg),
            scores,
            adjust,
            total,
            formula,
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct Favorite {
    pub index: usize,
    pub title_row: u32,
    pub title_col: u32,
    pub title: String,
    pub image_row: u32,
    pub image_col: u32,
    pub name_col: u32,
    pub char_name: String,
    pub image_id: Option<String>,
}

pub fn parse_favorites(x: &Xlsx, sheet: &str) -> Result<Vec<Favorite>, String> {
    let rows = x.read_sheet(sheet)?;
    let by_row: HashMap<u32, &crate::zipxlsx::Row> = rows.iter().map(|r| (r.r, r)).collect();
    let mut max_col = 9u32;
    for r in &rows {
        for c in r.cells.keys() {
            max_col = max_col.max(*c);
        }
    }
    let mut all_cols = Vec::new();
    let mut c = 1u32;
    while c <= max_col {
        all_cols.push(c);
        c += 2;
    }
    let mut out: Vec<Favorite> = Vec::new();
    let mut r = 1u32;
    while r <= 400 {
        let Some(row_t) = by_row.get(&r) else {
            if r > 60 {
                break;
            }
            r += 2;
            continue;
        };
        for col in &all_cols {
            let title = match row_t.cells.get(col) {
                Some(cell) => cell.as_str().map(|s| s.trim().to_string()).unwrap_or_default(),
                None => continue,
            };
            if title.is_empty() {
                continue;
            }
            let row_i = by_row.get(&(r + 1));
            let img_cell = row_i.and_then(|ri| ri.cells.get(col));
            let name_cell = row_i.and_then(|ri| ri.cells.get(&(col + 1)));
            let image_id = img_cell
                .and_then(|c| c.formula_text())
                .and_then(|f| regex_dispimg(f));
            out.push(Favorite {
                index: out.len(),
                title_row: r,
                title_col: *col,
                title,
                image_row: r + 1,
                image_col: *col,
                name_col: col + 1,
                char_name: name_cell
                    .and_then(|c| c.as_str())
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default(),
                image_id,
            });
        }
        r += 2;
    }
    Ok(out)
}

fn regex_dispimg(formula: &str) -> Option<String> {
    let re = regex::Regex::new(r#"DISPIMG\("([^"]+)""#).unwrap();
    re.captures(formula).map(|m| m[1].to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct WallItem {
    pub col: u32,
    pub col_label: String,
    pub image_id: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct WallRowOut {
    pub row: u32,
    pub label: String,
    pub items: Vec<WallItem>,
}

pub fn parse_wall(x: &Xlsx, sheet: &str) -> Result<Vec<WallRowOut>, String> {
    let rows = x.read_sheet(sheet)?;
    let mut out = Vec::new();
    for row in rows {
        let label = row
            .cells
            .get(&1)
            .and_then(|c| c.as_str())
            .map(|s| s.chars().filter(|c| !c.is_whitespace()).collect::<String>())
            .unwrap_or_default();
        let mut items = Vec::new();
        for c in 2u32..=60 {
            if let Some(cell) = row.cells.get(&c) {
                if let Some(f) = cell.formula_text() {
                    if let Some(id) = regex_dispimg(f) {
                        items.push(WallItem { col: c, col_label: idx_to_col(c), image_id: id });
                    }
                }
            }
        }
        if label.is_empty() && items.is_empty() {
            continue;
        }
        out.push(WallRowOut { row: row.r, label, items });
    }
    Ok(out)
}

/* ------------------------------------------------------------------ */
/* 系列（v2.6 新增，第四张表）                                          */
/* ------------------------------------------------------------------ */

/// 系列里的一个成员作品。
/// `vn_id` 优先（可在作品被改名后仍然认得出），没有绑定 VNDB 的作品只能靠名字。
#[derive(Debug, Clone, Serialize)]
pub struct SeriesMember {
    pub vn_id: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SeriesRow {
    pub row: u32,
    pub name: String,
    /// 最喜爱女主（显示名；角色 ID 存在 mapping.series_fav 里）
    pub favorites: Vec<String>,
    pub members: Vec<SeriesMember>,
}

/// 解析「系列」表：A 系列名 · B 最喜爱女主（「、」分隔）· C 成员（一行一个）
/// 表不存在返回空列表（老表格没这张表，属正常）
pub fn parse_series(x: &Xlsx, sheet: &str) -> Result<Vec<SeriesRow>, String> {
    if x.sheet_part(sheet).is_none() {
        return Ok(Vec::new());
    }
    let rows = x.read_sheet(sheet)?;
    let mut out = Vec::new();
    for row in rows {
        if row.r == 1 {
            continue; // 表头
        }
        let name = row
            .cells
            .get(&1)
            .and_then(|c| c.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if name.is_empty() || name == "系列名称" {
            continue;
        }
        let fav_text = row
            .cells
            .get(&2)
            .and_then(|c| c.as_str())
            .unwrap_or_default();
        let mem_text = row
            .cells
            .get(&3)
            .and_then(|c| c.as_str())
            .unwrap_or_default();
        let favorites = split_names(&fav_text);
        let members: Vec<SeriesMember> = mem_text
            .lines()
            .filter_map(parse_series_member_line)
            .collect();
        out.push(SeriesRow { row: row.r, name, favorites, members });
    }
    Ok(out)
}

/// 女主名字列表：允许「、」「，」「,」「/」「；」「;」和换行分隔
pub fn split_names(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for chunk in text.split(|c: char| {
        c == '、' || c == '，' || c == ',' || c == '/' || c == '；' || c == ';' || c == '\n' || c == '\r'
    }) {
        let t = chunk.trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}

/// 成员行：`名称 (v12345)` / `名称（v12345）` / `v12345 名称` / 纯名称
pub fn parse_series_member_line(line: &str) -> Option<SeriesMember> {
    let t = line.trim();
    if t.is_empty() {
        return None;
    }
    let re = regex::Regex::new(r"^(.*?)\s*[\(（]\s*(v\d+)\s*[\)）]\s*$").unwrap();
    if let Some(c) = re.captures(t) {
        let name = c[1].trim().to_string();
        let vn = c[2].to_string();
        return Some(SeriesMember { vn_id: Some(vn), name });
    }
    let re2 = regex::Regex::new(r"^(v\d+)\s+(.+)$").unwrap();
    if let Some(c) = re2.captures(t) {
        return Some(SeriesMember { vn_id: Some(c[1].to_string()), name: c[2].trim().to_string() });
    }
    let re3 = regex::Regex::new(r"^v\d+$").unwrap();
    if re3.is_match(t) {
        return Some(SeriesMember { vn_id: Some(t.to_string()), name: String::new() });
    }
    Some(SeriesMember { vn_id: None, name: t.to_string() })
}

/// 把成员写成表格里的一行：有 VNDB ID 就带上 `名称 (v12345)`
pub fn format_series_member(m: &SeriesMember) -> String {
    match &m.vn_id {
        Some(v) if !v.is_empty() => {
            if m.name.trim().is_empty() {
                v.clone()
            } else {
                format!("{} ({})", m.name.trim(), v)
            }
        }
        _ => m.name.trim().to_string(),
    }
}
