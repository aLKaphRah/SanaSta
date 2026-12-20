//! VNDB Kana API 客户端（Electron 版 main/vndb.js 的移植）
use crate::store::{Char, Dev, Rel, Trait, Va, Vn};
use serde_json::Value;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

const BASE: &str = "https://api.vndb.org/kana";
const UA: &str = "SanaSta/2.0 (1019791758@qq.com)";
/// 供其它模块复用
pub const UA_PUB: &str = UA;

/// 简单全局限速（≈2.7 req/s，VNDB 限额 200/5min 足够）
static LAST_AT: AtomicI64 = AtomicI64::new(0);

async fn throttle() {
    loop {
        let now = chrono::Local::now().timestamp_millis();
        let last = LAST_AT.load(Ordering::Relaxed);
        let wait = 340 - (now - last);
        if wait <= 0 {
            LAST_AT.store(now, Ordering::Relaxed);
            return;
        }
        tokio::time::sleep(Duration::from_millis(wait as u64)).await;
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .user_agent(UA)
        .build()
        .map_err(|e| format!("HTTP 客户端创建失败: {e}"))
}

async fn post(endpoint: &str, payload: Value) -> Result<Vec<Value>, String> {
    let mut last_err = String::new();
    for attempt in 0..3 {
        throttle().await;
        let c = client()?;
        let res = c
            .post(format!("{BASE}/{endpoint}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .json(&payload)
            .send()
            .await;
        match res {
            Ok(r) => {
                if r.status().as_u16() == 429 {
                    last_err = "VNDB 请求过于频繁，已重试仍失败".into();
                    tokio::time::sleep(Duration::from_secs(5 + attempt * 3)).await;
                    continue;
                }
                if !r.status().is_success() {
                    let status = r.status();
                    let body = r.text().await.unwrap_or_default();
                    last_err = format!("VNDB {status}: {}", body.chars().take(200).collect::<String>());
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    continue;
                }
                let v: Value = r.json().await.map_err(|e| format!("解析失败: {e}"))?;
                return Ok(v["results"].as_array().cloned().unwrap_or_default());
            }
            Err(e) => {
                last_err = format!("VNDB 连接失败: {e}");
                tokio::time::sleep(Duration::from_millis(1200 + attempt * 800)).await;
            }
        }
    }
    Err(last_err)
}

/* ---------------- 发色归类 ---------------- */

const COLOR_GROUPS: [(&str, &[&str]); 9] = [
    ("白", &["White", "Silver"]),
    ("黑", &["Black"]),
    ("红", &["Red", "Pink", "Crimson", "Maroon"]),
    ("橙", &["Orange"]),
    ("黄", &["Blond", "Yellow", "Golden"]),
    ("绿", &["Green"]),
    ("蓝", &["Blue", "Cyan", "Teal", "Aqua", "Navy"]),
    ("紫", &["Purple", "Violet", "Lavender"]),
    ("灰棕", &["Grey", "Gray", "Brown"]),
];

pub fn hair_color_of(hair: &[String]) -> Option<String> {
    for h in hair {
        for (group, names) in COLOR_GROUPS.iter() {
            if names.iter().any(|n| n.eq_ignore_ascii_case(h)) {
                return Some((*group).to_string());
            }
        }
    }
    None
}

/* ---------------- 归一化 ---------------- */

fn devs_of(v: &Value) -> Vec<Dev> {
    v["developers"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|d| Dev {
                    id: d["id"].as_str().unwrap_or("").to_string(),
                    name: d["name"].as_str().unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn normalize_vn(v: &Value) -> Vn {
    Vn {
        id: v["id"].as_str().unwrap_or("").to_string(),
        title: v["title"].as_str().unwrap_or("").to_string(),
        alttitle: v["alttitle"].as_str().map(|s| s.to_string()),
        released: v["released"].as_str().map(|s| s.to_string()),
        rating: v["rating"].as_f64(),
        votecount: v["votecount"].as_f64(),
        length: v["length"].as_f64(),
        image: v["image"]["url"].as_str().map(|s| s.to_string()),
        thumb: v["image"]["thumbnail"].as_str().or(v["image"]["url"].as_str()).map(|s| s.to_string()),
        developers: devs_of(v),
        description: v["description"].as_str().map(|s| s.to_string()),
        ..Default::default()
    }
}

pub fn normalize_char(c: &Value) -> Char {
    let traits: Vec<Trait> = c["traits"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| Trait {
                    n: t["name"].as_str().map(|s| s.to_string()),
                    g: t["group_name"].as_str().map(|s| s.to_string()),
                })
                .collect()
        })
        .unwrap_or_default();
    let hair: Vec<String> = traits
        .iter()
        .filter(|t| t.g.as_deref() == Some("Hair"))
        .filter_map(|t| t.n.clone())
        .collect();
    let rel: Vec<Rel> = c["vns"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|v| Rel {
                    vn: v["id"].as_str().map(|s| s.to_string()),
                    role: v["role"].as_str().map(|s| s.to_string()),
                    spoiler: v["spoiler"].as_f64(),
                })
                .collect()
        })
        .unwrap_or_default();
    let hair_color = hair_color_of(&hair);
    Char {
        id: c["id"].as_str().unwrap_or("").to_string(),
        name: c["name"].as_str().map(|s| s.to_string()),
        original: c["original"].as_str().map(|s| s.to_string()),
        aliases: c["aliases"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default(),
        sex: c["sex"].clone(),
        image: c["image"]["url"].as_str().map(|s| s.to_string()),
        traits,
        hair,
        hair_color,
        rel,
    }
}

/* ---------------- API ---------------- */

const VN_FIELDS: &str = "id,title,alttitle,released,rating,votecount,image.url,image.thumbnail,developers.id,developers.name,length,description,va.character.id,va.staff.id,va.staff.name,va.staff.original";
const CHAR_FIELDS: &str = "id,name,original,aliases,sex,image.url,traits.name,traits.group_name,vns.role,vns.spoiler,vns.id";

/// 把 VNDB 原始行整理成前端要的形状：thumb 直链、developers 为名称数组
fn norm_vn_rows(rows: Vec<Value>) -> Vec<Value> {
    rows.into_iter()
        .map(|v| {
            let image = v["image"]["url"].as_str().unwrap_or("").to_string();
            let thumb = match v["image"]["thumbnail"].as_str() {
                Some(t) if !t.is_empty() => t.to_string(),
                _ => image.clone(),
            };
            let devs: Vec<String> = v["developers"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|d| d["name"].as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            serde_json::json!({
                "id": v["id"], "title": v["title"], "alttitle": v["alttitle"],
                "released": v["released"], "rating": v["rating"], "votecount": v["votecount"],
                "length": v["length"], "image": image, "thumb": thumb, "developers": devs,
            })
        })
        .collect()
}

/// 角色搜索结果同理：image 为直链，vns 只留前端用的三个字段
fn norm_char_rows(rows: Vec<Value>) -> Vec<Value> {
    rows.into_iter()
        .map(|c| {
            let image = c["image"]["url"].as_str().unwrap_or("").to_string();
            let vns: Vec<Value> = c["vns"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|v| {
                            serde_json::json!({
                                "id": v["id"], "title": v["title"], "role": v["role"],
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            serde_json::json!({
                "id": c["id"], "name": c["name"], "original": c["original"],
                "aliases": c["aliases"], "sex": c["sex"], "image": image, "thumb": image, "vns": vns,
            })
        })
        .collect()
}

pub async fn search_vn(query: &str, limit: u32) -> Result<Vec<Value>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let payload = serde_json::json!({
        "filters": ["search", "=", q],
        "fields": "id,title,alttitle,released,rating,votecount,image.url,image.thumbnail,developers.name,length",
        "results": limit.min(30),
        "sort": "searchrank",
    });
    match post("vn", payload).await {
        Ok(v) => Ok(norm_vn_rows(v)),
        Err(_) => {
            // 含特殊字符时回退：去掉装饰后缀
            let fallback: String = q.trim_end_matches(|c: char| "*！!~～ ".contains(c)).to_string();
            if fallback.is_empty() || fallback == q {
                return Err("搜索失败".into());
            }
            post(
                "vn",
                serde_json::json!({
                    "filters": ["search", "=", fallback],
                    "fields": "id,title,alttitle,released,rating,votecount,image.url,image.thumbnail,developers.name,length",
                    "results": limit.min(30),
                    "sort": "searchrank",
                }),
            )
            .await
            .map(norm_vn_rows)
        }
    }
}

pub async fn fetch_vn_full(vn_id: &str) -> Result<Vn, String> {
    // VN 详情和角色列表并行拉（两者互不依赖，串行要多等一个限速周期 + 一次往返）
    let (vn_res, chars_res) = tokio::join!(
        post("vn", serde_json::json!({
            "filters": ["id", "=", vn_id],
            "fields": VN_FIELDS,
            "results": 1,
        })),
        fetch_characters(vn_id)
    );
    let rows = vn_res?;
    let v = rows.first().ok_or_else(|| format!("VNDB 上找不到 {vn_id}"))?;
    let mut vn = normalize_vn(v);
    // VA 映射
    let mut va_map: std::collections::HashMap<String, Vec<Va>> = std::collections::HashMap::new();
    if let Some(arr) = v["va"].as_array() {
        for e in arr {
            let cid = e["character"]["id"].as_str().unwrap_or("");
            let sid = e["staff"]["id"].as_str().unwrap_or("");
            if cid.is_empty() || sid.is_empty() {
                continue;
            }
            va_map.entry(cid.to_string()).or_default().push(Va {
                id: sid.to_string(),
                name: e["staff"]["name"].as_str().unwrap_or("").to_string(),
                original: e["staff"]["original"].as_str().map(|s| s.to_string()),
            });
        }
    }
    vn.va = va_map;
    vn.characters = chars_res.unwrap_or_default();
    Ok(vn)
}

pub async fn fetch_characters(vn_id: &str) -> Result<Vec<Char>, String> {
    let mut out = Vec::new();
    for page in 1..=3 {
        let rows = post("character", serde_json::json!({
            "filters": ["and", ["vn", "=", ["id", "=", vn_id]], ["sex", "=", "f"]],
            "fields": CHAR_FIELDS,
            "results": 100,
            "page": page,
        }))
        .await?;
        let n = rows.len();
        for c in rows {
            out.push(normalize_char(&c));
        }
        if n < 100 {
            break;
        }
    }
    Ok(out)
}

pub async fn search_character(query: &str) -> Result<Vec<Value>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    post("character", serde_json::json!({
        "filters": ["search", "=", q],
        "fields": "id,name,original,aliases,sex,image.url,vns.id,vns.title,vns.role",
        "results": 12,
    }))
    .await
    .map(norm_char_rows)
}

pub async fn fetch_character_vns(char_id: &str) -> Result<Value, String> {
    let rows = post("character", serde_json::json!({
        "filters": ["id", "=", char_id],
        "fields": "id,name,original,aliases,sex,image.url,vns.id,vns.title,vns.role,vns.spoiler",
        "results": 1,
    }))
    .await?;
    rows.first().cloned().ok_or_else(|| format!("VNDB 上找不到角色 {char_id}"))
}

/// 图片下载的并发闸门：最多 4 张同时下（图片走 CDN，不占 API 配额，
/// 但批量导入时几百张一起打出去仍可能被 CDN 限流/封 IP，所以单独限流）。
static IMAGE_GATE: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
static IMAGE_LAST: std::sync::OnceLock<std::sync::Mutex<std::time::Instant>> = std::sync::OnceLock::new();

async fn image_gate() -> tokio::sync::SemaphorePermit<'static> {
    let sem = IMAGE_GATE.get_or_init(|| tokio::sync::Semaphore::new(4));
    let permit = sem.acquire().await.expect("图片闸门");
    // 请求之间留 60ms 间隔，避免突刺
    let last = IMAGE_LAST.get_or_init(|| std::sync::Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1)));
    let wait = {
        let mut g = last.lock().unwrap();
        let since = g.elapsed();
        let gap = std::time::Duration::from_millis(60);
        let w = if since < gap { gap - since } else { std::time::Duration::ZERO };
        *g = std::time::Instant::now() + w;
        w
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
    permit
}

pub async fn download_image(url: &str) -> Result<Vec<u8>, String> {
    // 图片在 t.vndb.org 的 CDN 上，不占 API 的限速配额；之前这里也 throttle()，
    // 导致新作抓 8 张立绘 + 封面就白等 3 秒以上（用户实测写入近 20 秒的主因之一）。
    // 现在用图片专用闸门（并发 4 + 60ms 间隔）+ 限流退避重试。
    let _permit = image_gate().await;
    let c = client()?;
    let mut attempt = 0;
    let r = loop {
        let resp = c
            .get(url)
            .header("Accept", "image/jpeg,image/png,image/*;q=0.8")
            .send()
            .await
            .map_err(|e| format!("下载图片失败: {e}"))?;
        let code = resp.status().as_u16();
        // 429/403/5xx：礼貌退避后重试一次（CDN 侧限流时不要硬顶）
        if (code == 429 || code == 403 || code >= 500) && attempt < 2 {
            attempt += 1;
            let backoff = std::time::Duration::from_millis(800 * attempt as u64);
            tokio::time::sleep(backoff).await;
            continue;
        }
        break resp;
    };
    if !r.status().is_success() {
        return Err(format!("下载图片 HTTP {}", r.status()));
    }
    Ok(r.bytes().await.map_err(|e| e.to_string())?.to_vec())
}
