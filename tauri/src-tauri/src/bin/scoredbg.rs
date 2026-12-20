use sanasta::model::{Game, WeightsCfg};
use sanasta::patcher::Patcher;
use std::collections::HashMap;

fn main() {
    let src = r"C:\Apps\SanaStaDev\评分表.xlsx";
    let out = r"score-test.xlsx";
    std::fs::copy(src, out).unwrap();
    let cfg = WeightsCfg::default();
    let mut p = Patcher::open(out, cfg).unwrap();
    let mut sc: HashMap<String, f64> = HashMap::new();
    for d in ["plot","art","character","music","voice","sugar","system","sleep"] {
        sc.insert(d.into(), 2.0);
    }
    let g = Game { row: 2, seq: 1.0, name: "魔女的夜宴".into(), note: None, scores: sc.clone(), adjust: 0.0, total: None, total_calc: 0.0, formula: None };
    let total = p.set_game_scores(&g, &sc, 0.0).unwrap();
    println!("compute_total = {total}");
    p.save(out).unwrap();
    let raw = std::fs::read(out).unwrap();
    // 解压后找 N2
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(raw)).unwrap();
    let mut s = String::new();
    use std::io::Read;
    z.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut s).unwrap();
    let seg = &s[s.find("r=\"N2\"").unwrap_or(0)..];
    println!("保存后 N2: {}", &seg[..seg.find("</c>").unwrap_or(200).min(260)]);
}
