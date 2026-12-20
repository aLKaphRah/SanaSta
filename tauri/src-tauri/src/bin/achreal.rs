//! 用真实数据副本跑一遍模型与成就评估（调试用）
//! cargo run --release --bin achreal -- <data-dir>
use sanasta::commands::{build_model, AppState};

fn main() -> Result<(), String> {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "C:\\dsh\\tmp-sana-test\\data".into());
    let store = sanasta::store::Store::open(std::path::Path::new(&dir))?;
    let mut st = AppState {
        store,
        model: None,
        last_write_at: 0,
        pending: None,
        pending_edits: 0,
    };
    let model = build_model(&mut st)?;
    let favs = model["favorites"].as_array().cloned().unwrap_or_default();
    let with_va = favs.iter().filter(|f| f["va"].as_array().map(|a| !a.is_empty()).unwrap_or(false)).count();
    let with_hair = favs.iter().filter(|f| f["chObj"]["hairColor"].as_str().is_some()).count();
    println!("favorites={} withVa={} withHair={}", favs.len(), with_va, with_hair);
    let a = &model["achievements"];
    for it in a["items"].as_array().cloned().unwrap_or_default() {
        if it["kind"] == "stat" {
            println!("stat: {} field={:?}", it["title"].as_str().unwrap_or(""), it["field"]);
        }
    }
    // 复算声优/会社分布，核对统计类为什么没触发
    let mut va: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut seen_all: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut total = 0usize;
    for f in &favs {
        let mut seen = std::collections::HashSet::new();
        for x in f["va"].as_array().cloned().unwrap_or_default() {
            let id = x["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() || !seen.insert(id.clone()) { continue; }
            *va.entry(id.clone()).or_insert(0) += 1;
            seen_all.insert(id);
            total += 1;
        }
    }
    let mut v: Vec<(&String, &usize)> = va.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1));
    println!("va total={} top={:?}", total, v.iter().take(4).map(|(k, c)| (k, **c)).collect::<Vec<_>>());
    let mut dev: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut dtotal = 0usize;
    for g in model["games"].as_array().cloned().unwrap_or_default() {
        let mut seen = std::collections::HashSet::new();
        for d in g["vn"]["developers"].as_array().cloned().unwrap_or_default() {
            let n = d.as_str().unwrap_or("").to_string();
            if n.is_empty() || !seen.insert(n.clone()) { continue; }
            *dev.entry(n.clone()).or_insert(0) += 1;
            dtotal += 1;
        }
    }
    let mut dv: Vec<(&String, &usize)> = dev.iter().collect();
    dv.sort_by(|a, b| b.1.cmp(a.1));
    println!("dev total={} top={:?}", dtotal, dv.iter().take(4).map(|(k, c)| (k, **c)).collect::<Vec<_>>());
    // 偏度实验：真实数据 vs 几组参考分布
    let mut xs: Vec<f64> = model["games"].as_array().cloned().unwrap_or_default()
        .iter().filter_map(|g| g["total"].as_f64().or_else(|| g["totalCalc"].as_f64())).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let skew = |v: &[f64]| -> f64 {
        let n = v.len() as f64;
        if n < 3.0 { return 0.0; }
        let mean = v.iter().sum::<f64>() / n;
        let m2 = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
        let m3 = v.iter().map(|x| (x - mean).powi(3)).sum::<f64>() / n;
        if m2 <= 1e-12 { 0.0 } else { m3 / m2.powf(1.5) }
    };
    println!("user: n={} skew={:.3} min={:.2} max={:.2}", xs.len(), skew(&xs), xs.first().copied().unwrap_or(0.0), xs.last().copied().unwrap_or(0.0));
    // 参考分布：确定性伪随机
    let mut seed = 12345u64;
    let mut rnd = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((seed >> 33) as f64) / (u32::MAX as f64) };
    let n = xs.len().max(25);
    let normal: Vec<f64> = (0..n).map(|_| { let u = rnd().max(1e-9); let v = rnd(); (8.0 + 0.9 * ((-2.0 * u.ln()).sqrt() * (6.283185 * v).cos())).clamp(0.0, 10.0) }).collect();
    let normal_out: Vec<f64> = { let mut v = normal.clone(); v[0] = 10.0; v[1] = 10.0; v };
    let uniform: Vec<f64> = (0..n).map(|_| 5.0 + rnd() * 5.0).collect();
    let bimodal: Vec<f64> = (0..n).map(|i| if i % 2 == 0 { 6.0 + rnd() * 0.8 } else { 9.0 + rnd() * 0.8 }).collect();
    let lognormal: Vec<f64> = (0..n).map(|_| (4.0 * rnd().max(1e-9)).ln().abs().min(10.0)).collect();
    for (name, v) in [("normal", &normal), ("normal+2x10", &normal_out), ("uniform", &uniform), ("bimodal", &bimodal), ("lognormal", &lognormal)] {
        println!("ref {:12} n={} skew={:+.3}", name, v.len(), skew(v));
    }
    // 阈值敏感度：以真实数据为例，每组阈值是否触发
    for t in [1.0, 1.2, 1.5, 1.8, 2.0, 2.5] {
        println!("threshold {:.1} -> user {}", t, if skew(&xs).abs() >= t { "触发" } else { "不触发" });
    }
    let mut hair: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut hn = 0usize;
    for f in &favs {
        if let Some(h) = f["hairColor"].as_str() {
            if !h.trim().is_empty() { *hair.entry(h.to_string()).or_insert(0) += 1; hn += 1; }
        }
    }
    let mut hv: Vec<(&String, &usize)> = hair.iter().collect();
    hv.sort_by(|a, b| b.1.cmp(a.1));
    println!("hair total={} top={:?}", hn, hv.iter().take(6).map(|(k, c)| (k, **c)).collect::<Vec<_>>());
    let mut vm: std::collections::HashMap<String, (String, String, usize, std::collections::HashSet<String>)> = std::collections::HashMap::new();
    for f in &favs {
        let mut seen = std::collections::HashSet::new();
        for x in f["va"].as_array().cloned().unwrap_or_default() {
            let id = x["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() || !seen.insert(id.clone()) { continue; }
            let e = vm.entry(id.clone()).or_insert((x["name"].as_str().unwrap_or("").to_string(), x["original"].as_str().unwrap_or("").to_string(), 0, std::collections::HashSet::new()));
            e.2 += 1;
            e.3.insert(f["title"].as_str().unwrap_or("").to_string());
        }
    }
    let mut vv: Vec<(&String, &(String, String, usize, std::collections::HashSet<String>))> = vm.iter().collect();
    vv.sort_by(|a, b| b.1.2.cmp(&a.1.2));
    for (id, (name, orig, c, chars)) in vv.iter().take(8) {
        println!("va {:6} {} / {} x{} chars={}", id, orig, name, c, chars.len());
    }
    // 按角色 ID 去重后的声优/发色分布（与统计图口径一致）
    let mut seen_chars = std::collections::HashSet::new();
    let mut vm2: std::collections::HashMap<String, (String, String, usize)> = std::collections::HashMap::new();
    let mut hair2: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut hn2 = 0usize;
    for f in &favs {
        if let Some(cid) = f["charId"].as_str() { if !seen_chars.insert(cid.to_string()) { continue; } }
        if let Some(h) = f["hairColor"].as_str() { if !h.trim().is_empty() { *hair2.entry(h.to_string()).or_insert(0) += 1; hn2 += 1; } }
        let mut seen = std::collections::HashSet::new();
        for x in f["va"].as_array().cloned().unwrap_or_default() {
            let id = x["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() || !seen.insert(id.clone()) { continue; }
            let e = vm2.entry(id).or_insert((x["name"].as_str().unwrap_or("").to_string(), x["original"].as_str().unwrap_or("").to_string(), 0));
            e.2 += 1;
        }
    }
    let mut vv2: Vec<(&String, &(String, String, usize))> = vm2.iter().collect();
    vv2.sort_by(|a, b| b.1.2.cmp(&a.1.2));
    println!("dedup favorites: chars={} vaTop={:?}", seen_chars.len(), vv2.iter().take(6).map(|(id, (_, o, c))| (id.clone(), o.clone(), *c)).collect::<Vec<_>>());
    let mut hv2: Vec<(&String, &usize)> = hair2.iter().collect();
    hv2.sort_by(|a, b| b.1.cmp(a.1));
    println!("dedup hair: total={} top={:?}", hn2, hv2.iter().take(6).map(|(k, c)| (k.clone(), **c)).collect::<Vec<_>>());
    println!("summary={}", a["summary"]);
    println!("state file: {}", std::fs::read_to_string(std::path::Path::new(&dir).join("achievements.json")).unwrap_or_default());
    Ok(())
}





