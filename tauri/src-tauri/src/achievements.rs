//! 成就系统（v2.7.0）
//!
//! 设计要点：
//! - 状态（已获得的阶段 / 勋章 / 统计字段）存 `%APPDATA%\SanaSta\achievements.json`，不写用户表格；
//! - 每次建模型时按当前数据重新评估，**只增不减**：条件后来不满足也不收回；
//! - 首次评估（backfilled=false）按现有数据静默解锁，只返回一条汇总数量；
//! - 统计类成就（发色/声优/会社）的字段可被"更符合"的字段替换，但成就本身不撤销；
//! - 清空并重新计算 = 清状态 + backfilled=false，下一次评估就是一次新的静默回溯。
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/* ---------------------------------------------------------------- */
/* 输入数据                                                          */
/* ---------------------------------------------------------------- */

#[derive(Debug, Clone, Default)]
pub struct AchGame {
    pub name: String,
    /// 界面显示的总评（表格缓存值，没有就用公式值）
    pub total: Option<f64>,
    /// 不含主观调整的总评（六边形战神用）
    pub total_no_adj: f64,
    pub adjust: f64,
    pub note_len: usize,
    pub scores: HashMap<String, f64>,
    pub vn_rating: Option<f64>,
    pub released_year: Option<i32>,
    pub developers: Vec<String>,
    pub main_female_ids: Vec<String>,
    /// 该作所属系列名
    pub series: Vec<String>,
    /// 作品表的 VNDB ID
    pub vn_id: Option<String>,
    /// VNDB 标题 / 别名（作品类成就的名字兜底）
    pub vn_title: Option<String>,
    pub alttitle: Option<String>,
    /// 该作最喜爱女主的角色 ID / 名字
    pub fav_char_id: Option<String>,
    pub fav_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AchFav {
    pub char_id: Option<String>,
    /// (声优 id, 显示名)
    pub va: Vec<(String, String)>,
    pub hair: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AchSeries {
    pub name: String,
    pub member_count: usize,
    pub favorite_char_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AchDim {
    pub key: String,
    pub coef: f64,
    pub scale: f64,
    pub weight: f64,
}

#[derive(Debug, Clone, Default)]
pub struct AchData {
    pub games: Vec<AchGame>,
    pub favorites: Vec<AchFav>,
    pub series: Vec<AchSeries>,
    /// 全部主线女角色的声优人数（按角色 ID 去重后）
    pub va_count: usize,
    pub dims: Vec<AchDim>,
}

/* ---------------------------------------------------------------- */
/* 作品类成就（v2.7.1）                                              */
/* ---------------------------------------------------------------- */

#[derive(Debug, Clone, Deserialize, Default)]
struct WorkTarget {
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct WorkFav {
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct WorkCase {
    #[serde(default)]
    targets: Vec<WorkTarget>,
    #[serde(default)]
    favorites: Vec<WorkFav>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct WorkDef {
    id: String,
    title: String,
    condition: String,
    #[serde(rename = "type")]
    wtype: String,
    #[serde(default)]
    total: u32,
    #[serde(default)]
    targets: Vec<WorkTarget>,
    #[serde(default)]
    company: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    exclude_ids: Vec<String>,
    #[serde(default)]
    favorites: Vec<WorkFav>,
    /// 隐藏成就：未获得时不在成就页显示、不计入统计（v2.7.5）
    #[serde(default)]
    hidden: bool,
    /// title_fav_any：多组"作品 + 最喜爱女主"任一命中（v2.7.5）
    #[serde(default)]
    cases: Vec<WorkCase>,
}

fn works() -> &'static Vec<WorkDef> {
    static CACHE: std::sync::OnceLock<Vec<WorkDef>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/works_achievements.json")).unwrap_or_default()
    })
}

/// 归一化名字：只留字母/数字/中日文字符，转小写
fn norm_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || (*c as u32) >= 0x3000)
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn game_matches_target(g: &AchGame, t: &WorkTarget) -> bool {
    if let Some(v) = g.vn_id.as_deref() {
        if t.ids.iter().any(|id| id == v) {
            return true;
        }
    }
    let mut cands: Vec<String> = Vec::new();
    for s in [Some(g.name.as_str()), g.vn_title.as_deref(), g.alttitle.as_deref()] {
        if let Some(s) = s {
            let n = norm_name(s);
            if n.chars().count() >= 2 {
                cands.push(n);
            }
        }
    }
    t.names.iter().any(|name| {
        let tn = norm_name(name);
        let len = tn.chars().count();
        if len < 2 {
            return false;
        }
        cands.iter().any(|c| *c == tn || (c.chars().count() >= len && c.contains(&tn)))
    })
}

fn game_by_company(g: &AchGame, company: &str, aliases: &[String]) -> bool {
    g.developers.iter().any(|d| {
        let dn = norm_name(d);
        if dn.is_empty() {
            return false;
        }
        std::iter::once(company)
            .chain(aliases.iter().map(|s| s.as_str()))
            .any(|t| {
                let tn = norm_name(t);
                !tn.is_empty() && (dn == tn || dn.starts_with(&tn))
            })
    })
}

fn fav_matches(g: &AchGame, favs: &[WorkFav]) -> bool {
    let cid = g.fav_char_id.as_deref().unwrap_or("");
    let cname = norm_name(g.fav_name.as_deref().unwrap_or(""));
    favs.iter().any(|f| {
        f.ids.iter().any(|id| !cid.is_empty() && id == cid)
            || f.names.iter().any(|n| {
                let tn = norm_name(n);
                !tn.is_empty() && !cname.is_empty() && (cname == tn || cname.contains(&tn))
            })
    })
}

/// 计算某作品类成就的当前进度（未封顶）
fn work_current(def: &WorkDef, games: &[AchGame]) -> u32 {
    match def.wtype.as_str() {
        "titles" => def
            .targets
            .iter()
            .filter(|t| games.iter().any(|g| game_matches_target(g, t)))
            .count() as u32,
        "any" => {
            if def.targets.iter().any(|t| games.iter().any(|g| game_matches_target(g, t))) {
                1
            } else {
                0
            }
        }
        "company" => games
            .iter()
            .filter(|g| game_by_company(g, &def.company, &def.aliases))
            .count() as u32,
        "company_exclude" => {
            let hit = games.iter().any(|g| {
                if !game_by_company(g, &def.company, &def.aliases) {
                    return false;
                }
                let excluded = g
                    .vn_id
                    .as_deref()
                    .map(|v| def.exclude_ids.iter().any(|x| x == v))
                    .unwrap_or(false);
                !excluded
            });
            if hit { 1 } else { 0 }
        }
        "title_fav" => {
            let hit = games.iter().any(|g| {
                def.targets.iter().any(|t| game_matches_target(g, t)) && fav_matches(g, &def.favorites)
            });
            if hit { 1 } else { 0 }
        }
        "title_fav_any" => {
            let hit = def.cases.iter().any(|c| {
                games.iter().any(|g| {
                    c.targets.iter().any(|t| game_matches_target(g, t)) && fav_matches(g, &c.favorites)
                })
            });
            if hit { 1 } else { 0 }
        }
        _ => 0,
    }
}

/// 除隐藏成就外的所有成就是否都已解锁（给隐藏成就「全收集」用）
fn all_others_done(st: &AchState) -> bool {
    for (id, _) in STAGE_TITLES {
        let maxs: u32 = match id {
            "connoisseur" => 5,
            "masterpiece" => 3,
            "critic" => 4,
            "va_master" => 4,
            _ => 5,
        };
        if st.unlocked.get(id).map(|u| u.stage).unwrap_or(0) < maxs {
            return false;
        }
    }
    for (id, _, _) in MEDAL_TITLES {
        if st.medals.get(id).map(|v| v.is_empty()).unwrap_or(true) {
            return false;
        }
    }
    for (id, _, _) in STAT_TITLES {
        if !st.stats.contains_key(id) {
            return false;
        }
    }
    for (id, _, _) in MISC {
        if st.unlocked.get(id).map(|u| u.stage).unwrap_or(0) == 0 {
            return false;
        }
    }
    for def in works() {
        if def.hidden {
            continue;
        }
        let total = def.total.max(1) as u32;
        if st.work_progress.get(&def.id).copied().unwrap_or(0) < total {
            return false;
        }
    }
    true
}


#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AchState {
    #[serde(default)]
    pub version: u32,
    /// 是否已经做过一次"按现有数据回溯"
    #[serde(default)]
    pub backfilled: bool,
    /// 阶段性成就：id → 已达成的阶段数
    #[serde(default)]
    pub unlocked: HashMap<String, AchUnlock>,
    /// 勋章类成就：id → 已获得的勋章
    #[serde(default)]
    pub medals: HashMap<String, Vec<AchMedal>>,
    /// 统计类成就：id → 当前字段
    #[serde(default)]
    pub stats: HashMap<String, AchStat>,
    /// 作品类成就：id → 已达成的进度（只增不减）
    #[serde(default)]
    pub work_progress: HashMap<String, u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AchUnlock {
    pub stage: u32,
    #[serde(default)]
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AchMedal {
    pub label: String,
    #[serde(default)]
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AchStat {
    pub field: String,
    #[serde(default)]
    pub at: i64,
}

/* ---------------------------------------------------------------- */
/* 目录                                                              */
/* ---------------------------------------------------------------- */

const STAGE_TITLES: [(&str, &str); 5] = [
    ("connoisseur", "gal鉴赏家"),
    ("masterpiece", "佳作享受者"),
    ("critic", "严肃的批评家"),
    ("va_master", "耳听八方"),
    ("time_traveler", "时空旅者"),
];
const CONNOISSEUR: [&str; 5] = ["初出茅庐", "我已启动", "萌新入坑", "老资历", "梦想是成为gal冠军"];
const MASTERPIECE: [&str; 3] = ["优质作品", "不得不品", "人生无憾"];
const CRITIC: [&str; 4] = ["不太满意", "难以品鉴", "酣畅淋漓的赤石", "为什么我会玩它？"];
const VA_MASTER: [&str; 4] = ["你是？", "略知一二", "这下听懂了", "全知全能"];
const TIME_TRAVELER: [&str; 5] = ["远足的起点", "发掘宝藏", "时光倒流", "探索的时光", "千禧年挑战"];

const COND_CONNOISSEUR: &str = "添加 10 / 25 / 50 / 100 / 200 部作品";
const COND_MASTERPIECE: &str = "存在作品总评 ≥ 9.00 / 9.50 / 10.00";
const COND_CRITIC: &str = "存在作品总评 ≤ 6.00 / 4.00 / 2.00 / 0.00";
const COND_VA: &str = "全部主线女角色的声优累计 25 / 50 / 100 / 250 人";
const COND_TIME: &str = "最早游玩作品年份 ≤ 2016 / 2012 / 2008 / 2004 / 2000";

const MEDAL_TITLES: [(&str, &str, &str); 5] = [
    ("company_devotion", "会设专精", "某一会社的作品数 ≥ 6 部"),
    ("heart_attraction", "心心相吸", "某一会社作品数 ≥ 3 且平均总评 ≥ 9.00"),
    ("golden_age", "黄金年代", "某一年份作品数 ≥ 10 且平均总评 ≥ 8.00"),
    ("single_minded", "一心一意", "某一作品数 ≥ 5 的系列只有一位最喜爱女主"),
    ("wings", "你们都是我的翅膀", "某一主线女主数 ≥ 3 的作品，其女主都在该系列的最喜爱女主名单中"),
];

const STAT_TITLES: [(&str, &str, &str); 3] = [
    ("hair_master", "我是{}毛控", "最喜爱女主发色中，占比最高且唯一、且超过 25% 的发色"),
    ("va_chef", "我是{}厨", "最喜爱女主声优中，占比最高且唯一、且至少是第二名的 125% 的声优"),
    ("company_enjoyer", "{}社享受者", "游玩作品中，占比最高且唯一、且至少是第二名的 120% 的会社"),
];

const MISC: [(&str, &str, &str); 11] = [
    ("solo_army", "一人成军", "存在作品的「总评×10」恰好等于 VNDB 评分"),
    ("offbeat", "不走寻常路", "所有作品的总评分布偏度绝对值 ≥ 2（至少 25 部有评分的作品；2 以上属于严重偏离）"),
    ("hexagon", "六边形战神", "不依靠主观调整，让一部作品的总评达到 10.00"),
    ("writer", "杂谈文案", "存在一部作品的备注字数 ≥ 175"),
    ("regret", "意难平", "存在一部作品的主观调整 ≥ 1.25"),
    ("outsider", "你不该在这里", "存在一部作品的主观调整 ≤ -1.25"),
    ("barrel", "木桶效应", "存在总评 < 6.00 但仍有非扣分细则拿满分的作品"),
    ("stain", "污点", "存在总评 > 9.00 但仍有非扣分细则为 0 分的作品"),
    ("sleep_quality", "优质的睡眠质量", "存在一部作品的「催眠」拿到满分（删掉该评分项则无法获得）"),
    ("satisfied", "我很满意", "所有已评分作品的平均总评 ≥ 8.50（需要先获得「我已启动」）"),
    ("unsatisfied", "我不满意", "所有已评分作品的平均总评 ≤ 6.00（需要先获得「我已启动」）"),
];

/* ---------------------------------------------------------------- */
/* 评估结果                                                          */
/* ---------------------------------------------------------------- */

#[derive(Debug, Clone)]
pub struct AchEval {
    pub items: Vec<Value>,
    /// 新的解锁事件（给前端弹提示）
    pub unlocks: Vec<Value>,
    /// 首次按现有数据回溯时的一次性汇总数量
    pub summary: Option<usize>,
    pub changed: bool,
}

fn pct(n: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        n as f64 / total as f64
    }
}

fn count_at_least(values: &[f64], thresholds: &[f64]) -> u32 {
    thresholds
        .iter()
        .filter(|t| values.iter().any(|v| *v >= **t))
        .count() as u32
}

fn count_at_most(values: &[f64], thresholds: &[f64]) -> u32 {
    thresholds
        .iter()
        .filter(|t| values.iter().any(|v| *v <= **t))
        .count() as u32
}

fn parse_year(s: &str) -> Option<i32> {
    let y: String = s.chars().take(4).collect();
    y.parse::<i32>().ok().filter(|v| *v > 1900 && *v < 2200)
}

/// 样本偏度 m3 / m2^1.5
fn skewness(xs: &[f64]) -> Option<f64> {
    let n = xs.len() as f64;
    if xs.len() < 3 {
        return None;
    }
    let mean = xs.iter().sum::<f64>() / n;
    let m2 = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    let m3 = xs.iter().map(|x| (x - mean).powi(3)).sum::<f64>() / n;
    if m2 <= 1e-12 {
        return None;
    }
    Some(m3 / m2.powf(1.5))
}

/* ---------------------------------------------------------------- */
/* 主评估                                                            */
/* ---------------------------------------------------------------- */

pub fn evaluate(data: &AchData, st: &mut AchState, now: i64) -> AchEval {
    let backfill = !st.backfilled;
    let mut unlocks: Vec<Value> = Vec::new();
    let mut summary_count = 0usize;
    let mut changed = false;

    let scored: Vec<f64> = data.games.iter().filter_map(|g| g.total).collect();
    let max_score = scored.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let min_score = scored.iter().cloned().fold(f64::INFINITY, f64::min);

    // ---------- 阶段性 ----------
    let stage_defs: [(&str, u32, &str); 5] = [
        ("connoisseur", count_at_least(&[data.games.len() as f64], &[10.0, 25.0, 50.0, 100.0, 200.0]), COND_CONNOISSEUR),
        ("masterpiece", if scored.is_empty() { 0 } else { count_at_least(&[max_score], &[9.0, 9.5, 10.0]) }, COND_MASTERPIECE),
        ("critic", if scored.is_empty() { 0 } else { count_at_most(&[min_score], &[6.0, 4.0, 2.0, 0.0]) }, COND_CRITIC),
        ("va_master", count_at_least(&[data.va_count as f64], &[25.0, 50.0, 100.0, 250.0]), COND_VA),
        (
            "time_traveler",
            {
                let earliest = data.games.iter().filter_map(|g| g.released_year).min();
                match earliest {
                    Some(y) => count_at_most(&[y as f64], &[2016.0, 2012.0, 2008.0, 2004.0, 2000.0]),
                    None => 0,
                }
            },
            COND_TIME,
        ),
    ];
    let stage_names: HashMap<&str, &[&str]> = HashMap::from([
        ("connoisseur", &CONNOISSEUR[..]),
        ("masterpiece", &MASTERPIECE[..]),
        ("critic", &CRITIC[..]),
        ("va_master", &VA_MASTER[..]),
        ("time_traveler", &TIME_TRAVELER[..]),
    ]);
    for (id, achieved, _cond) in stage_defs {
        let old = st.unlocked.get(id).map(|u| u.stage).unwrap_or(0);
        if achieved > old {
            st.unlocked.insert(id.to_string(), AchUnlock { stage: achieved, at: now });
            changed = true;
            if backfill {
                summary_count += 1;
            } else {
                let names = stage_names.get(id).cloned().unwrap_or(&[]);
                let stage_name = names.get(achieved as usize - 1).copied().unwrap_or("");
                let title = STAGE_TITLES.iter().find(|(k, _)| *k == id).map(|(_, t)| *t).unwrap_or(id);
                unlocks.push(json!({
                    "kind": "stage", "id": id, "title": title,
                    "stage": achieved, "stageName": stage_name, "at": now,
                }));
            }
        }
    }

    // ---------- 勋章类 ----------
    let mut medal_defs: HashMap<&str, HashSet<String>> = HashMap::new();
    {
        // 会社统计（每部作品同一会社只算一次）
        let mut dev_games: HashMap<String, Vec<f64>> = HashMap::new();
        for g in &data.games {
            let mut seen = HashSet::new();
            for d in &g.developers {
                if d.trim().is_empty() || !seen.insert(d.clone()) {
                    continue;
                }
                dev_games.entry(d.clone()).or_default().push(g.total.unwrap_or(0.0));
            }
        }
        let mut company: HashSet<String> = HashSet::new();
        let mut heart: HashSet<String> = HashSet::new();
        for (name, totals) in &dev_games {
            if totals.len() >= 6 {
                company.insert(name.clone());
            }
            if totals.len() >= 3 {
                let avg = totals.iter().sum::<f64>() / totals.len() as f64;
                if avg >= 9.0 {
                    heart.insert(name.clone());
                }
            }
        }
        medal_defs.insert("company_devotion", company);
        medal_defs.insert("heart_attraction", heart);

        // 年份统计
        let mut year_games: HashMap<i32, Vec<f64>> = HashMap::new();
        for g in &data.games {
            if let (Some(y), Some(t)) = (g.released_year, g.total) {
                year_games.entry(y).or_default().push(t);
            }
        }
        let mut golden: HashSet<String> = HashSet::new();
        for (y, totals) in &year_games {
            if totals.len() >= 10 {
                let avg = totals.iter().sum::<f64>() / totals.len() as f64;
                if avg >= 8.0 {
                    golden.insert(y.to_string());
                }
            }
        }
        medal_defs.insert("golden_age", golden);

        // 系列：≥5 部且只有一位最喜爱女主
        let mut single: HashSet<String> = HashSet::new();
        for s in &data.series {
            if s.member_count >= 5 && s.favorite_char_ids.len() == 1 {
                single.insert(s.name.clone());
            }
        }
        medal_defs.insert("single_minded", single);

        // 你们都是我的翅膀：某作主线女主 ≥3 且都在所属系列的女主名单里
        let series_favs: HashMap<&str, &Vec<String>> = data
            .series
            .iter()
            .map(|s| (s.name.as_str(), &s.favorite_char_ids))
            .collect();
        let mut wings: HashSet<String> = HashSet::new();
        for g in &data.games {
            if g.main_female_ids.len() < 3 || g.series.is_empty() {
                continue;
            }
            for sn in &g.series {
                let Some(favs) = series_favs.get(sn.as_str()) else { continue };
                if g.main_female_ids.iter().all(|cid| favs.iter().any(|f| f == cid)) {
                    wings.insert(g.name.clone());
                    break;
                }
            }
        }
        medal_defs.insert("wings", wings);
    }
    for (id, titles, _cond) in MEDAL_TITLES {
        let Some(labels) = medal_defs.remove(id) else { continue };
        let entry = st.medals.entry(id.to_string()).or_default();
        let have: HashSet<String> = entry.iter().map(|m| m.label.clone()).collect();
        let mut added: Vec<String> = labels.into_iter().filter(|l| !have.contains(l)).collect();
        added.sort();
        for label in added {
            entry.push(AchMedal { label: label.clone(), at: now });
            changed = true;
            if backfill {
                summary_count += 1;
            } else {
                unlocks.push(json!({
                    "kind": "medal", "id": id, "title": titles,
                    "label": label, "at": now,
                }));
            }
        }
    }

    // ---------- 统计类（必须先拿到「我已启动」= connoisseur stage ≥ 2） ----------
    let conn_stage = st.unlocked.get("connoisseur").map(|u| u.stage).unwrap_or(0);
    if conn_stage >= 2 {
        // 先按 VNDB 角色 ID 去重：同一位女主被写进多部作品的女主卡片只算一次
        // （与 v2.6 起统计图的口径一致；没有绑定的卡片无法去重，照常参与）
        let mut seen_chars: HashSet<String> = HashSet::new();
        let mut favs: Vec<&AchFav> = Vec::new();
        for f in &data.favorites {
            if let Some(cid) = f.char_id.as_ref().filter(|c| !c.is_empty()) {
                if !seen_chars.insert(cid.clone()) {
                    continue;
                }
            }
            favs.push(f);
        }

        // 发色
        let mut hair: HashMap<String, usize> = HashMap::new();
        let mut hair_total = 0usize;
        for f in &favs {
            if let Some(h) = f.hair.as_ref().filter(|h| !h.trim().is_empty()) {
                *hair.entry(h.clone()).or_insert(0) += 1;
                hair_total += 1;
            }
        }
        let hair_field = top_unique(&hair, hair_total, |top, second, total| {
            top as f64 / total as f64 > 0.25 && top > second
        });

        // 声优（同一声优在一位女主里只计一次）
        let mut va: HashMap<String, (String, usize)> = HashMap::new();
        let mut va_total = 0usize;
        for f in &favs {
            let mut seen = HashSet::new();
            for (id, name) in &f.va {
                if id.is_empty() || !seen.insert(id.clone()) {
                    continue;
                }
                va.entry(id.clone()).or_insert((name.clone(), 0)).1 += 1;
                va_total += 1;
            }
        }
        let va_field = {
            let mut counts: Vec<(String, usize, String)> = va
                .into_iter()
                .map(|(id, (name, c))| (id, c, name))
                .collect();
            counts.sort_by(|a, b| b.1.cmp(&a.1));
            match counts.first() {
                Some((_, top, name)) if va_total > 0 => {
                    let second = counts.get(1).map(|x| x.1).unwrap_or(0);
                    let ok = *top > second && (second == 0 || (*top as f64) >= second as f64 * 1.25);
                    if ok { Some(name.clone()) } else { None }
                }
                _ => None,
            }
        };

        // 会社（每部作品同一会社只算一次）
        let mut dev: HashMap<String, usize> = HashMap::new();
        let mut dev_total = 0usize;
        for g in &data.games {
            let mut seen = HashSet::new();
            for d in &g.developers {
                if d.trim().is_empty() || !seen.insert(d.clone()) {
                    continue;
                }
                *dev.entry(d.clone()).or_insert(0) += 1;
                dev_total += 1;
            }
        }
        let dev_field = top_unique(&dev, dev_total, |top, second, _total| {
            top > second && (second == 0 || (top as f64) >= second as f64 * 1.2)
        });

        let stat_fields: [(&str, Option<String>); 3] = [
            ("hair_master", hair_field),
            ("va_chef", va_field),
            ("company_enjoyer", dev_field),
        ];
        for (id, field) in stat_fields {
            let Some(field) = field else { continue };
            let old_field = st.stats.get(id).map(|o| o.field.clone());
            let had_old = old_field.is_some();
            let need = old_field.as_deref() != Some(field.as_str());
            if need {
                st.stats.insert(id.to_string(), AchStat { field: field.clone(), at: now });
                changed = true;
                let title_tpl = STAT_TITLES.iter().find(|(k, _, _)| *k == id).map(|(_, t, _)| *t).unwrap_or("{}");
                if backfill {
                    summary_count += 1;
                } else {
                    unlocks.push(json!({
                        "kind": "stat", "id": id,
                        "title": title_tpl.replace("{}", &field.replace(' ', "").replace('\u{3000}', "")),
                        "field": field,
                        "updated": had_old, "at": now,
                    }));
                }
            }
        }
    }

    // ---------- 其它 ----------
    let mut misc_hit: HashSet<&str> = HashSet::new();
    // 一人成军：VNDB 评分是 0-100，总评是 0-10 → 乘 10 对齐小数位
    if data.games.iter().any(|g| {
        g.vn_rating
            .map(|r| r > 0.0 && g.total.map(|t| (t * 10.0 - r).abs() <= 0.05).unwrap_or(false))
            .unwrap_or(false)
    }) {
        misc_hit.insert("solo_army");
    }
    // 不走寻常路：至少 25 部有评分
    if scored.len() >= 25 {
        if let Some(sk) = skewness(&scored) {
            if sk.abs() >= 2.0 {
                misc_hit.insert("offbeat");
            }
        }
    }
    // 六边形战神
    if data.games.iter().any(|g| g.total_no_adj >= 10.0 - 1e-6) {
        misc_hit.insert("hexagon");
    }
    // 杂谈文案
    if data.games.iter().any(|g| g.note_len >= 175) {
        misc_hit.insert("writer");
    }
    // 主观调整
    if data.games.iter().any(|g| g.adjust >= 1.25) {
        misc_hit.insert("regret");
    }
    if data.games.iter().any(|g| g.adjust <= -1.25) {
        misc_hit.insert("outsider");
    }
    // 木桶效应 / 污点（细则 = 权重 > 0 的评分项）
    let positive_dims: Vec<&AchDim> = data.dims.iter().filter(|d| d.weight > 0.0).collect();
    for g in &data.games {
        let Some(t) = g.total else { continue };
        let has_full = positive_dims
            .iter()
            .any(|d| g.scores.get(&d.key).map(|v| *v >= d.scale - 1e-9).unwrap_or(false));
        let has_zero = positive_dims
            .iter()
            .any(|d| g.scores.get(&d.key).map(|v| *v <= 1e-9).unwrap_or(false));
        if t < 6.0 && has_full {
            misc_hit.insert("barrel");
        }
        if t > 9.0 && has_zero {
            misc_hit.insert("stain");
        }
    }
    // 优质的睡眠质量
    if data.dims.iter().any(|d| d.key == "sleep") {
        if let Some(sleep) = data.dims.iter().find(|d| d.key == "sleep") {
            if data
                .games
                .iter()
                .any(|g| g.scores.get("sleep").map(|v| *v >= sleep.scale - 1e-9).unwrap_or(false))
            {
                misc_hit.insert("sleep_quality");
            }
        }
    }
    // 我很满意 / 我不满意：需要先拿到「我已启动」（conn stage ≥ 2），按所有已评分作品的平均总评
    {
        let conn_stage_misc = st.unlocked.get("connoisseur").map(|u| u.stage).unwrap_or(0);
        if conn_stage_misc >= 2 && !scored.is_empty() {
            let avg = scored.iter().sum::<f64>() / scored.len() as f64;
            if avg >= 8.50 {
                misc_hit.insert("satisfied");
            }
            if avg <= 6.00 {
                misc_hit.insert("unsatisfied");
            }
        }
    }
    for (id, title, _cond) in MISC {
        if !misc_hit.contains(id) {
            continue;
        }
        let old = st.unlocked.get(id).map(|u| u.stage).unwrap_or(0);
        if old == 0 {
            st.unlocked.insert(id.to_string(), AchUnlock { stage: 1, at: now });
            changed = true;
            if backfill {
                summary_count += 1;
            } else {
                unlocks.push(json!({ "kind": "misc", "id": id, "title": title, "at": now }));
            }
        }
    }

    // ---------- 作品类（v2.7.1，进度只增不减） ----------
    // 第一次评估作品类（老版本升级上来）时静默初始化进度，不弹一堆历史进度提示
    let works_first = st.work_progress.is_empty();
    for def in works() {
        if def.wtype == "all_others" {
            continue; // 「全收集」等其它成就都算完再判断
        }
        let total = def.total.max(1) as u32;
        let cur = work_current(def, &data.games).min(total);
        let old = st.work_progress.get(&def.id).copied().unwrap_or(0);
        if cur > old {
            st.work_progress.insert(def.id.clone(), cur);
            changed = true;
            if backfill || works_first {
                if cur >= total {
                    summary_count += 1;
                }
            } else if !def.hidden || cur >= total {
                // 隐藏成就：解锁前不推任何进度提示（避免暴露）
                unlocks.push(json!({
                    "kind": "work", "id": def.id, "title": def.title,
                    "progress": cur, "total": total, "unlocked": cur >= total,
                    "hidden": def.hidden, "at": now,
                }));
            }
        }
    }

    // 隐藏成就「全收集」：除隐藏成就外的所有成就全部解锁
    if let Some(def) = works().iter().find(|d| d.wtype == "all_others") {
        let total = def.total.max(1) as u32;
        let cur = if all_others_done(st) { total } else { 0 };
        let old = st.work_progress.get(&def.id).copied().unwrap_or(0);
        if cur > old {
            st.work_progress.insert(def.id.clone(), cur);
            changed = true;
            if backfill || works_first {
                if cur >= total {
                    summary_count += 1;
                }
            } else if !def.hidden || cur >= total {
                // 隐藏成就：解锁前不推任何进度提示（避免暴露）
                unlocks.push(json!({
                    "kind": "work", "id": def.id, "title": def.title,
                    "progress": cur, "total": total, "unlocked": cur >= total,
                    "hidden": def.hidden, "at": now,
                }));
            }
        }
    }

    if backfill {
        st.backfilled = true;
        changed = true;
    }
    st.version = 1;

    AchEval {
        items: build_items(data, st),
        unlocks,
        summary: if backfill { Some(summary_count) } else { None },
        changed,
    }
}

/// 取"占比最高且唯一"的键：`ok(top, second, total)`
fn top_unique<F>(counts: &HashMap<String, usize>, total: usize, ok: F) -> Option<String>
where
    F: Fn(usize, usize, usize) -> bool,
{
    if counts.is_empty() || total == 0 {
        return None;
    }
    let mut v: Vec<(&String, &usize)> = counts.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1));
    let top = *v[0].1;
    let second = v.get(1).map(|x| *x.1).unwrap_or(0);
    if ok(top, second, total) {
        Some(v[0].0.clone())
    } else {
        None
    }
}

/* ---------------------------------------------------------------- */
/* 给前端的视图                                                      */
/* ---------------------------------------------------------------- */

fn stage_view(id: &str, title: &str, cond: &str, names: &[&str], st: &AchState) -> Value {
    let stage = st.unlocked.get(id).map(|u| u.stage).unwrap_or(0);
    json!({
        "id": id, "kind": "stage", "title": title, "condition": cond,
        "stage": stage, "maxStage": names.len(),
        "stageNames": names,
        "stageName": if stage > 0 { names.get(stage as usize - 1).copied().unwrap_or("") } else { "" },
        "unlocked": stage > 0,
        "at": st.unlocked.get(id).map(|u| u.at).unwrap_or(0),
    })
}

/// 给外部（关闭成就功能时也要能展示已获得状态）用的视图
pub fn view_items(data: &AchData, st: &AchState) -> Vec<Value> {
    build_items(data, st)
}

fn build_items(data: &AchData, st: &AchState) -> Vec<Value> {    let mut out: Vec<Value> = Vec::new();
    for (id, title) in STAGE_TITLES {
        let (names, cond): (&[&str], &str) = match id {
            "connoisseur" => (&CONNOISSEUR, COND_CONNOISSEUR),
            "masterpiece" => (&MASTERPIECE, COND_MASTERPIECE),
            "critic" => (&CRITIC, COND_CRITIC),
            "va_master" => (&VA_MASTER, COND_VA),
            _ => (&TIME_TRAVELER, COND_TIME),
        };
        out.push(stage_view(id, title, cond, names, st));
    }
    for (id, title, cond) in MEDAL_TITLES {
        let medals: Vec<Value> = st
            .medals
            .get(id)
            .map(|v| v.iter().map(|m| json!({"label": m.label, "at": m.at})).collect())
            .unwrap_or_default();
        out.push(json!({
            "id": id, "kind": "medal", "title": title, "condition": cond,
            "unlocked": !medals.is_empty(), "medals": medals,
            "count": medals.iter().count(),
        }));
    }
    for (id, tpl, cond) in STAT_TITLES {
        let field = st.stats.get(id).map(|s| s.field.clone());
        // 「我是{}毛控」里的 {} 只填字段本身（白→我是白毛控）；声优名去掉中间的空格
        let display = field
            .as_deref()
            .map(|f| f.replace(' ', "").replace('\u{3000}', ""));
        let title = match (&display, id) {
            (Some(f), _) => tpl.replace("{}", f),
            (None, _) => tpl.replace("{}", "__"),
        };
        out.push(json!({
            "id": id, "kind": "stat", "title": title,
            "condition": cond, "field": field,
            "unlocked": field.is_some(),
            "at": st.stats.get(id).map(|s| s.at).unwrap_or(0),
        }));
    }
    for (id, title, cond) in MISC {
        let stage = st.unlocked.get(id).map(|u| u.stage).unwrap_or(0);
        out.push(json!({
            "id": id, "kind": "misc", "title": title, "condition": cond,
            "unlocked": stage > 0, "at": st.unlocked.get(id).map(|u| u.at).unwrap_or(0),
        }));
    }
    // 作品类（v2.7.1）：带进度条
    for def in works() {
        let total = def.total.max(1) as u32;
        let progress = st.work_progress.get(&def.id).copied().unwrap_or(0).min(total);
        out.push(json!({
            "id": def.id, "kind": "work", "title": def.title, "condition": def.condition,
            "progress": progress, "total": total,
            "unlocked": progress >= total,
            "hidden": def.hidden,
            "at": 0,
        }));
    }
    // 附一点当前数据，方便页面显示进度
    let _ = data;
    out
}


