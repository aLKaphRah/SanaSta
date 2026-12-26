//! Tauri 命令层：IPC 命令、模型构建、写回编排（Electron 版 main.js 的移植）
use crate::model::{
    compute_total, parse_favorites, parse_games, parse_wall, weight_meta, Favorite, Game, DIMS,
};
use crate::patcher::{Patcher, SHEET_GAMES};
use crate::stats::{build_stats, FavRow, GameRow};
use crate::store::{now_ms, Store, Vn};
use crate::vndb;
use crate::zipxlsx::Xlsx;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{Emitter, Manager, State};

pub struct AppState {
    pub store: Store,
    pub model: Option<Value>,
    pub last_write_at: i64,
    /// 延迟写入模式下，改动暂存在这份内存表格里
    pub pending: Option<Patcher>,
    pub pending_edits: usize,
}

pub type Shared = Mutex<AppState>;

/// 当前版本号（发版时改这里 + tauri.conf.json + installer.iss）
pub const APP_VERSION: &str = "2.7.6";

/* ------------------------------------------------------------------ */
/* 工具                                                                */
/* ------------------------------------------------------------------ */

pub fn img_url(key: &str) -> String {
    format!("http://galimg.localhost/i/{key}")
}

fn lock_path(xlsx: &str) -> PathBuf {
    let p = Path::new(xlsx);
    let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    p.with_file_name(format!("~${name}"))
}

