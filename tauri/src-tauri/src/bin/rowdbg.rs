use sanasta::model::{WeightsCfg, parse_games};
use sanasta::patcher::Patcher;
use sanasta::template;
use sanasta::zipxlsx::Xlsx;
use std::collections::HashMap;

fn row_tags(path: &str) -> String {
    let Ok(bytes) = std::fs::read(path) else { return String::new() };
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return String::new() };
    let mut t = String::new();
    {
        use std::io::Read;
        if let Ok(mut f) = z.by_name("xl/worksheets/sheet1.xml") {
            let _ = f.read_to_string(&mut t);
        }
    }
    t.match_indices("<row ").map(|(i, _)| t[i..(i + 30).min(t.len())].split('>').next().unwrap_or("").to_string()).collect::<Vec<_>>().join(" | ")
}

fn struct_of(path: &str) -> String {
    let Ok(x) = Xlsx::open(path) else { return "打不开".into() };
    let Ok(rows) = x.read_sheet("评分表") else { return "读失败".into() };
    rows.iter().map(|r| {
        let mut ks: Vec<_> = r.cells.keys().cloned().collect();
        ks.sort();
        format!("row{}={:?}", r.r, ks)
    }).collect::<Vec<_>>().join(" ")
}

fn main() {
    let dir = std::path::Path::new("fresh-test");
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    let cfg = WeightsCfg::default();
    let p = template::ensure_default(dir, &cfg, "fresh-test/评分表.xlsx").unwrap();
    let path = p.to_string_lossy().to_string();
    println!("空表: 行标签=[{}] 结构={}", row_tags(&path), struct_of(&path));

    let mut scores: HashMap<String, f64> = HashMap::new();
    for k in ["plot","art","character","music","voice","sugar","system","sleep"] { scores.insert(k.into(), 5.0); }

    let mut patcher = Patcher::open(&path, cfg.clone()).unwrap();
    let ng = patcher.append_game("测试作", &scores, 0.0).unwrap();
    println!("append_game -> row={} seq={}", ng.row, ng.seq);
    patcher.save_clean(&path).unwrap();
    println!("append 后: 行标签=[{}] 结构={}", row_tags(&path), struct_of(&path));

    let mut p2 = Patcher::open(&path, cfg.clone()).unwrap();
    let mut sc2: HashMap<String, f64> = HashMap::new();
    for k in ["plot","art","character","music","voice","sugar","system","sleep"] { sc2.insert(k.into(), 2.0); }
    let g = sanasta::model::Game { row: 2, seq: 1.0, name: "测试作".into(), note: None, scores: sc2.clone(), adjust: 0.0, total: None, total_calc: 0.0, formula: None };
    let t = p2.set_game_scores(&g, &sc2, 0.0).unwrap();
    p2.save_clean(&path).unwrap();
    println!("改分({t:.2})后: 行标签=[{}] 结构={}", row_tags(&path), struct_of(&path));

    let x = Xlsx::open(&path).unwrap();
    let mut cfg2 = cfg.clone();
    cfg2.layout_v2 = sanasta::model::detect_layout_v2(&x, "评分表");
    let games = parse_games(&x, "评分表", &cfg2).unwrap();
    println!("解析 total = {:?} calc = {:.2}", games.first().map(|g| g.total), games.first().map(|g| g.total_calc).unwrap_or(0.0));
}
