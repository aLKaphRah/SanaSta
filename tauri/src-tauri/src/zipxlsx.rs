//! XLSX 读写引擎（Electron 版 main/xlsx.js 的 Rust 移植）
//!
//! 设计原则与原版一致：
//!  - 读：解压 zip → 用正则/字符串解析出 workbook / sharedStrings / 各 sheet 的单元格
//!  - 写：只对目标 sheet 的 XML 做"手术式"字符串替换 + 追加行/单元格/单元格图片，
//!        其余部件（WPS 的 xl/cellimages.xml、media、样式、主题）原样保留
//!  - 保存：重新打包 zip（[Content_Types].xml 放在最前）

use regex::Regex;
use std::collections::HashMap;

/// 正则缓存：同一个调用点只编译一次。
/// 之前 parse_sheet_xml 在**每行每格**里都 Regex::new 一次，62 行 × 13 列 ≈ 800 次编译，
/// 一次 read_sheet 要 340ms；换成缓存后应降到毫秒级。
macro_rules! rxc {
    ($pat:expr) => {{
        static RX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        RX.get_or_init(|| regex::Regex::new($pat).unwrap())
    }};
}

use std::fs;
use std::io::{Cursor, Read, Write};

/* ------------------------------------------------------------------ */
/* 基础工具                                                             */
/* ------------------------------------------------------------------ */

pub fn col_to_idx(s: &str) -> Option<(u32, u32)> {
    let re = Regex::new(r"^([A-Z]+)(\d+)$").ok()?;
    let caps = re.captures(s)?;
    let letters = caps.get(1)?.as_str();
    let row: u32 = caps.get(2)?.as_str().parse().ok()?;
    let mut col: u32 = 0;
    for ch in letters.chars() {
        col = col * 26 + (ch as u32 - 'A' as u32 + 1);
    }
    Some((col, row))
}

pub fn idx_to_col(mut n: u32) -> String {
    let mut s = String::new();
    while n > 0 {
        let r = ((n - 1) % 26) as u8;
        s.insert(0, (b'A' + r) as char);
        n = (n - 1) / 26;
    }
    s
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\r', "")
        .replace('\n', "&#10;")
}

pub fn unesc(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#10;", "\n")
        .replace("&#13;", "\r")
        .replace("&amp;", "&")
}

/// 从 <si> 或 <is> 块里取出纯文本（拼接所有 <t>，兼容富文本 <r>）
pub fn rich_text(block: &str) -> String {
    let re = rxc!(r"(?s)<t[^>]*>(.*?)</t>");
    let mut out = String::new();
    for cap in re.captures_iter(block) {
        out.push_str(&unesc(&cap[1]));
    }
    out
}

/* ------------------------------------------------------------------ */
/* 单元格                                                              */
/* ------------------------------------------------------------------ */

#[derive(Debug, Clone, PartialEq)]
pub enum CellType {
    Number,
    SharedString,
    InlineStr,
    FormulaStr,
    Bool,
    Error,
    Empty,
}

#[derive(Debug, Clone)]
pub struct Cell {
    pub ctype: CellType,
    pub raw: Option<String>,
    pub num: Option<f64>,
    pub text: Option<String>,
    pub formula: Option<String>,
    pub style: Option<String>,
}

impl Cell {
    /// 与原 JS 一致的取值语义：数字取 f64，文本取 String
    pub fn value_json(&self) -> serde_json::Value {
        match self.ctype {
            CellType::Number => match self.num {
                Some(n) => serde_json::json!(n),
                None => serde_json::Value::Null,
            },
            CellType::SharedString | CellType::InlineStr | CellType::FormulaStr => match &self.text {
                Some(t) => serde_json::json!(t),
                None => serde_json::Value::Null,
            },
            CellType::Bool => serde_json::json!(self.raw.as_deref() == Some("1")),
            CellType::Error => serde_json::json!({ "error": self.text.clone().unwrap_or_default() }),
            CellType::Empty => serde_json::Value::Null,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self.ctype {
            CellType::Number => self.num,
            CellType::Bool => Some(if self.raw.as_deref() == Some("1") { 1.0 } else { 0.0 }),
            _ => self.text.as_ref().and_then(|t| t.trim().parse::<f64>().ok()),
        }
    }
    pub fn as_str(&self) -> Option<String> {
        self.text.clone().or_else(|| self.raw.clone())
    }
    pub fn formula_text(&self) -> Option<&str> {
        self.formula.as_deref().filter(|f| !f.is_empty())
    }
}

#[derive(Debug, Clone)]
pub struct Row {
    pub r: u32,
    pub cells: HashMap<u32, Cell>,
}

/* ------------------------------------------------------------------ */
/* 写入规格                                                            */
/* ------------------------------------------------------------------ */

pub enum CellSpec {
    Number(f64),
    Blank,
    Inline(String),
    DispImg(String),
    Formula { formula: String, value: Option<f64> },
}

impl CellSpec {
    pub fn with_style(self, style: Option<String>) -> (CellSpec, Option<String>) {
        (self, style)
    }
}

/* ------------------------------------------------------------------ */
/* Xlsx                                                               */
/* ------------------------------------------------------------------ */

pub struct SheetMeta {
    pub name: String,
    pub part: String,
}

pub struct Xlsx {
    entries: Vec<(String, Vec<u8>)>,
    pos: HashMap<String, usize>,
    pub sheets: Vec<SheetMeta>,
    pub shared: Vec<String>,
    #[allow(dead_code)]
    skip_media: bool,
}

impl Xlsx {
    pub fn open(path: &str) -> Result<Xlsx, String> {
        let data = fs::read(path).map_err(|e| format!("读取失败: {e}"))?;
        Self::from_bytes(&data, false)
    }

