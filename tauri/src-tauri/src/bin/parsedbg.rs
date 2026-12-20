use sanasta::model::{WeightsCfg, parse_games};
use sanasta::zipxlsx::Xlsx;

fn main() {
    let p = r"C:\Apps\SanaStaDev\评分表.xlsx";
    println!("打开…");
    let x = Xlsx::open(p).unwrap();
    println!("打开成功");
    let mut cfg = WeightsCfg::default();
    cfg.layout_v2 = sanasta::model::detect_layout_v2(&x, "评分表");
    println!("layout_v2={}", cfg.layout_v2);
    let rows = x.read_sheet("评分表").unwrap();
    println!("行数={}", rows.len());
    let games = parse_games(&x, "评分表", &cfg).unwrap();
    println!("解析 OK，{len} 部", len = games.len());
    for g in games.iter().take(2) {
        println!("  {} total={:?} calc={:.2}", g.name, g.total, g.total_calc);
    }
}
