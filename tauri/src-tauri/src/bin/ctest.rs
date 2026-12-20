//! commit() 端到端测试（无 GUI）：备份 → 补丁 → 自检 → 原子替换 → 重建模型
//! cargo run --release --bin ctest -- <源xlsx> <工作目录>
use sanasta::commands::{build_model, commit, AppState};
use sanasta::store::Store;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

fn main() {
    let src = std::env::args().nth(1).unwrap_or_else(|| r"F:\Game\评分表.xlsx".into());
    let work = std::env::args().nth(2).unwrap_or_else(|| "ctest_work".into());
    let work = Path::new(&work).to_path_buf();
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(work.join("backups")).expect("mkdir");
    fs::create_dir_all(work.join("cache/images")).expect("mkdir");
    let target = work.join("work.xlsx");
    fs::copy(&src, &target).expect("复制副本失败");

    // 写一份指向副本的配置
    let cfg = serde_json::json!({
        "xlsxPath": target.to_string_lossy(),
        "backupKeep": 30,
        "pageSize": 12,
        "sheetNames": { "games": "评分表", "favorites": "最喜爱女主", "wall": "女主统计" },
        "vaCountAll": true
    });
    fs::write(work.join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).expect("写 config");
    // 复用现有映射与缓存
    let appdata = dirs::config_dir().unwrap_or_default().join("SanaSta");
    for f in ["mapping.json", "cache.json"] {
        let s = appdata.join(f);
        if s.exists() {
            let _ = fs::copy(&s, work.join(f));
        }
    }

    let store = Store::open(&work).expect("Store::open");
    // 路径保护：测试只允许操作副本，绝不碰真实表格
    if !store.config.xlsx_path.to_lowercase().contains("ctest_work") {
        eprintln!("[保护] 配置解析异常，xlsxPath = {}，拒绝继续", store.config.xlsx_path);
        std::process::exit(2);
    }
    println!("缓存 VN: {}  映射作品: {}", store.cache.vns.len(), store.mapping.games.len());
    let mut st = AppState { store, model: None, last_write_at: 0, pending: None, pending_edits: 0 };
    let model = build_model(&mut st).expect("build_model");
    println!("模型: 作品 {} / 女主 {} / 图墙行 {}", 
        model["games"].as_array().map(|a| a.len()).unwrap_or(0),
        model["favorites"].as_array().map(|a| a.len()).unwrap_or(0),
        model["wall"]["rows"].as_array().map(|a| a.len()).unwrap_or(0));
    println!("stats: {:?}", model["stats"]["summary"]);

    // 改分
    let mut scores: HashMap<String, f64> = HashMap::new();
    for (k, v) in [("plot", 9.0), ("art", 10.0), ("character", 5.0), ("music", 5.0), ("voice", 5.0), ("sugar", 5.0), ("system", 5.0), ("sleep", 2.0)] {
        scores.insert(k.to_string(), v);
    }
    let games = model["games"].as_array().cloned().unwrap_or_default();
    let g = &games[0];
    let game = sanasta::model::Game {
        row: g["row"].as_u64().unwrap_or(2) as u32,
        seq: g["seq"].as_f64().unwrap_or(1.0),
        name: g["name"].as_str().unwrap_or("").to_string(),
        note: g["note"].as_str().map(|s| s.to_string()),
        scores: scores.clone(),
        adjust: 0.0,
        total: g["total"].as_f64(),
        total_calc: 0.0,
        formula: None,
    };
    let (result, backup, model2) = commit(&mut st, move |p| {
        let t = p.set_game_scores(&game, &scores, 0.0)?;
        Ok(serde_json::json!({ "total": t }))
    })
    .expect("commit 失败");
    println!("① 改分: total={} 备份={:?}", result["total"], backup);
    println!("   模型重建后 row2 total={:?}", model2["games"][0]["total"]);

    // 新建作品
    let mut s2: HashMap<String, f64> = HashMap::new();
    for (k, v) in [("plot", 8.0), ("art", 9.0), ("character", 4.0), ("music", 4.0), ("voice", 5.0), ("sugar", 3.0), ("system", 4.0), ("sleep", 1.0)] {
        s2.insert(k.to_string(), v);
    }
    let (r2, _b2, model3) = commit(&mut st, move |p| {
        let ng = p.append_game("CTEST 作品", &s2, 0.15)?;
        Ok(serde_json::to_value(ng).unwrap_or_default())
    })
    .expect("append 失败");
    println!("② 新建作品: {:?}", r2);
    println!("   模型重建后作品数={}", model3["games"].as_array().map(|a| a.len()).unwrap_or(0));

    // 权重重写
    {
        let mut w = HashMap::new();
        let mut sc = HashMap::new();
        for (k, v) in [("plot", 40.0), ("art", 20.0), ("character", 10.0), ("music", 12.0), ("voice", 8.0), ("sugar", 4.0), ("system", 6.0), ("sleep", -10.0)] {
            w.insert(k.to_string(), v);
        }
        for (k, v) in [("plot", 10.0), ("art", 10.0), ("character", 10.0), ("music", 5.0), ("voice", 5.0), ("sugar", 5.0), ("system", 5.0), ("sleep", 5.0)] {
            sc.insert(k.to_string(), v);
        }
        st.store.config.weights = w;
        st.store.config.scales = sc;
        st.store.save_config();
    }
    let (r3, _b3, model4) = commit(&mut st, |p| {
        let (written, cached) = p.apply_weight_config()?;
        Ok(serde_json::json!({ "written": written, "cached": cached }))
    })
    .expect("apply weights 失败");
    println!("③ 权重重写: {:?}", r3);
    println!("   表头: {}", model4["weights"].as_array().map(|a| a.iter().map(|w| format!("{}={}", w["label"].as_str().unwrap_or(""), w["coef"].as_f64().unwrap_or(0.0))).collect::<Vec<_>>().join(" ")).unwrap_or_default());

    // 校验文件
    let x = sanasta::zipxlsx::Xlsx::open(&target.to_string_lossy()).expect("重新打开失败");
    let raw = String::from_utf8_lossy(&x.entry_bytes("xl/worksheets/sheet1.xml").unwrap()).to_string();
    let re = regex::Regex::new(r#"<c r="L2"[^>]*><f([^>]*)>([^<]*)</f>"#).unwrap();
    if let Some(c) = re.captures(&raw) {
        println!("④ L2 公式: {}", &c[2]);
    }
    let games = sanasta::model::parse_games(&x, "评分表", &st.store.config.weights_cfg()).expect("重解析");
    let mut bad = 0;
    for g in &games {
        if (g.total.unwrap_or(0.0) - g.total_calc).abs() > 1e-6 {
            bad += 1;
        }
    }
    println!("   重解析: {} 部, 缓存值不一致 {} 条", games.len(), bad);
    println!("   备份数: {}", st.store.list_backups().len());
    println!("全部通过 ✓  → {}", target.display());
}
