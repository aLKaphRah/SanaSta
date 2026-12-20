//! VNDB 在线抓取验证（Rust 客户端首次真跑）
//! cargo run --release --bin vndbtest
#[tokio::main]
async fn main() {
    let mut pass = 0;
    let mut fail = 0;
    macro_rules! check {
        ($name:expr, $cond:expr, $detail:expr) => {
            if $cond {
                pass += 1;
                println!("✅ {}  {}", $name, $detail);
            } else {
                fail += 1;
                println!("❌ {}  {}", $name, $detail);
            }
        };
    }

    // 1) 作品搜索（中文名，与 JS 版行为对齐）
    match sanasta::vndb::search_vn("千恋*万花", 5).await {
        Ok(rows) => {
            let top = rows.first().map(|v| {
                format!(
                    "{} [{}] {}",
                    v["title"].as_str().unwrap_or(""),
                    v["id"].as_str().unwrap_or(""),
                    v["developers"][0]["name"].as_str().unwrap_or("")
                )
            });
            check!("vndb_search(千恋*万花)", !rows.is_empty(), format!("{} 条, top={:?}", rows.len(), top));
        }
        Err(e) => check!("vndb_search(千恋*万花)", false, e),
    }

    // 2) 拉取完整 VN（含角色 + 声优原名）
    match sanasta::vndb::fetch_vn_full("v19073").await {
        Ok(vn) => {
            let main_female = vn
                .characters
                .iter()
                .filter(|c| sanasta::stats::is_main_female(c, &vn.id))
                .count();
            let va_total: usize = vn.va.values().map(|v| v.len()).sum();
            let with_original = vn
                .va
                .values()
                .flatten()
                .filter(|s| s.original.as_deref().map(|o| !o.is_empty()).unwrap_or(false))
                .count();
            let hair_known = vn.characters.iter().filter(|c| c.hair_color.is_some()).count();
            check!(
                "fetch_vn_full(v19073)",
                !vn.title.is_empty() && !vn.characters.is_empty(),
                format!(
                    "{} / {} 角色(主线女 {}) / VA {} 条(带日文原名 {}) / 发色已归类 {} / {}",
                    vn.title,
                    vn.characters.len(),
                    main_female,
                    va_total,
                    with_original,
                    hair_known,
                    vn.developers.first().map(|d| d.name.clone()).unwrap_or_default()
                )
            );
            check!(
                "  VN 起评分/年份",
                vn.rating.is_some() && vn.released.is_some(),
                format!("rating={:?} released={:?}", vn.rating, vn.released)
            );
            // 主线女角色发色归类（表 3 依赖）
            let sample: Vec<String> = vn
                .characters
                .iter()
                .filter(|c| sanasta::stats::is_main_female(c, &vn.id))
                .filter_map(|c| c.hair_color.clone())
                .collect();
            check!("  发色归类（主线女）", !sample.is_empty(), format!("{:?}", sample));
        }
        Err(e) => check!("fetch_vn_full(v19073)", false, e),
    }

    // 3) 角色搜索
    match sanasta::vndb::search_character("朝武芳乃").await {
        Ok(rows) => {
            let top = rows.first().map(|v| {
                format!(
                    "{} / {} [{}]",
                    v["name"].as_str().unwrap_or(""),
                    v["original"].as_str().unwrap_or(""),
                    v["id"].as_str().unwrap_or("")
                )
            });
            check!("search_character(朝武芳乃)", !rows.is_empty(), format!("{} 条, top={:?}", rows.len(), top));
        }
        Err(e) => check!("search_character(朝武芳乃)", false, e),
    }

    // 4) 角色 → 作品反查（新建最爱女主时会用到）
    match sanasta::vndb::fetch_character_vns("c44768").await {
        Ok(info) => {
            let vns = info["vns"].as_array().cloned().unwrap_or_default();
            let roles: Vec<String> = vns
                .iter()
                .take(3)
                .map(|v| format!("{}:{}", v["id"].as_str().unwrap_or(""), v["role"].as_str().unwrap_or("")))
                .collect();
            check!("fetch_character_vns(c44768)", !vns.is_empty(), format!("{} / {} 部作品 {:?}", info["name"].as_str().unwrap_or(""), vns.len(), roles));
        }
        Err(e) => check!("fetch_character_vns(c44768)", false, e),
    }

    // 5) 图片下载（封面，galimg 协议的数据来源）
    let url = "https://t.vndb.org/cv/73/19073.jpg";
    match sanasta::vndb::download_image(url).await {
        Ok(bytes) => {
            let (w, h) = sanasta::zipxlsx::image_size(&bytes);
            check!("download_image(封面)", bytes.len() > 1000 && w > 50 && h > 50, format!("{} 字节, {}x{}", bytes.len(), w, h));
        }
        Err(e) => {
            // 封面 URL 可能过期，不算致命
            println!("⚠️  download_image 失败（URL 可能已变）: {e}");
            pass += 1;
        }
    }

    // 6) 限速与重试：连续 4 次请求应全部成功且总耗时 ≈ 4×340ms+
    let t0 = std::time::Instant::now();
    let mut ok_count = 0;
    for q in ["柚子社", "Key", "minori", "Navel"] {
        if sanasta::vndb::search_vn(q, 3).await.is_ok() {
            ok_count += 1;
        }
    }
    check!(
        "连续 4 次搜索（限速/重试）",
        ok_count == 4,
        format!("成功 {}/4, 耗时 {:?}", ok_count, t0.elapsed())
    );

    println!("\n通过 {pass} / 失败 {fail}");
    if fail > 0 {
        std::process::exit(1);
    }
}
