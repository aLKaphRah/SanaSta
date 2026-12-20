use sanasta::model::{Game, WeightsCfg, DimDef};
use sanasta::patcher::Patcher;
use std::collections::HashMap;

fn rows_of(path: &str) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return vec![] };
    let mut t = String::new();
    use std::io::Read;
    let Ok(mut f) = z.by_name("xl/worksheets/sheet1.xml") else { return vec![] };
    let _ = f.read_to_string(&mut t);
    let mut out = vec![];
    let mut i = 0;
    while let Some(k) = t[i..].find("<row r=\"") {
        let start = i + k;
        let rest = &t[start..];
        let end = rest.find("</row>").map(|e| e + 6).unwrap_or(rest.len());
        let num: String = rest.chars().skip(8).take_while(|c| c.is_ascii_digit()).collect();
        out.push(num);
        i = start + end;
    }
    out
}

fn main() {
    let src = r"C:\Apps\SanaStaDev\评分表.xlsx";
    let out = "ten-test.xlsx";
    std::fs::copy(src, out).unwrap();
    // 模拟 GUI：10 个评分项（含 dim9/dim10 落在 K/L）
    let mut cfg = WeightsCfg::default();
    cfg.dims.push(DimDef { key: "dim9".into(), label: "配乐".into(), col: "K".into() });
    cfg.dims.push(DimDef { key: "dim10".into(), label: "演出".into(), col: "L".into() });
    cfg.layout_v2 = true;
    let mut p = Patcher::open(out, cfg.clone()).unwrap();
    let mut sc: HashMap<String, f64> = HashMap::new();
    for (k, v) in [("plot",3.0),("art",3.0),("character",2.0),("music",2.0),("voice",2.0),("sugar",2.0),("system",2.0),("sleep",2.0),("dim9",2.0),("dim10",2.0)] {
        sc.insert(k.into(), v);
    }
    let g = Game { row: 2, seq: 1.0, name: "魔女的夜宴".into(), note: None, scores: sc.clone(), adjust: 0.0, total: None, total_calc: 0.0, formula: None };
    let total = p.set_game_scores(&g, &sc, 0.0).unwrap();
    println!("算得总分 = {total}");
    p.save(out).unwrap();
    println!("保存后行号: {:?}", rows_of(out));
}
