//! 统计聚合（Electron 版 main/stats.js 的移植）
use crate::model::HAIR_ROWS;
use crate::store::{Char, Vn};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct GameRow {
    pub name: String,
    pub total: Option<f64>,
    pub vn_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FavRow {
    pub title: String,
    pub char_name: String,
    pub vn_id: Option<String>,
    pub char_id: Option<String>,
    pub display_name: Option<String>,
}

fn role_rank(r: &str) -> i32 {
    match r {
        "main" => 3,
        "primary" => 2,
        "side" => 1,
        _ => 0,
    }
}

/// 角色在该作品里的最高角色定位
pub fn role_in_vn(c: &Char, vn_id: &str) -> Option<String> {
    let rels: Vec<&crate::store::Rel> = c
        .rel
        .iter()
        .filter(|r| r.vn.as_deref().map(|v| v == vn_id).unwrap_or(true))
        .collect();
    if rels.is_empty() {
        return None;
    }
    let mut best: Option<String> = None;
    let mut best_rank = -1;
    for r in rels {
        if let Some(role) = &r.role {
            let rk = role_rank(role);
            if rk > best_rank {
                best_rank = rk;
                best = Some(role.clone());
            }
        }
    }
    best
}

/// 是否为「主线女角色」：女性 + role ∈ {main, primary}
pub fn is_main_female(c: &Char, vn_id: &str) -> bool {
    if c.sex_str() != "f" {
        return false;
    }
    match role_in_vn(c, vn_id) {
        Some(r) => r == "main" || r == "primary",
        None => false,
    }
}

fn va_display(v: &crate::store::Va) -> String {
    v.original.clone().unwrap_or_else(|| v.name.clone())
}

pub fn build_stats(
    games: &[GameRow],
    vns: &HashMap<String, Vn>,
    favorites: &[FavRow],
    va_count_all: bool,
    wall_counts: &[(String, usize)],
) -> Value {
    /* ---------- 厂商 ---------- */
    let mut dev_count: HashMap<String, usize> = HashMap::new();
    let mut games_with_vn = 0;
    let mut games_no_vn = 0;
    for g in games {
        let vn = g.vn_id.as_ref().and_then(|id| vns.get(id));
        match vn {
            None => games_no_vn += 1,
            Some(vn) => {
                games_with_vn += 1;
                let mut seen = HashSet::new();
                for d in &vn.developers {
                    if d.name.is_empty() || !seen.insert(d.name.clone()) {
                        continue;
                    }
                    *dev_count.entry(d.name.clone()).or_insert(0) += 1;
                }
            }
        }
    }
    let dev_total: usize = dev_count.values().sum();
    let mut developers: Vec<(String, usize)> = dev_count.into_iter().collect();
    developers.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let developers_json: Vec<Value> = developers
        .iter()
        .map(|(name, count)| {
            json!({
                "name": name,
                "count": count,
                "share": if dev_total > 0 { *count as f64 / dev_total as f64 * 100.0 } else { 0.0 },
            })
        })
        .collect();

    /* ---------- 声优：全部主线女角色 ---------- */
    struct VaRec {
        name: String,
        count: usize,
        chars: Vec<Value>,
    }
    let mut va_all: HashMap<String, VaRec> = HashMap::new();
    let mut unvoiced = 0usize;
    let mut main_char_count = 0usize;
    let mut main_char_duplicates = 0usize;
    // 去重键就是 VNDB 角色 ID：同一个角色在多部作品（续作 / 移植）里都算「一位」
    let mut char_seen: HashSet<String> = HashSet::new();
    for g in games {
        let Some(vn) = g.vn_id.as_ref().and_then(|id| vns.get(id)) else { continue };
        for ch in &vn.characters {
            if !is_main_female(ch, &vn.id) {
                continue;
            }
            if !char_seen.insert(ch.id.clone()) {
                main_char_duplicates += 1;
                continue;
            }
            main_char_count += 1;
            let mut vas = vn.va.get(&ch.id).cloned().unwrap_or_default();
            if !va_count_all && vas.len() > 1 {
                vas.truncate(1);
            }
            if vas.is_empty() {
                unvoiced += 1;
                continue;
            }
            let mut seen_va: HashSet<String> = HashSet::new();
            for s in vas {
                if s.id.is_empty() || !seen_va.insert(s.id.clone()) {
                    continue;
                }
                let rec = va_all.entry(s.id.clone()).or_insert_with(|| VaRec {
                    name: va_display(&s),
                    count: 0,
                    chars: Vec::new(),
                });
                rec.count += 1;
                rec.chars.push(json!({
                    "vnId": vn.id,
                    "vnTitle": vn.title,
                    "charId": ch.id,
                    "charName": ch.display_name(),
                }));
            }
        }
    }
    let va_all_total: usize = va_all.values().map(|r| r.count).sum();
    let mut seiyuu_all: Vec<(&String, &VaRec)> = va_all.iter().collect();
    seiyuu_all.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(a.1.name.cmp(&b.1.name)));
    let seiyuu_all_json: Vec<Value> = seiyuu_all
        .iter()
        .map(|(id, r)| {
            json!({
                "id": id,
                "name": r.name,
                "count": r.count,
                "share": if va_all_total > 0 { r.count as f64 / va_all_total as f64 * 100.0 } else { 0.0 },
                "chars": r.chars,
            })
        })
        .collect();

    /* ---------- 声优：我最爱女主 ---------- */
    let mut va_fav: HashMap<String, VaRec> = HashMap::new();
    let mut fav_bound = 0usize;
    let mut fav_unbound = 0usize;
    let mut fav_unvoiced = 0usize;
    // 同一位女主被写进多部作品的卡片（同系列共用女主时就常见）只算一次
    let mut fav_seen: HashSet<String> = HashSet::new();
    let mut fav_duplicates = 0usize;
    for f in favorites {
        let (Some(vn_id), Some(char_id)) = (f.vn_id.as_ref(), f.char_id.as_ref()) else {
            fav_unbound += 1;
            continue;
        };
        let Some(vn) = vns.get(vn_id) else {
            fav_unbound += 1;
            continue;
        };
        if !fav_seen.insert(char_id.clone()) {
            fav_duplicates += 1;
            continue;
        }
        fav_bound += 1;
        let char_name = vn
            .characters
            .iter()
            .find(|c| &c.id == char_id)
            .map(|c| c.display_name())
            .or_else(|| f.display_name.clone())
            .unwrap_or_else(|| f.char_name.clone());
        let vas = vn.va.get(char_id).cloned().unwrap_or_default();
        if vas.is_empty() {
            fav_unvoiced += 1;
            continue;
        }
        let mut seen_va: HashSet<String> = HashSet::new();
        for s in vas {
            if s.id.is_empty() || !seen_va.insert(s.id.clone()) {
                continue;
            }
            let rec = va_fav.entry(s.id.clone()).or_insert_with(|| VaRec {
                name: va_display(&s),
                count: 0,
                chars: Vec::new(),
            });
            rec.count += 1;
            rec.chars.push(json!({
                "vnId": vn.id,
                "vnTitle": vn.title,
                "charName": char_name,
            }));
        }
    }
    let va_fav_total: usize = va_fav.values().map(|r| r.count).sum();
    let mut seiyuu_fav: Vec<(&String, &VaRec)> = va_fav.iter().collect();
    seiyuu_fav.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(a.1.name.cmp(&b.1.name)));
    let seiyuu_fav_json: Vec<Value> = seiyuu_fav
        .iter()
        .map(|(id, r)| {
            json!({
                "id": id,
                "name": r.name,
                "count": r.count,
                "share": if va_fav_total > 0 { r.count as f64 / va_fav_total as f64 * 100.0 } else { 0.0 },
                "chars": r.chars,
            })
        })
        .collect();

    /* ---------- 评分区间（0.5 一档） ---------- */
    let scored: Vec<&GameRow> = games.iter().filter(|g| g.total.map(|t| t.is_finite()).unwrap_or(false)).collect();
    let mut bins_json: Vec<Value> = Vec::new();
    let mut avg = 0.0;
    let mut max_game: Option<(String, f64)> = None;
    let mut min_game: Option<(String, f64)> = None;
    if !scored.is_empty() {
        let totals: Vec<f64> = scored.iter().map(|g| g.total.unwrap()).collect();
        let min = totals.iter().cloned().fold(f64::INFINITY, f64::min);
        let max = totals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        // 分箱只认 0~10 的物理范围；单一分值/越界值也保证至少一个区间
        // （v2.7.6 修复：全部已评分作品都是 10.0 分时曾算出 0 个区间 → bins[0] 越界 panic 闪退）
        let (lo, hi) = score_bin_bounds(min, max);
        let mut v = lo;
        while v < hi - 1e-9 {
            let to = ((v + 0.5) * 10.0).round() / 10.0;
            let to = if to > 10.0 { 10.0 } else { to };
            bins_json.push(json!({
                "from": (v * 10.0).round() / 10.0,
                "to": to,
                "label": format!("{:.1}–{:.1}", v, to),
                "count": 0,
                "games": Vec::<String>::new(),
            }));
            v += 0.5;
        }
        // 兜底：任何情况下都不能让分箱为空（后面有 bins_json[idx] 访问）
        if bins_json.is_empty() {
            bins_json.push(json!({
                "from": lo, "to": hi, "label": format!("{:.1}–{:.1}", lo, hi),
                "count": 0, "games": Vec::<String>::new(),
            }));
        }
        let last_bin = bins_json.len() - 1;
        for g in &scored {
            let t = g.total.unwrap();
            let tc = clamp_score(t);
            let idx = (((tc - lo) / 0.5).floor() as i64).max(0) as usize;
            let idx = idx.min(last_bin);
            let c = bins_json[idx]["count"].as_u64().unwrap_or(0) + 1;
            bins_json[idx]["count"] = json!(c);
            bins_json[idx]["games"].as_array_mut().unwrap().push(json!(g.name));
            match &max_game {
                Some((_, mt)) if *mt >= t => {}
                _ => max_game = Some((g.name.clone(), t)),
            }
            match &min_game {
                Some((_, mt)) if *mt <= t => {}
                _ => min_game = Some((g.name.clone(), t)),
            }
        }
        avg = totals.iter().sum::<f64>() / totals.len() as f64;
    }

    /* ---------- 发色分布（口径：本地表格第三张表，用户可点图改判） ---------- */
    let hair_total: usize = wall_counts.iter().map(|(_, n)| *n).sum();
    let mut hair_list: Vec<(String, usize)> = wall_counts
        .iter()
        .filter(|(_, n)| *n > 0)
        .cloned()
        .collect();
    let order: Vec<String> = HAIR_ROWS.iter().map(|x| x.to_string()).collect();
    hair_list.sort_by(|a, b| {
        let ia = order.iter().position(|x| x == &a.0).unwrap_or(99);
        let ib = order.iter().position(|x| x == &b.0).unwrap_or(99);
        ia.cmp(&ib)
    });
    let hair_dist: Vec<Value> = hair_list
        .iter()
        .map(|(name, count)| {
            json!({
                "name": name,
                "count": count,
                "share": if hair_total > 0 { *count as f64 / hair_total as f64 * 100.0 } else { 0.0 },
            })
        })
        .collect();
    let hair_covered = hair_total;

    /* ---------- 厂商平均分 ---------- */
    let mut dev_score: HashMap<String, (usize, f64)> = HashMap::new();
    for g in games {
        let Some(vn) = g.vn_id.as_ref().and_then(|id| vns.get(id)) else { continue };
        let Some(total) = g.total else { continue };
        for d in &vn.developers {
            let e = dev_score.entry(d.name.clone()).or_insert((0, 0.0));
            e.0 += 1;
            e.1 += total;
        }
    }
    let mut dev_avg: Vec<Value> = dev_score
        .into_iter()
        .filter(|(_, (n, _))| *n >= 2)
        .map(|(name, (n, sum))| json!({ "name": name, "n": n, "avg": (sum / n as f64 * 100.0).round() / 100.0 }))
        .collect();
    dev_avg.sort_by(|a, b| {
        b["avg"].as_f64().partial_cmp(&a["avg"].as_f64()).unwrap_or(std::cmp::Ordering::Equal)
    });

    /* ---------- 发售年份 × 作品数（v2.7） ---------- */
    let mut year_rec: HashMap<i32, (usize, usize, f64)> = HashMap::new(); // (作品数, 有评分数量, 评分和)
    for g in games {
        let Some(vn) = g.vn_id.as_ref().and_then(|id| vns.get(id)) else { continue };
        let Some(y) = vn
            .released
            .as_deref()
            .and_then(|s| s.chars().take(4).collect::<String>().parse::<i32>().ok())
            .filter(|y| *y > 1900 && *y < 2200)
        else {
            continue;
        };
        let e = year_rec.entry(y).or_insert((0, 0, 0.0));
        e.0 += 1;
        if let Some(t) = g.total.filter(|t| t.is_finite()) {
            e.1 += 1;
            e.2 += t;
        }
    }
    let mut release_years: Vec<Value> = year_rec
        .into_iter()
        .map(|(y, (n, sn, sum))| {
            json!({
                "year": y,
                "count": n,
                "avg": if sn > 0 { json!(((sum / sn as f64) * 100.0).round() / 100.0) } else { Value::Null },
            })
        })
        .collect();
    release_years.sort_by_key(|v| v["year"].as_i64().unwrap_or(0));

    json!({
        "summary": {
            "games": games.len(),
            "scored": scored.len(),
            "gamesWithVN": games_with_vn,
            "gamesNoVN": games_no_vn,
            "avg": (avg * 100.0).round() / 100.0,
            "maxGame": max_game.map(|(n, t)| json!({"name": n, "total": t})),
            "minGame": min_game.map(|(n, t)| json!({"name": n, "total": t})),
            "mainCharCount": main_char_count,
            "mainCharDuplicates": main_char_duplicates,
            "unvoiced": unvoiced,
            "favBound": fav_bound,
            "favUnbound": fav_unbound,
            "favDuplicates": fav_duplicates,
            "favUnvoiced": fav_unvoiced,
            "devCount": developers.len(),
            "vaCount": va_all.len(),
            "vaFavCount": va_fav.len(),
            "hairCovered": hair_covered,
        },
        "developers": developers_json,
        "seiyuuAll": seiyuu_all_json,
        "seiyuuFav": seiyuu_fav_json,
        "scoreBins": bins_json,
        "hairDist": hair_dist,
        "devAvg": dev_avg,
        "releaseYears": release_years,
    })
}

