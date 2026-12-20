//! 成就评估的后端验证（不经过 GUI）
//! cargo run --release --bin achdbg
use sanasta::achievements::{evaluate, AchData, AchDim, AchFav, AchGame, AchSeries, AchState};
use std::collections::HashMap;

fn dims() -> Vec<AchDim> {
    vec![
        AchDim { key: "plot".into(), coef: 0.32, scale: 10.0, weight: 32.0 },
        AchDim { key: "art".into(), coef: 0.34, scale: 10.0, weight: 17.0 },
        AchDim { key: "sleep".into(), coef: -0.30, scale: 5.0, weight: -15.0 },
    ]
}

fn game(name: &str, total: f64, adjust: f64) -> AchGame {
    AchGame {
        name: name.into(),
        total: Some(total),
        total_no_adj: total - adjust,
        adjust,
        ..Default::default()
    }
}

fn stage(st: &AchState, id: &str) -> u32 {
    st.unlocked.get(id).map(|u| u.stage).unwrap_or(0)
}

fn main() {
    let now = 1_700_000_000_000i64;
    let mut st = AchState::default();

    // 1) 空数据：全部未解锁，回溯 0 项
    let empty = AchData::default();
    let ev = evaluate(&empty, &mut st, now);
    println!("[1] 空数据 summary={:?} items={} stage(connoisseur)={}", ev.summary, ev.items.len(), stage(&st, "connoisseur"));
    assert_eq!(stage(&st, "connoisseur"), 0);
    assert_eq!(ev.summary, Some(0));

    // 2) 10 部 → 初出茅庐
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    data.games = (0..10).map(|i| game(&format!("g{i}"), 8.0, 0.0)).collect();
    let ev = evaluate(&data, &mut st, now);
    println!("[2] 10 部 connoisseur={} summary={:?}", stage(&st, "connoisseur"), ev.summary);
    assert_eq!(stage(&st, "connoisseur"), 1);

    // 3) 25 部 + 高分/低分 + 声优 + 年份
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    data.games = (0..25)
        .map(|i| {
            let mut g = game(&format!("g{i}"), 8.0, 0.0);
            g.released_year = Some(2010 + (i % 5));
            g.vn_rating = Some(80.0);
            g
        })
        .collect();
    data.games[0].total = Some(9.6); // 佳作享受者 stage2
    data.games[1].total = Some(1.5); // 批评家 stage3 (≤6,≤4,≤2)
    data.va_count = 60; // 耳听八方 stage2
    let ev = evaluate(&data, &mut st, now);
    println!(
        "[3] conn={} masterpiece={} critic={} va={} time={} summary={:?}",
        stage(&st, "connoisseur"), stage(&st, "masterpiece"), stage(&st, "critic"),
        stage(&st, "va_master"), stage(&st, "time_traveler"), ev.summary
    );
    assert_eq!(stage(&st, "connoisseur"), 2);
    assert_eq!(stage(&st, "masterpiece"), 2);
    assert_eq!(stage(&st, "critic"), 3);
    assert_eq!(stage(&st, "va_master"), 2);
    assert_eq!(stage(&st, "time_traveler"), 2);
    assert!(ev.summary.unwrap() >= 5);

    // 4) 只增不减：数据缩水后仍保留
    let mut data2 = data.clone();
    data2.games.truncate(5);
    data2.games[0].total = Some(1.0);
    let ev2 = evaluate(&data2, &mut st, now + 1);
    println!("[4] 缩水后 conn={} masterpiece={} new_unlocks={}", stage(&st, "connoisseur"), stage(&st, "masterpiece"), ev2.unlocks.len());
    assert_eq!(stage(&st, "connoisseur"), 2);
    assert_eq!(stage(&st, "masterpiece"), 2);

    // 5) 勋章：会社 / 年份 / 系列 / 翅膀
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    data.games = (0..10)
        .map(|i| {
            let mut g = game(&format!("g{i}"), 9.2, 0.0);
            g.developers = vec!["Key".into()];
            g.released_year = Some(2015);
            g.main_female_ids = vec!["c1".into(), "c2".into(), "c3".into()];
            g.series = vec!["S1".into()];
            g
        })
        .collect();
    data.series = vec![
        AchSeries {
            name: "S1".into(),
            member_count: 5,
            favorite_char_ids: vec!["c1".into(), "c2".into(), "c3".into()],
        },
        // 只有一个最喜爱女主的系列（一心一意）
        AchSeries {
            name: "S2".into(),
            member_count: 5,
            favorite_char_ids: vec!["c9".into()],
        },
    ];
    let ev = evaluate(&data, &mut st, now);
    let m = |id: &str| st.medals.get(id).map(|v| v.iter().map(|x| x.label.clone()).collect::<Vec<_>>()).unwrap_or_default();
    println!("[5] 会设专精={:?} 心有灵犀={:?} 黄金年代={:?} 一心一意={:?} 翅膀={:?}", m("company_devotion"), m("heart_attraction"), m("golden_age"), m("single_minded"), m("wings"));
    assert_eq!(m("company_devotion"), vec!["Key"]);
    assert_eq!(m("heart_attraction"), vec!["Key"]);
    assert_eq!(m("golden_age"), vec!["2015"]);
    assert_eq!(m("single_minded"), vec!["S2"]);
    assert_eq!(m("wings").len(), 10);

    // 6) 统计类：先要有「我已启动」
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    data.games = (0..25).map(|i| game(&format!("g{i}"), 8.0, 0.0)).collect();
    let mut favs: Vec<AchFav> = (0..10)
        .map(|i| AchFav { char_id: Some(format!("c{i}")), va: vec![], hair: Some(if i < 6 { "白".into() } else { "黑".into() }) })
        .collect();
    for f in favs.iter_mut().take(6) {
        f.va = vec![("s1".into(), "声优A".into())];
    }
    data.favorites = favs;
    let ev = evaluate(&data, &mut st, now);
    println!("[6] 发色={:?} 声优={:?} 会社={:?}", st.stats.get("hair_master").map(|s| s.field.clone()), st.stats.get("va_chef").map(|s| s.field.clone()), st.stats.get("company_enjoyer").map(|s| s.field.clone()));
    assert_eq!(st.stats.get("hair_master").map(|s| s.field.clone()), Some("白".to_string()));
    assert_eq!(st.stats.get("va_chef").map(|s| s.field.clone()), Some("声优A".to_string()));

    // 7) 统计字段被更符合的替换（黑 → 6/10，白 3/10 不再 >25%？黑 6/10 >25%）
    let mut favs2 = data.favorites.clone();
    for f in favs2.iter_mut() {
        f.hair = Some("黑".into());
    }
    let mut st2 = st.clone();
    let ev2 = evaluate(&AchData { favorites: favs2, ..data.clone() }, &mut st2, now + 10);
    println!("[7] 替换后 发色={:?} unlocks={:?}", st2.stats.get("hair_master").map(|s| s.field.clone()), ev2.unlocks.iter().map(|u| u["kind"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>());
    assert_eq!(st2.stats.get("hair_master").map(|s| s.field.clone()), Some("黑".to_string()));

    // 8) 其它：一人成军 / 六边形 / 木桶 / 污点 / 睡眠 / 主观调整 / 备注
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    let mut g0 = game("solo", 8.7, 0.0);
    g0.vn_rating = Some(87.0);
    let mut g1 = game("hex", 9.9, 0.1);
    g1.total_no_adj = 10.0;
    let mut g2 = game("barrel", 5.0, 0.0);
    g2.scores.insert("plot".into(), 10.0);
    let mut g3 = game("stain", 9.5, 0.0);
    g3.scores.insert("art".into(), 0.0);
    let mut g4 = game("sleepy", 8.0, 0.0);
    g4.scores.insert("sleep".into(), 5.0);
    let mut g5 = game("note", 8.0, 1.3);
    g5.note_len = 180;
    let mut g6 = game("neg", 8.0, -1.3);
    g6.total = Some(8.0);
    data.games = vec![g0, g1, g2, g3, g4, g5, g6];
    let ev = evaluate(&data, &mut st, now);
    let hit = |id: &str| st.unlocked.get(id).map(|u| u.stage > 0).unwrap_or(false);
    println!("[8] 一人成军={} 六边形={} 木桶={} 污点={} 睡眠={} 备注={} 意难平={} 你不该在这里={} summary={:?}",
        hit("solo_army"), hit("hexagon"), hit("barrel"), hit("stain"), hit("sleep_quality"), hit("writer"), hit("regret"), hit("outsider"), ev.summary);
    assert!(hit("solo_army") && hit("hexagon") && hit("barrel") && hit("stain") && hit("sleep_quality") && hit("writer") && hit("regret") && hit("outsider"));

    // 9) 偏度：25 部全同分 → 偏度 0；极端分布 → |偏度| ≥1
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    data.games = (0..24).map(|_| game("x", 5.0, 0.0)).chain(std::iter::once(game("y", 10.0, 0.0))).collect();
    let _ = evaluate(&data, &mut st, now);
    println!("[9] 极端分布 不走寻常路={}", st.unlocked.get("offbeat").map(|u| u.stage > 0).unwrap_or(false));
    assert!(st.unlocked.get("offbeat").map(|u| u.stage > 0).unwrap_or(false));

    // 10) 第二次评估不应重复给 unlocks
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    data.games = (0..30).map(|i| game(&format!("g{i}"), 8.0, 0.0)).collect();
    let e1 = evaluate(&data, &mut st, now);
    let e2 = evaluate(&data, &mut st, now + 1);
    println!("[10] 首次 summary={:?} unlocks={} / 二次 summary={:?} unlocks={}", e1.summary, e1.unlocks.len(), e2.summary, e2.unlocks.len());
    assert!(e1.summary.is_some());
    assert_eq!(e2.summary, None);
    assert_eq!(e2.unlocks.len(), 0);

    // 11) 作品类：按 VNDB ID 匹配、进度只增不减、老版本升级首次静默
    let mut st = AchState::default();
    st.backfilled = true;
    let mk = |name: &str, vid: &str| {
        let mut g = game(name, 8.0, 0.0);
        g.vn_id = Some(vid.into());
        g
    };
    let mut data = AchData::default();
    data.dims = dims();
    data.games = vec![mk("近月少女的礼仪", "v10680"), mk("少女理论", "v12246")];
    let ev = evaluate(&data, &mut st, now);
    let wp = |ev: &sanasta::achievements::AchEval, id: &str| -> u32 {
        ev.items.iter().find(|i| i["id"] == id).and_then(|i| i["progress"].as_u64()).unwrap_or(0) as u32
    };
    println!("[11] 女装大佬 进度={} 弹提示={}", wp(&ev, "crossdress"), ev.unlocks.len());
    assert_eq!(wp(&ev, "crossdress"), 2);
    assert!(ev.unlocks.is_empty(), "老版本升级首次初始化不应弹进度");

    data.games.push(mk("近月少女的礼仪2", "v15293"));
    let ev2 = evaluate(&data, &mut st, now + 1000);
    let has_prog = ev2.unlocks.iter().any(|u| u["id"] == "crossdress" && u["progress"] == 3);
    println!("[11] 加一部 进度={} 事件={}", wp(&ev2, "crossdress"), has_prog);
    assert_eq!(wp(&ev2, "crossdress"), 3);
    assert!(has_prog, "进度增加应弹提示");

    // 删掉一部也不回退
    data.games.pop();
    let ev3 = evaluate(&data, &mut st, now + 2000);
    assert_eq!(wp(&ev3, "crossdress"), 3);

    // 集齐 5 部 → 解锁
    data.games.push(mk("近月少女的礼仪2", "v15293"));
    data.games.push(mk("少女*领域", "v18149"));
    data.games.push(mk("寄宿少女的誓言与魔法", "v55281"));
    let ev4 = evaluate(&data, &mut st, now + 3000);
    let w = ev4.items.iter().find(|i| i["id"] == "crossdress").unwrap();
    println!("[11] 集齐 进度={} unlocked={}", wp(&ev4, "crossdress"), w["unlocked"]);
    assert_eq!(wp(&ev4, "crossdress"), 5);
    assert_eq!(w["unlocked"], true);

    // 12) 我很满意 / 我不满意：需要「我已启动」（25 部）+ 平均总评门槛
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    data.games = (0..25).map(|_| game("x", 8.6, 0.0)).collect();
    let _ = evaluate(&data, &mut st, now);
    println!("[12] 25 部均 8.6 → 我很满意={}", st.unlocked.get("satisfied").is_some());
    assert!(st.unlocked.get("satisfied").is_some());
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    data.games = (0..25).map(|_| game("x", 5.5, 0.0)).collect();
    let _ = evaluate(&data, &mut st, now);
    println!("[12] 25 部均 5.5 → 我不满意={}", st.unlocked.get("unsatisfied").is_some());
    assert!(st.unlocked.get("unsatisfied").is_some());
    // 24 部（还没到「我已启动」）即使均分达标也不触发
    let mut st = AchState::default();
    let mut data = AchData::default();
    data.dims = dims();
    data.games = (0..24).map(|_| game("x", 8.6, 0.0)).collect();
    let _ = evaluate(&data, &mut st, now);
    println!("[12] 24 部均 8.6 → 我很满意={}", st.unlocked.get("satisfied").is_some());
    assert!(st.unlocked.get("satisfied").is_none());

    println!("\n✅ achdbg 全部通过");
}




