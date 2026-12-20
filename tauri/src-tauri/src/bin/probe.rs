//! 验证用 CLI：cargo run --bin probe -- "F:\Game\评分表.xlsx"
//! 打印解析结果，便于与 Electron/JS 版逐项比对
use sanasta::model::{compute_total, parse_favorites, parse_games, parse_wall, WeightsCfg};
use sanasta::zipxlsx::Xlsx;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).cloned().unwrap_or_else(|| r"F:\Game\评分表.xlsx".into());
    let t0 = std::time::Instant::now();
    let x = match Xlsx::open(&path) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("打开失败: {e}");
            std::process::exit(1);
        }
    };
    println!("sheets: {:?}", x.sheets.iter().map(|s| format!("{} => {}", s.name, s.part)).collect::<Vec<_>>());
    println!("sharedStrings: {}", x.shared.len());

    let cfg = WeightsCfg::default();
    let games = parse_games(&x, "评分表", &cfg).expect("parse games");
    println!("games: {}", games.len());
    if let Some(g) = games.first() {
        println!("first: row={} seq={} name={} scores={:?} total={:?} calc={}", g.row, g.seq, g.name, g.scores, g.total, g.total_calc);
    }
    if let Some(g) = games.last() {
        println!("last:  row={} seq={} name={} total={:?} calc={}", g.row, g.seq, g.name, g.total, g.total_calc);
    }
    let mut bad = 0;
    let mut maxdiff = 0.0f64;
    for g in &games {
        let d = (g.total.unwrap_or(0.0) - g.total_calc).abs();
        if d > 1e-6 {
            bad += 1;
            maxdiff = maxdiff.max(d);
            if bad <= 3 {
                println!("  mismatch: {} cached={:?} calc={}", g.name, g.total, g.total_calc);
            }
        }
    }
    println!("总评缓存值不一致: {bad} 条, 最大误差 {maxdiff}");

    let favs = parse_favorites(&x, "最喜爱女主").expect("parse favorites");
    println!("favorites: {}", favs.len());
    if let Some(f) = favs.first() {
        println!("fav0: {} / {} (image_id={:?})", f.title, f.char_name, f.image_id);
    }
    if let Some(f) = favs.last() {
        println!("favN: {} / {} (row {} col {})", f.title, f.char_name, f.title_row, f.title_col);
    }

    let wall = parse_wall(&x, "女主统计").expect("parse wall");
    let total_imgs: usize = wall.iter().map(|r| r.items.len()).sum();
    println!(
        "wall: {} 行 {} 张 -> {}",
        wall.len(),
        total_imgs,
        wall.iter().map(|r| format!("{}:{}", r.label, r.items.len())).collect::<Vec<_>>().join(" ")
    );

    // 单元格图片提取测试（取第一张）
    if let Some(row) = wall.iter().find(|r| !r.items.is_empty()) {
        let it = &row.items[0];
        match x.image_bytes_by_id(&it.image_id) {
            Some(b) => println!("提取图片 {} -> {} 字节, 尺寸 {:?}", it.image_id, b.len(), sanasta::zipxlsx::image_size(&b)),
            None => println!("提取图片 {} 失败", it.image_id),
        }
    }
    println!("elapsed: {:?}", t0.elapsed());

    // 默认权重下复算一个已知值（千恋*万花应为 8.44）
    let mut s = std::collections::HashMap::new();
    s.insert("plot".to_string(), 7.0);
    s.insert("art".to_string(), 10.0);
    s.insert("character".to_string(), 5.0);
    s.insert("music".to_string(), 5.0);
    s.insert("voice".to_string(), 5.0);
    s.insert("sugar".to_string(), 5.0);
    s.insert("system".to_string(), 5.0);
    s.insert("sleep".to_string(), 2.0);
    println!("千恋*万花 复算 = {} (期望 8.44)", compute_total(&s, 0.0, &cfg));
}