fn office_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::sync::Mutex;
        use std::sync::OnceLock;
        // 4 秒缓存，避免每次写回都起进程
        static CACHE: OnceLock<Mutex<(bool, std::time::Instant)>> = OnceLock::new();
        let cell = CACHE.get_or_init(|| Mutex::new((false, std::time::Instant::now() - std::time::Duration::from_secs(60))));
        if let Ok(g) = cell.lock() {
            if g.1.elapsed() < std::time::Duration::from_secs(4) {
                return g.0;
            }
        }
        let mut running = true;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = std::process::Command::new("tasklist")
            .arg("/NH")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let s = String::from_utf8_lossy(&out.stdout).to_lowercase();
            running = s.contains("wps.exe") || s.contains("et.exe") || s.contains("excel.exe");
        }
        if let Ok(mut g) = cell.lock() {
            *g = (running, std::time::Instant::now());
        }
        running
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// 以写方式打开目标文件：能打开才是真能写（WPS 只读打开会给出 os error 5）
fn file_writable(p: &str) -> Result<(), String> {
    match std::fs::OpenOptions::new().write(true).open(p) {
        Ok(_) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// 锁检测：锁文件存在 + Office 进程在跑 + 锁不算太旧（4h）
pub fn is_locked(xlsx: &str) -> bool {
    let lp = lock_path(xlsx);
    let Ok(md) = fs::metadata(&lp) else { return false };
    if !office_running() {
        return false;
    }
    let age = md
        .modified()
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|d| d.as_secs())
        .unwrap_or(u64::MAX);
    age < 4 * 3600
}

/// 图片内容哈希：用来把图墙里的图与「最爱女主」立绘对上（同一张图即同一角色）
fn hash_bytes(b: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

fn vn_summary(vn: &Vn) -> Value {
    json!({
        "id": vn.id,
        "title": vn.title,
        "alttitle": vn.alttitle,
        "released": vn.released,
        "rating": vn.rating,
        "votecount": vn.votecount,
        "length": vn.length,
        "developers": vn.developers.iter().map(|d| d.name.clone()).collect::<Vec<_>>(),
        "devIds": vn.developers.iter().map(|d| d.id.clone()).collect::<Vec<_>>(),
    })
}

/* ------------------------------------------------------------------ */
/* 模型构建                                                            */
/* ------------------------------------------------------------------ */

pub fn build_model(state: &mut AppState) -> Result<Value, String> {
    let xlsx_path = state.store.config.xlsx_path.clone();
    if !Path::new(&xlsx_path).exists() {
        return Err(format!("找不到表格文件：{xlsx_path}"));
    }
    let x = Xlsx::open(&xlsx_path)?;
    build_model_with(state, &x)
}

/// 从已打开的表格建模型（延迟写入模式下表还在内存里，不能重新读文件）
pub fn build_model_with(state: &mut AppState, x: &Xlsx) -> Result<Value, String> {
    let t0 = std::time::Instant::now();
    let cfg = state.store.config.clone();
    let mut wcfg = cfg.weights_cfg();
    let xlsx_path = cfg.xlsx_path.clone();
    // 必须先把布局检测出来（新表 N 列总评 / 老表 L 列总评），否则解析会读错列
    wcfg.layout_v2 = crate::model::detect_layout_v2(x, &cfg.sheet_names.games);

    let raw_games = parse_games(x, &cfg.sheet_names.games, &wcfg)?;
    let raw_favs = parse_favorites(x, &cfg.sheet_names.favorites)?;
    let raw_wall = parse_wall(x, &cfg.sheet_names.wall)?;

    // 单元格图片：缺失的从 xlsx 提取到缓存
    let mut needed = 0usize;
    let mut missing = 0usize;
    let mut save_cell_image = |id: &str, store: &Store, x: &Xlsx| -> Option<String> {
        needed += 1;
        let key = format!("cell_{id}");
        if store.find_image(&key).is_some() {
            return Some(img_url(&key));
        }
        missing += 1;
        match x.image_bytes_by_id(id) {
            Some(b) => match store.save_image(&key, &b) {
                Ok(_) => Some(img_url(&key)),
                Err(e) => {
                    eprintln!("[cell image] {e}");
                    None
                }
            },
            None => None,
        }
    };

    // 作品
    let mut games_json: Vec<Value> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut stats_games: Vec<GameRow> = Vec::new();
    for g in &raw_games {
        let bind = state.store.game_vn(&g.name).cloned();
        let vn = bind.as_ref().and_then(|b| state.store.cached_vn(&b.vn_id).cloned());
        let cover = vn.as_ref().and_then(|v| {
            let key = format!("vn_{}", v.id);
            // URL 带文件 mtime：本地换封面后同一 URL 命中浏览器缓存会显示旧图，加版本号破缓存
            state.store.find_image(&key).map(|p| {
                let ver = fs::metadata(&p)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                format!("{}?v={}", img_url(&key), ver)
            })
        });
        if bind.is_some() && vn.is_none() {
            pending.push(bind.as_ref().unwrap().vn_id.clone());
        }
        games_json.push(json!({
            "row": g.row,
            "seq": g.seq,
            "name": g.name,
            "scores": g.scores,
            "adjust": g.adjust,
            "note": g.note,
            "total": g.total,
            "totalCalc": g.total_calc,
            "formula": g.formula,
            "vnId": bind.as_ref().map(|b| b.vn_id.clone()),
            "vnSource": bind.as_ref().and_then(|b| b.source.clone()),
            "vn": vn.as_ref().map(vn_summary),
            "vnPending": bind.is_some() && vn.is_none(),
            "cover": cover,
        }));
        stats_games.push(GameRow {
            name: g.name.clone(),
            total: g.total,
            vn_id: bind.map(|b| b.vn_id),
        });
    }
    // 作品索引（名字 / VNDB ID），系列成员靠它在作品库里认作品
    let mut game_index: Vec<(String, Option<String>)> = Vec::new();
    for g in &games_json {
        game_index.push((
            g["name"].as_str().unwrap_or("").to_string(),
            g["vnId"].as_str().map(|s| s.to_string()),
        ));
    }

    // 最喜爱女主
    let mut favs_json: Vec<Value> = Vec::new();
    let mut stats_favs: Vec<FavRow> = Vec::new();
    let mut fav_hashes: std::collections::HashSet<u64> = std::collections::HashSet::new();
    // 图片内容哈希 → VNDB 角色 ID：图墙只有 DISPIMG 图片没有角色 ID，
    // 靠这张表把「同一角色的同一张立绘」认出来（去重用）。
    let mut char_of_hash: HashMap<u64, String> = HashMap::new();
    // 图墙分区 → 图片哈希：给「发色」兜底（种子缓存里很多角色只有 hair 标签数组，hair_color 是空的）
    let mut wall_hair_of_hash: HashMap<u64, String> = HashMap::new();
    for r in &raw_wall {
        for it in &r.items {
            if let Some(b) = x.image_bytes_by_id(&it.image_id) {
                wall_hair_of_hash
                    .entry(hash_bytes(&b))
                    .or_insert(r.label.clone());
            }
        }
    }
    for f in &raw_favs {
        let bind = state.store.favorite(&f.title, &f.char_name).cloned();
        let vn = bind
            .as_ref()
            .and_then(|b| state.store.cached_vn(&b.vn_id).cloned());
        let ch = vn.as_ref().and_then(|v| {
            bind.as_ref().and_then(|b| v.characters.iter().find(|c| c.id == b.char_id).cloned())
        });
        let va = match (&vn, &bind) {
            (Some(v), Some(b)) => v.va.get(&b.char_id).cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        // 发色优先级：①图墙里用户自己的分区（用户可改判，最贴合"发色统计"）
        //             ②VNDB 发色标签 ③VNDB hair 标签数组映射（老缓存只有这个）
        let mut hair_color: Option<String> = {
            let mut hs: Vec<u64> = Vec::new();
            if let Some(id) = &f.image_id {
                if let Some(b) = x.image_bytes_by_id(id) {
                    hs.push(hash_bytes(&b));
                }
            }
            if let Some(cid) = bind.as_ref().map(|b| b.char_id.clone()) {
                if let Some(p) = state.store.find_image(&format!("char_{cid}")) {
                    if let Ok(b) = fs::read(p) {
                        hs.push(hash_bytes(&b));
                    }
                }
            }
            hs.iter().find_map(|h| wall_hair_of_hash.get(h).cloned())
        };
        if hair_color.is_none() {
            hair_color = ch
                .as_ref()
                .and_then(|c| c.hair_color.clone().filter(|s| !s.trim().is_empty()))
                .or_else(|| ch.as_ref().and_then(|c| crate::vndb::hair_color_of(&c.hair)));
        }
        let cell_img = f
            .image_id
            .as_ref()
            .and_then(|id| save_cell_image(id, &state.store, &x));
        // 收集最爱女主的立绘哈希（单元格图优先，其次 VNDB 缓存图），用于图墙绿色描边
        if let Some(id) = &f.image_id {
            if let Some(b) = x.image_bytes_by_id(id) {
                let h = hash_bytes(&b);
                fav_hashes.insert(h);
                if let Some(cid) = bind.as_ref().map(|b| b.char_id.clone()) {
                    char_of_hash.entry(h).or_insert(cid);
                }
            }
        }
        if let Some(cid) = bind.as_ref().map(|b| b.char_id.clone()) {
            if let Some(p) = state.store.find_image(&format!("char_{cid}")) {
                if let Ok(b) = fs::read(p) {
                    let h = hash_bytes(&b);
                    fav_hashes.insert(h);
                    char_of_hash.entry(h).or_insert(cid);
                }
            }
        }
        let char_img = ch.as_ref().and_then(|c| {
            let key = format!("char_{}", c.id);
            if state.store.find_image(&key).is_some() {
                Some(img_url(&key))
            } else {
                c.image.as_ref().map(|_| img_url(&key))
            }
        });
        favs_json.push(json!({
            "index": f.index,
            "titleRow": f.title_row,
            "titleCol": f.title_col,
            "title": f.title,
            "imageRow": f.image_row,
            "imageCol": f.image_col,
            "nameCol": f.name_col,
            "charName": f.char_name,
            "charId": bind.as_ref().map(|b| b.char_id.clone()),
            "vnId": bind.as_ref().map(|b| b.vn_id.clone()),
            "vnSource": bind.as_ref().and_then(|b| b.source.clone()),
            "displayName": bind
                .as_ref()
                .and_then(|b| b.display_name.clone())
                .unwrap_or_else(|| f.char_name.clone()),
            "vnTitle": vn.as_ref().map(|v| v.title.clone()),
            "va": va.iter().map(|s| json!({"id": s.id, "name": s.name, "original": s.original})).collect::<Vec<_>>(),
            "chObj": ch.as_ref().map(|c| json!({"id": c.id, "hairColor": hair_color.clone(), "image": c.image})),
            "hairColor": hair_color,
            "img": cell_img.or(char_img),
        }));
        stats_favs.push(FavRow {
            title: f.title.clone(),
            char_name: f.char_name.clone(),
            vn_id: bind.as_ref().map(|b| b.vn_id.clone()),
            char_id: bind.as_ref().map(|b| b.char_id.clone()),
            display_name: bind.and_then(|b| b.display_name),
        });
    }

    // 角色 ID → 表 2 卡片里的立绘 URL（系列女主优先用角色缓存图，没有就退回卡片图，避免坏图）
    let mut fav_img_by_char: HashMap<String, String> = HashMap::new();
    for f in &favs_json {
        if let (Some(cid), Some(img)) = (f["charId"].as_str(), f["img"].as_str()) {
            fav_img_by_char
                .entry(cid.to_string())
                .or_insert_with(|| img.to_string());
        }
    }

    // VNDB 缓存里的角色立绘也登记进哈希→角色表（之前下载过 char_<id> 的都能认出来）
    for vn in state.store.cache.vns.values() {
        for c in &vn.characters {
            if let Some(p) = state.store.find_image(&format!("char_{}", c.id)) {
                if let Ok(b) = fs::read(p) {
                    char_of_hash.entry(hash_bytes(&b)).or_insert(c.id.clone());
                }
            }
        }
    }

    // 图墙（同一角色的重复立绘只保留第一张：显示与统计都按角色算一次）
    let mut wall_json: Vec<Value> = Vec::new();
    let mut wall_rows = 0;
    let mut wall_counts: Vec<(String, usize)> = Vec::new();
    let mut wall_seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut wall_dup_hidden = 0usize;
    for r in &raw_wall {
        let mut items = Vec::new();
        for it in &r.items {
            let bytes = x.image_bytes_by_id(&it.image_id);
            let is_fav = match &bytes {
                Some(b) => fav_hashes.contains(&hash_bytes(b)),
                None => false,
            };
            let dup_key = match &bytes {
                Some(b) => {
                    let h = hash_bytes(b);
                    char_of_hash.get(&h).cloned().unwrap_or_else(|| format!("h:{h}"))
                }
                None => format!("id:{}", it.image_id),
            };
            if !wall_seen.insert(dup_key) {
                wall_dup_hidden += 1;
                continue;
            }
            let url = save_cell_image(&it.image_id, &state.store, &x);
            items.push(json!({
                "col": it.col,
                "colLabel": it.col_label,
                "imageId": it.image_id,
                "img": url,
                "isFav": is_fav,
                "custom": state.store.mapping.wall_custom.contains_key(&it.image_id),
            }));
        }
        wall_rows += 1;
        wall_counts.push((r.label.clone(), items.len()));
        wall_json.push(json!({ "row": r.row, "label": r.label, "items": items }));
    }

    // 发色口径：本地表 3（用户可点图改判）；重复立绘已在上面的循环里去掉
    let stats = build_stats(
        &stats_games,
        &state.store.cache.vns,
        &stats_favs,
        cfg.va_count_all,
        &wall_counts,
    );

    /* ---------------- 系列（第四张表） ---------------- */
    let raw_series = crate::model::parse_series(x, &cfg.sheet_names.series).unwrap_or_default();
    let mut series_json: Vec<Value> = Vec::new();
    // 作品标识（vnId 或 name:xxx）→ 所属系列名
    let mut game_series: HashMap<String, Vec<String>> = HashMap::new();
    let mut series_fav_total = 0usize;
    for s in &raw_series {
        let mut members_json: Vec<Value> = Vec::new();
        for m in &s.members {
            // 先在作品库里认：VNDB ID 优先，其次按表格里的名字
            let mut lib: Option<(String, Option<String>)> = None;
            if let Some(v) = m.vn_id.as_deref().filter(|v| !v.trim().is_empty()) {
                if let Some(g) = game_index.iter().find(|(_, gv)| gv.as_deref() == Some(v)) {
                    lib = Some(g.clone());
                }
            }
            if lib.is_none() && !m.name.trim().is_empty() {
                if let Some(g) = game_index.iter().find(|(n, _)| n.trim() == m.name.trim()) {
                    lib = Some(g.clone());
                }
            }
            let (disp, vn_id, in_library) = match lib {
                Some((n, v)) => (n, v, true),
                None => {
                    // 未入库的作品：只能靠 VNDB 缓存取标题
                    let vn = m.vn_id.as_ref().and_then(|id| state.store.cached_vn(id));
                    let disp = vn
                        .and_then(|v| {
                            v.alttitle
                                .clone()
                                .filter(|x| !x.trim().is_empty())
                                .or_else(|| Some(v.title.clone()))
                        })
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| m.name.clone());
                    (disp, m.vn_id.clone(), false)
                }
            };
            let cover = vn_id.as_ref().and_then(|id| {
                let key = format!("vn_{id}");
                if state.store.find_image(&key).is_some() {
                    Some(img_url(&key))
                } else {
                    None
                }
            });
            let key = vn_id
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| format!("name:{}", disp));
            game_series.entry(key).or_default().push(s.name.clone());
            members_json.push(json!({
                "name": disp,
                "vnId": vn_id,
                "inLibrary": in_library,
                "cover": cover,
            }));
        }

        // 系列最喜爱女主：先用 mapping 里的绑定，找不到再拿成员作品的角色表按名字认
        let mut fav_out: Vec<Value> = Vec::new();
        for fname in &s.favorites {
            let mut vn_id: Option<String> = None;
            let mut char_id: Option<String> = None;
            if let Some(b) = state
                .store
                .series_favorites(&s.name)
                .iter()
                .find(|b| b.display_name.as_deref() == Some(fname.as_str()))
            {
                vn_id = Some(b.vn_id.clone());
                char_id = Some(b.char_id.clone());
            }
            if char_id.is_none() {
                'outer: for m in &s.members {
                    if let Some(v) = m.vn_id.as_ref().and_then(|id| state.store.cached_vn(id)) {
                        for c in &v.characters {
                            if c.display_name() == *fname
                                || c.original.as_deref() == Some(fname.as_str())
                                || c.name.as_deref() == Some(fname.as_str())
                            {
                                vn_id = Some(v.id.clone());
                                char_id = Some(c.id.clone());
                                break 'outer;
                            }
                        }
                    }
                }
            }
            let vn = vn_id.as_ref().and_then(|id| state.store.cached_vn(id));
            let ch = char_id
                .as_ref()
                .and_then(|cid| vn.and_then(|v| v.characters.iter().find(|c| &c.id == cid).cloned()));
            let va = match (vn, &char_id) {
                (Some(v), Some(cid)) => v.va.get(cid).cloned().unwrap_or_default(),
                _ => Vec::new(),
            };
            let img = char_id.as_ref().and_then(|cid| {
                if state.store.find_image(&format!("char_{cid}")).is_some() {
                    Some(img_url(&format!("char_{cid}")))
                } else {
                    fav_img_by_char.get(cid).cloned()
                }
            });
            series_fav_total += 1;
            fav_out.push(json!({
                "name": fname,
                "charId": char_id,
                "vnId": vn_id,
                "img": img,
                "va": va.iter().map(|s| json!({"id": s.id, "name": s.name, "original": s.original})).collect::<Vec<_>>(),
                "hairColor": ch.as_ref().and_then(|c| c.hair_color.clone()),
                "displayName": ch.as_ref().map(|c| c.display_name()).unwrap_or_else(|| fname.clone()),
            }));
        }
        series_json.push(json!({
            "name": s.name,
            "row": s.row,
            "favorites": fav_out,
            "members": members_json,
        }));
    }
    // 每部作品挂上所属系列名（卡片/抽屉上的系列胶囊用）
    for g in games_json.iter_mut() {
        let mut names: Vec<String> = Vec::new();
        if let Some(v) = g["vnId"].as_str() {
            if let Some(x) = game_series.get(v) {
                names.extend(x.iter().cloned());
            }
        }
        let nm = g["name"].as_str().unwrap_or("").to_string();
        if let Some(x) = game_series.get(&format!("name:{nm}")) {
            names.extend(x.iter().cloned());
        }
        names.dedup();
        g["series"] = json!(names);
    }

    /* ---------------- 成就（v2.7.0） ---------------- */
    let dims_meta = weight_meta(&wcfg);
    // 作品 → 最喜爱女主（作品类成就的 "title + 女主" 条件用）
    let mut fav_by_title: HashMap<String, (Option<String>, String)> = HashMap::new();
    let mut fav_by_vn: HashMap<String, (Option<String>, String)> = HashMap::new();
    for f in favs_json.iter() {
        let cid = f["charId"].as_str().map(|s| s.to_string());
        let nm = f["charName"].as_str().unwrap_or("").to_string();
        if let Some(t) = f["title"].as_str() {
            fav_by_title.entry(t.to_string()).or_insert((cid.clone(), nm.clone()));
        }
        if let Some(v) = f["vnId"].as_str() {
            fav_by_vn.entry(v.to_string()).or_insert((cid.clone(), nm.clone()));
        }
    }
    let mut ach_games: Vec<crate::achievements::AchGame> = Vec::new();
    for (rg, gj) in raw_games.iter().zip(games_json.iter()) {
        let vn = gj["vnId"].as_str().and_then(|id| state.store.cached_vn(id));
        let main_female_ids = vn
            .map(|v| {
                v.characters
                    .iter()
                    .filter(|c| crate::stats::is_main_female(c, &v.id))
                    .map(|c| c.id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let developers = vn
            .map(|v| {
                v.developers
                    .iter()
                    .filter(|d| !d.name.trim().is_empty())
                    .map(|d| d.name.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let released_year = vn.and_then(|v| v.released.as_deref()).and_then(|s| {
            let y: String = s.chars().take(4).collect();
            y.parse::<i32>().ok().filter(|v| *v > 1900 && *v < 2200)
        });
        let total = gj["total"].as_f64().or_else(|| gj["totalCalc"].as_f64());
        let no_adj: f64 = dims_meta
            .iter()
            .map(|d| d.coef * rg.scores.get(&d.key).copied().unwrap_or(0.0))
            .sum();
        let note_len = rg.note.as_deref().map(|s| s.chars().count()).unwrap_or(0);
        let series_names: Vec<String> = gj["series"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        let vn_id = gj["vnId"].as_str().map(|s| s.to_string());
        let fav = fav_by_title
            .get(&rg.name)
            .or_else(|| vn_id.as_deref().and_then(|v| fav_by_vn.get(v)));
        let (fav_char_id, fav_name) = match fav {
            Some((c, n)) => (c.clone(), Some(n.clone())),
            None => (None, None),
        };
        ach_games.push(crate::achievements::AchGame {
            name: rg.name.clone(),
            total,
            total_no_adj: (no_adj * 1e6).round() / 1e6,
            adjust: rg.adjust,
            note_len,
            scores: rg.scores.clone(),
            vn_rating: vn.and_then(|v| v.rating),
            released_year,
            developers,
            main_female_ids,
            series: series_names,
            vn_id,
            vn_title: vn.map(|v| v.title.clone()),
            alttitle: vn.and_then(|v| v.alttitle.clone()),
            fav_char_id,
            fav_name,
        });
    }
    let ach_favs: Vec<crate::achievements::AchFav> = favs_json
        .iter()
        .map(|f| crate::achievements::AchFav {
            char_id: f["charId"].as_str().map(|s| s.to_string()),
            va: f["va"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| {
                            Some((
                                x["id"].as_str()?.to_string(),
                                x["original"]
                                    .as_str()
                                    .or_else(|| x["name"].as_str())
                                    .unwrap_or("")
                                    .to_string(),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            hair: f["hairColor"]
                .as_str()
                .or_else(|| f["chObj"]["hairColor"].as_str())
                .map(|s| s.to_string()),
        })
        .collect();
    let ach_series: Vec<crate::achievements::AchSeries> = series_json
        .iter()
        .map(|s| crate::achievements::AchSeries {
            name: s["name"].as_str().unwrap_or("").to_string(),
            member_count: s["members"].as_array().map(|a| a.len()).unwrap_or(0),
            favorite_char_ids: s["favorites"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|f| f["charId"].as_str().map(|x| x.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect();
    let ach_dims: Vec<crate::achievements::AchDim> = dims_meta
        .iter()
        .map(|d| crate::achievements::AchDim {
            key: d.key.clone(),
            coef: d.coef,
            scale: d.scale,
            weight: d.weight,
        })
        .collect();
    let ach_data = crate::achievements::AchData {
        games: ach_games,
        favorites: ach_favs,
        series: ach_series,
        va_count: stats["summary"]["vaCount"].as_u64().unwrap_or(0) as usize,
        dims: ach_dims,
    };
    let ach_now = now_ms();
    let mut ach_state = state.store.achievements.clone();
    let ach_eval = if cfg.achievements_enabled {
        let ev = crate::achievements::evaluate(&ach_data, &mut ach_state, ach_now);
        if ev.changed {
            state.store.achievements = ach_state;
            state.store.save_achievements();
        }
        ev
    } else {
        crate::achievements::AchEval {
            items: crate::achievements::view_items(&ach_data, &ach_state),
            unlocks: Vec::new(),
            summary: None,
            changed: false,
        }
    };

    let used_slots = raw_favs.len();
    let meta = weight_meta(&wcfg);
    let model = json!({
        "meta": {
            "xlsxPath": xlsx_path,
            "loadedAt": now_ms(),
            "elapsedMs": t0.elapsed().as_millis() as u64,
            "sheetNames": [cfg.sheet_names.games, cfg.sheet_names.favorites, cfg.sheet_names.wall, cfg.sheet_names.series],
            "pendingVns": pending.len(),
            "isLocked": is_locked(&cfg.xlsx_path),
            "imagesNeeded": needed,
            "imagesMissing": missing,
            "wallDuplicateHidden": wall_dup_hidden,
            "backupCount": state.store.list_backups().len(),
        },
        "weights": meta,
        "dims": meta.iter().map(|d| json!({
            "key": d.key, "label": d.label, "col": d.col,
            "weight": d.weight, "scale": d.scale, "coef": d.coef,
            "max": if d.scale >= 10.0 { 10 } else { 5 },
        })).collect::<Vec<_>>(),
        "scales": cfg.scales,
        "weightSum": meta.iter().filter(|d| d.weight > 0.0).map(|d| d.weight).sum::<f64>(),
        "games": games_json,
        "favorites": favs_json,
        "wall": { "rows": wall_json },
        "series": series_json,
        "seriesEnabled": cfg.series_enabled,
        "seriesFavMulti": cfg.series_fav_multi,
        "seriesFavCount": series_fav_total,
        "achievements": {
            "enabled": cfg.achievements_enabled,
            "toast": cfg.achievement_toast,
            "items": ach_eval.items,
            "unlocks": ach_eval.unlocks,
            "summary": ach_eval.summary.map(|count| json!({ "count": count, "at": ach_now })),
        },
        "stats": stats,
        "pendingWrites": state.pending_edits,
        "autoWrite": cfg.auto_write,
        "profile": { "name": state.store.profile.name, "avatar": state.store.profile.avatar },
        "hairColors": crate::model::HAIR_ROWS,
        "favSlots": 40usize.saturating_sub(used_slots),
        "wallRows": wall_rows,
    });
    state.model = Some(model.clone());
    Ok(model)
}

/* ------------------------------------------------------------------ */
/* 写回编排：备份 → 补丁 → 自检 → 原子替换                              */
/* ------------------------------------------------------------------ */

pub fn commit<F>(state: &mut AppState, mutator: F) -> Result<(Value, Option<PathBuf>, Value), String>
where
    F: FnOnce(&mut Patcher) -> Result<Value, String>,
{
    // 延迟写入模式：改动只落在内存里的这张表上，等用户点"写入本地"或退出程序再落盘
    if !state.store.config.auto_write {
        let p = state.store.config.xlsx_path.clone();
        if !Path::new(&p).exists() {
            return Err(format!("找不到表格文件：{p}"));
        }
        eprintln!("[defer] 进入延迟分支");
        let cfg = state.store.config.weights_cfg();
        let mut patcher = match state.pending.take() {
            Some(prev) => prev,
            None => {
                let mut np = Patcher::open(&p, cfg)?;
                if np.migrate_layout()? {
                    np.apply_weight_config()?;
                }
                np
            }
        };
        eprintln!("[defer] 开始改内存表");
        let result = mutator(&mut patcher)?;
        // 计数要在建模型之前加，否则返回给前端的 pendingWrites 是旧值
        state.pending_edits += 1;
        eprintln!("[defer] 改完，开始建模型");
        let model = build_model_with(state, patcher.x_ref())?;
        eprintln!("[defer] 模型建好");
        state.pending = Some(patcher);
        return Ok((result, None, model));
    }
    let p = state.store.config.xlsx_path.clone();
    if !Path::new(&p).exists() {
        return Err(format!("找不到表格文件：{p}"));
    }
    if is_locked(&p) {
        return Err("表格正在 WPS/Excel 中打开，请先保存并关闭后再试（检测到临时锁文件）".into());
    }
    // 预检只作为提示，不再阻断：即使原表现在覆盖不了，也先把改好的副本做出来，别让编辑白费
    let writable_now = file_writable(&p);
    if let Err(e) = &writable_now {
        eprintln!("[commit] 原表当前不可写（{e}），将生成副本");
    }
    let backup = state.store.backup(Path::new(&p));
    let cfg = state.store.config.weights_cfg();
    let mut patcher = Patcher::open(&p, cfg)?;
    let result = mutator(&mut patcher)?;

    // 临时文件：优先同目录（保证同盘原子替换）；不可写时退到数据目录
    let stamp = std::process::id();
    let same_dir = format!("{p}.{stamp}.sanasta-tmp");
    let fallback = state.store.dir.join(format!("patch-{stamp}.xlsx"));
    eprintln!("[commit] 目标={p} 临时={same_dir}");
    let mut tmp_path = PathBuf::from(&same_dir);
    let mut saved = patcher.save_clean(&same_dir).is_ok();
    if !saved {
        eprintln!("[commit] 同目录不可写，改写到 {:?}", fallback);
        saved = patcher.save_clean(&fallback.to_string_lossy()).is_ok();
        if saved {
            tmp_path = fallback.clone();
        }
    }
    if !saved {
        let hint = state.store.dir.join("last-write-error.txt");
        let msg = format!(
            "写临时文件失败（目标目录不可写）。\n表格：{p}\n临时：{same_dir}\n备用：{}\n请确认该目录可写、表格未被 WPS 独占，或到设置里换一个表格位置。",
            fallback.display()
        );
        let _ = fs::write(&hint, format!("[{}]\n{msg}\n", chrono::Local::now().to_rfc3339()));
        return Err(msg);
    }
    eprintln!("[commit] 临时文件已写 {:?} 大小 {}", tmp_path, fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(0));

    // 自检：能重新解析
    match Xlsx::open(&tmp_path.to_string_lossy()) {
        Ok(x) => {
            if let Err(e) = crate::model::parse_games(&x, &state.store.config.sheet_names.games, &{
                let mut c = state.store.config.weights_cfg();
                c.layout_v2 = crate::model::detect_layout_v2(&x, &state.store.config.sheet_names.games);
                c
            }) {
                let _ = fs::remove_file(&tmp_path);
                return Err(format!("写回自检失败，已放弃修改：{e}"));
            }
            // 系列表是 v2.6 新增的部件（workbook.xml / rels / content-types 都改过），
            // 能读出来才说明这张新加的表没把整个文件弄坏
            if x.sheet_part(crate::patcher::SHEET_SERIES).is_some() {
                if let Err(e) = x.read_sheet(crate::patcher::SHEET_SERIES) {
                    let _ = fs::remove_file(&tmp_path);
                    return Err(format!("写回自检失败（系列表读不出）：{e}"));
                }
            }
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("写回自检失败，已放弃修改：{e}"));
        }
    }

    // 覆盖原文件：copy → rename（原子替换）→ 删后重写
    let mut write_err = String::new();
    let mut done = false;
    for attempt in 0..3 {
        let r: std::io::Result<()> = match attempt {
            0 => fs::copy(&tmp_path, &p).map(|_| ()),
            1 => fs::rename(&tmp_path, &p).map(|_| ()),
            _ => {
                let _ = fs::remove_file(&p);
                fs::copy(&tmp_path, &p).map(|_| ())
            }
        };
        match r {
            Ok(_) => {
                done = true;
                break;
            }
            Err(e) => {
                write_err = e.to_string();
                std::thread::sleep(std::time::Duration::from_millis(180));
            }
        }
    }
    if !done {
        // 覆盖失败：把改好的副本留在数据目录，用户可手动替换，编辑不白费
        let keep = state.store.dir.join("评分表.已修改.xlsx");
        let kept = fs::copy(&tmp_path, &keep).is_ok();
        let _ = fs::remove_file(&tmp_path);
        if tmp_path != PathBuf::from(&same_dir) {
            let _ = fs::remove_file(&same_dir);
        }
        let hint = state.store.dir.join("last-write-error.txt");
        let keep_txt = if kept {
            format!("已另存为 {}", keep.display())
        } else {
            "（另存副本也失败了）".to_string()
        };
        let msg = format!(
            "表格写入失败：{write_err}\n目标：{p}\n{keep_txt}\n（关掉 WPS 后可直接用它替换原表）\n可能原因：表格被 WPS 独占、目录只读、杀软拦截。\n若仍失败，把 {} 发给开发者。",
            hint.display()
        );
        let _ = fs::write(&hint, format!("[{}]\n{msg}\n", chrono::Local::now().to_rfc3339()));
        return Err(msg);
    }
    let _ = fs::remove_file(&tmp_path);
    if tmp_path != PathBuf::from(&same_dir) {
        let _ = fs::remove_file(&same_dir);
    }
    state.last_write_at = now_ms();
    let model = build_model(state)?;
    Ok((result, backup, model))
}

fn pick_free_row(model: &Value, sheet: &str) -> Option<u32> {
    let _ = (model, sheet);
    None
}

/* ------------------------------------------------------------------ */
/* 命令                                                               */
/* ------------------------------------------------------------------ */

#[tauri::command]
pub fn app_bootstrap(state: State<'_, Shared>) -> Result<Value, String> {
    // 老表布局迁移（K/L/M → M/N/O）：迁移前强制备份，失败则继续启动
    {
        let (path, cfg, backup_dir) = {
            let g = state.lock().map_err(|e| e.to_string())?;
            (
                g.store.config.xlsx_path.clone(),
                g.store.config.weights_cfg(),
                g.store.backup_dir.clone(),
            )
        };
        if let Err(e) = ensure_layout_migrated(&path, &cfg, Some(&backup_dir)) {
            eprintln!("[layout] 迁移失败（继续启动）: {e}");
        }
    }
    // 图墙重复立绘清理（v2.6）：同一角色随多部作品被追加过多次时只保留第一张。
    // 只在真的发现重复时才写盘（写前自动备份），幂等。
    let mut wall_removed = 0usize;
    {
        let (path, cfg, idx, backup_dir) = {
            let g = state.lock().map_err(|e| e.to_string())?;
            let path = g.store.config.xlsx_path.clone();
            let cfg = g.store.config.weights_cfg();
            let idx = Xlsx::open(&path)
                .map(|x| char_hash_index(&g.store, &x))
                .unwrap_or_default();
            (path, cfg, idx, g.store.backup_dir.clone())
        };
        match ensure_wall_deduped(&path, &cfg, &idx, Some(&backup_dir)) {
            Ok(n) => {
                wall_removed = n;
                if n > 0 {
                    eprintln!("[wall] 已清理重复立绘 {n} 张");
                }
            }
            Err(e) => eprintln!("[wall] 去重失败（继续启动）: {e}"),
        }
    }
    let st = state.lock().map_err(|e| e.to_string())?;
    let cfg = st.store.config.clone();
    Ok(json!({
        "config": cfg,
        "dataDir": st.store.dir.to_string_lossy(),
        "backupDir": st.store.backup_dir.to_string_lossy(),
        "xlsxPath": cfg.xlsx_path,
        "xlsxExists": Path::new(&cfg.xlsx_path).exists(),
        "isLocked": is_locked(&cfg.xlsx_path),
        "profile": { "name": st.store.profile.name, "avatar": st.store.profile.avatar },
        "exportDir": export_root(cfg.export_dir.as_deref()).to_string_lossy(),
        "version": APP_VERSION,
        "wallDuplicateRemoved": wall_removed,
    }))
}

#[tauri::command]
pub fn model_load(state: State<'_, Shared>) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    build_model(&mut st)
}

#[tauri::command]
pub async fn model_ensure(state: State<'_, Shared>) -> Result<Value, String> {
    // 1) 补齐缺失的 VN
    let (missing_ids, covers) = {
        let st = state.lock().map_err(|e| e.to_string())?;
        let model = st.model.clone().ok_or("模型尚未加载")?;
        let mut missing = Vec::new();
        if let Some(games) = model["games"].as_array() {
            for g in games {
                if let Some(vn_id) = g["vnId"].as_str() {
                    if st.store.cached_vn(vn_id).is_none() {
                        missing.push(vn_id.to_string());
                    }
                }
            }
        }
        let mut covers = Vec::new();
        for (id, vn) in st.store.cache.vns.iter() {
            if let Some(thumb) = &vn.thumb {
                if st.store.find_image(&format!("vn_{id}")).is_none() {
                    covers.push((id.clone(), thumb.clone()));
                }
            }
        }
        (missing, covers)
    };
    for id in missing_ids {
        if let Ok(vn) = vndb::fetch_vn_full(&id).await {
            let mut st = state.lock().map_err(|e| e.to_string())?;
            st.store.put_vn(vn);
        }
    }
    for (id, thumb) in covers {
        if let Ok(bytes) = vndb::download_image(&thumb).await {
            let st = state.lock().map_err(|e| e.to_string())?;
            let _ = st.store.save_image(&format!("vn_{id}"), &bytes);
        }
    }
    let mut st = state.lock().map_err(|e| e.to_string())?;
    build_model(&mut st)
}

#[tauri::command]
pub fn config_set(
    state: State<'_, Shared>,
    va_count_all: Option<bool>,
    xlsx_path: Option<String>,
    page_size: Option<u32>,
    name_prefer: Option<String>,
    title_from: Option<String>,
    export_dir: Option<String>,
    click_outside_close: Option<bool>,
    open_export_dir: Option<bool>,
    auto_write: Option<bool>,
    close_action: Option<String>,
    series_enabled: Option<bool>,
    series_fav_multi: Option<bool>,
    achievements_enabled: Option<bool>,
    achievement_toast: Option<String>,
    chart_export_full: Option<bool>,
    sum_sheet_columns: Option<String>,
    ui_beautify: Option<bool>,
    backup_keep: Option<u32>,
) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    if let Some(v) = backup_keep {
        // 0=不备份；10/20/30=保留份数；32767=无上限（旧版用 1000000，兼容映射）
        let v = if v >= 1_000_000 { 32767 } else { v };
        if matches!(v, 0 | 10 | 20 | 30 | 32767) {
            st.store.config.backup_keep = v;
            st.store.config.backup_keep_custom = true;
        }
    }
    if let Some(v) = xlsx_path {
        st.store.config.xlsx_path = v;
    }
    if let Some(v) = va_count_all {
        st.store.config.va_count_all = v;
    }
    if let Some(v) = page_size {
        st.store.config.page_size = v.max(3);
    }
    if let Some(v) = name_prefer {
        st.store.config.name_prefer = if v == "romaji" { "romaji".into() } else { "original".into() };
    }
    if let Some(v) = title_from {
        st.store.config.title_from = if v == "original" { "original".into() } else { "input".into() };
    }
    if let Some(v) = export_dir {
        st.store.config.export_dir = if v.trim().is_empty() { None } else { Some(v.trim().to_string()) };
    }
    if let Some(v) = click_outside_close {
        st.store.config.click_outside_close = v;
    }
    if let Some(v) = open_export_dir {
        st.store.config.open_export_dir = v;
    }
    if let Some(v) = close_action {
        st.store.config.close_action = if v == "tray" { "tray".into() } else { "exit".into() };
    }
    if let Some(v) = auto_write {
        // 从"延迟写入"切回"自动写回"时，先把还挂着的改动落盘，避免丢失
        if v && !st.store.config.auto_write {
            let _ = flush_pending(&mut st);
        }
        st.store.config.auto_write = v;
    }
    if let Some(v) = series_enabled {
        st.store.config.series_enabled = v;
    }
    if let Some(v) = series_fav_multi {
        st.store.config.series_fav_multi = v;
    }
    if let Some(v) = achievements_enabled {
        st.store.config.achievements_enabled = v;
    }
    if let Some(v) = achievement_toast {
        st.store.config.achievement_toast = match v.as_str() {
            "off" | "3s" | "5s" | "10s" | "manual" => v,
            _ => "5s".into(),
        };
    }
    if let Some(v) = chart_export_full {
        st.store.config.chart_export_full = v;
    }
    if let Some(v) = sum_sheet_columns {
        st.store.config.sum_sheet_columns = if v == "2" { "2".into() } else { "1".into() };
    }
    if let Some(v) = ui_beautify {
        st.store.config.ui_beautify = v;
    }
    st.store.save_config();
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "model": model }))
}

#[tauri::command]
pub fn config_weights(state: State<'_, Shared>, weights: Value, scales: Value) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let dims = st.store.config.weights_cfg().dim_list();
    for d in dims {
        let key = d.key.as_str();
        if let Some(v) = weights.get(key).and_then(|v| v.as_f64()) {
            st.store.config.weights.insert(key.to_string(), (v * 100.0).round() / 100.0);
        }
        let s = scales.get(key).and_then(|v| v.as_f64()).unwrap_or(5.0);
        st.store.config.scales.insert(key.to_string(), if s == 10.0 { 10.0 } else { 5.0 });
    }
    st.store.save_config();
    let (result, _backup, model) = commit(&mut st, |p| Ok(json!(p.apply_weight_config()?)))?;
    Ok(json!({ "ok": true, "result": result, "model": model }))
}

#[tauri::command]
pub async fn vndb_search(query: String, limit: Option<u32>) -> Result<Value, String> {
    let rows = vndb::search_vn(&query, limit.unwrap_or(12)).await?;
    Ok(Value::Array(rows))
}

#[tauri::command]
pub async fn vndb_vn(state: State<'_, Shared>, vn_id: String, force: Option<bool>) -> Result<Value, String> {
    if force != Some(true) {
        let st = state.lock().map_err(|e| e.to_string())?;
        if let Some(vn) = st.store.cached_vn(&vn_id) {
            return Ok(serde_json::to_value(vn).unwrap_or(Value::Null));
        }
    }
    let vn = vndb::fetch_vn_full(&vn_id).await?;
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store.put_vn(vn.clone());
    Ok(serde_json::to_value(vn).unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn vndb_primary_female(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    vn_id: String,
) -> Result<Value, String> {
    let cached = {
        let st = state.lock().map_err(|e| e.to_string())?;
        st.store.cached_vn(&vn_id).cloned()
    };
    let vn = match cached {
        Some(v) => v,
        None => {
            let v = vndb::fetch_vn_full(&vn_id).await?;
            let mut st = state.lock().map_err(|e| e.to_string())?;
            st.store.put_vn(v.clone());
            v
        }
    };
    // 已缓存 → 本地 galimg URL（快且离线可用）；未缓存 → 先给 VNDB 直链，同时后台下载进缓存
    let mut to_cache: Vec<(String, String)> = Vec::new();
    let mut out = Vec::new();
    for c in &vn.characters {
        if !crate::stats::is_main_female(c, &vn.id) {
            continue;
        }
        let va = vn.va.get(&c.id).cloned().unwrap_or_default();
        let key = format!("char_{}", c.id);
        let has = { state.lock().map(|s| s.store.find_image(&key).is_some()).unwrap_or(false) };
        let img = match (&c.image, has) {
            (Some(_), true) => Some(img_url(&key)),
            (Some(url), false) => {
                to_cache.push((key.clone(), url.clone()));
                Some(url.clone())
            }
            (None, _) => None,
        };
        out.push(json!({
            "id": c.id,
            "name": c.name,
            "original": c.original,
            "displayName": c.display_name(),
            "aliases": c.aliases,
            "hair": c.hair,
            "hairColor": c.hair_color,
            "va": va.iter().map(|s| json!({"id": s.id, "name": s.name, "original": s.original})).collect::<Vec<_>>(),
            "image": c.image,
            "img": img,
            "role": crate::stats::role_in_vn(c, &vn.id),
        }));
    }
    // 后台把没缓存的立绘拉下来，下次打开就走本地缓存
    if !to_cache.is_empty() {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            for (key, url) in to_cache {
                if let Ok(bytes) = vndb::download_image(&url).await {
                    if let Some(st) = handle.try_state::<Shared>() {
                        if let Ok(g) = st.lock() {
                            let _ = g.store.save_image(&key, &bytes);
                        }
                    }
                }
            }
        });
    }
    Ok(Value::Array(out))
}

#[tauri::command]
pub async fn vndb_search_character(query: String) -> Result<Value, String> {
    Ok(Value::Array(vndb::search_character(&query).await?))
}

#[tauri::command]
pub async fn vndb_character(char_id: String) -> Result<Value, String> {
    vndb::fetch_character_vns(&char_id).await
}

#[tauri::command]
pub async fn img_ensure(state: State<'_, Shared>, url: String, key: String) -> Result<Value, String> {
    {
        let st = state.lock().map_err(|e| e.to_string())?;
        if st.store.find_image(&key).is_some() {
            return Ok(json!(img_url(&key)));
        }
    }
    let bytes = vndb::download_image(&url).await?;
    let st = state.lock().map_err(|e| e.to_string())?;
    st.store.save_image(&key, &bytes)?;
    Ok(json!(img_url(&key)))
}

#[tauri::command]
pub async fn mapping_bind_game(state: State<'_, Shared>, name: String, vn_id: String) -> Result<Value, String> {
    let vn = vndb::fetch_vn_full(&vn_id).await?;
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store.put_vn(vn);
    st.store.set_game_vn(&name, &vn_id, "manual");
    build_model(&mut st)
}

#[tauri::command]
pub async fn mapping_bind_favorite(
    state: State<'_, Shared>,
    title: String,
    char_name: String,
    vn_id: Option<String>,
    char_id: String,
    display_name: Option<String>,
) -> Result<Value, String> {
    let mut vn = vn_id.unwrap_or_default();
    if vn.is_empty() {
        let info = vndb::fetch_character_vns(&char_id).await?;
        let vns = info["vns"].as_array().cloned().unwrap_or_default();
        let main = vns
            .iter()
            .find(|v| matches!(v["role"].as_str(), Some("main") | Some("primary")))
            .or_else(|| vns.first())
            .ok_or("该角色没有关联作品")?;
        vn = main["id"].as_str().unwrap_or("").to_string();
    }
    // 只在同步作用域里持锁
    let need = {
        let st = state.lock().map_err(|e| e.to_string())?;
        st.store.cached_vn(&vn).is_none()
    };
    if need {
        let full = vndb::fetch_vn_full(&vn).await?;
        let mut st = state.lock().map_err(|e| e.to_string())?;
        st.store.put_vn(full);
    }
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store.set_favorite(
        &title,
        &char_name,
        &vn,
        &char_id,
        display_name.as_deref().unwrap_or(&char_name),
        "manual",
    );
    build_model(&mut st)
}

#[tauri::command]
pub fn game_save(
    state: State<'_, Shared>,
    row: u32,
    scores: Value,
    adjust: f64,
    note: Option<String>,
) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let cfg = st.store.config.weights_cfg();
    let games = {
        let model = st.model.clone().ok_or("模型尚未加载")?;
        model["games"].as_array().cloned().unwrap_or_default()
    };
    let g = games
        .iter()
        .find(|g| g["row"].as_u64() == Some(row as u64))
        .cloned()
        .ok_or(format!("找不到第 {row} 行"))?;
    let mut sc: HashMap<String, f64> = HashMap::new();
    // 注意：这里绝不能再 state.lock()——上面已经持有 st，std 的 Mutex 不可重入，
    // 二次加锁会让命令永久阻塞（表现为界面卡死、invoke 永不返回）。
    let dims = st.store.config.weights_cfg().dim_list();
    for d in dims {
        let key = d.key.as_str();
        if let Some(v) = scores.get(key).and_then(|v| v.as_f64()) {
            sc.insert(key.to_string(), v);
        }
    }
    let name = g["name"].as_str().unwrap_or("").to_string();
    let game = Game {
        row,
        seq: g["seq"].as_f64().unwrap_or(0.0),
        name,
        note: g["note"].as_str().map(|s| s.to_string()),
        scores: sc.clone(),
        adjust,
        total: g["total"].as_f64(),
        total_calc: compute_total(&sc, adjust, &cfg),
        formula: g["formula"].as_str().map(|s| s.to_string()),
    };
    let note_for_patch = note.clone();
    let (result, backup, model) = commit(&mut st, move |p| {
        let total = p.set_game_scores(&game, &sc, adjust)?;
        if let Some(n) = note_for_patch.as_deref() {
            p.set_game_note(row, n)?;
        }
        Ok(json!({ "row": row, "total": total }))
    })?;
    Ok(json!({ "ok": true, "backup": backup.map(|b| b.to_string_lossy().to_string()), "result": result, "model": model }))
}

#[tauri::command]
pub async fn game_create(
    state: State<'_, Shared>,
    name: String,
    scores: Value,
    adjust: Option<f64>,
    vn_id: Option<String>,
    favorite_char_id: Option<String>,
    add_wall: Option<bool>,
    series_name: Option<String>,
    cover_data_url: Option<String>,
    note: Option<String>,
) -> Result<Value, String> {
    let t_all = std::time::Instant::now();
    let nm = name.trim().to_string();
    if nm.is_empty() {
        return Err("作品名不能为空".into());
    }
    let mut sc: HashMap<String, f64> = HashMap::new();
    let dims = state.lock().map_err(|e| e.to_string())?.store.config.weights_cfg().dim_list();
    for d in dims {
        let key = d.key.as_str();
        if let Some(v) = scores.get(key).and_then(|v| v.as_f64()) {
            sc.insert(key.to_string(), v);
        }
    }
    let adjust = adjust.unwrap_or(0.0);

    // ---- await 阶段（不持锁）：抓 VN / 立绘 / 图墙图片 ----
    let mut vn: Option<Vn> = None;
    if let Some(id) = &vn_id {
        let t_vn = std::time::Instant::now();
        vn = Some(vndb::fetch_vn_full(id).await?);
        eprintln!("[create] 抓 VNDB 资料 {} ms", t_vn.elapsed().as_millis());
    }
    let mut fav_char: Option<crate::store::Char> = None;
    let mut fav_img: Option<Vec<u8>> = None;
    if let (Some(v), Some(cid)) = (&vn, &favorite_char_id) {
        if let Some(c) = v.characters.iter().find(|c| &c.id == cid).cloned() {
            if let Some(url) = c.image.clone() {
                if let Ok(b) = vndb::download_image(&url).await {
                    fav_img = Some(b);
                }
            }
            fav_char = Some(c);
        }
    }
    let t_dl = std::time::Instant::now();
    let mut wall_groups: Vec<(String, Vec<(Vec<u8>, String, u32, u32)>)> = Vec::new();
    if add_wall.unwrap_or(false) {
        if let Some(v) = &vn {
            // 收集需要下载的立绘，然后并发下载（串行 8 张会拖到十几秒）
            let mut jobs: Vec<(String, String, String)> = Vec::new();
            for c in &v.characters {
                if !crate::stats::is_main_female(c, &v.id) {
                    continue;
                }
                if let (Some(url), Some(color)) = (c.image.clone(), c.hair_color.clone()) {
                    jobs.push((url, color, c.display_name()));
                }
            }
            let mut set = tokio::task::JoinSet::new();
            for (url, color, disp) in jobs {
                set.spawn(async move {
                    let bytes = vndb::download_image(&url).await.ok();
                    (bytes, color, disp)
                });
            }
            while let Some(joined) = set.join_next().await {
                let Ok((Some(b), color, disp)) = joined else { continue };
                let (w, h) = crate::zipxlsx::image_size(&b);
                let leaf = if color == "灰棕" { "灰/棕".to_string() } else { color };
                match wall_groups.iter_mut().find(|(k, _)| k == &leaf) {
                    Some((_, v2)) => v2.push((b, disp, w, h)),
                    None => wall_groups.push((leaf, vec![(b, disp, w, h)])),
                }
            }
        }
    }
    eprintln!(
        "[create] 立绘并行下载 {} 张 用时 {} ms",
        wall_groups.iter().map(|(_, v2)| v2.len()).sum::<usize>(),
        t_dl.elapsed().as_millis()
    );

    // ---- 同步写回阶段（作用域内持锁，结束即释放）----
    let t_write = std::time::Instant::now();
    // 封面字节：优先用前端搜索时已加载的图；拿不到（或 CORS 拦截）就自己下缩略图，
    // 保证"建完立刻有封面"，不再等 model:ensure / 重启。
    let mut cover_bytes: Option<Vec<u8>> = cover_data_url
        .as_deref()
        .and_then(|u| b64_decode(u.splitn(2, "base64,").nth(1).unwrap_or("")));
    if cover_bytes.is_none() {
        if let Some(v) = &vn {
            if let Some(u) = v.thumb.clone().or_else(|| v.image.clone()) {
                cover_bytes = vndb::download_image(&u).await.ok();
            }
        }
    }
    let (result, model) = {
        let mut st = state.lock().map_err(|e| e.to_string())?;
        if let (Some(v), Some(bytes)) = (&vn, cover_bytes.as_ref()) {
            let key = format!("vn_{}", v.id);
            st.store.remove_image(&key);
            let _ = st.store.save_image(&key, bytes);
        }
        if let Some(v) = &vn {
            st.store.put_vn(v.clone());
            st.store.set_game_vn(&nm, &v.id, "manual");
        }
        if let (Some(v), Some(c)) = (&vn, &fav_char) {
            st.store.set_favorite(&nm, &c.display_name(), &v.id, &c.id, &c.display_name(), "manual");
        }
        let fav_for_patch = fav_char.clone();
        let img_for_patch = fav_img.clone();
        let groups_for_patch = wall_groups.clone();
        let series_for_patch = series_name.clone().filter(|s| !s.trim().is_empty());
        let member_vn = vn.as_ref().map(|v| v.id.clone());
        let note_for_patch = note.clone();
        let (result, _backup, model) = commit(&mut st, move |p| {
            let ng = p.append_game(&nm, &sc, adjust)?;
            if let Some(t) = &note_for_patch {
                if !t.trim().is_empty() {
                    p.set_game_note(ng.row, t)?;
                }
            }
            let mut series_added = false;
            if let Some(sn) = series_for_patch.as_deref() {
                series_added = p.append_series_member(sn, &nm, member_vn.as_deref())?;
            }
            let mut fav_slot: Option<crate::patcher::NewFavorite> = None;
            if let Some(c) = &fav_for_patch {
                let (w, h) = img_for_patch
                    .as_ref()
                    .map(|b| crate::zipxlsx::image_size(b))
                    .unwrap_or((0, 0));
                fav_slot = Some(p.append_favorite_card(
                    &nm,
                    &c.display_name(),
                    img_for_patch.as_deref(),
                    &c.display_name(),
                    w,
                    h,
                )?);
            }
            let mut wall_added = 0usize;
            for (leaf, imgs) in &groups_for_patch {
                wall_added += p.append_wall_images(leaf, imgs)?.len();
            }
            Ok(json!({ "added": ng, "favSlot": fav_slot, "wallAdded": wall_added, "seriesAdded": series_added }))
        })?;
        (result, model)
    };

    // 说明：这里原本会 await "为缓存里所有缺封面的 VN 顺序下载封面"，
    // 缓存被清过或有几十部作品时，新建一部会卡几十秒（用户实测"第一个作品写入极慢"）。
    // 新建流程本身已下载了本作封面，其余缺失封面由各页面按需加载，故不再全量补齐。

    // 复用 commit 里构建好的模型：成就解锁事件只在"状态刚变化"的那一次模型里，
    // 再 build_model 一次会拿到空 unlocks（表现为"成就拿到了但不弹提示"）。
    Ok(json!({
        "ok": true,
        "row": result["added"]["row"],
        "seq": result["added"]["seq"],
        "wallAdded": result["wallAdded"],
        "seriesAdded": result["seriesAdded"],
        "model": model,
    }))
}

#[tauri::command]
pub async fn favorite_create(
    state: State<'_, Shared>,
    title: String,
    char_name: String,
    vn_id: Option<String>,
    char_id: Option<String>,
) -> Result<Value, String> {
    let mut vn = vn_id.unwrap_or_default();
    let mut ch: Option<Value> = None;
    if let Some(cid) = &char_id {
        let info = vndb::fetch_character_vns(cid).await?;
        if vn.is_empty() {
            let vns = info["vns"].as_array().cloned().unwrap_or_default();
            let main = vns
                .iter()
                .find(|v| matches!(v["role"].as_str(), Some("main") | Some("primary")))
                .or_else(|| vns.first())
                .ok_or("该角色没有关联作品")?;
            vn = main["id"].as_str().unwrap_or("").to_string();
        }
        ch = Some(info);
    }
    if !vn.is_empty() {
        let need = {
            let st = state.lock().map_err(|e| e.to_string())?;
            st.store.cached_vn(&vn).is_none()
        };
        if need {
            let full = vndb::fetch_vn_full(&vn).await?;
            let mut st = state.lock().map_err(|e| e.to_string())?;
            st.store.put_vn(full);
        }
    }
    // 名字优先级：渲染层传入（用户在弹窗里确认过的） > VNDB 日文原名 > 英文名
    let disp = if !char_name.trim().is_empty() {
        char_name.clone()
    } else {
        ch.as_ref()
            .map(|c| {
                c["original"]
                    .as_str()
                    .or(c["name"].as_str())
                    .unwrap_or("")
                    .to_string()
            })
            .unwrap_or_default()
    };
    let mut img: Option<Vec<u8>> = None;
    if let Some(url) = ch.as_ref().and_then(|c| c["image"]["url"].as_str()).map(|s| s.to_string()) {
        img = vndb::download_image(&url).await.ok();
    }
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store
        .set_favorite(&title, &disp, &vn, char_id.as_deref().unwrap_or(""), &disp, "manual");
    let img2 = img.clone();
    let disp2 = disp.clone();
    let (result, _backup, model) = commit(&mut st, move |p| {
        let (w, h) = img2.as_ref().map(|b| crate::zipxlsx::image_size(b)).unwrap_or((0, 0));
        let slot = p.append_favorite_card(&title, &disp2, img2.as_deref(), &disp2, w, h)?;
        Ok(serde_json::to_value(slot).unwrap_or(Value::Null))
    })?;
    Ok(json!({ "ok": true, "slot": result, "model": model }))
}

#[tauri::command]
pub fn favorite_rename(state: State<'_, Shared>, index: usize, name: String) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let model = st.model.clone().ok_or("模型尚未加载")?;
    let f = model["favorites"]
        .as_array()
        .and_then(|a| a.iter().find(|f| f["index"].as_u64() == Some(index as u64)))
        .cloned()
        .ok_or("找不到卡片")?;
    let new_name = name.trim().to_string();
    if new_name.is_empty() {
        return Err("女主角名字不能为空".into());
    }
    let title = f["title"].as_str().unwrap_or("").to_string();
    let old_name = f["charName"].as_str().unwrap_or("").to_string();
    if old_name == new_name {
        return Ok(json!({ "ok": true, "model": model }));
    }
    let vn_id = f["vnId"].as_str().unwrap_or("").to_string();
    let char_id = f["charId"].as_str().unwrap_or("").to_string();
    let card = Favorite {
        index,
        title_row: f["titleRow"].as_u64().unwrap_or(1) as u32,
        title_col: f["titleCol"].as_u64().unwrap_or(1) as u32,
        title: title.clone(),
        image_row: f["imageRow"].as_u64().unwrap_or(2) as u32,
        image_col: f["imageCol"].as_u64().unwrap_or(1) as u32,
        name_col: f["nameCol"].as_u64().unwrap_or(2) as u32,
        char_name: old_name.clone(),
        image_id: None,
    };
    // 系列表里引用这位女主时用的显示名（可能和卡片上的名字不完全一致，比如 VNDB 原名带空格）
    let mut series_names: Vec<String> = Vec::new();
    if !char_id.is_empty() {
        for binds in st.store.mapping.series_fav.values() {
            for b in binds {
                if b.char_id == char_id {
                    if let Some(d) = &b.display_name {
                        if !series_names.iter().any(|x| x == d) {
                            series_names.push(d.clone());
                        }
                    }
                }
            }
        }
    }
    if !series_names.iter().any(|x| x == &old_name) {
        series_names.push(old_name.clone());
    }
    let old2 = old_name.clone();
    let new2 = new_name.clone();
    let names_for_patch = series_names.clone();
    let (_r, _b, _m) = commit(&mut st, move |p| {
        p.set_favorite_name(&card, &new2)?;
        // 系列表里同一个女主名也一起换（表里只存显示名，不换就会认不到人）
        for oldn in &names_for_patch {
            p.rename_series_favorite_name(oldn, &new2)?;
        }
        Ok(json!({ "index": index }))
    })?;
    // 映射：卡片键 (作品||旧名) → (作品||新名)，保留 VNDB 绑定
    if let Some(mut bind) = st.store.mapping.favorites.remove(&Store::fav_key(&title, &old2)) {
        bind.display_name = Some(new_name.clone());
        st.store
            .mapping
            .favorites
            .insert(Store::fav_key(&title, &new_name), bind);
    }
    // 系列女主绑定：同一角色同步显示名
    if !char_id.is_empty() {
        for binds in st.store.mapping.series_fav.values_mut() {
            for b in binds.iter_mut() {
                if b.char_id == char_id {
                    b.display_name = Some(new_name.clone());
                }
            }
        }
    }
    st.store.save_mapping();
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "model": model }))
}

#[tauri::command]
pub fn wall_move(state: State<'_, Shared>, image_id: String, to_label: String) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let (result, _b, model) = commit(&mut st, move |p| {
        let moved = p.move_wall_image(&image_id, &to_label)?;
        Ok(json!({ "moved": moved }))
    })?;
    Ok(json!({ "ok": true, "moved": result["moved"], "model": model }))
}

#[tauri::command]
pub async fn wall_append_for_game(state: State<'_, Shared>, vn_id: String) -> Result<Value, String> {
    let vn = {
        let st = state.lock().map_err(|e| e.to_string())?;
        st.store.cached_vn(&vn_id).cloned()
    };
    let vn = match vn {
        Some(v) => v,
        None => vndb::fetch_vn_full(&vn_id).await?,
    };
    let mut groups: Vec<(String, Vec<(Vec<u8>, String, u32, u32)>)> = Vec::new();
    for c in &vn.characters {
        if !crate::stats::is_main_female(c, &vn.id) {
            continue;
        }
        let (Some(url), Some(color)) = (c.image.clone(), c.hair_color.clone()) else { continue };
        if let Ok(b) = vndb::download_image(&url).await {
            let (w, h) = crate::zipxlsx::image_size(&b);
            let leaf = if color == "灰棕" { "灰/棕".to_string() } else { color };
            match groups.iter_mut().find(|(k, _)| k == &leaf) {
                Some((_, v)) => v.push((b, c.display_name(), w, h)),
                None => groups.push((leaf, vec![(b, c.display_name(), w, h)])),
            }
        }
    }
    if groups.is_empty() {
        return Err("该作品没有可用的主线女角色立绘".into());
    }
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let (result, _b, model) = commit(&mut st, move |p| {
        let mut added = 0usize;
        for (leaf, imgs) in &groups {
            added += p.append_wall_images(leaf, imgs)?.len();
        }
        Ok(json!({ "added": added }))
    })?;
    Ok(json!({ "ok": true, "added": result["added"], "model": model }))
}

/* ------------------------------------------------------------------ */
/* 系列（v2.6 新增）                                                    */
/* ------------------------------------------------------------------ */

/// 图片内容哈希 → VNDB 角色 ID：用来在图墙里按「角色」而不是「名字/图片」去重。
/// 两个来源：①表 2 女主卡片里的单元格图 ②缓存里的 char_<id> 立绘。
fn char_hash_index(store: &Store, x: &Xlsx) -> HashMap<u64, String> {
    let mut out: HashMap<u64, String> = HashMap::new();
    let fav_sheet = store.config.sheet_names.favorites.clone();
    if let Ok(favs) = crate::model::parse_favorites(x, &fav_sheet) {
        for f in favs {
            if let Some(id) = f.image_id.as_ref() {
                if let Some(bind) = store.favorite(&f.title, &f.char_name) {
                    if let Some(b) = x.image_bytes_by_id(id) {
                        out.entry(hash_bytes(&b)).or_insert(bind.char_id.clone());
                    }
                }
            }
        }
    }
    for vn in store.cache.vns.values() {
        for c in &vn.characters {
            if let Some(p) = store.find_image(&format!("char_{}", c.id)) {
                if let Ok(b) = fs::read(p) {
                    out.entry(hash_bytes(&b)).or_insert(c.id.clone());
                }
            }
        }
    }
    out
}

/// 整组保存系列（新增 / 改名 / 删成员 / 排序都走这一个命令，前端发全量列表）
#[tauri::command]
pub fn series_save(state: State<'_, Shared>, rows: Value) -> Result<Value, String> {
    let arr = rows.as_array().cloned().unwrap_or_default();
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let mut names: Vec<String> = Vec::new();
    let mut table_rows: Vec<(String, String, String)> = Vec::new();
    let mut fav_binds: Vec<(String, Vec<crate::store::SeriesFavBind>)> = Vec::new();
    for it in &arr {
        let name = it["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() || names.iter().any(|n| n == &name) {
            continue;
        }
        names.push(name.clone());
        let mut fav_names: Vec<String> = Vec::new();
        let mut binds: Vec<crate::store::SeriesFavBind> = Vec::new();
        for f in it["favorites"].as_array().cloned().unwrap_or_default() {
            let n = f["name"].as_str().unwrap_or("").trim().to_string();
            if n.is_empty() || fav_names.iter().any(|x| x == &n) {
                continue;
            }
            fav_names.push(n.clone());
            let cid = f["charId"].as_str().unwrap_or("").trim().to_string();
            if !cid.is_empty() {
                binds.push(crate::store::SeriesFavBind {
                    vn_id: f["vnId"].as_str().unwrap_or("").trim().to_string(),
                    char_id: cid,
                    display_name: Some(n),
                });
            }
        }
        let mut mem_lines: Vec<String> = Vec::new();
        let mut seen_mem: Vec<String> = Vec::new();
        for m in it["members"].as_array().cloned().unwrap_or_default() {
            let vn = m["vnId"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let nm = m["name"].as_str().unwrap_or("").trim().to_string();
            let key = vn.clone().unwrap_or_else(|| format!("n:{nm}"));
            if seen_mem.contains(&key) {
                continue;
            }
            seen_mem.push(key);
            let member = crate::model::SeriesMember { vn_id: vn, name: nm };
            let line = crate::model::format_series_member(&member);
            if !line.trim().is_empty() {
                mem_lines.push(line);
            }
        }
        table_rows.push((name.clone(), fav_names.join("、"), mem_lines.join("\n")));
        fav_binds.push((name, binds));
    }
    // 先更新映射：这样 commit 内部的 build_model 一次就能把系列女主解析出来（少建一次模型）
    for (n, binds) in fav_binds {
        st.store.set_series_favorites(&n, binds);
    }
    st.store.retain_series_favorites(&names);
    let (result, _b, model) = commit(&mut st, move |p| {
        let n = p.write_series(&table_rows)?;
        Ok(json!({ "count": n }))
    })?;
    Ok(json!({ "ok": true, "result": result, "model": model }))
}

/// 把若干作品在表 2 的女主卡片统一改成「系列的最喜爱女主」（单个模式下的"否"分支）
#[tauri::command]
pub async fn series_apply_single_favorite(
    state: State<'_, Shared>,
    series_name: String,
    titles: Vec<String>,
) -> Result<Value, String> {
    // 1) 取系列女主（按表格里的顺序取第一位）
    let (vn_id, char_id, disp) = {
        let st = state.lock().map_err(|e| e.to_string())?;
        let model = st.model.clone().ok_or("模型尚未加载")?;
        let s = model["series"]
            .as_array()
            .and_then(|a| a.iter().find(|s| s["name"].as_str() == Some(series_name.as_str())))
            .cloned()
            .ok_or_else(|| format!("找不到系列「{series_name}」"))?;
        let f = s["favorites"]
            .as_array()
            .and_then(|a| a.first())
            .cloned()
            .ok_or("这个系列还没有设置最喜爱女主")?;
        (
            f["vnId"].as_str().unwrap_or("").to_string(),
            f["charId"].as_str().unwrap_or("").to_string(),
            f["name"].as_str().unwrap_or("").to_string(),
        )
    };
    if char_id.is_empty() || disp.is_empty() {
        return Err("系列女主还没有绑定 VNDB 角色".into());
    }

    // 2) 立绘：缓存优先，其次从 VNDB 下载（await 期间不持锁）
    let mut img: Option<Vec<u8>> = None;
    {
        let st = state.lock().map_err(|e| e.to_string())?;
        if let Some(p) = st.store.find_image(&format!("char_{char_id}")) {
            img = fs::read(p).ok();
        }
    }
    if img.is_none() && !vn_id.is_empty() {
        let cached = {
            let st = state.lock().map_err(|e| e.to_string())?;
            st.store.cached_vn(&vn_id).cloned()
        };
        let vn = match cached {
            Some(v) => Some(v),
            None => vndb::fetch_vn_full(&vn_id).await.ok(),
        };
        if let Some(url) = vn
            .as_ref()
            .and_then(|v| v.characters.iter().find(|c| c.id == char_id))
            .and_then(|c| c.image.clone())
        {
            if let Ok(b) = vndb::download_image(&url).await {
                let st = state.lock().map_err(|e| e.to_string())?;
                let _ = st.store.save_image(&format!("char_{char_id}"), &b);
                img = Some(b);
            }
        }
    }
    let (w, h) = img
        .as_ref()
        .map(|b| crate::zipxlsx::image_size(b))
        .unwrap_or((0, 0));

    // 3) 映射先改成系列女主（commit 内部的 build_model 一次就能解析出来）
    let mut st = state.lock().map_err(|e| e.to_string())?;
    for t in &titles {
        let t = t.trim();
        if t.is_empty() {
            continue;
        }
        let prefix = format!("{t}||");
        let stale: Vec<String> = st
            .store
            .mapping
            .favorites
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        for k in stale {
            st.store.mapping.favorites.remove(&k);
        }
        st.store.set_favorite(t, &disp, &vn_id, &char_id, &disp, "manual");
    }

    // 4) 写回：有卡片就换人，没有就新建
    let img2 = img.clone();
    let disp2 = disp.clone();
    let titles2 = titles.clone();
    let (result, _b, model) = commit(&mut st, move |p| {
        let mut changed = 0usize;
        for t in &titles2 {
            let t = t.trim();
            if t.is_empty() {
                continue;
            }
            let ok = p.set_favorite_card_char(t, &disp2, img2.as_deref(), w, h)?;
            if !ok {
                p.append_favorite_card(t, &disp2, img2.as_deref(), &disp2, w, h)?;
            }
            changed += 1;
        }
        Ok(json!({ "changed": changed }))
    })?;
    Ok(json!({ "ok": true, "changed": result["changed"], "model": model }))
}

/// 清空成就状态并立刻按当前表格数据重新计算（一次新的静默回溯）
#[tauri::command]
pub fn achievements_reset(state: State<'_, Shared>) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store.achievements = crate::achievements::AchState::default();
    st.store.save_achievements();
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "model": model }))
}

/// 清理图墙里重复的立绘（同一角色/同一张图只留第一张）
#[tauri::command]
pub fn wall_dedupe(state: State<'_, Shared>) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let path = st.store.config.xlsx_path.clone();
    let idx = match Xlsx::open(&path) {
        Ok(x) => char_hash_index(&st.store, &x),
        Err(_) => HashMap::new(),
    };
    let (result, _b, model) = commit(&mut st, move |p| {
        Ok(json!({ "removed": p.dedupe_wall(&idx)? }))
    })?;
    Ok(json!({ "ok": true, "removed": result["removed"], "model": model }))
}

#[tauri::command]
pub fn backup_list(state: State<'_, Shared>) -> Result<Value, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    Ok(Value::Array(st.store.list_backups()))
}

#[tauri::command]
pub fn backup_restore(state: State<'_, Shared>, name: String) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let src = st.store.backup_dir.join(&name);
    if !src.exists() {
        return Err(format!("备份不存在：{name}"));
    }
    let p = st.store.config.xlsx_path.clone();
    if is_locked(&p) {
        return Err("表格正在 WPS/Excel 中打开，请先关闭".into());
    }
    let _ = st.store.backup(Path::new(&p));
    fs::copy(&src, &p).map_err(|e| format!("恢复失败: {e}"))?;
    st.last_write_at = now_ms();
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "model": model }))
}

