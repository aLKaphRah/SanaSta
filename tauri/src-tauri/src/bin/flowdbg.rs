use sanasta::model::{Game, WeightsCfg, compute_total, parse_games};
use sanasta::patcher::Patcher;
use sanasta::zipxlsx::Xlsx;
use std::collections::HashMap;

fn parse(path: &str) -> (Option<f64>, f64) {
    let x = Xlsx::open(path).unwrap();
    let mut cfg = WeightsCfg::default();
    let s = sanasta::model::detect_layout_v2(&x, "评分表");
    cfg.layout_v2 = s;
    let rows = parse_games(&x, "评分表", &cfg).unwrap();
    let g = rows.first().unwrap();
    (g.total, g.total_calc)
}

fn main() {
    let src = r"C:\Apps\SanaStaDev\评分表.xlsx";
    let out = "flow-test.xlsx";
    std::fs::copy(src, out).unwrap();
    println!("初始: total={:?} calc={:.2}", parse(out).0, parse(out).1);

    let cfg = WeightsCfg::default();
    let mut sc: HashMap<String, f64> = HashMap::new();
    for k in ["plot","art","character","music","voice","sugar","system","sleep"] { sc.insert(k.into(), 3.0); }
    let g = Game { row: 2, seq: 1.0, name: "验证作".into(), note: None, scores: sc.clone(), adjust: 0.0, total: None, total_calc: compute_total(&sc, 0.0, &cfg), formula: None };

    let mut p = Patcher::open(out, cfg.clone()).unwrap();
    let t1 = p.set_game_scores(&g, &sc, 0.0).unwrap();
    println!("内存中 N2: {:?}", p.cell_for_test("N2"));
    p.save_clean(out).unwrap();
    let re = Xlsx::open(out).unwrap();
    println!("落盘后 N2: {:?}", re.cell_xml("评分表", "N2"));
    {
        let x = Xlsx::open(out).unwrap();
        let mut c2 = WeightsCfg::default();
        c2.layout_v2 = sanasta::model::detect_layout_v2(&x, "评分表");
        println!("同一实例 N2 原始: {:?}", x.cell_xml("评分表", "N2"));
        for row in x.read_sheet("评分表").unwrap().iter() {
            if row.r == 2 {
                let mut keys: Vec<_> = row.cells.iter().collect();
                keys.sort_by_key(|(k, _)| **k);
                for (ci, cell) in keys {
                    println!("  col{ci} num={:?} str={:?} formula={:?}", cell.as_f64(), cell.as_str(), cell.formula);
                }
            }
        }
        let rows = parse_games(&x, "评分表", &c2).unwrap();
        for g in rows.iter().take(2) {
            println!("解析记录: row={} name={} total={:?} calc={:.2} adjust={} scores={:?} formula={:?}", g.row, g.name, g.total, g.total_calc, g.adjust, g.scores, g.formula);
        }
    }
    println!("改分到 3 分后: 写入={t1:.2} 读回 total={:?} calc={:.2}", parse(out).0, parse(out).1);

    let mut sc2: HashMap<String, f64> = HashMap::new();
    for k in ["plot","art","character","music","voice","sugar","system","sleep"] { sc2.insert(k.into(), 1.0); }
    let mut p2 = Patcher::open(out, cfg.clone()).unwrap();
    let t2 = p2.set_game_scores(&g, &sc2, 0.0).unwrap();
    p2.save_clean(out).unwrap();
    println!("再改到 1 分后: 写入={t2:.2} 读回 total={:?} calc={:.2}", parse(out).0, parse(out).1);
}
