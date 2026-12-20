//! 领域写操作（Electron 版 main/patcher.js 的 Rust 移植）
use crate::model::{
    compute_total, formula_for, header_for, parse_wall, weight_meta, Favorite, Game, WeightsCfg, HAIR_ROWS,
};
use crate::zipxlsx::{col_to_idx, idx_to_col, CellSpec, Xlsx};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn hash_bytes(b: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

/// 生成一个内联字符串单元格的 XML（空文本直接不写单元格）
fn inline_cell(col: &str, row: u32, text: &str) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    format!(
        r#"<c r="{col}{row}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
        crate::zipxlsx::esc(text)
    )
}

pub const SHEET_GAMES: &str = "评分表";
pub const SHEET_FAV: &str = "最喜爱女主";
pub const SHEET_WALL: &str = "女主统计";
/// 「系列」表：程序自己维护的可选表，老表格里没有，第一次用到时才建
pub const SHEET_SERIES: &str = "系列";

const STYLE_SEQ: &str = "14";
const STYLE_NAME: &str = "11";
const STYLE_SCORE: &str = "13";
const STYLE_TAIL: &str = "15";
const FAV_IMG_ROW_H: f64 = 129.0;
const WALL_COL_W: f64 = 20.7777777777778;

pub struct Patcher {
    pub x: Xlsx,
    pub cfg: WeightsCfg,
    /// 追加行的位置缓存（避免每次 append 都全表扫描找最后一行）
    last_row: Option<u32>,
    last_seq: f64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct NewGame {
    pub row: u32,
    pub seq: f64,
    pub total: f64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct NewFavorite {
    pub title_row: u32,
    pub title_col: u32,
    pub image_row: u32,
    pub name_col: u32,
}

impl Patcher {
    pub fn open(path: &str, cfg: WeightsCfg) -> Result<Self, String> {
        {
            let x = Xlsx::open(path)?;
            let mut cfg = cfg;
            cfg.layout_v2 = crate::model::detect_layout_v2(&x, SHEET_GAMES);
            eprintln!("[layout] 检测 layout_v2={} (path={})", cfg.layout_v2, path);
            Ok({
            let mut cfg = cfg;
            cfg.layout_v2 = crate::model::detect_layout_v2(&x, SHEET_GAMES);
            Self { x, cfg, last_row: None, last_seq: 0.0 }
        })
        }
    }
    pub fn from_xlsx(x: Xlsx, cfg: WeightsCfg) -> Self {
        Self { x, cfg, last_row: None, last_seq: 0.0 }
    }

    /* ---------------- 作品表 ---------------- */

    /// 更新某行评分/主观调整/总评缓存值，返回总评
    pub fn set_game_scores(
        &mut self,
        game: &Game,
        scores: &HashMap<String, f64>,
        adjust: f64,
    ) -> Result<f64, String> {
        for d in self.cfg.dim_list() {
            let key = d.key.as_str();
            let col = d.col.as_str();
            let v = scores.get(key).copied();
            let reference = format!("{}{}", col, game.row);
            match v {
                Some(v) if v.is_finite() => self.x.set_cell(SHEET_GAMES, &reference, CellSpec::Number(v))?,
                _ => self.x.set_cell(SHEET_GAMES, &reference, CellSpec::Blank)?,
            }
        }
        // 主观调整 / 总评的列要跟着布局走（新布局 M/N，老布局 K/L）。
        // 之前这里硬编码成 K/L，导致新布局下改分数时总评被写到空的 L 列、界面看着没生效。
        let kref = format!("{}{}", self.cfg.adj_col(), game.row);
        if adjust.is_finite() && adjust != 0.0 {
            self.x.set_cell(SHEET_GAMES, &kref, CellSpec::Number(adjust))?;
        } else {
            self.x.set_cell(SHEET_GAMES, &kref, CellSpec::Blank)?;
        }
        let total = compute_total(scores, adjust, &self.cfg);
        let total_ref = format!("{}{}", self.cfg.total_col(), game.row);
        self.x
            .set_cell_cached_value(SHEET_GAMES, &total_ref, total)?;
        let after = self
            .x
            .entry_bytes(&self.x.sheet_part(SHEET_GAMES).unwrap_or_default())
            .map(|b| {
                let t = String::from_utf8_lossy(&b).into_owned();
                crate::zipxlsx::find_cell_span(&t, &total_ref)
                    .map(|(a, b2)| t[a..b2].chars().take(120).collect::<String>())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        eprintln!("[score] 写后 {} 单元格: {}", total_ref, after);
        // 公式文本也要按当前布局重写（否则改分后公式仍指向调整列 K）
        let _ = self
            .x
            .set_formula_text(SHEET_GAMES, &format!("{}{}", self.cfg.total_col(), game.row), &crate::model::formula_for(game.row, &self.cfg));
        Ok(total)
    }

    /// 追加一部作品到末尾
    pub fn append_game(
        &mut self,
        name: &str,
        scores: &HashMap<String, f64>,
        adjust: f64,
    ) -> Result<NewGame, String> {
        let (row, seq) = if let Some(cached) = self.last_row {
            (cached + 1, self.last_seq + 1.0)
        } else {
            let rows = self.x.read_sheet(SHEET_GAMES)?;
            let data: Vec<_> = rows.iter().filter(|r| r.r > 1).collect();
            let last_row = data.iter().map(|r| r.r).max().unwrap_or(1);
        let last_seq = data
            .iter()
            .filter(|r| r.r == last_row)
            .find_map(|r| r.cells.get(&1).and_then(|c| c.as_f64()))
            .or_else(|| {
                data.iter()
                    .filter_map(|r| r.cells.get(&1).and_then(|c| c.as_f64()))
                    .fold(None, |acc, v| Some(acc.map_or(v, |a: f64| a.max(v))))
            })
            .unwrap_or(data.len() as f64);
            (last_row + 1, last_seq + 1.0)
        };
        self.last_row = Some(row);
        self.last_seq = seq;

        let mut cells: Vec<(u32, CellSpec)> = vec![(
            1,
            CellSpec::Number(seq),
        )];
        cells.push((2, CellSpec::Inline(name.to_string())));
        for d in self.cfg.dim_list() {
            let key = d.key.as_str();
            let col = d.col.as_str();
            let ci = col_to_idx(&format!("{col}1")).map(|(c, _)| c).unwrap_or(0);
            let v = scores.get(key).copied().unwrap_or(f64::NAN);
            cells.push((
                ci,
                if v.is_finite() { CellSpec::Number(v) } else { CellSpec::Blank },
            ));
        }
        let adj_ci = col_to_idx(&format!("{}1", self.cfg.adj_col())).map(|(c, _)| c).unwrap_or(11);
        let tot_ci = col_to_idx(&format!("{}1", self.cfg.total_col())).map(|(c, _)| c).unwrap_or(12);
        cells.push((
            adj_ci,
            if adjust.is_finite() && adjust != 0.0 { CellSpec::Number(adjust) } else { CellSpec::Blank },
        ));
        let total = compute_total(scores, adjust, &self.cfg);
        cells.push((
            tot_ci,
            CellSpec::Formula { formula: formula_for(row, &self.cfg), value: Some(total) },
        ));
        // 整行一次写入（各自样式，spans 自动正确）
        let styled: Vec<(u32, CellSpec, Option<String>)> = cells
            .into_iter()
            .map(|(col, spec)| {
                let style = match col {
                    1 => Some(STYLE_SEQ.to_string()),
                    2 => Some(STYLE_NAME.to_string()),
                    c if c == adj_ci || c == tot_ci => Some(STYLE_TAIL.to_string()),
                    _ => Some(STYLE_SCORE.to_string()),
                };
                (col, spec, style)
            })
            .collect();
        self.x.set_row_styled(SHEET_GAMES, row, &styled, "")?;
        Ok(NewGame { row, seq, total })
    }

    pub fn set_game_name(&mut self, game: &Game, name: &str) -> Result<(), String> {
        self.x
            .set_cell(SHEET_GAMES, &format!("B{}", game.row), CellSpec::Inline(name.to_string()))
    }

    /* ---------------- 最喜爱女主 ---------------- */

    /// 图墙：把某一格的立绘换成上传的图片（v2.7.4）
    pub fn set_wall_cell_image(
        &mut self,
        row: u32,
        col: u32,
        bytes: &[u8],
        descr: &str,
    ) -> Result<String, String> {
        let (w, h) = crate::zipxlsx::image_size(bytes);
        self.x.add_cell_image(
            SHEET_WALL,
            &format!("{}{}", idx_to_col(col), row),
            bytes,
            descr,
            w,
            h,
        )
    }

    /// 图墙：把某一格还原成指定的 image_id（撤销上传）
    pub fn set_wall_cell_dispimg(&mut self, row: u32, col: u32, image_id: &str) -> Result<(), String> {
        self.x.set_cell(
            SHEET_WALL,
            &format!("{}{}", idx_to_col(col), row),
            CellSpec::DispImg(image_id.to_string()),
        )
    }

    /// 图墙：删除某一格的立绘，并把同一行后面的图左移补位（v2.7.5）
    pub fn delete_wall_item(&mut self, row: u32, col: u32) -> Result<bool, String> {
        let rows = self.x.read_sheet(SHEET_WALL)?;
        let Some(r) = rows.iter().find(|r| r.r == row) else { return Ok(false); };
        let mut tail: Vec<(u32, String)> = r
            .cells
            .iter()
            .filter(|(c, _)| **c > col)
            .filter_map(|(c, cell)| {
                cell.formula_text()
                    .and_then(|f| crate::zipxlsx::dispimg_id(f).map(|id| (*c, id)))
            })
            .collect();
        tail.sort_by_key(|(c, _)| *c);
        // 目标格与尾部的图全部清空，再紧凑地重新贴回
        self.x.set_cell(SHEET_WALL, &format!("{}{}", idx_to_col(col), row), CellSpec::Blank)?;
        for (c, _) in &tail {
            self.x.set_cell(SHEET_WALL, &format!("{}{}", idx_to_col(*c), row), CellSpec::Blank)?;
        }
        let mut c2 = col;
        for (_, id) in &tail {
            self.x.set_cell(SHEET_WALL, &format!("{}{}", idx_to_col(c2), row), CellSpec::DispImg(id.clone()))?;
            c2 += 1;
        }
        Ok(true)
    }

    /// 删除表 2 的一张女主卡片并把后面所有卡片按阅读顺序前移补位（v2.7.5）
    pub fn delete_favorite_card(&mut self, index: usize) -> Result<(), String> {
        let favs = crate::model::parse_favorites(&self.x, SHEET_FAV)?;
        if index >= favs.len() {
            return Err("找不到要删除的女主卡片".into());
        }
        // 固定槽位：每 2 行一组（标题行、图片行），每行 5 组（1/3/5/7/9 列），最多 31 组
        let mut slots: Vec<(u32, u32)> = Vec::new();
        let mut r = 1u32;
        while r <= 61 {
            for c in [1u32, 3, 5, 7, 9] {
                slots.push((r, c));
            }
            r += 2;
        }
        if favs.len() > slots.len() {
            return Err("女主卡片超出布局范围".into());
        }
        // 先读出全部卡片
        let cards: Vec<(String, String, Option<String>)> = favs
            .iter()
            .map(|f| (f.title.clone(), f.char_name.clone(), f.image_id.clone()))
            .collect();
        // 清空当前占用的所有槽位
        for f in &favs {
            self.x.set_cell(SHEET_FAV, &format!("{}{}", idx_to_col(f.title_col), f.title_row), CellSpec::Blank)?;
            self.x.set_cell(SHEET_FAV, &format!("{}{}", idx_to_col(f.image_col), f.image_row), CellSpec::Blank)?;
            self.x.set_cell(SHEET_FAV, &format!("{}{}", idx_to_col(f.name_col), f.image_row), CellSpec::Blank)?;
        }
        // 去掉目标卡片后按顺序重新写回（前面的空缺自动补上）
        let mut kept: Vec<&(String, String, Option<String>)> = cards.iter().collect();
        kept.remove(index);
        for (i, (title, name, image_id)) in kept.iter().enumerate() {
            let (rr, cc) = slots[i];
            let ir = rr + 1;
            self.x.set_cell(SHEET_FAV, &format!("{}{}", idx_to_col(cc), rr), CellSpec::Inline(title.clone()))?;
            if let Some(id) = image_id {
                self.x.set_cell(SHEET_FAV, &format!("{}{}", idx_to_col(cc), ir), CellSpec::DispImg(id.clone()))?;
            }
            if !name.is_empty() {
                self.x.set_cell(SHEET_FAV, &format!("{}{}", idx_to_col(cc + 1), ir), CellSpec::Inline(name.clone()))?;
            }
        }
        Ok(())
    }

    pub fn set_favorite_name(&mut self, card: &Favorite, name: &str) -> Result<(), String> {
        let reference = format!("{}{}", idx_to_col(card.name_col), card.image_row);
        self.x.set_cell(SHEET_FAV, &reference, CellSpec::Inline(name.to_string()))
    }

    /// 换绑女主时把表 2 的立绘一起换掉（v2.7.1）
    pub fn set_favorite_image(
        &mut self,
        card: &Favorite,
        bytes: &[u8],
        descr: &str,
        width_px: u32,
        height_px: u32,
    ) -> Result<(), String> {
        self.x.add_cell_image(
            SHEET_FAV,
            &format!("{}{}", idx_to_col(card.image_col), card.image_row),
            bytes,
            descr,
            width_px,
            height_px,
        )?;
        Ok(())
    }

    pub fn set_favorite_title(&mut self, card: &Favorite, title: &str) -> Result<(), String> {
        let reference = format!("{}{}", idx_to_col(card.title_col), card.title_row);
        self.x.set_cell(SHEET_FAV, &reference, CellSpec::Inline(title.to_string()))
    }

    pub fn find_free_favorite_slot(&self) -> Result<(u32, u32), String> {
        let rows = self.x.read_sheet(SHEET_FAV)?;
        let by_row: HashMap<u32, &crate::zipxlsx::Row> = rows.iter().map(|r| (r.r, r)).collect();
        let mut r = 1u32;
        while r <= 61 {
            for col in [1u32, 3, 5, 7, 9] {
                let occupied = by_row
                    .get(&r)
                    .and_then(|row| row.cells.get(&col))
                    .and_then(|c| c.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false);
                if !occupied {
                    return Ok((r, col));
                }
            }
            r += 2;
        }
        Err("女主卡片位已满（每行 5 组 × 30 行），请先在表格里扩展布局".into())
    }

    pub fn append_favorite_card(
        &mut self,
        title: &str,
        char_name: &str,
        image: Option<&[u8]>,
        descr: &str,
        width_px: u32,
        height_px: u32,
    ) -> Result<NewFavorite, String> {
        let (title_row, title_col) = self.find_free_favorite_slot()?;
        let image_row = title_row + 1;
        if title_col > 9 {
            self.x.ensure_col_width(SHEET_FAV, title_col, 27.44, false)?;
            self.x.ensure_col_width(SHEET_FAV, title_col + 1, 11.77, false)?;
        }
        self.x.set_cell(
            SHEET_FAV,
            &format!("{}{}", idx_to_col(title_col), title_row),
            CellSpec::Inline(title.to_string()),
        )?;
        self.x.ensure_row_height(SHEET_FAV, image_row, FAV_IMG_ROW_H)?;
        if let Some(bytes) = image {
            self.x.add_cell_image(
                SHEET_FAV,
                &format!("{}{}", idx_to_col(title_col), image_row),
                bytes,
                descr,
                width_px,
                height_px,
            )?;
        }
        if !char_name.is_empty() {
            self.x.set_cell(
                SHEET_FAV,
                &format!("{}{}", idx_to_col(title_col + 1), image_row),
                CellSpec::Inline(char_name.to_string()),
            )?;
        }
        Ok(NewFavorite { title_row, title_col, image_row, name_col: title_col + 1 })
    }

    /* ---------------- 发色图墙 ---------------- */

    pub fn append_wall_images(
        &mut self,
        label: &str,
        images: &[(Vec<u8>, String, u32, u32)],
    ) -> Result<Vec<u32>, String> {
        let want: String = label.chars().filter(|c| !c.is_whitespace()).collect();
        let idx = HAIR_ROWS
            .iter()
            .position(|h| h.chars().filter(|c| !c.is_whitespace()).collect::<String>() == want)
            .ok_or_else(|| format!("未知发色行: {label}"))?;
        let row_num = (idx as u32) + 1;
        let rows = self.x.read_sheet(SHEET_WALL)?;
        // 图墙里已有的立绘按「图片内容」去重：同一角色（VNDB 角色图全局唯一）只出现一次。
        // 历史上同一角色随多部作品各被追加过一次，这里从源头拦住。
        let mut seen: HashSet<u64> = HashSet::new();
        for row in &rows {
            for cell in row.cells.values() {
                if let Some(id) = cell.formula_text().and_then(crate::zipxlsx::dispimg_id) {
                    if let Some(b) = self.x.image_bytes_by_id(&id) {
                        seen.insert(hash_bytes(&b));
                    }
                }
            }
        }
        let mut max_col = 1u32;
        if let Some(row) = rows.iter().find(|r| r.r == row_num) {
            for (c, cell) in row.cells.iter() {
                if cell.formula_text().is_some() {
                    max_col = max_col.max(*c);
                }
            }
        }
        let mut added = Vec::new();
        let mut col = max_col + 1;
        for (bytes, desc, w, h) in images {
            let hh = hash_bytes(bytes);
            if !seen.insert(hh) {
                continue; // 这张立绘已经在图墙里了
            }
            self.x.ensure_col_width(SHEET_WALL, col, WALL_COL_W, true)?;
            let reference = format!("{}{}", idx_to_col(col), row_num);
            self.x.add_cell_image(SHEET_WALL, &reference, bytes, desc, *w, *h)?;
            added.push(col);
            col += 1;
        }
        Ok(added)
    }

    /// 清理图墙里重复的立绘（同一张图 / 同一角色被追加多次）。
    /// `char_of_hash`：图片内容哈希 → VNDB 角色 ID（能认出来时优先按角色 ID 去重，
    /// 这样同名角色换了立绘也能认；认不出来就按图片内容去重）。
    /// 只动第 3 张表里的图片单元格，返回删掉的数量。
    pub fn dedupe_wall(&mut self, char_of_hash: &HashMap<u64, String>) -> Result<usize, String> {
        let rows = self.x.read_sheet(SHEET_WALL)?;
        let mut seen: HashSet<String> = HashSet::new();
        let mut plan: Vec<(u32, Vec<(u32, String)>)> = Vec::new();
        let mut removed = 0usize;
        for row in &rows {
            let mut items: Vec<(u32, String)> = row
                .cells
                .iter()
                .filter_map(|(c, cell)| {
                    cell.formula_text()
                        .and_then(crate::zipxlsx::dispimg_id)
                        .map(|id| (*c, id))
                })
                .collect();
            if items.is_empty() {
                continue;
            }
            items.sort_by_key(|(c, _)| *c);
            let total = items.len();
            let mut kept: Vec<(u32, String)> = Vec::new();
            for (c, id) in items {
                let key = match self.x.image_bytes_by_id(&id) {
                    Some(b) => {
                        let h = hash_bytes(&b);
                        char_of_hash
                            .get(&h)
                            .cloned()
                            .unwrap_or_else(|| format!("h:{h}"))
                    }
                    None => format!("id:{id}"),
                };
                if seen.insert(key) {
                    kept.push((c, id));
                } else {
                    removed += 1;
                }
            }
            if kept.len() != total {
                plan.push((row.r, kept));
            }
        }
        if removed == 0 {
            return Ok(0);
        }
        for (r, kept) in plan {
            // 该行原有多少列就清多少列，再从左往右紧凑重排（不用 move 逐个搬，避免中间态被读坏）
            let old_max = self
                .x
                .read_sheet(SHEET_WALL)?
                .iter()
                .find(|row| row.r == r)
                .map(|row| {
                    row.cells
                        .iter()
                        .filter(|(_, cell)| cell.formula_text().is_some())
                        .map(|(c, _)| *c)
                        .max()
                        .unwrap_or(1)
                })
                .unwrap_or(1);
            for c in 2..=old_max.max(2) {
                self.x.set_cell(SHEET_WALL, &format!("{}{}", idx_to_col(c), r), CellSpec::Blank)?;
            }
            for (i, (_, id)) in kept.iter().enumerate() {
                let c = 2 + i as u32;
                self.x.ensure_col_width(SHEET_WALL, c, WALL_COL_W, true)?;
                self.x
                    .set_cell(SHEET_WALL, &format!("{}{}", idx_to_col(c), r), CellSpec::DispImg(id.clone()))?;
            }
        }
        Ok(removed)
    }

    /// 把图墙里的某张图移到另一个发色分区（源行自动左移补位）
    pub fn move_wall_image(&mut self, image_id: &str, to_label: &str) -> Result<bool, String> {
        let rows = self.x.read_sheet(SHEET_WALL)?;
        let want: String = to_label.chars().filter(|c| !c.is_whitespace()).collect();
        let to_idx = HAIR_ROWS
            .iter()
            .position(|h| h.chars().filter(|c| !c.is_whitespace()).collect::<String>() == want)
            .ok_or_else(|| format!("未知发色分区: {to_label}"))?;
        let to_row = (to_idx as u32) + 1;

        let mut src: Option<(u32, u32)> = None;
        for r in &rows {
            for (c, cell) in r.cells.iter() {
                if let Some(f) = cell.formula_text() {
                    if f.contains(image_id) {
                        src = Some((r.r, *c));
                    }
                }
            }
        }
        let (src_row, src_col) = src.ok_or("图墙里找不到这张图（可能刚被移动过）")?;
        if src_row == to_row {
            return Ok(false);
        }
        // 源行：右侧图片左移一格
        let src_row_data = rows.iter().find(|r| r.r == src_row).ok_or("源行不存在")?;
        let mut tail: Vec<(u32, String)> = src_row_data
            .cells
            .iter()
            .filter(|(c, cell)| **c > src_col && cell.formula_text().is_some())
            .filter_map(|(c, cell)| {
                cell.formula_text().and_then(|f| crate::zipxlsx::dispimg_id(f).map(|id| (*c, id)))
            })
            .collect();
        tail.sort_by_key(|(c, _)| *c);
        for (c, _) in &tail {
            self.x.set_cell(
                SHEET_WALL,
                &format!("{}{}", idx_to_col(*c), src_row),
                CellSpec::Blank,
            )?;
        }
        self.x.set_cell(
            SHEET_WALL,
            &format!("{}{}", idx_to_col(src_col), src_row),
            CellSpec::Blank,
        )?;
        let mut c2 = src_col;
        for (_, id) in &tail {
            self.x.set_cell(
                SHEET_WALL,
                &format!("{}{}", idx_to_col(c2), src_row),
                CellSpec::DispImg(id.clone()),
            )?;
            c2 += 1;
        }
        // 目标行：追加到末尾
        let mut max_col = 1u32;
        if let Some(row) = rows.iter().find(|r| r.r == to_row) {
            for (c, cell) in row.cells.iter() {
                if cell.formula_text().is_some() {
                    max_col = max_col.max(*c);
                }
            }
        }
        let dst_col = max_col + 1;
        self.x.ensure_col_width(SHEET_WALL, dst_col, WALL_COL_W, true)?;
        self.x.set_cell(
            SHEET_WALL,
            &format!("{}{}", idx_to_col(dst_col), to_row),
            CellSpec::DispImg(image_id.to_string()),
        )?;
        Ok(true)
    }

    /* ---------------- 系列表（v2.6 新增） ---------------- */

    /// 整表重写「系列」表（表不存在时自动创建）。
    /// 这张表完全由程序维护、没有公式也没有图片，所以整表重写比逐行增删安全；
    /// 其余三张表仍然只做最小单元格改动。
    /// rows: (系列名, 最喜爱女主拼接文本, 成员拼接文本)
    pub fn write_series(&mut self, rows: &[(String, String, String)]) -> Result<usize, String> {
        let part = self.x.ensure_sheet(SHEET_SERIES)?;
        let xml = self
            .x
            .entry_bytes(&part)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .ok_or("缺少系列表部件")?;
        let mut body = String::new();
        let header = format!(
            r#"<row r="1" spans="1:3">{}{}{}</row>"#,
            inline_cell("A", 1, "系列名称"),
            inline_cell("B", 1, "最喜爱女主（多个用「、」分隔）"),
            inline_cell("C", 1, "成员（一行一个；未入库作品写成 名称 (v12345)）"),
        );
        body.push_str(&header);
        for (i, (name, favs, members)) in rows.iter().enumerate() {
            let r = (i + 2) as u32;
            body.push_str(&format!(
                r#"<row r="{r}" spans="1:3">{}{}{}</row>"#,
                inline_cell("A", r, name),
                inline_cell("B", r, favs),
                inline_cell("C", r, members),
            ));
        }
        let sd = regex::Regex::new(r"(?s)<sheetData[^>]*?(?:/>|>.*?</sheetData>)").unwrap();
        if !sd.is_match(&xml) {
            return Err("系列表缺少 sheetData".into());
        }
        let out = sd
            .replace(&xml, format!("<sheetData>{body}</sheetData>").as_str())
            .into_owned();
        self.x.set_text_pub(&part, out);
        Ok(rows.len())
    }

    /// 把一部作品追加到某个系列的成员列表里（系列不存在返回 false）。
    pub fn append_series_member(
        &mut self,
        series: &str,
        name: &str,
        vn_id: Option<&str>,
    ) -> Result<bool, String> {
        let rows = crate::model::parse_series(&self.x, SHEET_SERIES)?;
        let Some(s) = rows.iter().find(|s| s.name.trim() == series.trim()) else {
            return Ok(false);
        };
        let exists = s.members.iter().any(|m| {
            (vn_id.is_some() && !m.vn_id.as_deref().unwrap_or("").is_empty() && m.vn_id.as_deref() == vn_id)
                || (!name.trim().is_empty() && m.name.trim() == name.trim() && vn_id.is_none())
        });
        if exists {
            return Ok(false);
        }
        let mut members = s.members.clone();
        members.push(crate::model::SeriesMember {
            vn_id: vn_id.filter(|v| !v.trim().is_empty()).map(|v| v.to_string()),
            name: name.to_string(),
        });
        let text = members
            .iter()
            .map(crate::model::format_series_member)
            .collect::<Vec<_>>()
            .join("\n");
        self.x.set_cell(
            SHEET_SERIES,
            &format!("C{}", s.row),
            CellSpec::Inline(text),
        )?;
        Ok(true)
    }

    /// 把某作品在「最喜爱女主」表里的卡片改成指定的角色（改名字 + 换立绘）。
    /// 找不到该作品的卡片返回 false（调用方再决定要不要新建一张）。
    pub fn set_favorite_card_char(
        &mut self,
        title: &str,
        char_name: &str,
        image: Option<&[u8]>,
        width_px: u32,
        height_px: u32,
    ) -> Result<bool, String> {
        let favs = crate::model::parse_favorites(&self.x, SHEET_FAV)?;
        let Some(card) = favs
            .iter()
            .find(|f| f.title.trim() == title.trim())
            .cloned()
        else {
            return Ok(false);
        };
        let name_ref = format!("{}{}", idx_to_col(card.name_col), card.image_row);
        if char_name.trim().is_empty() {
            self.x.set_cell(SHEET_FAV, &name_ref, CellSpec::Blank)?;
        } else {
            self.x
                .set_cell(SHEET_FAV, &name_ref, CellSpec::Inline(char_name.trim().to_string()))?;
        }
        if let Some(bytes) = image {
            self.x.ensure_row_height(SHEET_FAV, card.image_row, FAV_IMG_ROW_H)?;
            self.x.add_cell_image(
                SHEET_FAV,
                &format!("{}{}", idx_to_col(card.image_col), card.image_row),
                bytes,
                char_name,
                width_px,
                height_px,
            )?;
        }
        Ok(true)
    }

    /// 删除作品时把它从所有系列里摘掉（按 VNDB ID 或表格名认）
    pub fn remove_series_member(&mut self, name: &str, vn_id: Option<&str>) -> Result<usize, String> {
        let rows = crate::model::parse_series(&self.x, SHEET_SERIES)?;
        let mut n = 0usize;
        for s in &rows {
            let keep: Vec<crate::model::SeriesMember> = s
                .members
                .iter()
                .filter(|m| {
                    let same_vn = vn_id
                        .map(|v| m.vn_id.as_deref() == Some(v))
                        .unwrap_or(false);
                    let same_name = m.name.trim() == name.trim();
                    !(same_vn || same_name)
                })
                .cloned()
                .collect();
            if keep.len() != s.members.len() {
                n += s.members.len() - keep.len();
                let text = keep
                    .iter()
                    .map(crate::model::format_series_member)
                    .collect::<Vec<_>>()
                    .join("\n");
                if text.trim().is_empty() {
                    self.x
                        .set_cell(SHEET_SERIES, &format!("C{}", s.row), CellSpec::Blank)?;
                } else {
                    self.x
                        .set_cell(SHEET_SERIES, &format!("C{}", s.row), CellSpec::Inline(text))?;
                }
            }
        }
        Ok(n)
    }

    /// 作品改名后同步系列成员里显示的名字（VNDB ID 保留）
    pub fn rename_series_member(
        &mut self,
        old: &str,
        new: &str,
        vn_id: Option<&str>,
    ) -> Result<usize, String> {
        let rows = crate::model::parse_series(&self.x, SHEET_SERIES)?;
        let mut n = 0usize;
        for s in &rows {
            let mut changed = false;
            let members: Vec<crate::model::SeriesMember> = s
                .members
                .iter()
                .map(|m| {
                    let same_vn = vn_id
                        .map(|v| m.vn_id.as_deref() == Some(v))
                        .unwrap_or(false);
                    let same_name = m.name.trim() == old.trim();
                    if (same_vn || same_name) && m.name.trim() != new.trim() {
                        changed = true;
                        crate::model::SeriesMember {
                            vn_id: m.vn_id.clone(),
                            name: new.to_string(),
                        }
                    } else {
                        m.clone()
                    }
                })
                .collect();
            if changed {
                n += 1;
                let text = members
                    .iter()
                    .map(crate::model::format_series_member)
                    .collect::<Vec<_>>()
                    .join("\n");
                self.x
                    .set_cell(SHEET_SERIES, &format!("C{}", s.row), CellSpec::Inline(text))?;
            }
        }
        Ok(n)
    }

    /// 系列表里「最喜爱女主」的名字跟着改（表里只存显示名，按名字精确匹配）
    pub fn rename_series_favorite_name(&mut self, old: &str, new: &str) -> Result<usize, String> {
        let rows = crate::model::parse_series(&self.x, SHEET_SERIES)?;
        let mut n = 0usize;
        for s in &rows {
            let mut changed = false;
            let favs: Vec<String> = s
                .favorites
                .iter()
                .map(|f| {
                    if f.trim() == old.trim() {
                        changed = true;
                        new.trim().to_string()
                    } else {
                        f.clone()
                    }
                })
                .collect();
            if changed {
                n += 1;
                self.x.set_cell(
                    SHEET_SERIES,
                    &format!("B{}", s.row),
                    CellSpec::Inline(favs.join("、")),
                )?;
            }
        }
        Ok(n)
    }

    /* ---------------- 权重/分制写回 ---------------- */

    /// 重写表头(第 1 行) + L 列公式 + 全部缓存值
    pub fn apply_weight_config(&mut self) -> Result<(usize, usize), String> {
        let meta = weight_meta(&self.cfg);
        for d in &meta {
            self.x.set_cell(
                SHEET_GAMES,
                &format!("{}1", d.col),
                CellSpec::Inline(header_for(d)),
            )?;
        }
        // 新布局下：未使用的评分项列清空（C..L 共 10 个位置）
        if self.cfg.layout_v2 {
            let used_cols: Vec<String> = meta.iter().map(|d| d.col.clone()).collect();
            for col in crate::model::DIM_COLS.iter() {
                if !used_cols.iter().any(|c| c == col) {
                    self.x.set_cell(SHEET_GAMES, &format!("{col}1"), CellSpec::Blank)?;
                }
            }
        }
        // 尾部三列：主观调整 / 总评 / 备注（新老布局写在不同列）
        for (col, label) in [
            (self.cfg.adj_col(), "主观调整"),
            (self.cfg.total_col(), "总评"),
            (self.cfg.note_col(), "备注"),
        ] {
            self.x.set_cell(
                SHEET_GAMES,
                &format!("{col}1"),
                CellSpec::Inline(label.into()),
            )?;
        }
        let rows = self.x.read_sheet(SHEET_GAMES)?;
        let mut written = 0usize;
        let mut cached = 0usize;
        let adj_ci = col_to_idx(&format!("{}1", crate::model::ADJ_COL)).map(|(c, _)| c).unwrap_or(13);
        let tot_ci = col_to_idx(&format!("{}1", crate::model::TOTAL_COL)).map(|(c, _)| c).unwrap_or(14);
        for row in &rows {
            if row.r == 1 || !row.cells.contains_key(&tot_ci) {
                continue;
            }
            let mut scores: HashMap<String, f64> = HashMap::new();
            for d in self.cfg.dim_list() {
            let key = d.key.as_str();
            let col = d.col.as_str();
                let ci = col_to_idx(&format!("{col}1")).map(|(c, _)| c).unwrap_or(0);
                if let Some(v) = row.cells.get(&ci).and_then(|c| c.as_f64()) {
                    scores.insert(key.to_string(), v);
                }
            }
            let adj = row.cells.get(&adj_ci).and_then(|c| c.as_f64()).unwrap_or(0.0);
            let total = compute_total(&scores, adj, &self.cfg);
            let has_own_formula = row
                .cells
                .get(&tot_ci)
                .and_then(|c| c.formula_text())
                .map(|f| !f.is_empty())
                .unwrap_or(false);
            if has_own_formula
                && self
                    .x
                    .set_formula_text(
                        SHEET_GAMES,
                        &format!("{}{}", self.cfg.total_col(), row.r),
                        &formula_for(row.r, &self.cfg),
                    )?
            {
                written += 1;
            }
            self.x
                .set_cell_cached_value(SHEET_GAMES, &format!("{}{}", crate::model::TOTAL_COL, row.r), total)?;
            cached += 1;
        }
        Ok((written, cached))
    }

    /* ---------------- 备注（M 列） ---------------- */

    pub fn set_game_note(&mut self, game_row: u32, note: &str) -> Result<(), String> {
        let reference = format!("{}{game_row}", self.cfg.note_col());
        if note.trim().is_empty() {
            self.x.set_cell(SHEET_GAMES, &reference, CellSpec::Blank)
        } else {
            self.x
                .set_cell(SHEET_GAMES, &reference, CellSpec::Inline(note.trim().to_string()))
        }
    }

    /* ---------------- 删除作品 ---------------- */

    /// 物理删除评分表里的一整行（后续行整体上移并重编号），
    /// 同时清掉表 2 里标题相同的女主卡片、表 3 里属于该作立绘的单元格图片。
    pub fn delete_game(&mut self, row: u32, title: &str, fav_hashes: &[u64]) -> Result<Value, String> {
        let part = self
            .x
            .sheet_part(SHEET_GAMES)
            .ok_or_else(|| format!("找不到工作表「{SHEET_GAMES}」"))?;
        let xml = self
            .x
            .entry_bytes(&part)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .ok_or("缺少 sheet 部件")?;

        // 1) 拆行块，建立 旧行号 → 新行号
        let row_re = regex::Regex::new(r#"(?s)<row\b[^>]*\br="(\d+)"[^>]*?(?:/>|>.*?</row>)"#).unwrap();
        let mut blocks: Vec<(u32, String)> = Vec::new();
        for cap in row_re.captures_iter(&xml) {
            blocks.push((cap[1].parse().unwrap_or(0), cap[0].to_string()));
        }
        if !blocks.iter().any(|(r, _)| *r == row) {
            return Err(format!("表格里找不到第 {row} 行"));
        }
        let mut mapping: HashMap<u32, u32> = HashMap::new();
        let mut next = 1u32;
        for (old, _) in &blocks {
            if *old == row {
                continue;
            }
            mapping.insert(*old, next);
            next += 1;
        }

        // 2) 重写保留的行块：单元格引用、公式里的本行引用、行号属性
        let mut new_xml = String::with_capacity(xml.len());
        for (old, block) in &blocks {
            if *old == row {
                continue;
            }
            let newn = *mapping.get(old).unwrap_or(old);
            let mut b = block.clone();
            if newn != *old {
                let cellref = regex::Regex::new(&format!(r"([A-Z]{{1,3}}){}\b", old)).unwrap();
                let repl = format!("${{1}}{newn}");
                b = cellref.replace_all(&b, repl.as_str()).into_owned();
                let attr = regex::Regex::new(&format!(r#"\br="{}""#, old)).unwrap();
                b = attr.replace(&b, format!(r#"r="{newn}""#).as_str()).into_owned();
            }
            new_xml.push_str(&b);
        }

        // 3) 替换 sheetData，并收缩 dimension / autoFilter 的行范围
        let sd = regex::Regex::new(r"(?s)<sheetData[^>]*?(?:/>|>.*?</sheetData>)").unwrap();
        if !sd.is_match(&xml) {
            return Err("表格缺少 sheetData".into());
        }
        let mut out = sd.replace(&xml, format!("<sheetData>{new_xml}</sheetData>").as_str()).into_owned();
        let max_row = blocks.len() as u32 - 1;
        let dim = regex::Regex::new(r#"<dimension\s+ref="([A-Z]+)(\d+):([A-Z]+)(\d+)"\s*/>"#).unwrap();
        let dim_repl = format!("<dimension ref=\"A1:${{3}}{max_row}\"/>");
        out = dim.replace(&out, dim_repl.as_str()).into_owned();
        let af = regex::Regex::new(r#"<autoFilter\s+ref="([A-Z]+)(\d+):([A-Z]+)(\d+)""#).unwrap();
        let af_repl = format!("<autoFilter ref=\"${{1}}${{2}}:${{3}}{max_row}\"");
        out = af.replace(&out, af_repl.as_str()).into_owned();
        self.x.set_text_pub(&part, out);

        // 4) L 列统一改普通公式 + 重算缓存值（避免共享公式组跨行失效）
        let cfg = self.cfg.clone();
        let rows = self.x.read_sheet(SHEET_GAMES)?;
        for r in &rows {
            if r.r == 1 {
                continue;
            }
            let name = r.cells.get(&2).and_then(|c| c.as_str()).unwrap_or_default();
            if name.trim().is_empty() {
                continue;
            }
            let mut scores: HashMap<String, f64> = HashMap::new();
            for d in self.cfg.dim_list() {
            let key = d.key.as_str();
            let col = d.col.as_str();
                let ci = crate::zipxlsx::col_to_idx(&format!("{col}1")).map(|(c, _)| c).unwrap_or(0);
                if let Some(v) = r.cells.get(&ci).and_then(|c| c.as_f64()) {
                    scores.insert(key.to_string(), v);
                }
            }
            let adj_ci2 = col_to_idx(&format!("{}1", cfg.adj_col())).map(|(c, _)| c).unwrap_or(11);
            let adj = r.cells.get(&adj_ci2).and_then(|c| c.as_f64()).unwrap_or(0.0);
            let total = crate::model::compute_total(&scores, adj, &cfg);
            self.x.set_cell_opt(
                SHEET_GAMES,
                &format!("{}{}", cfg.total_col(), r.r),
                CellSpec::Formula { formula: crate::model::formula_for(r.r, &cfg), value: Some(total) },
                Some("15"),
            )?;
        }

        // 4.5) A 列序号重排成 1..N（删行后不能留断号）
        let rows2 = self.x.read_sheet(SHEET_GAMES)?;
        let mut seq = 0u32;
        for r in &rows2 {
            if r.r == 1 {
                continue;
            }
            let nm = r.cells.get(&2).and_then(|c| c.as_str()).unwrap_or_default();
            if nm.trim().is_empty() {
                continue;
            }
            seq += 1;
            self.x.set_cell(SHEET_GAMES, &format!("A{}", r.r), CellSpec::Number(seq as f64))?;
        }

        // 5) 清掉表 2 里同名的女主卡片
        let favs = crate::model::parse_favorites(&self.x, SHEET_FAV)?;
        let mut cleared = 0usize;
        for f in favs.iter().filter(|f| f.title.trim() == title.trim()) {
            self.x.set_cell(SHEET_FAV, &format!("{}{}", crate::zipxlsx::idx_to_col(f.title_col), f.title_row), CellSpec::Blank)?;
            self.x.set_cell(SHEET_FAV, &format!("{}{}", crate::zipxlsx::idx_to_col(f.image_col), f.image_row), CellSpec::Blank)?;
            self.x.set_cell(SHEET_FAV, &format!("{}{}", crate::zipxlsx::idx_to_col(f.name_col), f.image_row), CellSpec::Blank)?;
            cleared += 1;
        }

        // 6) 清掉表 3 里属于该作立绘的图（按字节哈希认）
        let wall = crate::model::parse_wall(&self.x, SHEET_WALL)?;
        let mut wall_cleared = 0usize;
        for r in &wall {
            for it in &r.items {
                let hit = self
                    .x
                    .image_bytes_by_id(&it.image_id)
                    .map(|b| fav_hashes.contains(&hash_bytes(&b)))
                    .unwrap_or(false);
                if hit {
                    self.x.set_cell(SHEET_WALL, &format!("{}{}", it.col_label, r.row), CellSpec::Blank)?;
                    wall_cleared += 1;
                }
            }
        }
        Ok(json!({ "removedRow": row, "favCleared": cleared, "wallCleared": wall_cleared }))
    }


    /* ---------------- 重命名 ---------------- */

    pub fn set_game_name_by_row(&mut self, row: u32, name: &str) -> Result<(), String> {
        self.x.set_cell(
            SHEET_GAMES,
            &format!("B{row}"),
            CellSpec::Inline(name.to_string()),
        )
    }

    /// 把表 2 里标题等于 old 的卡片改成 new（保持卡片位置不变）
    pub fn rename_favorite_title(&mut self, old: &str, new: &str) -> Result<usize, String> {
        let favs = crate::model::parse_favorites(&self.x, SHEET_FAV)?;
        let mut n = 0usize;
        for f in favs.iter().filter(|f| f.title.trim() == old.trim()) {
            self.x.set_cell(
                SHEET_FAV,
                &format!("{}{}", crate::zipxlsx::idx_to_col(f.title_col), f.title_row),
                CellSpec::Inline(new.to_string()),
            )?;
            n += 1;
        }
        Ok(n)
    }


    /* ---------------- 旧布局迁移 ---------------- */

    /// 把老表的「K 主观调整 / L 总评 / M 备注」整体右移到「M / N / O」，
    /// 腾出 K、L 给第 9、10 个评分项。已迁移则返回 false（幂等）。
    pub fn migrate_layout(&mut self) -> Result<bool, String> {
        let part = self
            .x
            .sheet_part(SHEET_GAMES)
            .ok_or_else(|| format!("找不到工作表「{SHEET_GAMES}」"))?;
        let xml = self
            .x
            .entry_bytes(&part)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .ok_or("缺少 sheet 部件")?;
        // 已经迁移过：总评列（N）已有表头
        if regex::Regex::new(r#"<c r="N1""#).unwrap().is_match(&xml) {
            return Ok(false);
        }
        let mut out = xml.clone();
        // 用不可作列名的前缀做中转，避免 M←K 时把原 M 覆盖
        for (from, tmp) in [("M", "__O"), ("L", "__N"), ("K", "__M")] {
            let re = regex::Regex::new(&format!(r#"r="{from}(\d+)""#)).unwrap();
            out = re.replace_all(&out, format!(r#"r="{tmp}${{1}}""#).as_str()).into_owned();
        }
        for (tmp, to) in [("__O", "O"), ("__N", "N"), ("__M", "M")] {
            out = out.replace(&format!(r#"r="{tmp}"#), &format!(r#"r="{to}"#));
        }
        // spans / dimension / autoFilter 的范围扩到 O（15 列）
        out = regex::Regex::new(r#"spans="1:(\d+)""#)
            .unwrap()
            .replace_all(&out, r#"spans="1:15""#)
            .into_owned();
        out = regex::Regex::new(r#"<dimension ref="([A-Z]+)(\d+):([A-Z]+)(\d+)""#)
            .unwrap()
            .replace_all(&out, r#"<dimension ref="${1}${2}:O${4}""#)
            .into_owned();
        out = regex::Regex::new(r#"<autoFilter ref="([A-Z]+)(\d+):([A-Z]+)(\d+)""#)
            .unwrap()
            .replace_all(&out, r#"<autoFilter ref="${1}${2}:O${4}""#)
            .into_owned();
        self.x.set_text_pub(&part, out);
        self.last_row = None;
        // 迁移完成后立刻切成新布局，否则后续写表头/公式还会用老列（K/L/M）
        self.cfg.layout_v2 = true;
        Ok(true)
    }

    pub fn is_layout_v2(&self) -> bool {
        self.cfg.layout_v2
    }

    pub fn x_ref(&self) -> &Xlsx {
        &self.x
    }


    /// 修复"半旧布局"残留数据：把老列里的内容搬到新列。
    /// - K 有数字、M 为空 → K 是主观调整，搬到 M（并清空 K）
    /// - L 有数字、N 为空 → L 是总评缓存，搬到 N
    /// - M 是文本、O 为空 → M 是备注，搬到 O
    pub fn repair_tail_columns(&mut self) -> Result<usize, String> {
        if !self.cfg.layout_v2 {
            return Ok(0);
        }
        let rows = self.x.read_sheet(SHEET_GAMES)?;
        let k = col_to_idx("K1").map(|(c, _)| c).unwrap_or(11);
        let l = col_to_idx("L1").map(|(c, _)| c).unwrap_or(12);
        let m = col_to_idx("M1").map(|(c, _)| c).unwrap_or(13);
        let n = col_to_idx("N1").map(|(c, _)| c).unwrap_or(14);
        let o = col_to_idx("O1").map(|(c, _)| c).unwrap_or(15);
        let mut fixed = 0usize;
        for row in rows.iter().filter(|r| r.r > 1) {
            let m_cell = row.cells.get(&m);
            let m_empty = m_cell.map(|c| c.as_f64().is_none() && c.as_str().map(|s| s.trim().is_empty()).unwrap_or(true)).unwrap_or(true);
            // 1) K(数字) → M
            if m_empty {
                if let Some(v) = row.cells.get(&k).and_then(|c| c.as_f64()) {
                    if v.is_finite() {
                        self.x.set_cell(SHEET_GAMES, &format!("M{}", row.r), CellSpec::Number(v))?;
                        self.x.set_cell(SHEET_GAMES, &format!("K{}", row.r), CellSpec::Blank)?;
                        fixed += 1;
                    }
                }
            }
            // 2) M(文本) → O（备注）
            if row.cells.get(&o).and_then(|c| c.as_str()).map(|s| s.trim().is_empty()).unwrap_or(true) {
                if let Some(t) = row.cells.get(&m).and_then(|c| c.as_str()).map(|s| s.to_string()) {
                    if !t.trim().is_empty() {
                        self.x.set_cell(SHEET_GAMES, &format!("O{}", row.r), CellSpec::Inline(t))?;
                        self.x.set_cell(SHEET_GAMES, &format!("M{}", row.r), CellSpec::Blank)?;
                        fixed += 1;
                    }
                }
            }
            // 3) L(数字) → N（仅当 N 缺缓存值）
            if row.cells.get(&n).and_then(|c| c.as_f64()).is_none() {
                if let Some(v) = row.cells.get(&l).and_then(|c| c.as_f64()) {
                    if v.is_finite() {
                        self.x.set_cell_cached_value(SHEET_GAMES, &format!("N{}", row.r), v)?;
                        self.x.set_cell(SHEET_GAMES, &format!("L{}", row.r), CellSpec::Blank)?;
                        fixed += 1;
                    }
                }
            }
        }
        Ok(fixed)
    }

    pub fn save(&self, path: &str) -> Result<usize, String> {
        self.x.save(path)
    }

    pub fn cell_for_test(&self, reference: &str) -> Option<String> {
        self.x.cell_xml(SHEET_GAMES, reference)
    }

    pub fn fix_misplaced_for_test(&mut self) -> (usize, usize) {
        match self.x.fix_misplaced_cells(SHEET_GAMES) {
            Ok(v) => v,
            Err(e) => { eprintln!("fix err {e}"); (0, 0) }
        }
    }

    pub fn normalize_for_test(&mut self) -> (usize, usize) {
        match self.x.fix_misplaced_cells(SHEET_GAMES) {
            Ok((m, d)) if m > 0 || d > 0 => eprintln!("[save] 修复错位单元格：搬回 {m} 个、丢弃 {d} 个"),
            Err(e) => eprintln!("[save] 错位修复失败: {e}"),
            _ => {}
        }
        match self.x.normalize_rows(SHEET_GAMES) {
            Ok(v) => v,
            Err(e) => { eprintln!("normalize err {e}"); (0, 0) }
        }
    }

    pub fn dedupe_for_test(&mut self) -> usize {
        match self.x.dedupe_rows(SHEET_GAMES) {
            Ok(n) => n,
            Err(e) => { eprintln!("dedupe err {e}"); 0 }
        }
    }

    /// 保存前先清理重复行（防止历史脏数据让解析器读到旧值）
    pub fn save_clean(&mut self, path: &str) -> Result<usize, String> {
        match self.x.normalize_rows(SHEET_GAMES) {
            Ok((r, c)) if r > 0 || c > 0 => {
                eprintln!("[save] 规范化：丢弃重复行 {r} 个、重复单元格 {c} 个")
            }
            Err(e) => eprintln!("[save] 规范化失败: {e}"),
            _ => {}
        }
        self.x.save(path)
    }
}

/// 供测试/命令层使用：图墙当前分区概况
pub fn wall_summary(x: &Xlsx) -> Result<Vec<(String, usize)>, String> {
    Ok(parse_wall(x, SHEET_WALL)?
        .into_iter()
        .map(|r| (r.label, r.items.len()))
        .collect())
}