/// 按当前 backup_keep 清理多余的备份（降档时由前端确认后调用）
#[tauri::command]
pub fn backup_prune(state: State<'_, Shared>) -> Result<Value, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    let keep = st.store.config.backup_keep;
    let mut bases: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(rd) = fs::read_dir(&st.store.backup_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some((base, _)) = name.rsplit_once('_') {
                if name.ends_with(".xlsx") {
                    bases.insert(base.to_string());
                }
            }
        }
    }
    for b in bases {
        st.store.prune_backups(&b);
    }
    let left = st.store.list_backups().len();
    Ok(json!({ "ok": true, "keep": keep, "left": left }))
}

/// 清空全部备份（用户在设置里主动点「清理备份文件」）
#[tauri::command]
pub fn backup_clear(state: State<'_, Shared>) -> Result<Value, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    let mut removed = 0usize;
    if let Ok(rd) = fs::read_dir(&st.store.backup_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".xlsx") && fs::remove_file(e.path()).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(json!({ "ok": true, "removed": removed }))
}

#[tauri::command]
pub fn cache_clear(state: State<'_, Shared>) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store.clear_cache();
    Ok(json!({ "ok": true }))
}

/// 用图片哈希反查图墙这张图对应哪个角色（有缓存立绘才能比对）
fn resolve_char_by_image(st: &AppState, image_id: &str) -> Option<(String, String)> {
    let x = Xlsx::open(&st.store.config.xlsx_path).ok()?;
    let bytes = x.image_bytes_by_id(image_id)?;
    let target = hash_bytes(&bytes);
    for vn in st.store.cache.vns.values() {
        for c in &vn.characters {
            if c.image.is_none() {
                continue;
            }
            let Some(p) = st.store.find_image(&format!("char_{}", c.id)) else { continue };
            if let Ok(b) = fs::read(p) {
                if hash_bytes(&b) == target {
                    return Some((c.id.clone(), vn.id.clone()));
                }
            }
        }
    }
    None
}

