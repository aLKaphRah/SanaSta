//! 「系列」表 / 图墙去重 的后端验证（不经过 GUI）
//! cargo run --release --bin seriestest
use sanasta::model::{parse_series, WeightsCfg};
use sanasta::patcher::{Patcher, SHEET_SERIES, SHEET_WALL};
use sanasta::template;
use sanasta::zipxlsx::Xlsx;
use std::collections::HashMap;

fn unhex(s: &str) -> Vec<u8> {
    let bytes: Vec<u8> = s.bytes().filter(|b| b.is_ascii_hexdigit()).collect();
    bytes
        .chunks(2)
        .map(|c| {
            let hi = (c[0] as char).to_digit(16).unwrap() as u8;
            let lo = if c.len() > 1 { (c[1] as char).to_digit(16).unwrap() as u8 } else { 0 };
            (hi << 4) | lo
        })
        .collect()
}

/// 1x1 透明 PNG
fn png() -> Vec<u8> {
    unhex("89504E470D0A1A0A0000000D49484452000000010000000108060000001F15C4890000000A49444154789C63000100000500010D0A2DB40000000049454E44AE426082")
}

fn main() -> Result<(), String> {
    let dir = std::env::temp_dir().join("sanasta-seriestest");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("book.xlsx");
    let _ = std::fs::remove_file(&path);
    let cfg = WeightsCfg::default();
    std::fs::write(&path, template::build(&cfg)).map_err(|e| e.to_string())?;
    let p = path.to_string_lossy().to_string();
    println!("[0] 测试表: {p}");

    // ---------- 1) 建表 + 写系列 ----------
    let mut pt = Patcher::open(&p, cfg.clone())?;
    let n = pt.write_series(&[
        (
            "千恋*万花系列".to_string(),
            "朝武芳乃、丛雨".to_string(),
            "千恋*万花 (v19073)\n未入库作品 (v99999)".to_string(),
        ),
        ("另一系列".to_string(), String::new(), "只有名字的作品".to_string()),
    ])?;
    println!("[1] write_series rows = {n}");

    let added = pt.append_series_member("千恋*万花系列", "新增的作品", None)?;
    let added_dup = pt.append_series_member("千恋*万花系列", "千恋*万花", Some("v19073"))?;
    let missing = pt.append_series_member("不存在的系列", "x", None)?;
    println!("[1b] 追加成员 added={added} 重复={added_dup} 系列不存在={missing}");

    pt.append_favorite_card("测试作品", "朝武芳乃", None, "朝武芳乃", 0, 0)?;
    let ok = pt.set_favorite_card_char("测试作品", "丛雨", None, 0, 0)?;
    let no = pt.set_favorite_card_char("不存在", "x", None, 0, 0)?;
    println!("[1c] 女主卡片换人 ok={ok} 没有卡片={no}");

    // 图墙：同一张图塞两次 + 另一行一张不同的图
    let img = png();
    let mut img2 = img.clone();
    img2.extend_from_slice(b"different");
    pt.x.add_cell_image(SHEET_WALL, "B1", &img, "dup", 1, 1)?;
    pt.x.add_cell_image(SHEET_WALL, "C1", &img, "dup", 1, 1)?;
    pt.x.add_cell_image(SHEET_WALL, "B2", &img2, "other", 1, 1)?;
    let removed = pt.dedupe_wall(&HashMap::new())?;
    let removed_again = pt.dedupe_wall(&HashMap::new())?;
    println!("[1d] 图墙去重 removed={removed} 再跑一次={removed_again}");
    pt.save_clean(&p)?;

    // ---------- 2) 重新打开解析 ----------
    let x = Xlsx::open(&p)?;
    let parts: Vec<String> = x.sheets.iter().map(|s| format!("{}={}", s.name, s.part)).collect();
    println!("[2] 工作表: {}", parts.join(", "));
    if x.sheet_part(SHEET_SERIES).is_none() {
        return Err("系列表没建出来".into());
    }
    let series = parse_series(&x, SHEET_SERIES)?;
    println!("[2] 系列数 = {}", series.len());
    for s in &series {
        println!(
            "    「{}」 favs={:?} members={:?}",
            s.name,
            s.favorites,
            s.members
                .iter()
                .map(|m| (m.vn_id.clone(), m.name.clone()))
                .collect::<Vec<_>>()
        );
    }
    if series.len() != 2 {
        return Err(format!("系列数不对: {}", series.len()));
    }
    if series[0].favorites != vec!["朝武芳乃".to_string(), "丛雨".to_string()] {
        return Err(format!("女主解析不对: {:?}", series[0].favorites));
    }
    if series[0].members.len() != 3 {
        return Err(format!("成员数不对: {}", series[0].members.len()));
    }

    // ---------- 3) 三处 XML ----------
    let wb = String::from_utf8_lossy(&x.entry_bytes("xl/workbook.xml").ok_or("缺 workbook")?).to_string();
    let rels = String::from_utf8_lossy(&x.entry_bytes("xl/_rels/workbook.xml.rels").ok_or("缺 rels")?).to_string();
    let ct = String::from_utf8_lossy(&x.entry_bytes("[Content_Types].xml").ok_or("缺 ct")?).to_string();
    println!("[3] workbook 有「系列」: {}", wb.contains("name=\"系列\""));
    println!("[3] rels worksheet 条数: {}", rels.matches("/worksheet").count());
    println!("[3] content-types 有 series 部件: {}", ct.contains("worksheets/sheet"));
    if !wb.contains("name=\"系列\"") {
        return Err("workbook.xml 没写入系列表".into());
    }

    // ---------- 4) 图墙解析去重结果 ----------
    let wall = sanasta::model::parse_wall(&x, SHEET_WALL)?;
    let total: usize = wall.iter().map(|r| r.items.len()).sum();
    println!("[4] 图墙剩余图片 = {total}（应为 2：B1 的重复被删、B2 保留）");
    if total != 2 {
        return Err(format!("去重后图墙图片数不对: {total}"));
    }

    // ---------- 5) 成员行解析的各种写法 ----------
    for line in [
        "千恋*万花 (v19073)",
        "千恋*万花（v19073）",
        "v19073 千恋*万花",
        "v19073",
        "没绑定的作品",
    ] {
        let m = sanasta::model::parse_series_member_line(line).ok_or(format!("解析失败: {line}"))?;
        println!("[5] {line:?} -> vn={:?} name={:?}", m.vn_id, m.name);
    }

    println!("\n✅ seriestest 全部通过");
    Ok(())
}
