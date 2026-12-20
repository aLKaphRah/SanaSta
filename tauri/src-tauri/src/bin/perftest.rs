//! 写入性能分解：打开 / 追加 / 保存 / 重读校验
use sanasta::model::parse_games;
use sanasta::patcher::Patcher;
use sanasta::zipxlsx::Xlsx;
use std::collections::HashMap;
use std::fs;
use std::time::Instant;

fn main() {
    let src = r"F:\Game\评分表.xlsx";
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("perf"))).expect("dir");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let path = dir.join("perf.xlsx");
    fs::copy(src, &path).expect("copy");
    let p = path.to_string_lossy().to_string();
    let cfg = sanasta::model::WeightsCfg::default();

    let t = Instant::now();
    let mut patcher = Patcher::open(&p, cfg.clone()).expect("open");
    println!("① Patcher::open      {:>7.1} ms", t.elapsed().as_secs_f64() * 1000.0);

    let mut sc = HashMap::new();
    for (k, v) in [("plot", 7.0), ("art", 8.0), ("character", 4.0), ("music", 4.0), ("voice", 5.0), ("sugar", 3.0), ("system", 4.0), ("sleep", 1.0)] {
        sc.insert(k.to_string(), v);
    }
    let t = Instant::now();
    for i in 0..10 {
        patcher.append_game(&format!("性能测试{i}"), &sc, 0.0).expect("append");
    }
    println!("② append_game ×10     {:>7.1} ms", t.elapsed().as_secs_f64() * 1000.0);

    let t = Instant::now();
    let n = patcher.save(&p).expect("save");
    println!("③ save（重打包 {} 字节）{:>7.1} ms", n, t.elapsed().as_secs_f64() * 1000.0);
    drop(patcher);

    let t = Instant::now();
    let x = Xlsx::open(&p).expect("reopen");
    println!("④ Xlsx::open（校验）  {:>7.1} ms", t.elapsed().as_secs_f64() * 1000.0);

    let t = Instant::now();
    let games = parse_games(&x, "评分表", &cfg).expect("games");
    println!("⑤ parse_games（{} 部） {:>7.1} ms", games.len(), t.elapsed().as_secs_f64() * 1000.0);

    // 模拟 100 部数据：继续追加到 ~100
    let need = 100usize.saturating_sub(games.len());
    let t = Instant::now();
    let mut patcher = Patcher::open(&p, cfg.clone()).expect("open2");
    for i in 0..need {
        patcher.append_game(&format!("批量{i}"), &sc, 0.0).expect("append2");
    }
    println!("⑥ append_game ×{}    {:>7.1} ms", need, t.elapsed().as_secs_f64() * 1000.0);
    let t = Instant::now();
    patcher.save(&p).expect("save2");
    println!("⑦ save（100 部）      {:>7.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    drop(patcher);
    let t = Instant::now();
    let x = Xlsx::open(&p).expect("reopen2");
    let g2 = parse_games(&x, "评分表", &cfg).expect("games2");
    println!("⑧ 重开+解读（{} 部）   {:>7.1} ms", g2.len(), t.elapsed().as_secs_f64() * 1000.0);
    println!("\n文件: {}", p);
}