/// 评分夹紧到 0~10 的物理范围
fn clamp_score(t: f64) -> f64 {
    if t < 0.0 {
        0.0
    } else if t > 10.0 {
        10.0
    } else {
        t
    }
}

/// 评分区间的上下界（0.5 一档，物理范围 0~10）。保证恒有 hi > lo（至少一个区间）。
/// v2.7.6：全部已评分作品都是 10.0 分时，旧实现 hi 被夹到 10 且 lo=10 → 0 个区间 → bins[0] 越界 panic。
fn score_bin_bounds(min: f64, max: f64) -> (f64, f64) {
    let min = clamp_score(min);
    let max = clamp_score(max);
    let mut lo = (min * 2.0).floor() / 2.0;
    let mut hi = ((max * 2.0).ceil() / 2.0).min(10.0);
    if hi <= lo + 1e-9 {
        if hi >= 10.0 {
            lo = 9.5;
            hi = 10.0;
        } else {
            hi = (lo + 0.5).min(10.0);
            if hi <= lo + 1e-9 {
                lo = (hi - 0.5).max(0.0);
            }
        }
    }
    (lo, hi)
}

#[cfg(test)]
mod stats_bin_tests {
    use super::*;

    fn bin_count(min: f64, max: f64) -> usize {
        let (lo, hi) = score_bin_bounds(min, max);
        let mut v = lo;
        let mut n = 0;
        while v < hi - 1e-9 {
            n += 1;
            v += 0.5;
        }
        n
    }

