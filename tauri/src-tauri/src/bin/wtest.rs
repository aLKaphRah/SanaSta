//! 写入链路测试：在副本上跑 改分/新建作品/女主卡片/图墙新增+移动/权重重写
//! cargo run --release --bin wtest -- "F:\Game\评分表.xlsx" "C:\dsh\.tmp\rust_wtest.xlsx"
use sanasta::model::{parse_favorites, parse_games, parse_wall, WeightsCfg};
use sanasta::patcher::{Patcher, SHEET_WALL};
use sanasta::zipxlsx::Xlsx;
use std::collections::HashMap;
use std::fs;

fn main() {
    let src = std::env::args().nth(1).unwrap_or_else(|| r"F:\Game\评分表.xlsx".into());
    let dst = std::env::args().nth(2).unwrap_or_else(|| r"C:\dsh\.tmp\rust_wtest.xlsx".into());
    fs::copy(&src, &dst).expect("复制副本失败");
    let cfg = WeightsCfg::default();
    let mut p = Patcher::open(&dst, cfg.clone()).expect("打开失败");

    // 1) 改分：第 1 部作品 剧情 7→9
    let mut games = parse_games(&p.x, "评分表", &cfg).expect("parse");
    let g0 = games[0].clone();
    let mut scores = g0.scores.clone();
    scores.insert("plot".into(), 9.0);
    let t1 = p.set_game_scores(&g0, &scores, g0.adjust).expect("set scores");
    println!("① 改分 → 总评 {t1} (JS 版为 9.08)");
    p.save(&dst).expect("save1");
    p = Patcher::open(&dst, cfg.clone()).expect("reopen");
    games = parse_games(&p.x, "评分表", &cfg).expect("parse2");
    println!("   复读: row2 total={:?} calc={} 作品数={}", games[0].total, games[0].total_calc, games.len());
    assert!((games[0].total.unwrap_or(0.0) - t1).abs() < 1e-9);

    // 2) 新建作品
    let mut s2 = HashMap::new();
    for (k, v) in [("plot", 8.0), ("art", 9.0), ("character", 4.0), ("music", 4.0), ("voice", 5.0), ("sugar", 3.0), ("system", 4.0), ("sleep", 1.0)] {
        s2.insert(k.to_string(), v);
    }
    let ng = p.append_game("RUST 自测作品 A", &s2, 0.15).expect("append");
    println!("② 新建作品 → 行 {} 序号 {} 总评 {} (JS 版: 行53 序号52 总评8.1)", ng.row, ng.seq, ng.total);
    p.save(&dst).expect("save2");
    p = Patcher::open(&dst, cfg.clone()).expect("reopen2");
    let games2 = parse_games(&p.x, "评分表", &cfg).expect("parse3");
    let last = games2.last().unwrap();
    println!("   复读: 作品数={} 最后={} total={:?} calc={}", games2.len(), last.name, last.total, last.total_calc);
    assert_eq!(games2.len(), 53);
    assert_eq!(last.name, "RUST 自测作品 A");

    // 3) 女主卡片（不带图片）
    let nf = p.append_favorite_card("RUST 自测作品 A", "自测女主", None, "", 0, 0).expect("append fav");
    println!("③ 新建女主卡片 → 第 {} 行 / {} 列 (JS 版: 第15行/5列)", nf.title_row, nf.title_col);
    p.save(&dst).expect("save3");
    p = Patcher::open(&dst, cfg.clone()).expect("reopen3");
    let favs = parse_favorites(&p.x, "最喜爱女主").expect("parse fav");
    println!("   复读: 卡片数={} 最后={}/{}", favs.len(), favs.last().unwrap().title, favs.last().unwrap().char_name);
    assert_eq!(favs.len(), 38);

    // 4) 图墙：新增两张 + 移动一张
    let wall_before: Vec<(String, usize)> = parse_wall(&p.x, SHEET_WALL).expect("wall")
        .into_iter().map(|r| (r.label, r.items.len())).collect();
    println!("④ 图墙前: {:?}", wall_before);
    let img = p.x.image_bytes_by_id(&parse_wall(&p.x, SHEET_WALL).unwrap()[2].items[0].image_id)
        .expect("取图失败");
    let size = sanasta::zipxlsx::image_size(&img);
    let added = p.append_wall_images("绿", &[(img.clone(), "测试".into(), size.0, size.1)])
        .expect("append wall");
    println!("   追加到绿: {:?}", added);
    let moved_id = parse_wall(&p.x, SHEET_WALL).unwrap()[2].items[0].image_id.clone();
    let moved = p.move_wall_image(&moved_id, "黄").expect("move");
    println!("   移动 {} → 黄, moved={}", moved_id, moved);
    p.save(&dst).expect("save4");
    p = Patcher::open(&dst, cfg.clone()).expect("reopen4");
    let wall_after: Vec<(String, usize)> = parse_wall(&p.x, SHEET_WALL).unwrap()
        .into_iter().map(|r| (r.label, r.items.len())).collect();
    println!("   图墙后: {:?}", wall_after);
    println!("   预期: 红-1 黄+1 绿+1");

    // 5) 权重/分制写回
    let mut cfg2 = WeightsCfg::default();
    cfg2.weights.insert("plot".into(), 40.0);
    cfg2.weights.insert("art".into(), 20.0);
    cfg2.weights.insert("character".into(), 10.0);
    cfg2.weights.insert("music".into(), 12.0);
    cfg2.weights.insert("voice".into(), 8.0);
    cfg2.weights.insert("sugar".into(), 4.0);
    cfg2.weights.insert("system".into(), 6.0);
    cfg2.weights.insert("sleep".into(), -10.0);
    cfg2.scales.insert("character".into(), 10.0);
    p.cfg = cfg2.clone();
    let (written, cached) = p.apply_weight_config().expect("apply weights");
    println!("⑤ 权重写回: 公式改写 {written} 行, 缓存 {cached} 行");
    p.save(&dst).expect("save5");

    let x = Xlsx::open(&dst).expect("open5");
    let raw = x.entry_bytes("xl/worksheets/sheet1.xml").unwrap();
    let xml = String::from_utf8_lossy(&raw);
    let re = regex::Regex::new(r#"<c r="L2"[^>]*><f([^>]*)>([^<]*)</f>"#).unwrap();
    if let Some(c) = re.captures(&xml) {
        println!("   L2 属性=[{}] 公式={}", &c[1], &c[2]);
    }
    let games5 = parse_games(&x, "评分表", &cfg2).expect("parse5");
    let mut bad = 0;
    for g in &games5 {
        if (g.total.unwrap_or(0.0) - g.total_calc).abs() > 1e-6 { bad += 1; }
    }
    println!("   权重版复读: {} 部, 缓存值不一致 {} 条", games5.len(), bad);
    let hdr = x.read_sheet("评分表").unwrap();
    let row1 = &hdr[0];
    let mut labels = Vec::new();
    for col in 3u32..=10 {
        if let Some(c) = row1.cells.get(&col) { labels.push(c.as_str().unwrap_or_default()); }
    }
    println!("   新表头: {}", labels.join(" | "));

    println!("\n全部完成 → {}", dst);
}
