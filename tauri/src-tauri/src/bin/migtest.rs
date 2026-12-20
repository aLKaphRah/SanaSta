//! 列布局迁移验证：K/L/M → M/N/O，值必须一一对应
use sanasta::model::{parse_games, WeightsCfg};
use sanasta::patcher::Patcher;
use sanasta::zipxlsx::{col_to_idx, Xlsx};
use std::fs;

fn main() {
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("mig-test"))).expect("dir");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let path = dir.join("mig.xlsx");
    fs::copy(r"F:\Game\评分表.xlsx", &path).expect("copy");
    let p = path.to_string_lossy().to_string();
    let cfg = WeightsCfg::default();

    // 迁移前：直接按老列号取 K/L/M
    let x = Xlsx::open(&p).expect("open");
    let rows = x.read_sheet("评分表").expect("rows");
    let mut before = Vec::new();
    for r in rows.iter().filter(|r| r.r >= 2 && r.r <= 8) {
        let name = r.cells.get(&2).and_then(|c| c.as_str()).unwrap_or_default();
        if name.trim().is_empty() { continue; }
        let adj = r.cells.get(&11).and_then(|c| c.as_f64()).unwrap_or(0.0);
        let total = r.cells.get(&12).and_then(|c| c.as_f64());
        let note = r.cells.get(&13).and_then(|c| c.as_str()).unwrap_or_default().to_string();
        before.push((r.r, name, adj, total, note));
    }
    println!("迁移前样本 {} 行", before.len());
    drop(x);

    // 迁移
    let mut patcher = Patcher::open(&p, cfg.clone()).expect("open");
    let changed = patcher.migrate_layout().expect("migrate");
    patcher.apply_weight_config().expect("header");
    patcher.save(&p).expect("save");
    drop(patcher);
    println!("migrate_layout 返回: {}", changed);

    // 迁移后：用新常量解析
    let x = Xlsx::open(&p).expect("reopen");
    let games = parse_games(&x, "评分表", &cfg).expect("games");
    println!("迁移后作品数: {}", games.len());
    let mut ok = 0; let mut bad = 0;
    for (row, name, adj, total, note) in &before {
        let g = games.iter().find(|g| g.row == *row);
        match g {
            Some(g) => {
                let adj_ok = (g.adjust - adj).abs() < 1e-9;
                let total_ok = match (g.total, total) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                    (None, None) => true,
                    _ => false,
                };
                let note_ok = g.note.clone().unwrap_or_default() == *note;
                if adj_ok && total_ok && note_ok { ok += 1; }
                else {
                    bad += 1;
                    println!("  ✗ 行{} {} adj({} vs {}) total({:?} vs {:?}) note({:?} vs {:?})",
                        row, name, g.adjust, adj, g.total, total, g.note, note);
                }
            }
            None => { bad += 1; println!("  ✗ 行{} {} 丢失", row, name); }
        }
    }
    println!("值对应: {} 好 / {} 坏", ok, bad);

    // 表头检查
    let header = x.read_sheet("评分表").expect("rows").into_iter().find(|r| r.r == 1).unwrap();
    let get = |col: &str| -> String {
        let (ci, _) = col_to_idx(&format!("{col}1")).unwrap();
        header.cells.get(&ci).and_then(|c| c.as_str()).unwrap_or_default()
    };
    for col in ["K", "L", "M", "N", "O"] {
        println!("  {}1 = {:?}", col, get(col));
    }
    // 公式检查
    let g2 = &games[0];
    println!("首行公式: {:?}", g2.formula);
    println!("文件: {}", p);
}