    #[test]
    fn all_tens_have_a_bin() {
        assert_eq!(score_bin_bounds(10.0, 10.0), (9.5, 10.0));
        assert!(bin_count(10.0, 10.0) >= 1);
    }

    #[test]
    fn single_value_has_a_bin() {
        for v in [0.0, 2.5, 5.0, 9.5, 10.0] {
            assert!(bin_count(v, v) >= 1, "value {v}");
        }
    }

    #[test]
    fn out_of_range_is_clamped() {
        assert!(bin_count(-3.0, 12.0) >= 1);
        assert!(bin_count(11.0, 12.0) >= 1);
        assert!(bin_count(-5.0, -1.0) >= 1);
    }

    #[test]
    fn normal_span_unchanged() {
        assert_eq!(score_bin_bounds(7.5, 9.0), (7.5, 9.0));
        assert_eq!(score_bin_bounds(6.2, 8.9), (6.0, 9.0));
    }
}

#[cfg(test)]
mod stats_build_tests {
    use super::*;

    #[test]
    fn build_stats_all_tens_no_panic() {
        let games: Vec<GameRow> = (0..3)
            .map(|i| GameRow { name: format!("g{i}"), total: Some(10.0), vn_id: None })
            .collect();
        let vns: HashMap<String, Vn> = HashMap::new();
        let val = build_stats(&games, &vns, &[], true, &[]);
        let bins = val["scoreBins"].as_array().unwrap();
        assert!(!bins.is_empty(), "all-10 scores must still produce at least one bin");
        let sum: u64 = bins.iter().map(|b| b["count"].as_u64().unwrap()).sum();
        assert_eq!(sum, 3);
        assert_eq!(bins[0]["label"], "9.5–10.0");
    }

    #[test]
    fn build_stats_no_scored_games_ok() {
        let games = vec![GameRow { name: "x".into(), total: None, vn_id: None }];
        let vns: HashMap<String, Vn> = HashMap::new();
        let val = build_stats(&games, &vns, &[], true, &[]);
        assert_eq!(val["scoreBins"].as_array().unwrap().len(), 0);
    }
}