/// 图墙：本地上传替换某张立绘（会写回表格；原 image_id 记入 mapping 供"还原默认"）
#[tauri::command]
pub async fn wall_replace_image(
    state: State<'_, Shared>,
    image_id: String,
    row: u32,
    col: u32,
    data_url: String,
) -> Result<Value, String> {
    let bytes = b64_decode(data_url.splitn(2, "base64,").nth(1).unwrap_or(""))
        .ok_or("图片解码失败（需要 base64 图片）")?;
    let resolved = {
        let st = state.lock().map_err(|e| e.to_string())?;
        resolve_char_by_image(&st, &image_id)
    };
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let (result, _b, _m) = commit(&mut st, move |p| {
        let id = p.set_wall_cell_image(row, col, &bytes, "自定义立绘")?;
        Ok(json!({ "imageId": id }))
    })?;
    let new_id = result["imageId"].as_str().unwrap_or("").to_string();
    if !new_id.is_empty() {
        let (char_id, vn_id) = resolved.unwrap_or_default();
        st.store.mapping.wall_custom.insert(
            new_id,
            crate::store::WallCustom { old_image_id: image_id, char_id, vn_id },
        );
        st.store.save_mapping();
    }
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "model": model }))
}

/// 图墙：还原默认立绘（优先从 VNDB 取该角色原图，取不到则还原成原 image_id）
#[tauri::command]
pub async fn wall_restore_image(
    state: State<'_, Shared>,
    image_id: String,
    row: u32,
    col: u32,
) -> Result<Value, String> {
    let custom = {
        let st = state.lock().map_err(|e| e.to_string())?;
        st.store.mapping.wall_custom.get(&image_id).cloned()
    };
    let Some(c) = custom else {
        return Err("这张立绘不是上传替换的，无法还原".into());
    };
    // 1) 角色原图：缓存优先，其次按 VN 里记录的 URL 重新下载
    let mut img: Option<Vec<u8>> = None;
    if !c.char_id.is_empty() {
        {
            let st = state.lock().map_err(|e| e.to_string())?;
            if let Some(p) = st.store.find_image(&format!("char_{}", c.char_id)) {
                img = fs::read(p).ok();
            }
        }
        if img.is_none() && !c.vn_id.is_empty() {
            let url = {
                let st = state.lock().map_err(|e| e.to_string())?;
                st.store.cached_vn(&c.vn_id).and_then(|v| {
                    v.characters
                        .iter()
                        .find(|x| x.id == c.char_id)
                        .and_then(|x| x.image.clone())
                })
            };
            if let Some(u) = url {
                img = vndb::download_image(&u).await.ok();
            }
        }
    }
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store.mapping.wall_custom.remove(&image_id);
    st.store.save_mapping();
    let (result, _b, model) = commit(&mut st, move |p| {
        match &img {
            Some(b) => {
                p.set_wall_cell_image(row, col, b, "还原 VNDB 立绘")?;
            }
            None => {
                p.set_wall_cell_dispimg(row, col, &c.old_image_id)?;
            }
        }
        Ok(json!({}))
    })?;
    let _ = result;
    Ok(json!({ "ok": true, "model": model }))
}