    pub fn from_bytes(data: &[u8], skip_media: bool) -> Result<Xlsx, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(data))
            .map_err(|e| format!("不是有效的 xlsx(zip): {e}"))?;
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = f.name().to_string();
            if name.ends_with('/') {
                continue;
            }
            if skip_media && name.starts_with("xl/media/") {
                // 解析阶段不解压图片，加快速度；此时仍占位（空数据）
                entries.push((name, Vec::new()));
                continue;
            }
            let mut buf = Vec::new();
            f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            entries.push((name, buf));
        }
        let mut pos = HashMap::new();
        for (i, (n, _)) in entries.iter().enumerate() {
            pos.insert(n.clone(), i);
        }
        let mut x = Xlsx { entries, pos, sheets: Vec::new(), shared: Vec::new(), skip_media };
        x.parse_workbook()?;
        x.parse_shared_strings();
        Ok(x)
    }

    /* ---------------- 部件读写 ---------------- */

    fn get_bytes(&self, name: &str) -> Option<&[u8]> {
        self.pos.get(name).map(|i| self.entries[*i].1.as_slice())
    }
    fn get_text(&self, name: &str) -> Option<String> {
        self.get_bytes(name).map(|b| String::from_utf8_lossy(b).into_owned())
    }
    fn set_text(&mut self, name: &str, text: String) {
        let bytes = text.into_bytes();
        match self.pos.get(name) {
            Some(i) => self.entries[*i].1 = bytes,
            None => {
                self.pos.insert(name.to_string(), self.entries.len());
                self.entries.push((name.to_string(), bytes));
            }
        }
    }
    /// 直接覆盖某个部件文本（供上层整段改写 XML）
    pub fn set_text_pub(&mut self, name: &str, text: String) {
        self.set_text(name, text);
    }

    pub fn has(&self, name: &str) -> bool {
        self.pos.contains_key(name)
    }
    pub fn entry_bytes(&self, name: &str) -> Option<Vec<u8>> {
        self.get_bytes(name).map(|b| b.to_vec())
    }

    fn parse_workbook(&mut self) -> Result<(), String> {
        let wb = self.get_text("xl/workbook.xml").ok_or("缺少 xl/workbook.xml")?;
        let rels = self.get_text("xl/_rels/workbook.xml.rels").unwrap_or_default();
        let mut rel_map: HashMap<String, String> = HashMap::new();
        let rel_re = rxc!(r#"<Relationship\b[^>]*Id="([^"]+)"[^>]*Target="([^"]+)""#);
        for c in rel_re.captures_iter(&rels) {
            rel_map.insert(c[1].to_string(), unesc(&c[2]));
        }
        // 也兼容属性顺序反转的写法
        let rel_re2 = rxc!(r#"<Relationship\b[^>]*Target="([^"]+)"[^>]*Id="([^"]+)""#);
        for c in rel_re2.captures_iter(&rels) {
            rel_map.entry(c[2].to_string()).or_insert_with(|| unesc(&c[1]));
        }
        let sheet_re = rxc!(r#"<sheet\b([^>]*)/>"#);
        for c in sheet_re.captures_iter(&wb) {
            let attrs = &c[1];
            let name = rxc!(r#"name="([^"]*)""#)
                .captures(attrs)
                .map(|m| unesc(&m[1]))
                .unwrap_or_default();
            let rid = rxc!(r#"r:id="([^"]+)""#)
                .captures(attrs)
                .map(|m| m[1].to_string())
                .unwrap_or_default();
            let mut target = rel_map.get(&rid).cloned().unwrap_or_default();
            target = target.trim_start_matches('/').to_string();
            if !target.starts_with("xl/") {
                let t = target.trim_start_matches("./");
                target = format!("xl/{t}");
            }
            self.sheets.push(SheetMeta { name, part: target });
        }
        Ok(())
    }

    fn parse_shared_strings(&mut self) {
        let Some(txt) = self.get_text("xl/sharedStrings.xml") else { return };
        let si_re = rxc!(r"(?s)<si>(.*?)</si>");
        for c in si_re.captures_iter(&txt) {
            self.shared.push(rich_text(&c[1]));
        }
    }

    pub fn sheet_index(&self, name: &str) -> Option<usize> {
        self.sheets.iter().position(|s| s.name == name)
    }
    pub fn sheet_part(&self, name: &str) -> Option<String> {
        self.sheet_index(name).map(|i| self.sheets[i].part.clone())
    }

    /// 确保存在名为 name 的工作表（不存在就补一张空表），返回部件路径。
    /// 只给「系列」这类程序自己管理的可选表用：老表格里没有这张表是正常状态。
    /// 需要同步四处：workbook.xml 的 <sheets>、workbook.xml.rels、[Content_Types].xml、新 sheet 部件本身。
    pub fn ensure_sheet(&mut self, name: &str) -> Result<String, String> {
        if let Some(p) = self.sheet_part(name) {
            return Ok(p);
        }
        if name.trim().is_empty() {
            return Err("工作表名不能为空".into());
        }
        if name.chars().any(|c| "[]:*?/\\'".contains(c)) {
            return Err(format!("工作表名不合法：{name}"));
        }
        // 1) 选一个未被占用的部件名
        let mut n = self.sheets.len() + 1;
        let mut part = format!("xl/worksheets/sheet{n}.xml");
        while self.has(&part) || self.sheets.iter().any(|s| s.part == part) {
            n += 1;
            part = format!("xl/worksheets/sheet{n}.xml");
        }
        // 2) workbook.xml：追加 <sheet name=... sheetId=... r:id=.../>
        let wb = self.get_text("xl/workbook.xml").ok_or("缺少 xl/workbook.xml")?;
        if !wb.contains("</sheets>") {
            return Err("workbook.xml 结构异常（找不到 </sheets>）".into());
        }
        let mut max_sheet_id = self.sheets.len() as u32;
        for c in rxc!(r#"<sheet\b[^>]*\bsheetId="(\d+)""#).captures_iter(&wb) {
            max_sheet_id = max_sheet_id.max(c[1].parse().unwrap_or(0));
        }
        // 3) 关系：取一个没用过的 rIdN
        let rels_part = "xl/_rels/workbook.xml.rels";
        let rels = self.get_text(rels_part).unwrap_or_default();
        if !rels.contains("</Relationships>") {
            return Err("workbook.xml.rels 结构异常".into());
        }
        let mut used_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut max_rid = 0u32;
        for c in rxc!(r#"Id="([^"]+)""#).captures_iter(&rels) {
            used_ids.insert(c[1].to_string());
            if let Some(num) = c[1].strip_prefix("rId").and_then(|s| s.parse::<u32>().ok()) {
                max_rid = max_rid.max(num);
            }
        }
        let mut rid_num = max_rid + 1;
        while used_ids.contains(&format!("rId{rid_num}")) {
            rid_num += 1;
        }
        let rid = format!("rId{rid_num}");
        let target = part.trim_start_matches("xl/").to_string();
        let sheet_tag = format!(
            r#"<sheet name="{}" sheetId="{}" r:id="{}"/>"#,
            esc(name),
            max_sheet_id + 1,
            rid
        );
        let wb_new = wb.replace("</sheets>", &format!("{sheet_tag}</sheets>"));
        let rel_tag = format!(
            r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="{target}"/>"#
        );
        let rels_new = rels.replace("</Relationships>", &format!("{rel_tag}</Relationships>"));
        // 4) [Content_Types].xml
        let ct_part = "[Content_Types].xml";
        let ct = self.get_text(ct_part).ok_or("缺少 [Content_Types].xml")?;
        if !ct.contains("</Types>") {
            return Err("[Content_Types].xml 结构异常".into());
        }
        let ct_tag = format!(
            r#"<Override PartName="/{}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
            part
        );
        let ct_new = ct.replace("</Types>", &format!("{ct_tag}</Types>"));
        // 5) 新表部件（列宽：A 系列名 / B 女主 / C 成员）
        let sheet_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cols><col min="1" max="1" width="26" customWidth="1"/><col min="2" max="2" width="40" customWidth="1"/><col min="3" max="3" width="72" customWidth="1"/></cols><sheetData/></worksheet>"#;
        self.set_text(&part, sheet_xml.to_string());
        self.set_text("xl/workbook.xml", wb_new);
        self.set_text(rels_part, rels_new);
        self.set_text(ct_part, ct_new);
        self.sheets.push(SheetMeta { name: name.to_string(), part: part.clone() });
        Ok(part)
    }

    /* ---------------- 读单元格 ---------------- */

    pub fn read_sheet(&self, name: &str) -> Result<Vec<Row>, String> {
        let part = self.sheet_part(name).ok_or_else(|| format!("找不到工作表「{name}」"))?;
        let xml = self.get_text(&part).ok_or_else(|| format!("缺少部件 {part}"))?;
        Ok(parse_sheet_xml(&xml, &self.shared))
    }

    pub fn read_sheet_by_part(&self, part: &str) -> Result<Vec<Row>, String> {
        let xml = self.get_text(part).ok_or_else(|| format!("缺少部件 {part}"))?;
        Ok(parse_sheet_xml(&xml, &self.shared))
    }

    /// 单元格图片（WPS DISPIMG）→ 媒体字节
    pub fn cell_image_bytes(&self, part: &str, row: u32, col: u32) -> Option<Vec<u8>> {
        let xml = self.get_text(part)?;
        let reference = format!("{}{}", idx_to_col(col), row);
        let (s, e) = find_cell_span(&xml, &reference)?;
        let img_id = dispimg_id(&xml[s..e])?;
        self.image_bytes_by_id(&img_id)
    }

    pub fn image_bytes_by_id(&self, image_id: &str) -> Option<Vec<u8>> {
        let ci = self.get_text("xl/cellimages.xml")?;
        let rels = self.get_text("xl/_rels/cellimages.xml.rels")?;
        let mut rel_map: HashMap<String, String> = HashMap::new();
        let re = rxc!(r#"<Relationship\b[^>]*Id="([^"]+)"[^>]*Target="([^"]+)""#);
        for c in re.captures_iter(&rels) {
            rel_map.insert(c[1].to_string(), unesc(&c[2]));
        }
        let entry_re = rxc!(r"(?s)<etc:cellImage>.*?</etc:cellImage>");
        for c in entry_re.captures_iter(&ci) {
            let block = &c[0];
            let name = rxc!(r#"<xdr:cNvPr\b[^>]*name="([^"]*)""#)
                .captures(block)
                .map(|m| m[1].to_string());
            if name.as_deref() != Some(image_id) {
                continue;
            }
            let embed = rxc!(r#"r:embed="([^"]+)""#)
                .captures(block)
                .map(|m| m[1].to_string())?;
            let target = rel_map.get(&embed)?;
            let part = format!("xl/{}", target.trim_start_matches("./").trim_start_matches("xl/"));
            return self.get_bytes(&part).map(|b| b.to_vec());
        }
        None
    }

    /* ---------------- 写单元格 ---------------- */

    pub fn set_cell(&mut self, sheet: &str, reference: &str, spec: CellSpec) -> Result<(), String> {
        self.set_cell_opt(sheet, reference, spec, None)
    }

    /// forced_style 优先于「沿用原单元格样式」
    pub fn set_cell_opt(
        &mut self,
        sheet: &str,
        reference: &str,
        spec: CellSpec,
        forced_style: Option<&str>,
    ) -> Result<(), String> {
        let (col, row) = col_to_idx(reference).ok_or_else(|| format!("非法单元格 {reference}"))?;
        let part = self.sheet_part(sheet).ok_or_else(|| format!("找不到工作表「{sheet}」"))?;
        let mut xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let existing = find_cell_span(&xml, reference).map(|(s, e)| xml[s..e].to_string());
        let style = forced_style.map(|s| s.to_string()).or_else(|| existing.as_deref().and_then(|t| {
            rxc!(r#"\bs="(\d+)""#)
                .captures(t)
                .map(|m| m[1].to_string())
        }));
        let cell_xml = build_cell_xml(reference, &spec, style.as_deref());

        if existing.is_some() {
            if let Some((s, e)) = find_cell_span(&xml, reference) {
                xml = format!("{}{}{}", &xml[..s], cell_xml, &xml[e..]);
            }
            self.set_text(&part, xml);
            return Ok(());
        }

        // 行不存在 → 新建行
        if let Some((start, end)) = find_row_range(&xml, row) {
            let row_text = xml[start..end].to_string();
            let self_closing = row_text.trim_end().ends_with("/>");
            let new_row = if self_closing {
                let open = row_text.trim_end_matches("/>").trim_end().to_string() + ">";
                format!("{open}{cell_xml}</row>")
            } else {
                let inner_start = row_text.find('>').unwrap() + 1;
                let inner_end = row_text.rfind("</row>").unwrap();
                let inner = &row_text[inner_start..inner_end];
                // 按列序插入
                let cre = rxc!(r#"<c\b[^>]*\br="([A-Z]+)\d+"[^>]*?(?:/>|>[\s\S]*?</c>)"#);
                let mut insert_at = inner.len();
                for c in cre.captures_iter(inner) {
                    if let Some((ci, _)) = col_to_idx(&format!("{}1", &c[1])) {
                        if ci > col {
                            insert_at = c.get(0).unwrap().start();
                            break;
                        }
                    }
                }
                let mut new_inner = String::with_capacity(inner.len() + cell_xml.len());
                new_inner.push_str(&inner[..insert_at]);
                new_inner.push_str(&cell_xml);
                new_inner.push_str(&inner[insert_at..]);
                format!("{}{}</row>", &row_text[..inner_start], new_inner)
            };
            xml = format!("{}{}{}", &xml[..start], new_row, &xml[end..]);
        } else {
            // 整行都不存在
            let new_row = format!(r#"<row r="{row}" spans="1:{col}">{cell_xml}</row>"#);
            xml = insert_row_ordered(&xml, &new_row, row);
        }
        self.set_text(&part, xml);
        Ok(())
    }

    /// 只替换缓存值 <v>，保留公式（含共享公式 si 引用）
    pub fn set_cell_cached_value(&mut self, sheet: &str, reference: &str, value: f64) -> Result<(), String> {
        let part = self.sheet_part(sheet).ok_or_else(|| format!("找不到工作表「{sheet}」"))?;
        let xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let Some((span_s, span_e)) = find_cell_span(&xml, reference) else {
            self.set_cell(sheet, reference, CellSpec::Number(value))?;
            return Ok(());
        };
        let cell = xml[span_s..span_e].to_string();
        if !cell.contains("<f") || cell.trim_end().ends_with("/>") {
            self.set_cell(sheet, reference, CellSpec::Number(value))?;
            return Ok(());
        }
        let v_text = if value.fract() == 0.0 && value.abs() < 1e15 {
            format!("{}", value as i64)
        } else {
            format!("{value}")
        };
        let new_cell = if let Some(vm) = rxc!(r"(?s)<v>.*?</v>").find(&cell) {
            format!("{}{}{}", &cell[..vm.start()], format!("<v>{v_text}</v>"), &cell[vm.end()..])
        } else {
            cell.replacen("</c>", &format!("<v>{v_text}</v></c>"), 1)
        };
        let out = format!("{}{}{}", &xml[..span_s], new_cell, &xml[span_e..]);
        self.set_text(&part, out);
        Ok(())
    }

    /// 只替换 <f> 内的公式文本，保留 t="shared"/ref/si 属性
    pub fn set_formula_text(&mut self, sheet: &str, reference: &str, text: &str) -> Result<bool, String> {
        let part = self.sheet_part(sheet).ok_or_else(|| format!("找不到工作表「{sheet}」"))?;
        let xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let Some((span_s, span_e)) = find_cell_span(&xml, reference) else { return Ok(false) };
        let cell = xml[span_s..span_e].to_string();
        let fre = rxc!(r"(?s)<f\b([^>]*)>(.*?)</f>");
        let Some(fc) = fre.captures(&cell) else { return Ok(false) };
        let attrs = fc[1].to_string();
        let new_f = format!("<f{}>{}</f>", attrs, esc(text));
        let new_cell = format!(
            "{}{}{}",
            &cell[..fc.get(0).unwrap().start()],
            new_f,
            &cell[fc.get(0).unwrap().end()..]
        );
        let out = format!("{}{}{}", &xml[..span_s], new_cell, &xml[span_e..]);
        self.set_text(&part, out);
        Ok(true)
    }

    pub fn set_row(&mut self, sheet: &str, row: u32, cells: &[(u32, CellSpec)], extra_attrs: &str) -> Result<(), String> {
        let part = self.sheet_part(sheet).ok_or_else(|| format!("找不到工作表「{sheet}」"))?;
        let mut xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let mut inner = String::new();
        let mut max_col = 0;
        for (col, spec) in cells {
            max_col = max_col.max(*col);
            inner.push_str(&build_cell_xml(&format!("{}{}", idx_to_col(*col), row), spec, None));
        }
        let attrs = if extra_attrs.is_empty() { format!(r#" spans="1:{max_col}""#) } else { extra_attrs.to_string() };
        let row_xml = format!(r#"<row r="{row}"{attrs}>{inner}</row>"#);
        if let Some((start, end)) = find_row_range(&xml, row) {
            xml = format!("{}{}{}", &xml[..start], row_xml, &xml[end..]);
        } else {
            xml = insert_row_ordered(&xml, &row_xml, row);
        }
        self.set_text(&part, xml);
        self.extend_dimension(sheet, row, max_col)?;
        Ok(())
    }

    pub fn extend_dimension(&mut self, sheet: &str, row: u32, col: u32) -> Result<(), String> {
        let part = self.sheet_part(sheet).ok_or("找不到 sheet")?;
        let mut xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let re = rxc!(r#"<dimension\s+ref="([^"]+)"\s*/>"#);
        if let Some(c) = re.captures(&xml) {
            let cur = c[1].to_string();
            let part_re = rxc!(r"^([A-Z]+)(\d+):([A-Z]+)(\d+)$");
            if let Some(pc) = part_re.captures(&cur) {
                let max_row = pc[4].parse::<u32>().unwrap_or(1).max(row);
                let max_col = col_to_idx(&format!("{}1", &pc[3])).map(|(c, _)| c).unwrap_or(1).max(col);
                let new_ref = format!("{}{}:{}{}", &pc[1], &pc[2], idx_to_col(max_col), max_row);
                xml = re
                    .replace(&xml, format!(r#"<dimension ref="{new_ref}"/>"#).as_str())
                    .into_owned();
            }
        } else {
            let re2 = rxc!(r"(<worksheet\b[^>]*>)");
            xml = re2
                .replace(&xml, format!("$1<dimension ref=\"A1:{}{}\"/>", idx_to_col(col), row).as_str())
                .into_owned();
        }
        self.set_text(&part, xml);
        Ok(())
    }

    pub fn ensure_row_height(&mut self, sheet: &str, row: u32, ht: f64) -> Result<(), String> {
        let part = self.sheet_part(sheet).ok_or("找不到 sheet")?;
        let mut xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        match find_row_range(&xml, row) {
            Some((start, end)) => {
                let row_text = xml[start..end].to_string();
                let open_end = row_text.find('>').unwrap() + 1;
                let open_tag = &row_text[..open_end];
                if open_tag.contains("ht=") {
                    return Ok(());
                }
                let new_open = rxc!(r"^<row\b")
                    .replace(open_tag, format!(r#"<row ht="{ht}" customHeight="1""#).as_str())
                    .into_owned();
                xml = format!("{}{}{}", &xml[..start], new_open + &row_text[open_end..], &xml[end..]);
            }
            None => {
                let new_row = format!(r#"<row r="{row}" ht="{ht}" customHeight="1"/>"#);
                xml = insert_row_ordered(&xml, &new_row, row);
            }
        }
        self.set_text(&part, xml);
        Ok(())
    }

    pub fn ensure_col_width(&mut self, sheet: &str, col: u32, width: f64, extend_last: bool) -> Result<(), String> {
        let part = self.sheet_part(sheet).ok_or("找不到 sheet")?;
        let xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let cols_re = rxc!(r"(?s)<cols>(.*?)</cols>");
        let Some(cm) = cols_re.captures(&xml) else { return Ok(()) };
        let inner = cm[1].to_string();
        let col_re = rxc!(r#"<col\b[^>]*>"#);
        let mut items: Vec<(usize, usize, String)> = Vec::new(); // (start, end, text)
        for m in col_re.find_iter(&inner) {
            items.push((m.start(), m.end(), m.as_str().to_string()));
        }
        for (start, end, text) in &items {
            let min = rxc!(r#"min="(\d+)""#).captures(text).and_then(|m| m[1].parse::<u32>().ok());
            let max = rxc!(r#"max="(\d+)""#).captures(text).and_then(|m| m[1].parse::<u32>().ok());
            let (Some(mn), Some(mx)) = (min, max) else { continue };
            if col >= mn && col <= mx {
                return Ok(()); // 已有定义
            }
            if extend_last && mx == col - 1 {
                let new_text = rxc!(r#"max="\d+""#)
                    .replace(text, format!(r#"max="{col}""#).as_str())
                    .into_owned();
                let new_inner = format!("{}{}{}", &inner[..*start], new_text, &inner[*end..]);
                let out = format!("<cols>{new_inner}</cols>");
                let new_xml = cols_re.replace(&xml, out.as_str()).into_owned();
                self.set_text(&part, new_xml);
                return Ok(());
            }
        }
        let add = format!(r#"<col min="{col}" max="{col}" width="{width}" customWidth="1"/>"#);
        let out = format!("<cols>{}{}</cols>", inner, add);
        let new_xml = cols_re.replace(&xml, out.as_str()).into_owned();
        self.set_text(&part, new_xml);
        Ok(())
    }

    /// 整行写入（每格可带样式）
    pub fn set_row_styled(
        &mut self,
        sheet: &str,
        row: u32,
        cells: &[(u32, CellSpec, Option<String>)],
        extra_attrs: &str,
    ) -> Result<(), String> {
        let part = self.sheet_part(sheet).ok_or_else(|| format!("找不到工作表「{sheet}」"))?;
        let mut xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let mut inner = String::new();
        let mut max_col = 0u32;
        let mut sorted: Vec<&(u32, CellSpec, Option<String>)> = cells.iter().collect();
        sorted.sort_by_key(|(c, _, _)| *c);
        for (col, spec, style) in sorted {
            max_col = max_col.max(*col);
            inner.push_str(&build_cell_xml(
                &format!("{}{}", idx_to_col(*col), row),
                spec,
                style.as_deref(),
            ));
        }
        let attrs = if extra_attrs.is_empty() { format!(r#" spans="1:{max_col}""#) } else { extra_attrs.to_string() };
        let row_xml = format!(r#"<row r="{row}"{attrs}>{inner}</row>"#);
        if let Some((start, end)) = find_row_range(&xml, row) {
            xml = format!("{}{}{}", &xml[..start], row_xml, &xml[end..]);
        } else {
            xml = insert_row_ordered(&xml, &row_xml, row);
        }
        self.set_text(&part, xml);
        self.extend_dimension(sheet, row, max_col)?;
        Ok(())
    }
    /* ---------------- 单元格图片 ---------------- */

    /// 确保 WPS「单元格图片」所需部件存在。
    /// Excel 原生文件、或我们自己生成的空表都没有 xl/cellimages.xml，缺了就会报
    /// "缺少 cellimages.xml.rels"。这里按 WPS 的真实结构把它们补齐。
    fn ensure_cellimages(&mut self) -> Result<(), String> {
        if !self.has("xl/cellimages.xml") {
            let skeleton = concat!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                "\n",
                r#"<etc:cellImages xmlns:etc="http://www.wps.cn/officeDocument/2017/etCustomData" "#,
                r#"xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" "#,
                r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
                r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"></etc:cellImages>"#
            );
            self.set_text("xl/cellimages.xml", skeleton.to_string());
        }
        if !self.has("xl/_rels/cellimages.xml.rels") {
            self.set_text(
                "xl/_rels/cellimages.xml.rels",
                concat!(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                    "\n",
                    r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#
                )
                .to_string(),
            );
        }
        if let Some(mut ct) = self.get_text("[Content_Types].xml") {
            if !ct.contains("/xl/cellimages.xml") {
                ct = ct.replace(
                    "</Types>",
                    r#"<Override PartName="/xl/cellimages.xml" ContentType="application/vnd.wps-officedocument.cellimage+xml"/></Types>"#,
                );
                self.set_text("[Content_Types].xml", ct);
            }
        }
        if let Some(mut wbr) = self.get_text("xl/_rels/workbook.xml.rels") {
            if !wbr.contains("cellimages.xml") {
                let mut max_id = 0u32;
                for c in rxc!(r#"Id="rId(\d+)""#).captures_iter(&wbr) {
                    max_id = max_id.max(c[1].parse().unwrap_or(0));
                }
                let rel = format!(
                    r#"<Relationship Id="rId{}" Type="http://www.wps.cn/officeDocument/2020/cellImage" Target="cellimages.xml"/>"#,
                    max_id + 1
                );
                wbr = wbr.replace("</Relationships>", &format!("{rel}</Relationships>"));
                self.set_text("xl/_rels/workbook.xml.rels", wbr);
            }
        }
        Ok(())
    }
    pub fn add_cell_image(
        &mut self,
        sheet: &str,
        reference: &str,
        bytes: &[u8],
        descr: &str,
        width_px: u32,
        height_px: u32,
    ) -> Result<String, String> {
        let (col, row) = col_to_idx(reference).ok_or("非法单元格")?;
        let kind = detect_image(bytes).ok_or("不支持的图片格式")?;
        self.ensure_content_type(kind)?;
        // 1) media
        let mut max_media = 0u32;
        for (name, _) in &self.entries {
            let re = rxc!(r"^xl/media/image(\d+)\.");
            if let Some(c) = re.captures(name) {
                max_media = max_media.max(c[1].parse().unwrap_or(0));
            }
        }
        let media_name = format!("xl/media/image{}.{}", max_media + 1, if kind == "jpeg" { "jpeg" } else { kind });
        // 1.5) 确保 WPS 单元格图片部件存在（没有 WPS 的机器 / 我们自己生成的空表都缺）
        self.ensure_cellimages()?;
        // 2) rels
        let rel_part = "xl/_rels/cellimages.xml.rels";
        let mut rel_xml = self.get_text(rel_part).unwrap_or_default();
        let mut max_rid = 0u32;
        for c in rxc!(r#"Id="rId(\d+)""#).captures_iter(&rel_xml) {
            max_rid = max_rid.max(c[1].parse().unwrap_or(0));
        }
        let rid = format!("rId{}", max_rid + 1);
        let rel_add = format!(
            r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/{}"/>"#,
            media_name.rsplit('/').next().unwrap()
        );
        rel_xml = rel_xml.replace("</Relationships>", &format!("{rel_add}</Relationships>"));
        self.set_text(rel_part, rel_xml);
        // 3) cellimages.xml
        let ci_part = "xl/cellimages.xml";
        let mut ci_xml = self.get_text(ci_part).unwrap_or_default();
        let mut max_pic_id = 1u32;
        for c in rxc!(r#"<xdr:cNvPr\b[^>]*\bid="(\d+)""#).captures_iter(&ci_xml) {
            max_pic_id = max_pic_id.max(c[1].parse().unwrap_or(1));
        }
        let image_id = format!("ID_{}", random_hex(32).to_uppercase());
        let cx = (width_px.max(1) as i64) * 9525;
        let cy = (height_px.max(1) as i64) * 9525;
        let entry = format!(
            r#"<etc:cellImage><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{pid}" name="{name}" descr="{descr}"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic></etc:cellImage>"#,
            pid = max_pic_id + 1,
            name = image_id,
            descr = esc(descr),
            rid = rid,
            cx = cx,
            cy = cy
        );
        ci_xml = ci_xml.replace("</etc:cellImages>", &format!("{entry}</etc:cellImages>"));
        self.set_text(ci_part, ci_xml);
        // 4) 单元格 + media 落盘
        self.set_cell(sheet, reference, CellSpec::DispImg(image_id.clone()))?;
        self.extend_dimension(sheet, row, col)?;
        self.entries.push((media_name.clone(), bytes.to_vec()));
        self.pos.insert(media_name, self.entries.len() - 1);
        Ok(image_id)
    }

    fn ensure_content_type(&mut self, kind: &str) -> Result<(), String> {
        let part = "[Content_Types].xml";
        let Some(mut xml) = self.get_text(part) else { return Ok(()) };
        let ext = if kind == "jpeg" { "jpeg" } else { kind };
        if xml.to_lowercase().contains(&format!(r#"<default\s+extension="{ext}""#).to_lowercase()) {
            return Ok(());
        }
        let ct = if kind == "jpeg" { "jpeg" } else { kind };
        xml = xml.replace("</Types>", &format!(r#"<Default Extension="{ext}" ContentType="image/{ct}"/></Types>"#));
        self.set_text(part, xml);
        Ok(())
    }

    /* ---------------- 保存 ---------------- */

    /// 清理重复的 <row r="N">（同一行号出现多次会让解析器/Excel 读到旧数据）。
    /// 保留第一次出现的整行（set_cell 也是改第一处），丢弃后续同号行。
    /// 测试用：读出某个单元格的 XML 片段
    pub fn cell_xml(&self, sheet: &str, reference: &str) -> Option<String> {
        let part = self.sheet_part(sheet)?;
        let xml = self.get_text(&part)?;
        let (a, b) = find_cell_span(&xml, reference)?;
        Some(xml[a..b].to_string())
    }

    /// 规范化：同一行号只保留第一份行元素，行内同一单元格只保留第一份。
    /// 我们的写入总是改"第一处"，所以保留第一份才与内存中的修改一致。
    /// 返回 (丢弃的重复行数, 丢弃的重复单元格数)
    /// 结构性修复：把"行号与单元格引用不匹配"的单元格搬回它该在的行，
    /// 并丢弃无法归属的重复单元格。这类错位会让解析器读到旧值（历史 bug）。
    /// 返回 (搬移数, 丢弃数)。
    pub fn fix_misplaced_cells(&mut self, sheet: &str) -> Result<(usize, usize), String> {
        let part = self.sheet_part(sheet).ok_or_else(|| format!("找不到工作表「{sheet}」"))?;
        let xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let rows = scan_rows(&xml);
        if rows.is_empty() {
            return Ok((0, 0));
        }

        // 1) 按行扫描单元格，挑出 ref 的行号 ≠ 所在行号的
        struct MoveCell { target: u32, col: u32, xml: String }
        let mut moves: Vec<MoveCell> = Vec::new();
        let mut row_edits: Vec<(usize, usize, String)> = Vec::new(); // (start,end,new_row_text)
        let mut moved = 0usize;
        let mut dropped = 0usize;
        for (r, start, end) in rows.iter().copied() {
            let row_text = &xml[start..end];
            let mut cells: Vec<(usize, usize)> = Vec::new();
            let bytes = row_text.as_bytes();
            let mut i = 0usize;
            while let Some(k) = row_text[i..].find("<c") {
                let cs = i + k;
                match bytes.get(cs + 2) {
                    Some(b' ') | Some(b'>') | Some(b'/') | Some(b'\t') | Some(b'\r') | Some(b'\n') => {}
                    _ => {
                        i = cs + 2;
                        continue;
                    }
                }
                let Some(te) = row_text[cs..].find('>') else { break };
                let tag_end = cs + te + 1;
                let head = &row_text[cs..tag_end];
                let self_closed = head.trim_end().ends_with("/>");
                let ce = if self_closed {
                    tag_end
                } else {
                    match row_text[tag_end..].find("</c>") {
                        Some(e) => tag_end + e + 4,
                        None => break,
                    }
                };
                cells.push((cs, ce));
                i = ce;
            }
            if cells.is_empty() {
                continue;
            }
            let mut remove: Vec<(usize, usize)> = Vec::new();
            for (cs, ce) in cells {
                let head = &row_text[cs..(cs + 40).min(ce)];
                let Some(rc) = rxc!(r#"\br="([A-Z]+)(\d+)""#).captures(head) else { continue };
                let cell_row: u32 = rc[2].parse().unwrap_or(r);
                if cell_row == r {
                    continue;
                }
                let cell_xml = row_text[cs..ce].to_string();
                // 目标行里已经有同一个单元格 → 以正确行的为准，丢弃这份错位的
                let ref_str = format!("{}{}", &rc[1], &rc[2]);
                let already = find_row_range(&xml, cell_row)
                    .and_then(|(rs, re)| find_cell_in(&xml, &ref_str, rs, re))
                    .is_some();
                if already {
                    dropped += 1;
                } else {
                    let col = col_to_idx(&format!("{}1", &rc[1])).map(|(c, _)| c).unwrap_or(1);
                    moves.push(MoveCell { target: cell_row, col, xml: cell_xml });
                    moved += 1;
                }
                remove.push((cs, ce));
            }
            if !remove.is_empty() {
                let mut out = String::with_capacity(row_text.len());
                let mut cur = 0usize;
                for (a, b) in remove {
                    out.push_str(&row_text[cur..a]);
                    cur = b;
                }
                out.push_str(&row_text[cur..]);
                row_edits.push((start, end, out));
            }
        }

        if moves.is_empty() && dropped == 0 {
            return Ok((0, 0));
        }
        // 2) 先应用行内删除（从后往前，避免偏移失效）
        let mut out = xml.clone();
        row_edits.sort_by_key(|(s, _, _)| *s);
        for (start, end, new_text) in row_edits.iter().rev() {
            out = format!("{}{}{}", &out[..*start], new_text, &out[*end..]);
        }
        // 3) 把搬移的单元格插回目标行（结尾插入，列序由解析器按 r 处理）
        for mv in moves {
            let rows2 = scan_rows(&out);
            match rows2.iter().find(|(r, _, _)| *r == mv.target) {
                Some((_, start, end)) => {
                    let row_text = out[*start..*end].to_string();
                    // 目标行里若已有同引用（前面判过没有，这里再兜一次）→ 就地替换
                    let ref_in_cell = rxc!(r#"r="([A-Z]+\d+)""#)
                        .captures(&mv.xml)
                        .map(|c| c[1].to_string())
                        .unwrap_or_default();
                    let new_row = match find_cell_in(&row_text, &ref_in_cell, 0, row_text.len()) {
                        Some((a, b)) => format!("{}{}{}", &row_text[..a], mv.xml, &row_text[b..]),
                        None => {
                            let insert_at = row_text.rfind("</row>").unwrap_or(row_text.len());
                            format!("{}{}{}", &row_text[..insert_at], mv.xml, &row_text[insert_at..])
                        }
                    };
                    out = format!("{}{}{}", &out[..*start], new_row, &out[*end..]);
                }
                None => {
                    dropped += 1;
                }
            }
        }
        self.set_text(&part, out);
        Ok((moved, dropped))
    }

    pub fn normalize_rows(&mut self, sheet: &str) -> Result<(usize, usize), String> {
        let part = self.sheet_part(sheet).ok_or_else(|| format!("找不到工作表「{sheet}」"))?;
        let xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let Some(sd_start) = xml.find("<sheetData") else { return Ok((0, 0)) };
        let Some(sd_open_end) = xml[sd_start..].find('>').map(|i| sd_start + i + 1) else { return Ok((0, 0)) };
        let Some(sd_close) = xml.rfind("</sheetData>") else { return Ok((0, 0)) };
        if sd_close < sd_open_end {
            return Ok((0, 0));
        }
        let open_tag_is_self_closed = xml[sd_start..sd_open_end].trim_end().ends_with("/>");
        if open_tag_is_self_closed {
            return Ok((0, 0));
        }
        let inner = &xml[sd_open_end..sd_close];

        // 切分成行片段
        struct Seg { r: u32, start: usize, end: usize }
        let mut segs: Vec<Seg> = Vec::new();
        let mut i = 0usize;
        while let Some(k) = inner[i..].find("<row") {
            let start = i + k;
            let Some(tag_end_off) = inner[start..].find('>') else { break };
            let tag_end = start + tag_end_off + 1;
            let self_closed = inner[start..tag_end].trim_end().ends_with("/>");
            let end = if self_closed {
                tag_end
            } else {
                match inner[tag_end..].find("</row>") {
                    Some(e) => tag_end + e + 6,
                    None => break,
                }
            };
            let head = &inner[start..tag_end];
            let r = rxc!(r#"\br="(\d+)""#)
                .captures(head)
                .and_then(|c| c[1].parse::<u32>().ok())
                .unwrap_or(0);
            segs.push(Seg { r, start, end });
            i = end;
        }
        if segs.is_empty() {
            return Ok((0, 0));
        }
        let mut seen_rows: std::collections::HashSet<u32> = std::collections::HashSet::new();
        let mut kept: Vec<&Seg> = Vec::new();
        let mut dup_rows = 0usize;
        for seg in &segs {
            if seen_rows.insert(seg.r) {
                kept.push(seg);
            } else {
                dup_rows += 1;
            }
        }
        let mut dup_cells = 0usize;
        let mut rebuilt = String::with_capacity(inner.len());
        for seg in &kept {
            let mut row_text = inner[seg.start..seg.end].to_string();
            // 行内重复单元格：保留第一份
            let mut seen_cells: std::collections::HashSet<String> = std::collections::HashSet::new();
            let mut drop: Vec<(usize, usize)> = Vec::new();
            let mut j = 0usize;
            while let Some(k) = row_text[j..].find("<c ") {
                let a = j + k;
                let Some(te) = row_text[a..].find('>') else { break };
                let tag_end = a + te + 1;
                let self_closed = row_text[a..tag_end].trim_end().ends_with("/>");
                let b = if self_closed {
                    tag_end
                } else {
                    match row_text[tag_end..].find("</c>") {
                        Some(e) => tag_end + e + 4,
                        None => break,
                    }
                };
                let head = &row_text[a..tag_end];
                if let Some(rc) = rxc!(r#"\br="([A-Z]+\d+)""#).captures(head) {
                    if !seen_cells.insert(rc[1].to_string()) {
                        drop.push((a, b));
                    }
                }
                j = b;
            }
            if !drop.is_empty() {
                dup_cells += drop.len();
                let mut out = String::with_capacity(row_text.len());
                let mut cur = 0usize;
                for (a, b) in drop {
                    out.push_str(&row_text[cur..a]);
                    cur = b;
                }
                out.push_str(&row_text[cur..]);
                row_text = out;
            }
            rebuilt.push_str(&row_text);
        }
        if dup_rows == 0 && dup_cells == 0 {
            return Ok((0, 0));
        }
        let out = format!("{}{}{}", &xml[..sd_open_end], rebuilt, &xml[sd_close..]);
        self.set_text(&part, out);
        Ok((dup_rows, dup_cells))
    }

    pub fn dedupe_rows(&mut self, sheet: &str) -> Result<usize, String> {
        let part = self.sheet_part(sheet).ok_or_else(|| format!("找不到工作表「{sheet}」"))?;
        let xml = self.get_text(&part).ok_or("缺少 sheet 部件")?;
        let re = rxc!(r#"(?s)<row\b[^>]*?\br="(\d+)"[^>]*?(?:/>|>.*?</row>)"#);
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut drop: Vec<(usize, usize)> = Vec::new();
        for m in re.find_iter(&xml) {
            let text = &xml[m.start()..m.end()];
            let Some(rc) = rxc!(r#"\br="(\d+)""#).captures(text) else { continue };
            let num = rc[1].to_string();
            if !seen.insert(num) {
                drop.push((m.start(), m.end()));
            }
        }
        if drop.is_empty() {
            return Ok(0);
        }
        let n = drop.len();
        let mut out = String::with_capacity(xml.len());
        let mut cursor = 0usize;
        for (a, b) in drop {
            out.push_str(&xml[cursor..a]);
            cursor = b;
        }
        out.push_str(&xml[cursor..]);
        self.set_text(&part, out);
        Ok(n)
    }

    pub fn save(&self, path: &str) -> Result<usize, String> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            // [Content_Types].xml 放最前
            let mut ordered: Vec<&(String, Vec<u8>)> = Vec::new();
            for e in &self.entries {
                if e.0 == "[Content_Types].xml" {
                    ordered.insert(0, e);
                }
            }
            for e in &self.entries {
                if e.0 != "[Content_Types].xml" && !e.1.is_empty() {
                    ordered.push(e);
                }
            }
            for (name, data) in ordered {
                zw.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
                zw.write_all(data).map_err(|e| e.to_string())?;
            }
            zw.finish().map_err(|e| e.to_string())?;
        }
        let bytes = buf.into_inner();
        let len = bytes.len();
        fs::write(path, bytes).map_err(|e| format!("写入失败: {e}"))?;
        Ok(len)
    }

    pub fn save_bytes(&self) -> Result<Vec<u8>, String> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            let mut ordered: Vec<&(String, Vec<u8>)> = Vec::new();
            for e in &self.entries {
                if e.0 == "[Content_Types].xml" {
                    ordered.insert(0, e);
                }
            }
            for e in &self.entries {
                if e.0 != "[Content_Types].xml" && !e.1.is_empty() {
                    ordered.push(e);
                }
            }
            for (name, data) in ordered {
                zw.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
                zw.write_all(data).map_err(|e| e.to_string())?;
            }
            zw.finish().map_err(|e| e.to_string())?;
        }
        Ok(buf.into_inner())
    }
}

/* ------------------------------------------------------------------ */
/* 解析辅助                                                            */
/* ------------------------------------------------------------------ */

fn parse_sheet_xml(xml: &str, shared: &[String]) -> Vec<Row> {
    let mut out = Vec::new();
    let row_re = rxc!(r"(?s)<row\b([^>]*?)(?:/>|>(.*?)</row>)");
    let cell_full_re = rxc!(r"(?s)<c\b([^>]*?)(?:/>|>(.*?)</c>)");
    let v_re = rxc!(r"(?s)<v>(.*?)</v>");
    let f_re = rxc!(r"(?s)<f\b([^>]*)>(.*?)</f>");
    let f_self_re = rxc!(r"(?s)<f\b([^>]*)/>");
    let is_re = rxc!(r"(?s)<is>(.*?)</is>");

    for rc in row_re.captures_iter(xml) {
        let attrs = &rc[1];
        let row_num = rxc!(r#"\br="(\d+)""#)
            .captures(attrs)
            .map(|m| m[1].parse::<u32>().unwrap_or(0))
            .unwrap_or(0);
        if row_num == 0 {
            continue;
        }
        let inner = rc.get(2).map(|m| m.as_str()).unwrap_or("");
        let mut cells = HashMap::new();
        for cc in cell_full_re.captures_iter(inner) {
            let cattrs = &cc[1];
            let Some(rref) = rxc!(r#"\br="([A-Z]+\d+)""#).captures(cattrs).map(|m| m[1].to_string()) else { continue };
            let Some((col, _)) = col_to_idx(&rref) else { continue };
            let ctype_attr = rxc!(r#"\bt="([A-Za-z]+)""#).captures(cattrs).map(|m| m[1].to_string());
            let style = rxc!(r#"\bs="(\d+)""#).captures(cattrs).map(|m| m[1].to_string());
            let body = cc.get(2).map(|m| m.as_str()).unwrap_or("");

            let mut formula: Option<String> = None;
            if let Some(fc) = f_re.captures(body) {
                formula = Some(unesc(&fc[2]));
            } else if let Some(fc) = f_self_re.captures(body) {
                let _ = fc;
                formula = Some(String::new());
            } else if body.contains("<f") {
                formula = Some(String::new());
            }

            let raw_v = v_re.captures(body).map(|m| unesc(&m[1]));
            let inline = is_re.captures(body).map(|m| rich_text(&m[1]));

            let (ctype, text, num) = match ctype_attr.as_deref() {
                Some("s") => {
                    let idx = raw_v.as_deref().and_then(|v| v.trim().parse::<usize>().ok());
                    let t = idx.and_then(|i| shared.get(i).cloned());
                    (CellType::SharedString, t, None)
                }
                Some("inlineStr") => (CellType::InlineStr, inline.clone(), None),
                Some("str") => (CellType::FormulaStr, raw_v.clone(), None),
                Some("b") => (CellType::Bool, None, None),
                Some("e") => (CellType::Error, raw_v.clone(), None),
                _ => {
                    if raw_v.is_none() {
                        (CellType::Empty, None, None)
                    } else {
                        (CellType::Number, None, raw_v.as_deref().and_then(|v| v.trim().parse::<f64>().ok()))
                    }
                }
            };
            // 同一列出现多次时保留第一份：写入侧（find_cell_span）总是改第一处，
            // 若解析取最后一份，就会读到旧值（表现为"改了分数界面不变"）。
            if cells.contains_key(&col) {
                continue;
            }
            cells.insert(
                col,
                Cell {
                    ctype,
                    raw: raw_v,
                    num,
                    text,
                    formula,
                    style,
                },
            );
        }
        out.push(Row { r: row_num, cells });
    }
    out.sort_by_key(|r| r.r);
    out
}

fn cell_iter_re() -> &'static Regex {
    rxc!(r"(?s)<c\b[^>]*?(?:/>|>[\s\S]*?</c>)")
}

fn attr_r_of(tag: &str) -> Option<String> {
    rxc!(r#"\br="([A-Z]+\d+)""#)
        .captures(tag)
        .map(|m| m[1].to_string())
}

/// 找到某单元格在 XML 中的字节区间（regex crate 不支持 lookahead，故遍历比较）
pub fn find_cell_span(xml: &str, reference: &str) -> Option<(usize, usize)> {
    // 只在"行号与引用一致"的那一行里找：历史上出现过写入落到错位单元格上的事故
    let want_row: u32 = reference
        .chars()
        .skip_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .parse()
        .unwrap_or(0);
    if want_row > 0 {
        if let Some((rs, re)) = find_row_range(xml, want_row) {
            if let Some((a, b)) = find_cell_in(xml, reference, rs, re) {
                return Some((a, b));
            }
            // 该行内没有 → 不再去别处找（避免改到错位的那份）
            return None;
        }
    }
    find_cell_in(xml, reference, 0, xml.len())
}

/// 在 [from, to) 范围内找单元格（手写扫描，避免正则对 <cols>/自闭合/属性顺序的误判）
fn find_cell_in(xml: &str, reference: &str, from: usize, to: usize) -> Option<(usize, usize)> {
    let bytes = xml.as_bytes();
    let mut i = from;
    while i < to {
        let Some(k) = xml[i..to].find("<c") else { break };
        let start = i + k;
        match bytes.get(start + 2) {
            Some(b' ') | Some(b'>') | Some(b'/') | Some(b'\t') | Some(b'\r') | Some(b'\n') => {}
            _ => {
                i = start + 2;
                continue;
            }
        }
        let Some(te) = xml[start..].find('>') else { break };
        let tag_end = start + te + 1;
        let head = &xml[start..tag_end];
        let self_closed = head.trim_end().ends_with("/>");
        let end = if self_closed {
            tag_end
        } else {
            match xml[tag_end..].find("</c>") {
                Some(e) => tag_end + e + 4,
                None => break,
            }
        };
        if attr_r_of(head).as_deref() == Some(reference) {
            return Some((start, end));
        }
        i = end;
    }
    None
}

pub fn dispimg_id(cell_xml: &str) -> Option<String> {
    rxc!(r#"DISPIMG\("([^"]+)""#)
        .captures(cell_xml)
        .map(|m| m[1].to_string())
}

fn build_cell_xml(reference: &str, spec: &CellSpec, style: Option<&str>) -> String {
    let st = style.map(|s| format!(r#" s="{s}""#)).unwrap_or_default();
    match spec {
        CellSpec::Number(n) => {
            let txt = if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            };
            format!(r#"<c r="{reference}"{st}><v>{txt}</v></c>"#)
        }
        CellSpec::Blank => format!(r#"<c r="{reference}"{st}/>"#),
        CellSpec::Inline(s) => format!(
            r#"<c r="{reference}"{st} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
            esc(s)
        ),
        CellSpec::DispImg(id) => format!(
            r#"<c r="{reference}"{st} t="str"><f>_xlfn.DISPIMG(&quot;{id}&quot;,1)</f><v>=DISPIMG(&quot;{id}&quot;,1)</v></c>"#
        ),
        CellSpec::Formula { formula, value } => {
            let v = match value {
                Some(n) => format!("<v>{n}</v>"),
                None => String::new(),
            };
            format!(r#"<c r="{reference}"{st}><f>{}</f>{v}</c>"#, esc(formula))
        }
    }
}

/// 扫描出所有行元素：(行号, 起, 止)。用手写扫描而不是正则——
/// 正则对 `<rowBreaks>`、属性顺序、自闭合、重复结构都不可靠，曾导致单元格被插进错误的行。
fn scan_rows(xml: &str) -> Vec<(u32, usize, usize)> {
    let mut out: Vec<(u32, usize, usize)> = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while let Some(k) = xml[i..].find("<row") {
        let start = i + k;
        // 必须是 <row 后面跟空白 / '>' / '/'（排除 <rowBreaks> 之类）
        match bytes.get(start + 4) {
            Some(b' ') | Some(b'>') | Some(b'/') | Some(b'\t') | Some(b'\r') | Some(b'\n') => {}
            _ => {
                i = start + 4;
                continue;
            }
        }
        let Some(te) = xml[start..].find('>') else { break };
        let tag_end = start + te + 1;
        let head = &xml[start..tag_end];
        let r = rxc!(r#"[\s]r="(\d+)""#)
            .captures(head)
            .or_else(|| rxc!(r#"^<row r="(\d+)""#).captures(head))
            .and_then(|c| c[1].parse::<u32>().ok())
            .unwrap_or(0);
        let self_closed = head.trim_end().ends_with("/>");
        let end = if self_closed {
            tag_end
        } else {
            match xml[tag_end..].find("</row>") {
                Some(e) => tag_end + e + 6,
                None => break,
            }
        };
        out.push((r, start, end));
        i = end;
    }
    out
}

fn find_row_range(xml: &str, row: u32) -> Option<(usize, usize)> {
    scan_rows(xml)
        .into_iter()
        .find(|(r, _, _)| *r == row)
        .map(|(_, s, e)| (s, e))
}

fn insert_row_ordered(xml: &str, row_xml: &str, row: u32) -> String {
    let re = rxc!(r#"(?s)<row\b[^>]*\br="(\d+)"[^>]*?(?:/>|>.*?</row>)"#);
    let mut last_end: Option<usize> = None;
    for m in re.find_iter(xml) {
        let text = &xml[m.start()..m.end()];
        let rn = rxc!(r#"\br="(\d+)""#)
            .captures(text)
            .map(|c| c[1].parse::<u32>().unwrap_or(0))
            .unwrap_or(0);
        if rn > row {
            return format!("{}{}{}", &xml[..m.start()], row_xml, &xml[m.start()..]);
        }
        last_end = Some(m.end());
    }
    match last_end {
        Some(e) => format!("{}{}{}", &xml[..e], row_xml, &xml[e..]),
        None => {
            // sheetData 可能是自闭合 <sheetData/>（我们生成的空表就是这样），
            // 只往 </sheetData> 前插会**静默丢行**，必须先展开。
            let self_closing = rxc!(r"<sheetData\s*/>");
            if self_closing.is_match(xml) {
                self_closing
                    .replace(xml, format!("<sheetData>{row_xml}</sheetData>").as_str())
                    .into_owned()
            } else if xml.contains("<sheetData></sheetData>") {
                xml.replace("<sheetData></sheetData>", &format!("<sheetData>{row_xml}</sheetData>"))
            } else {
                xml.replace("</sheetData>", &format!("{row_xml}</sheetData>"))
            }
        }
    }
}

/* ------------------------------------------------------------------ */
/* 图片工具                                                            */
/* ------------------------------------------------------------------ */

pub fn detect_image(buf: &[u8]) -> Option<&'static str> {
    if buf.len() > 3 && buf[0] == 0xFF && buf[1] == 0xD8 && buf[2] == 0xFF {
        return Some("jpeg");
    }
    if buf.len() > 8 && buf[0] == 0x89 && buf[1] == 0x50 && buf[2] == 0x4E && buf[3] == 0x47 {
        return Some("png");
    }
    if buf.len() > 3 && buf[0] == 0x47 && buf[1] == 0x49 && buf[2] == 0x46 {
        return Some("gif");
    }
    None
}

/// 读取 JPEG/PNG/GIF 像素尺寸（失败给 320x320 兜底）
pub fn image_size(buf: &[u8]) -> (u32, u32) {
    match detect_image(buf) {
        Some("png") if buf.len() > 24 => {
            let w = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
            let h = u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
            (w, h)
        }
        Some("gif") if buf.len() > 10 => (
            u16::from_le_bytes([buf[6], buf[7]]) as u32,
            u16::from_le_bytes([buf[8], buf[9]]) as u32,
        ),
        Some("jpeg") => {
            let mut i = 2usize;
            while i + 9 < buf.len() {
                if buf[i] != 0xFF {
                    i += 1;
                    continue;
                }
                let marker = buf[i + 1];
                if marker == 0xD8 || marker == 0xD9 || (0xD0..=0xD7).contains(&marker) {
                    i += 2;
                    continue;
                }
                let len = u16::from_be_bytes([buf[i + 2], buf[i + 3]]) as usize;
                if (0xC0..=0xCF).contains(&marker) && marker != 0xC4 && marker != 0xC8 && marker != 0xCC {
                    let h = u16::from_be_bytes([buf[i + 5], buf[i + 6]]) as u32;
                    let w = u16::from_be_bytes([buf[i + 7], buf[i + 8]]) as u32;
                    return (w, h);
                }
                i += 2 + len;
            }
            (320, 320)
        }
        _ => (320, 320),
    }
}

fn random_hex(n: usize) -> String {
    // 不引入 rand 依赖：用时间 + 地址熵
    use std::time::{SystemTime, UNIX_EPOCH};
    let mut seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
    let mut out = String::with_capacity(n);
    let chars = "0123456789ABCDEF";
    for _ in 0..n {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let idx = ((seed >> 33) % 16) as usize;
        out.push(chars.as_bytes()[idx] as char);
    }
    out
}
