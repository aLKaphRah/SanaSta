//! 首次运行时生成一份空的标准表格（三个工作表、表头、L 列公式、发色分区）
use crate::model::{formula_for, header_for, weight_meta, WeightsCfg, HAIR_ROWS};
use std::io::Write;
use std::path::{Path, PathBuf};

fn sheet1(cfg: &WeightsCfg) -> String {
    let meta = weight_meta(cfg);
    let mut cells = String::new();
    // 表头
    cells.push_str(r#"<c r="A1" s="1" t="inlineStr"><is><t>序号</t></is></c>"#);
    cells.push_str(r#"<c r="B1" s="1" t="inlineStr"><is><t>游戏名</t></is></c>"#);
    for d in &meta {
        cells.push_str(&format!(
            r#"<c r="{col}1" s="1" t="inlineStr"><is><t>{h}</t></is></c>"#,
            col = d.col,
            h = header_for(d)
        ));
    }
    cells.push_str(r#"<c r="M1" s="1" t="inlineStr"><is><t>主观调整</t></is></c>"#);
    cells.push_str(r#"<c r="N1" s="1" t="inlineStr"><is><t>总评</t></is></c>"#);
    cells.push_str(r#"<c r="O1" s="1" t="inlineStr"><is><t>备注</t></is></c>"#);
    // 第 2 行：留空的样板行（含总评公式，照着往下填即可）
    cells.push_str(r#"<c r="A2" s="1"><v>1</v></c>"#);
    cells.push_str(r#"<c r="N2" s="1"><f>"#);
    cells.push_str(&crate::zipxlsx::esc(&formula_for(2, cfg)));
    cells.push_str(r#"</f><v>0</v></c>"#);

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<cols><col min="1" max="1" width="6" customWidth="1"/><col min="2" max="2" width="34" customWidth="1"/><col min="3" max="10" width="9" customWidth="1"/><col min="11" max="12" width="11" customWidth="1"/></cols>
<sheetData><row r="1" spans="1:12">{cells}</row></sheetData>
</worksheet>"#
    )
}

fn sheet2() -> String {
    // 最喜爱女主：两张一组（标题行 + 立绘/名字行），先留空
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<cols><col min="1" max="1" width="27" customWidth="1"/><col min="2" max="2" width="12" customWidth="1"/><col min="3" max="3" width="27" customWidth="1"/><col min="4" max="4" width="12" customWidth="1"/><col min="5" max="5" width="27" customWidth="1"/><col min="6" max="6" width="12" customWidth="1"/><col min="7" max="7" width="27" customWidth="1"/><col min="8" max="8" width="12" customWidth="1"/><col min="9" max="9" width="27" customWidth="1"/><col min="10" max="10" width="12" customWidth="1"/></cols>
<sheetData/>
</worksheet>"#
        .to_string()
}

fn sheet3() -> String {
    let mut rows = String::new();
    for (i, label) in HAIR_ROWS.iter().enumerate() {
        let r = i + 1;
        rows.push_str(&format!(
            r#"<row r="{r}" spans="1:30"><c r="A{r}" s="1" t="inlineStr"><is><t>{label}</t></is></c></row>"#
        ));
    }
    let mut cols = String::from(r#"<cols><col min="1" max="1" width="8" customWidth="1"/>"#);
    for c in 2..=30 {
        cols.push_str(&format!(r#"<col min="{c}" max="{c}" width="21" customWidth="1"/>"#));
    }
    cols.push_str("</cols>");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{cols}
<sheetData>{rows}</sheetData>
</worksheet>"#
    )
}

/// 第 4 张表「系列」（v2.6）：A 系列名 · B 最喜爱女主 · C 成员（一行一个）
fn sheet4() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<cols><col min="1" max="1" width="26" customWidth="1"/><col min="2" max="2" width="40" customWidth="1"/><col min="3" max="3" width="72" customWidth="1"/></cols>
<sheetData><row r="1" spans="1:3"><c r="A1" s="1" t="inlineStr"><is><t>系列名称</t></is></c><c r="B1" s="1" t="inlineStr"><is><t>最喜爱女主（多个用「、」分隔）</t></is></c><c r="C1" s="1" t="inlineStr"><is><t>成员（一行一个；未入库作品写成 名称 (v12345)）</t></is></c></row></sheetData>
</worksheet>"#
        .to_string()
}

/// 生成一份完整可用的空表格（zip 字节）
pub fn build(cfg: &WeightsCfg) -> Vec<u8> {
    let ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/worksheets/sheet3.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/worksheets/sheet4.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
</Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;
    let workbook = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets>
<sheet name="评分表" sheetId="1" r:id="rId1"/>
<sheet name="最喜爱女主" sheetId="2" r:id="rId2"/>
<sheet name="女主统计" sheetId="3" r:id="rId3"/>
<sheet name="系列" sheetId="4" r:id="rId5"/>
</sheets>
</workbook>"#;
    let wb_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet3.xml"/>
<Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet4.xml"/>
<Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;
    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<fonts count="2"><font><sz val="11"/><name val="微软雅黑"/></font><font><b/><sz val="11"/><name val="微软雅黑"/></font></fonts>
<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>
<borders count="1"><border/></borders>
<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
<cellXfs count="16"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="center"/></xf><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="center"/></xf><xf numFmtId="2" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyAlignment="1"><alignment horizontal="center"/></xf></cellXfs>
<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>
</styleSheet>"#;

    let mut buf = Vec::new();
    {
        let mut zw = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in [
            ("[Content_Types].xml", ct),
            ("_rels/.rels", rels),
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", wb_rels),
            ("xl/styles.xml", styles),
        ] {
            let _ = zw.start_file(name, opt);
            let _ = zw.write_all(body.as_bytes());
        }
        for (name, body) in [
            ("xl/worksheets/sheet1.xml", sheet1(cfg)),
            ("xl/worksheets/sheet2.xml", sheet2()),
            ("xl/worksheets/sheet3.xml", sheet3()),
            ("xl/worksheets/sheet4.xml", sheet4()),
        ] {
            let _ = zw.start_file(name, opt);
            let _ = zw.write_all(body.as_bytes());
        }
        let _ = zw.finish();
    }
    buf
}

/// 若配置的表格不存在，就在数据目录里生成一份空的，并把配置指过去
pub fn ensure_default(data_dir: &Path, cfg: &WeightsCfg, current: &str) -> Option<PathBuf> {
    if !current.trim().is_empty() && Path::new(current).exists() {
        return None;
    }
    let target = data_dir.join("评分表.xlsx");
    if !target.exists() {
        let bytes = build(cfg);
        if std::fs::write(&target, bytes).is_err() {
            return None;
        }
    }
    Some(target)
}