/// 打开外部链接（关于页的 GitHub 等）
#[tauri::command]
pub fn url_open(url: String) -> Result<Value, String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("不支持的链接".into());
    }
    // 用 cmd start 交给默认浏览器：explorer.exe 遇到带 ?query 的 URL 会当成本地路径打开
    #[cfg(windows)]
    std::process::Command::new("cmd")
        .args(["/C", "start", "", &url])
        .spawn()
        .map_err(|e| format!("打开链接失败: {e}"))?;
    Ok(json!({ "ok": true }))
}

/// 作品封面：本地上传替换（首次替换会把原图另存为 vn_<id>_orig 供还原）
#[tauri::command]
pub fn game_set_cover(state: State<'_, Shared>, vn_id: String, data_url: String) -> Result<Value, String> {
    let bytes = b64_decode(data_url.splitn(2, "base64,").nth(1).unwrap_or(""))
        .ok_or("图片解码失败（需要 base64 图片）")?;
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let key = format!("vn_{vn_id}");
    if st.store.find_image(&format!("{key}_orig")).is_none() {
        if let Some(p) = st.store.find_image(&key) {
            if let Ok(orig) = fs::read(p) {
                let _ = st.store.save_image(&format!("{key}_orig"), &orig);
            }
        }
    }
    st.store.remove_image(&key);
    st.store.save_image(&key, &bytes)?;
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "model": model }))
}

