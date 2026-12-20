//! 外部改单元格（模拟用户在 WPS 里修改并保存），用于验证文件监听
//! cargo run --release --bin setrow -- <xlsx> <c2=9>
use sanasta::model::{compute_total, WeightsCfg};
use sanasta::patcher::Patcher;
use sanasta::zipxlsx::Xlsx;
use std::collections::HashMap;

fn main() {
    let path = std::env::args().nth(1).expect("用法: setrow <xlsx> [剧情分]");
    let plot: f64 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(9.0);
    let cfg = WeightsCfg::default();
    let mut p = Patcher::open(&path, cfg.clone()).expect("打开失败");
    let games = sanasta::model::parse_games(&p.x, "评分表", &cfg).expect("解析失败");
    let g = &games[0];
    let mut scores = g.scores.clone();
    scores.insert("plot".into(), plot);
    p.set_game_scores(g, &scores, g.adjust).expect("改分失败");
    p.save(&path).expect("保存失败");
    let x = Xlsx::open(&path).expect("复读失败");
    let after = sanasta::model::parse_games(&x, "评分表", &cfg).expect("复读解析失败");
    println!(
        "{} 剧情 {} → {}，总评 {} → {:?}",
        after[0].name,
        g.scores.get("plot").copied().unwrap_or(0.0),
        plot,
        compute_total(&scores, g.adjust, &cfg),
        after[0].total
    );
}
