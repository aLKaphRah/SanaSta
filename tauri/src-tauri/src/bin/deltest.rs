//! 删除作品 + 备注 的验证（在副本上）
use sanasta::model::{parse_favorites, parse_games, parse_wall, WeightsCfg};
use sanasta::patcher::Patcher;
use std::fs;

fn main() {
    let src = std::env::args().nth(1).unwrap_or_else(|| r"F:\Game\评分表.xlsx".into());
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("del-test"))).expect("dir");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let path = dir.join("copy.xlsx");
    fs::copy(&src, &path).expect("copy");
    let p = path.to_string_lossy().to_string();
    let cfg = WeightsCfg::default();
    let mut patcher = Patcher::open(&p, cfg.clone()).expect("open");
    let before = parse_games(&patcher.x, "评分表", &cfg).expect("games");
    println!("删除前: {} 部作品", before.len());
    // 找一个可删的（倒数第 3 部，避免动第一行）
    let target = before[before.len() - 3].clone();
    println!("目标: 行{} 序号{} {}", target.row, target.seq, target.name);
    let r = patcher.delete_game(target.row, &target.name, &[]).expect("delete");
    println!("删除结果: {}", r);
    // 备注写入
    let first = &before[0];
    let g2 = before.iter().find(|g| g.row != target.row).unwrap();
    patcher.set_game_note(g2.row, "测试备注：这是一条很长的备注用来验证自动换行与导出卡片时的高度自适应能力").expect("note");
    println!("备注写入: 行{}", g2.row);
    patcher.save(&p).expect("save");
    drop(patcher);

    let x = sanasta::zipxlsx::Xlsx::open(&p).expect("reopen");
    let after = parse_games(&x, "评分表", &cfg).expect("games2");
    println!("删除后: {} 部作品", after.len());
    println!("序号连续: {}", after.iter().enumerate().all(|(i, g)| g.seq as usize == i + 1));
    println!("目标还在吗: {}", after.iter().any(|g| g.name == target.name));
    let noted = after.iter().find(|g| g.note.is_some());
    println!("备注读回: {:?}", noted.map(|g| g.note.clone()).flatten());
    let mut bad = 0;
    for g in &after {
        if (g.total.unwrap_or(0.0) - g.total_calc).abs() > 1e-6 { bad += 1; }
    }
    println!("总评缓存不一致: {} 条", bad);
    println!("女主卡片: {} 张, 图墙: {:?}", parse_favorites(&x, "最喜爱女主").map(|v| v.len()).unwrap_or(0),
        parse_wall(&x, "女主统计").map(|r| r.iter().map(|x| x.items.len()).sum::<usize>()).unwrap_or(0));
    println!("OK -> {}", p);
}