/// 作品封面：还原为 VNDB 原图（优先用替换前的备份，其次按 VN 记录重新下载）
#[tauri::command]
pub async fn game_reset_cover(state: State<'_, Shared>, vn_id: String) -> Result<Value, String> {
    let key = format!("vn_{vn_id}");
    let orig = {
        let st = state.lock().map_err(|e| e.to_string())?;
        st.store.find_image(&format!("{key}_orig"))
    };
    if let Some(p) = orig {
        let bytes = fs::read(p).map_err(|e| e.to_string())?;
        let mut st = state.lock().map_err(|e| e.to_string())?;
        st.store.remove_image(&key);
        st.store.save_image(&key, &bytes)?;
        let model = build_model(&mut st)?;
        return Ok(json!({ "ok": true, "model": model }));
    }
    // 没有备份：从 VNDB 重新取（缓存里的 image.url）
    let url = {
        let st = state.lock().map_err(|e| e.to_string())?;
        st.store.cached_vn(&vn_id).and_then(|v| v.image.clone())
    };
    let Some(url) = url else {
        return Err("没有找到这张封面的来源（作品可能未绑定 VNDB）".into());
    };
    let bytes = vndb::download_image(&url).await?;
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store.remove_image(&key);
    st.store.save_image(&key, &bytes)?;
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "model": model }))
}

#[tauri::command]
pub fn dir_open(which: Option<String>, state: State<'_, Shared>) -> Result<Value, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    let p = match which.as_deref() {
        Some("backup") => st.store.backup_dir.clone(),
        Some("data") => st.store.dir.clone(),
        Some("xlsx") | _ => {
            let x = Path::new(&st.store.config.xlsx_path);
            x.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| st.store.dir.clone())
        }
    };
    open_path(&p)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub fn file_open_xlsx(state: State<'_, Shared>) -> Result<Value, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    open_path(Path::new(&st.store.config.xlsx_path))?;
    Ok(json!({ "ok": true }))
}

fn open_path(p: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(p)
            .spawn()
            .map_err(|e| format!("打开失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        Err("仅支持 Windows".into())
    }
}

/* ---------------- 对话框相关 ---------------- */

#[tauri::command]
pub fn dialog_pick_xlsx(app: tauri::AppHandle, state: State<'_, Shared>) -> Result<Value, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .add_filter("Excel 表格", &["xlsx"])
        .blocking_pick_file();
    let Some(fp) = picked else { return Ok(json!({ "canceled": true })) };
    let path = fp.to_string();
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store.config.xlsx_path = path;
    st.store.save_config();
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "model": model }))
}

#[tauri::command]
pub fn export_save_png(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    files: Vec<Value>,
    subdir: Option<String>,
) -> Result<Value, String> {
    use tauri_plugin_dialog::DialogExt;
    // 默认直接写到「程序目录\output」或设置里的导出目录，不再每次弹目录选择
    let configured = {
        let st = state.lock().map_err(|e| e.to_string())?;
        st.store.config.export_dir.clone()
    };
    let base = match std::env::var("SANASTA_EXPORT_DIR") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => export_root(configured.as_deref()),
    };
    let _ = &app;
    let leaf = subdir.unwrap_or_else(|| "SanaSta图表".into());
    // 选中的目录可能不可写（受保护目录/只读磁盘），按顺序找第一个能写的
    let mut candidates: Vec<PathBuf> = vec![base.join(&leaf)];
    if let Some(pic) = dirs::picture_dir() {
        candidates.push(pic.join("SanaSta").join(&leaf));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join("SanaSta").join(&leaf));
    }
    candidates.push(std::env::temp_dir().join("SanaSta").join(&leaf));
    // 数据目录作为最后的保底：程序自己的地盘一定能写
    let store_dir = {
        let st = state.lock().map_err(|e| e.to_string())?;
        st.store.dir.clone()
    };
    candidates.push(store_dir.join("导出").join(&leaf));
    let mut dir: Option<PathBuf> = None;
    let mut last_err = String::new();
    for cand in &candidates {
        match fs::create_dir_all(cand) {
            Ok(_) => {
                // 真写一个探针确认可写
                let probe = cand.join(".write-test");
                if fs::write(&probe, b"x").is_ok() {
                    let _ = fs::remove_file(&probe);
                    dir = Some(cand.clone());
                    break;
                } else {
                    last_err = format!("{} 不可写", cand.display());
                }
            }
            Err(e) => last_err = format!("{}: {e}", cand.display()),
        }
    }
    let dir = dir.ok_or_else(|| format!("找不到可写的导出目录（{last_err}）"))?;
    let mut saved = Vec::new();
    for f in files {
        let name = f["name"].as_str().unwrap_or("chart.png");
        let data_url = f["dataUrl"].as_str().unwrap_or("");
        let b64 = data_url.splitn(2, "base64,").nth(1).unwrap_or("");
        let bytes = b64_decode(b64).ok_or("图表数据解码失败")?;
        let target = dir.join(name);
        fs::write(&target, bytes).map_err(|e| format!("写文件失败: {e}"))?;
        saved.push(target.to_string_lossy().to_string());
    }
    // 是否自动打开导出文件夹，完全由设置里的偏好决定（默认开）
    let fell_back = dir != base.join(&leaf);
    let open_after = {
        let st = state.lock().map_err(|e| e.to_string())?;
        st.store.config.open_export_dir
    };
    eprintln!(
        "[export] 导出 {} 个文件 -> {} | 自动打开文件夹={}",
        saved.len(),
        dir.display(),
        open_after
    );
    if open_after {
        if fell_back {
            if let Some(first) = saved.first() {
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("explorer")
                        .arg(format!("/select,{first}"))
                        .spawn();
                }
                #[cfg(not(windows))]
                {
                    let _ = open_path(&dir);
                }
            }
        } else {
            let _ = open_path(&dir);
        }
    }
    Ok(json!({
        "ok": true,
        "dir": dir.to_string_lossy(),
        "saved": saved,
        "fellBack": fell_back,
    }))
}


/// 解析导出根目录：设置里指定的优先；否则用「程序目录\output」

/// 启动时确保表格是新布局（K/L 空出、M/N/O 为调整/总评/备注）
fn ensure_layout_migrated(
    path: &str,
    cfg: &crate::model::WeightsCfg,
    backup_dir: Option<&std::path::Path>,
) -> Result<(), String> {
    if !std::path::Path::new(path).exists() {
        return Ok(());
    }
    let mut p = Patcher::open(path, cfg.clone())?;
    if p.migrate_layout()? {
        p.apply_weight_config()?;
        // 迁移前强制备份（这是改列结构，必须留一份原样）
        if let Some(dir) = backup_dir {
            let _ = fs::create_dir_all(dir);
            let stamp = chrono::Local::now().format("%Y%m%d%H%M%S");
            let dst = dir.join(format!("评分表_迁移前_{stamp}.xlsx"));
            if let Err(e) = fs::copy(path, &dst) {
                return Err(format!("迁移前备份失败，已中止: {e}"));
            }
            eprintln!("[layout] 迁移前备份 -> {}", dst.display());
        } else {
            return Err("没有备份目录，已中止迁移".into());
        }
        p.save(path)?;
        eprintln!("[layout] 已把 K/L/M 迁移为 M/N/O");
        return Ok(());
    }
    // 半迁移自愈：已经是新布局，但 K1/L1 还残留旧表头（早期版本迁移不完整）
    {
        let mut p = Patcher::open(path, cfg.clone())?;
        if p.is_layout_v2() {
            let rows = p.x_ref().read_sheet("评分表")?;
            if let Some(h) = rows.iter().find(|r| r.r == 1) {
                let k1 = h.cells.get(&11).and_then(|c| c.as_str()).unwrap_or_default().trim().to_string();
                let l1 = h.cells.get(&12).and_then(|c| c.as_str()).unwrap_or_default().trim().to_string();
                // 只认老布局的表头文字：评分项扩到 10 项时 K/L 是正常的评分列（如"配乐""演出"），
                // 仅凭"非空"判断会误触发自愈，每启动一次就重写一遍表头/公式（还会插出重复行）。
                let is_old_header = |t: &str| {
                    t.contains("主观调整") || t.contains("调整") || t.contains("总评") || t.contains("备注")
                };
                if is_old_header(&k1) || is_old_header(&l1) {
                    if let Some(dir) = backup_dir {
                        let _ = fs::create_dir_all(dir);
                        let stamp = chrono::Local::now().format("%Y%m%d%H%M%S");
                        let _ = fs::copy(path, dir.join(format!("评分表_自愈前_{stamp}.xlsx")));
                    }
                    let n_fixed = p.repair_tail_columns()?;
                    p.apply_weight_config()?;
                    p.save(path)?;
                    eprintln!("[layout] 已自愈：清理残留表头、搬运 {n_fixed} 处旧列数据并重写总评公式");
                }
            }
        }
    }
    Ok(())
}

/// 图墙重复立绘清理（启动时调用；没有重复就直接返回，不写盘）
fn ensure_wall_deduped(
    path: &str,
    cfg: &crate::model::WeightsCfg,
    char_of_hash: &HashMap<u64, String>,
    backup_dir: Option<&Path>,
) -> Result<usize, String> {
    if !Path::new(path).exists() {
        return Ok(0);
    }
    let mut p = Patcher::open(path, cfg.clone())?;
    let removed = p.dedupe_wall(char_of_hash)?;
    if removed == 0 {
        return Ok(0);
    }
    if let Some(dir) = backup_dir {
        let _ = fs::create_dir_all(dir);
        let stamp = chrono::Local::now().format("%Y%m%d%H%M%S");
        let dst = dir.join(format!("评分表_图墙去重前_{stamp}.xlsx"));
        if let Err(e) = fs::copy(path, &dst) {
            return Err(format!("去重前备份失败，已中止: {e}"));
        }
        eprintln!("[wall] 去重前备份 -> {}", dst.display());
    } else {
        return Err("没有备份目录，已中止图墙去重".into());
    }
    p.save_clean(path)?;
    Ok(removed)
}

fn export_root(configured: Option<&str>) -> PathBuf {
    if let Some(d) = configured.map(|x| x.trim()).filter(|x| !x.is_empty()) {
        return PathBuf::from(d);
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("output")))
        .unwrap_or_else(|| PathBuf::from("output"))
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let s: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in s {
        if b == b'=' {
            break;
        }
        let v = T.iter().position(|t| *t == b)? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

/// 首次创建时补齐封面（供命令内复用）
pub fn unused_pick_free_row() -> Option<u32> {
    pick_free_row(&Value::Null, SHEET_GAMES)
}

/// 新建/更新后补齐封面等远程图片（只在启动流程之外主动触发，避免"重启才正常"）
/// 后台补齐封面：**不能阻塞新建返回**。以前这里是 await 顺序下载"缓存里所有缺封面的 VN"，
/// 缓存被清过或有几十部作品时，新建一部作品会卡几十秒甚至更久。
async fn ensure_images_after_create(state: &State<'_, Shared>) -> Result<(), String> {
    let jobs = {
        let st = state.lock().map_err(|e| e.to_string())?;
        let mut jobs = Vec::new();
        for (id, vn) in st.store.cache.vns.iter() {
            if let Some(thumb) = &vn.thumb {
                if st.store.find_image(&format!("vn_{id}")).is_none() {
                    jobs.push((id.clone(), thumb.clone()));
                }
            }
        }
        jobs
    };
    if jobs.is_empty() {
        return Ok(());
    }
    eprintln!("[create] 后台补封面 {} 张", jobs.len());
    for (id, thumb) in jobs {
        if let Ok(bytes) = vndb::download_image(&thumb).await {
            let st = state.lock().map_err(|e| e.to_string())?;
            let _ = st.store.save_image(&format!("vn_{id}"), &bytes);
        }
    }
    Ok(())
}

/// 调试上报：前端把观测结果写到后端 stderr（供自动化验证使用）
#[tauri::command]
pub fn debug_report(text: String) -> Result<(), String> {
    eprintln!("[js] {text}");
    Ok(())
}

/// 调试：让后端发一个 push_model，前端应立即收到（验证事件通道）
#[tauri::command]
pub fn debug_emit(app: tauri::AppHandle, state: State<'_, Shared>) -> Result<Value, String> {
    use tauri::Emitter;
    let st = state.lock().map_err(|e| e.to_string())?;
    let marker = format!("from-command-{}", now_ms());
    let games = st.model.as_ref().map(|m| m["games"].clone()).unwrap_or(serde_json::Value::Array(vec![]));
    let payload = serde_json::json!({ "marker": marker, "games": games });
    drop(st);
    let _ = app.emit("push_model", payload);
    Ok(json!({ "emitted": marker }))
}

/// 把某张「最爱女主」卡片改绑到指定作品/角色（会改写表 2 的名字单元格并更新映射）
#[tauri::command]
pub async fn favorite_rebind(
    state: State<'_, Shared>,
    index: usize,
    vn_id: String,
    char_id: String,
    display_name: String,
    keep_vn: Option<bool>,
) -> Result<Value, String> {
    // vnId 允许为空：按角色的关联作品自动推断（与 favorite:create 一致）
    let mut vn_id = vn_id;
    if vn_id.trim().is_empty() && !char_id.is_empty() {
        if let Ok(info) = vndb::fetch_character_vns(&char_id).await {
            let vns = info["vns"].as_array().cloned().unwrap_or_default();
            if let Some(main) = vns
                .iter()
                .find(|v| matches!(v["role"].as_str(), Some("main") | Some("primary")))
                .or_else(|| vns.first())
            {
                vn_id = main["id"].as_str().unwrap_or("").to_string();
            }
        }
    }
    // 1) 取卡片信息（锁内）
    let (card, title, old_name, cur_vn) = {
        let st = state.lock().map_err(|e| e.to_string())?;
        let model = st.model.clone().ok_or("模型尚未加载")?;
        let f = model["favorites"]
            .as_array()
            .and_then(|a| a.iter().find(|f| f["index"].as_u64() == Some(index as u64)))
            .cloned()
            .ok_or("找不到这张女主卡片")?;
        let card = Favorite {
            index,
            title_row: f["titleRow"].as_u64().unwrap_or(1) as u32,
            title_col: f["titleCol"].as_u64().unwrap_or(1) as u32,
            title: f["title"].as_str().unwrap_or("").to_string(),
            image_row: f["imageRow"].as_u64().unwrap_or(2) as u32,
            image_col: f["imageCol"].as_u64().unwrap_or(1) as u32,
            name_col: f["nameCol"].as_u64().unwrap_or(2) as u32,
            char_name: f["charName"].as_str().unwrap_or("").to_string(),
            image_id: None,
        };
        let title = card.title.clone();
        let old_name = card.char_name.clone();
        let cur_vn = f["vnId"].as_str().unwrap_or("").to_string();
        (card, title, old_name, cur_vn)
    };
    // keep_vn（前端"手动修改女主"传 true）：保持这张卡片原来的作品绑定，
    // 不因为选了别处的同角色而把作品切到别的 VN（v2.7.5 用户反馈）
    if keep_vn.unwrap_or(false) && !cur_vn.trim().is_empty() {
        vn_id = cur_vn;
    }

    // 2) 新角色的立绘：缓存优先，其次 VNDB 下载（await 期间不持锁）
    let mut img: Option<Vec<u8>> = None;
    if !char_id.is_empty() {
        {
            let st = state.lock().map_err(|e| e.to_string())?;
            if let Some(p) = st.store.find_image(&format!("char_{char_id}")) {
                img = fs::read(p).ok();
            }
        }
        if img.is_none() {
            let mut url: Option<String> = None;
            {
                let st = state.lock().map_err(|e| e.to_string())?;
                if let Some(v) = st.store.cached_vn(&vn_id) {
                    if let Some(c) = v.characters.iter().find(|c| c.id == char_id) {
                        url = c.image.clone();
                    }
                }
            }
            if url.is_none() {
                if let Ok(info) = vndb::fetch_character_vns(&char_id).await {
                    url = info["image"]["url"].as_str().map(|s| s.to_string());
                }
            }
            if let Some(u) = url {
                if let Ok(b) = vndb::download_image(&u).await {
                    {
                        let st = state.lock().map_err(|e| e.to_string())?;
                        let _ = st.store.save_image(&format!("char_{char_id}"), &b);
                    }
                    img = Some(b);
                }
            }
        }
    }

    // 3) 映射先改：这样 commit 内部那次 build_model 就是最终结果（成就事件不会丢）
    let disp = display_name.clone();
    {
        let mut st = state.lock().map_err(|e| e.to_string())?;
        st.store.mapping.favorites.remove(&Store::fav_key(&title, &old_name));
        st.store.set_favorite(&title, &disp, &vn_id, &char_id, &disp, "manual");
    }

    // 4) 写表：名字 + 立绘，并复用 commit 的模型（成就事件只在这一次模型里）
    let card2 = card.clone();
    let disp2 = disp.clone();
    let (_r, _b, model) = {
        let mut st = state.lock().map_err(|e| e.to_string())?;
        commit(&mut st, move |p| {
            p.set_favorite_name(&card2, &disp2)?;
            if let Some(b) = &img {
                let (w, h) = crate::zipxlsx::image_size(b);
                p.set_favorite_image(&card2, b, &disp2, w, h)?;
            }
            Ok(json!({ "ok": true }))
        })?
    };
    Ok(json!({ "ok": true, "model": model }))
}

/// 写入诊断：逐个目录试写探针，返回哪些能写（设置页展示，便于定位环境限制）
#[tauri::command]
pub fn diag_write(state: State<'_, Shared>) -> Result<Value, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    let mut targets: Vec<(String, PathBuf)> = vec![
        ("数据目录".into(), st.store.dir.clone()),
        ("表格所在目录".into(), Path::new(&st.store.config.xlsx_path)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| st.store.dir.clone())),
    ];
    if let Some(p) = dirs::picture_dir() { targets.push(("图片目录".into(), p)); }
    if let Some(p) = dirs::document_dir() { targets.push(("文档目录".into(), p)); }
    if let Some(p) = dirs::desktop_dir() { targets.push(("桌面".into(), p)); }
    if let Some(p) = dirs::home_dir() { targets.push(("用户目录".into(), p)); }
    if let Ok(p) = std::env::var("APPDATA") { targets.push(("%APPDATA%".into(), PathBuf::from(p))); }
    targets.push(("临时目录".into(), std::env::temp_dir()));
    let mut rows = Vec::new();
    for (label, dir) in targets {
        let probe = dir.join("sanasta-write-probe.tmp");
        let (ok, err) = match std::fs::write(&probe, b"x") {
            Ok(_) => {
                let _ = std::fs::remove_file(&probe);
                (true, String::new())
            }
            Err(e) => (false, e.to_string()),
        };
        rows.push(json!({ "label": label, "path": dir.to_string_lossy(), "ok": ok, "err": err }));
    }
    Ok(json!({ "rows": rows }))
}

/// 写回备注（M 列）
#[tauri::command]
pub fn game_note(state: State<'_, Shared>, row: u32, note: String) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let (_r, _b, model) = commit(&mut st, move |p| {
        p.set_game_note(row, &note)?;
        Ok(json!({ "ok": true }))
    })?;
    Ok(json!({ "ok": true, "model": model }))
}

/// 删除作品：整行删除 + 清掉同名女主卡片 + 清掉图墙里属于该作的立绘
#[tauri::command]
pub fn game_delete(state: State<'_, Shared>, row: u32) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let model = st.model.clone().ok_or("模型尚未加载")?;
    let g = model["games"]
        .as_array()
        .and_then(|a| a.iter().find(|g| g["row"].as_u64() == Some(row as u64)))
        .cloned()
        .ok_or(format!("找不到第 {row} 行"))?;
    let name = g["name"].as_str().unwrap_or("").to_string();
    let vn_id = g["vnId"].as_str().map(|s| s.to_string());

    // 收集该作主线女角色立绘的哈希（用于从图墙里认出这些图）
    let mut hashes: Vec<u64> = Vec::new();
    if let Some(vn) = vn_id.as_ref().and_then(|id| st.store.cached_vn(id)) {
        for c in &vn.characters {
            if !crate::stats::is_main_female(c, &vn.id) {
                continue;
            }
            if let Some(p) = st.store.find_image(&format!("char_{}", c.id)) {
                if let Ok(b) = fs::read(p) {
                    hashes.push(hash_bytes(&b));
                }
            }
        }
    }
    let name2 = name.clone();
    let vn_for_series = vn_id.clone();
    let (result, _b, _model) = commit(&mut st, move |p| {
        let v = p.delete_game(row, &name2, &hashes)?;
        // 系列里也要把这个成员摘掉，否则会留下一个"未入库"的幽灵作品
        p.remove_series_member(&name2, vn_for_series.as_deref())?;
        Ok(v)
    })?;

    // 映射也要清掉
    st.store.mapping.games.remove(&name);
    let prefix = format!("{name}||");
    let stale: Vec<String> = st
        .store
        .mapping
        .favorites
        .keys()
        .filter(|k| k.starts_with(&prefix))
        .cloned()
        .collect();
    for k in stale {
        st.store.mapping.favorites.remove(&k);
    }
    st.store.save_mapping();
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "result": result, "model": model }))
}

/// 批量新建作品：先把所有 VN 抓完（网络），最后一次写回表格
#[tauri::command]
pub async fn game_create_batch(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    items: Vec<Value>,
) -> Result<Value, String> {
    let n = items.len();
    if n == 0 {
        return Err("没有要新增的作品".into());
    }
    // ---- 阶段一：抓取（不持锁）----
    let dims = state.lock().map_err(|e| e.to_string())?.store.config.weights_cfg().dim_list();
    let mut prepared: Vec<PreparedGame> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        let name = it["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            continue;
        }
        let vn_id = it["vnId"].as_str().filter(|s| !s.trim().is_empty()).map(|s| s.to_string());
        let mut scores: HashMap<String, f64> = HashMap::new();
        for d in &dims {
            let key = d.key.as_str();
            if let Some(v) = it["scores"].get(key).and_then(|v| v.as_f64()) {
                scores.insert(key.to_string(), v);
            }
        }
        let adjust = it["adjust"].as_f64().unwrap_or(0.0);
        let add_wall = it["addWall"].as_bool().unwrap_or(false);
        let want_fav = it["favoriteCharId"].as_str().map(|s| s.to_string());

        let _ = app.emit("push_progress", json!({ "stage": "fetch", "i": i + 1, "n": n, "name": name }));
        let mut vn: Option<Vn> = None;
        if let Some(id) = &vn_id {
            vn = vndb::fetch_vn_full(id).await.ok();
        }
        let mut fav_char: Option<crate::store::Char> = None;
        let mut fav_img: Option<Vec<u8>> = None;
        if let (Some(v), Some(cid)) = (&vn, &want_fav) {
            if let Some(c) = v.characters.iter().find(|c| &c.id == cid).cloned() {
                if let Some(url) = c.image.clone() {
                    if let Ok(b) = vndb::download_image(&url).await {
                        fav_img = Some(b);
                    }
                }
                fav_char = Some(c);
            }
        }
        let mut wall: Vec<(String, Vec<(Vec<u8>, String, u32, u32)>)> = Vec::new();
        if add_wall {
            if let Some(v) = &vn {
                for c in &v.characters {
                    if !crate::stats::is_main_female(c, &v.id) {
                        continue;
                    }
                    let (Some(url), Some(color)) = (c.image.clone(), c.hair_color.clone()) else { continue };
                    if let Ok(b) = vndb::download_image(&url).await {
                        let (w, h) = crate::zipxlsx::image_size(&b);
                        let leaf = if color == "灰棕" { "灰/棕".to_string() } else { color };
                        match wall.iter_mut().find(|(k, _)| k == &leaf) {
                            Some((_, v2)) => v2.push((b, c.display_name(), w, h)),
                            None => wall.push((leaf, vec![(b, c.display_name(), w, h)])),
                        }
                    }
                }
            }
        }
        prepared.push(PreparedGame { name, vn, scores, adjust, fav_char, fav_img, wall });
    }
    if prepared.is_empty() {
        return Err("所有条目都缺少作品名".into());
    }

    // ---- 阶段二：一次写回 ----
    let _ = app.emit("push_progress", json!({ "stage": "write", "n": prepared.len() }));
    let count = prepared.len();
    let mut st = state.lock().map_err(|e| e.to_string())?;
    for pg in &prepared {
        if let Some(vn) = &pg.vn {
            st.store.put_vn(vn.clone());
            st.store.set_game_vn(&pg.name, &vn.id, "manual");
        }
        if let (Some(vn), Some(c)) = (&pg.vn, &pg.fav_char) {
            st.store.set_favorite(&pg.name, &c.display_name(), &vn.id, &c.id, &c.display_name(), "manual");
        }
    }
    let data: Vec<PreparedGame> = prepared;
    let (result, _b, model) = commit(&mut st, move |p| {
        let mut rows = Vec::new();
        let mut wall_added = 0usize;
        for pg in &data {
            let ng = p.append_game(&pg.name, &pg.scores, pg.adjust)?;
            rows.push(json!({ "name": pg.name, "row": ng.row, "seq": ng.seq, "total": ng.total }));
            if let Some(c) = &pg.fav_char {
                let (w, h) = pg.fav_img.as_ref().map(|b| crate::zipxlsx::image_size(b)).unwrap_or((0, 0));
                let _ = p.append_favorite_card(&pg.name, &c.display_name(), pg.fav_img.as_deref(), &c.display_name(), w, h);
            }
            for (leaf, imgs) in &pg.wall {
                wall_added += p.append_wall_images(leaf, imgs)?.len();
            }
        }
        Ok(json!({ "added": rows, "wallAdded": wall_added }))
    })?;
    Ok(json!({ "ok": true, "count": count, "result": result, "model": model }))
}

/// 批量导入时暂存的一条
struct PreparedGame {
    name: String,
    vn: Option<Vn>,
    scores: HashMap<String, f64>,
    adjust: f64,
    fav_char: Option<crate::store::Char>,
    fav_img: Option<Vec<u8>>,
    wall: Vec<(String, Vec<(Vec<u8>, String, u32, u32)>)>,
}

/// 设置"伪登录"的用户名与头像（头像存进图片缓存，走 galimg 协议）
#[tauri::command]
pub fn profile_set(state: State<'_, Shared>, name: Option<String>, avatar: Option<String>) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    if let Some(n) = name {
        st.store.profile.name = n.trim().to_string();
    }
    if let Some(data_url) = avatar {
        let b64 = data_url.splitn(2, "base64,").nth(1).unwrap_or("");
        if let Some(bytes) = b64_decode(b64) {
            st.store.save_image("profile_avatar", &bytes)?;
            st.store.profile.avatar = Some(img_url("profile_avatar"));
        }
    }
    let p = st.store.profile.clone();
    st.store.save_profile();
    Ok(json!({ "ok": true, "profile": { "name": p.name, "avatar": p.avatar } }))
}

/// 选择导出目录并写进配置（空目录/取消则不改）
#[tauri::command]
pub fn dialog_pick_export_dir(app: tauri::AppHandle, state: State<'_, Shared>) -> Result<Value, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog().file().blocking_pick_folder();
    let Some(dir) = picked else { return Ok(json!({ "canceled": true })) };
    let path = dir.to_string();
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.store.config.export_dir = Some(path.clone());
    st.store.save_config();
    Ok(json!({ "ok": true, "exportDir": path }))
}

/// 检测更新：查 GitHub 最新 Release，与当前版本比较
#[tauri::command]
pub async fn update_check() -> Result<Value, String> {
    const REPO: &str = "aLKaphRah/SanaSta";
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent(crate::vndb::UA_PUB)
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("检查更新失败：{e}"))?;
    if !resp.status().is_success() {
        return Ok(json!({ "ok": false, "error": format!("HTTP {}", resp.status()), "current": APP_VERSION }));
    }
    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or("").to_string();
    let latest = tag.trim_start_matches('v').to_string();
    let has = version_gt(&latest, APP_VERSION);
    // 优先挑 Setup.exe 资产
    let mut url = String::new();
    let mut size = 0u64;
    if let Some(arr) = v["assets"].as_array() {
        for a in arr {
            let name = a["name"].as_str().unwrap_or("");
            if name.to_lowercase().contains("setup") && name.to_lowercase().ends_with(".exe") {
                url = a["browser_download_url"].as_str().unwrap_or("").to_string();
                size = a["size"].as_u64().unwrap_or(0);
                break;
            }
        }
    }
    Ok(json!({
        "ok": true,
        "current": APP_VERSION,
        "latest": latest,
        "hasUpdate": has && !url.is_empty(),
        "url": url,
        "size": size,
        "notes": v["body"].as_str().unwrap_or(""),
        "publishedAt": v["published_at"].as_str().unwrap_or(""),
        "page": v["html_url"].as_str().unwrap_or(""),
    }))
}

/// 下载安装包并启动安装程序，随后退出本程序
#[tauri::command]
pub async fn update_install(app: tauri::AppHandle, url: String) -> Result<Value, String> {
    if url.trim().is_empty() {
        return Err("没有可用的下载地址".into());
    }
    let _ = app.emit("push_progress", json!({ "stage": "update", "state": "downloading" }));
    // 安装包下载：独立客户端（不共用 VNDB 图片下载器）——长超时、流式读完、不压缩
    let dl = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .user_agent(crate::vndb::UA_PUB)
        .build()
        .map_err(|_| "网络连接超时，请稍后再试或手动更新".to_string())?;
    let resp = dl
        .get(&url)
        .header("Accept", "application/octet-stream")
        .header("Accept-Encoding", "identity")
        .send()
        .await
        .map_err(|_| "网络连接超时，请稍后再试或手动更新".to_string())?;
    if !resp.status().is_success() {
        return Err(format!(
            "下载失败（HTTP {}），请稍后再试或手动更新",
            resp.status()
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|_| "网络连接超时，请稍后再试或手动更新".to_string())?
        .to_vec();
    if bytes.len() < 1024 {
        return Err("下载到的文件不完整，请稍后再试或手动更新".into());
    }
    let name = format!(
        "SanaSta-update-{}.exe",
        chrono::Local::now().format("%Y%m%d%H%M%S")
    );
    let path = std::env::temp_dir().join(name);
    fs::write(&path, &bytes).map_err(|e| format!("写入更新包失败：{e}"))?;
    // 启动安装程序（静默、自动关闭正在运行的旧进程、装完自动重启）
    std::process::Command::new(&path)
        .args(["/SILENT", "/CLOSEAPPLICATIONS", "/NORESTART"])
        .spawn()
        .map_err(|e| format!("启动安装程序失败：{e}"))?;
    // 先把结果回给界面，再退出，让安装程序接管
    let p = path.to_string_lossy().to_string();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        std::process::exit(0);
    });
    Ok(json!({ "ok": true, "path": p, "size": bytes.len() }))
}

/// 比较版本号：a 是否大于 b（1.2.10 > 1.2.9）
fn version_gt(a: &str, b: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split('.')
            .map(|x| {
                x.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    }
    let (pa, pb) = (parts(a), parts(b));
    for i in 0..pa.len().max(pb.len()) {
        let x = *pa.get(i).unwrap_or(&0);
        let y = *pb.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// 重命名作品（写回表 1 B 列，并同步表 2 里同名女主卡片的标题、以及映射键）
#[tauri::command]
pub fn game_rename(state: State<'_, Shared>, row: u32, name: String) -> Result<Value, String> {
    let new_name = name.trim().to_string();
    if new_name.is_empty() {
        return Err("作品名不能为空".into());
    }
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let model = st.model.clone().ok_or("模型尚未加载")?;
    let g = model["games"]
        .as_array()
        .and_then(|a| a.iter().find(|g| g["row"].as_u64() == Some(row as u64)))
        .cloned()
        .ok_or(format!("找不到第 {row} 行"))?;
    let old_name = g["name"].as_str().unwrap_or("").to_string();
    if old_name == new_name {
        return Ok(json!({ "ok": true, "name": new_name, "model": model }));
    }
    let target = new_name.clone();
    let old2 = old_name.clone();
    let vn_for_series = g["vnId"].as_str().map(|s| s.to_string());
    let (_r, _b, _m) = commit(&mut st, move |p| {
        p.set_game_name_by_row(row, &target)?;
        // 表 2 里同名卡片的标题也跟着改
        p.rename_favorite_title(&old2, &target)?;
        // 系列成员里的显示名同步（不然卡片胶囊是对的、系列横栏还是旧名）
        p.rename_series_member(&old2, &target, vn_for_series.as_deref())?;
        Ok(json!({ "ok": true }))
    })?;
    // 映射换键：games 与 favorites 的前缀都要换
    if let Some(bind) = st.store.mapping.games.remove(&old_name) {
        st.store.mapping.games.insert(new_name.clone(), bind);
    }
    let prefix = format!("{old_name}||");
    let moved: Vec<(String, crate::store::FavBind)> = st
        .store
        .mapping
        .favorites
        .iter()
        .filter(|(k, _)| k.starts_with(&prefix))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (k, v) in moved {
        st.store.mapping.favorites.remove(&k);
        let key = format!("{new_name}||{}", k.trim_start_matches(&prefix));
        st.store.mapping.favorites.insert(key, v);
    }
    st.store.save_mapping();
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "name": new_name, "model": model }))
}


/// 保存评分项列表（增删改名 + 排序 + 权重/分制），并回写表头与总评公式。
/// 注意：排序只改显示顺序，列的归属跟着 key 走，不动表格列。
#[tauri::command]
pub fn dims_set(state: State<'_, Shared>, dims: Value) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let arr = dims.as_array().ok_or("dims 必须是数组")?;
    if arr.is_empty() {
        return Err("至少保留一个评分项".into());
    }
    if arr.len() > crate::model::DIM_COLS.len() {
        return Err(format!("最多 {} 个评分项", crate::model::DIM_COLS.len()));
    }
    let old = st.store.config.weights_cfg().dim_list();
    let mut used_cols: Vec<String> = Vec::new();
    let mut used_keys: Vec<String> = Vec::new();
    let mut out: Vec<crate::model::DimDef> = Vec::new();
    let mut weights: HashMap<String, f64> = HashMap::new();
    let mut scales: HashMap<String, f64> = HashMap::new();
    for (i, it) in arr.iter().enumerate() {
        let label = it["label"].as_str().unwrap_or("").trim().to_string();
        if label.is_empty() {
            return Err(format!("第 {} 项名称不能为空", i + 1));
        }
        let base_key = it["key"]
            .as_str()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("dim{}", i + 1));
        let mut key = base_key.clone();
        let mut n = 2;
        while used_keys.iter().any(|k| k == &key) {
            key = format!("{base_key}{n}");
            n += 1;
        }
        let col = old
            .iter()
            .find(|d| d.key == key)
            .map(|d| d.col.clone())
            .filter(|c| !used_cols.iter().any(|u| u == c))
            .or_else(|| {
                crate::model::DIM_COLS
                    .iter()
                    .map(|c| c.to_string())
                    .find(|c| !used_cols.iter().any(|u| u == c))
            })
            .ok_or("没有空闲的评分列了（最多 10 项）")?;
        used_cols.push(col.clone());
        used_keys.push(key.clone());
        weights.insert(key.clone(), it["weight"].as_f64().unwrap_or(0.0));
        let sc = it["scale"].as_f64().unwrap_or(5.0);
        scales.insert(key.clone(), if sc >= 10.0 { 10.0 } else { 5.0 });
        out.push(crate::model::DimDef { key, label, col });
    }
    st.store.config.dims = out;
    st.store.config.weights = weights;
    st.store.config.scales = scales;
    st.store.save_config();
    let (written, cached) = {
        let mut res = (0usize, 0usize);
        let (_r, _b, _m) = commit(&mut st, |p| {
            res = p.apply_weight_config()?;
            Ok(json!({ "written": res.0, "cached": res.1 }))
        })?;
        res
    };
    let model = build_model(&mut st)?;
    Ok(json!({ "ok": true, "written": written, "cached": cached, "model": model }))
}


/// 把内存里暂存的改动落盘（延迟写入模式）
pub fn flush_pending(state: &mut AppState) -> Result<Value, String> {
    let Some(mut patcher) = state.pending.take() else {
        return Ok(json!({ "ok": true, "flushed": 0 }));
    };
    let p = state.store.config.xlsx_path.clone();
    let backup = state.store.backup(Path::new(&p));
    let tmp = format!("{p}.{}.sanasta-tmp", std::process::id());
    let mut written_via_fallback = false;
    if patcher.save_clean(&tmp).is_ok() {
        if std::fs::rename(&tmp, &p).is_err() {
            std::fs::copy(&tmp, &p).map_err(|e| format!("替换失败: {e}"))?;
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        // 同目录不可写：先落到数据目录，再复制回去
        let fb = state.store.dir.join("评分表.待写入.xlsx");
        let fb_s = fb.to_string_lossy().to_string();
        patcher.save_clean(&fb_s)?;
        std::fs::copy(&fb, &p).map_err(|e| format!("写入失败: {e}"))?;
        written_via_fallback = true;
    }
    let n = state.pending_edits;
    state.pending_edits = 0;
    let model = build_model(state)?;
    eprintln!("[flush] 已写入 {n} 处改动 目标={p}");
    Ok(json!({
        "ok": true,
        "flushed": n,
        "backup": backup.map(|b| b.to_string_lossy().to_string()),
        "fellBack": written_via_fallback,
        "model": model,
    }))
}

/// 手动"写入本地"按钮
#[tauri::command]
pub fn flush_writes(state: State<'_, Shared>) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let r = flush_pending(&mut st)?;
    if let Ok(rb) = serde_json::to_string(&r) {
        let _ = rb;
    }
    Ok(r)
}

/// 图墙：删除一张女主立绘（同一行后面的图左移补位）。如果这张图同时是「最喜爱女主」的卡片，
/// 连表 2 的卡片一起删掉并紧凑补位，同时清理该女主的映射与系列引用（v2.7.5）
#[tauri::command]
pub fn wall_delete(state: State<'_, Shared>, image_id: String, row: u32, col: u32) -> Result<Value, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let (favs_del, series_rows) = {
        let x = Xlsx::open(&st.store.config.xlsx_path)?;
        let Some(target) = x.image_bytes_by_id(&image_id) else {
            return Err("找不到这张立绘".into());
        };
        let target_hash = hash_bytes(&target);
        let favs = crate::model::parse_favorites(&x, &st.store.config.sheet_names.favorites).unwrap_or_default();
        let mut del: Vec<crate::model::Favorite> = Vec::new();
        for f in &favs {
            if let Some(id) = &f.image_id {
                if let Some(b) = x.image_bytes_by_id(id) {
                    if hash_bytes(&b) == target_hash {
                        del.push(f.clone());
                    }
                }
            }
        }
        let series = crate::model::parse_series(&x, &st.store.config.sheet_names.series).unwrap_or_default();
        (del, series)
    };
    let norm = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric() || (*c as u32) >= 0x3000)
            .flat_map(|c| c.to_lowercase())
            .collect()
    };
    // 被删女主的角色 ID / 显示名（用于清理系列引用）
    let mut char_ids: Vec<String> = Vec::new();
    let mut del_norms: Vec<String> = Vec::new();
    for f in &favs_del {
        if let Some(b) = st.store.favorite(&f.title, &f.char_name) {
            if !b.char_id.is_empty() {
                char_ids.push(b.char_id.clone());
            }
            if let Some(d) = &b.display_name {
                let n = norm(d);
                if !n.is_empty() {
                    del_norms.push(n);
                }
            }
        }
        let n = norm(&f.char_name);
        if !n.is_empty() {
            del_norms.push(n);
        }
    }
    for f in &favs_del {
        st.store.mapping.favorites.remove(&Store::fav_key(&f.title, &f.char_name));
    }
    // 系列引用清理（表 4 的 B 列 + mapping.series_fav）
    let mut new_rows: Vec<(String, String, String)> = Vec::new();
    let mut series_changed = false;
    for srow in &series_rows {
        let mut favs = srow.favorites.clone();
        let before = favs.len();
        if !del_norms.is_empty() {
            favs.retain(|name| {
                let nm = norm(name);
                !del_norms
                    .iter()
                    .any(|d| nm == *d || (!nm.is_empty() && (nm.contains(d.as_str()) || d.contains(nm.as_str()))))
            });
        }
        if favs.len() != before {
            series_changed = true;
            if let Some(binds) = st.store.mapping.series_fav.get_mut(&srow.name) {
                binds.retain(|b| {
                    let cid_hit = !b.char_id.is_empty() && char_ids.iter().any(|x| x == &b.char_id);
                    let name_hit = b
                        .display_name
                        .as_deref()
                        .map(|d| {
                            let nm = norm(d);
                            !nm.is_empty()
                                && del_norms
                                    .iter()
                                    .any(|x| nm == *x || nm.contains(x.as_str()) || x.contains(nm.as_str()))
                        })
                        .unwrap_or(false);
                    !(cid_hit || name_hit)
                });
            }
        }
        let mem = srow
            .members
            .iter()
            .map(crate::model::format_series_member)
            .collect::<Vec<_>>()
            .join("\n");
        new_rows.push((srow.name.clone(), favs.join("、"), mem));
    }
    st.store.mapping.wall_custom.remove(&image_id);
    st.store.save_mapping();

    let del_indices: Vec<usize> = favs_del.iter().map(|f| f.index).collect();
    let mut idx_desc = del_indices.clone();
    idx_desc.sort_unstable();
    idx_desc.reverse();
    let (result, _b, model) = commit(&mut st, move |p| {
        p.delete_wall_item(row, col)?;
        for idx in &idx_desc {
            p.delete_favorite_card(*idx)?;
        }
        if series_changed {
            p.write_series(&new_rows)?;
        }
        Ok(json!({}))
    })?;
    let _ = result;
    Ok(json!({ "ok": true, "deletedFavorites": del_indices.len(), "model": model }))
}


