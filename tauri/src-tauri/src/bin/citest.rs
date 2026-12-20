//! 无 WPS 部件适配测试：用我们生成的空表（没有 cellimages）新建作品 + 女主卡片（带图片）
use sanasta::model::{parse_favorites, parse_games, WeightsCfg};
use sanasta::patcher::Patcher;
use std::collections::HashMap;
use std::fs;

fn main() {
    // 注意：本仓库在 C:\dsh 下，从该目录启动的进程只能写自己所在目录，所以测试产物放在 exe 旁边
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ci-test"))).unwrap_or_else(|| std::path::PathBuf::from("ci-test"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let path = dir.join("empty.xlsx");
    let cfg = WeightsCfg::default();
    // 1) 生成空表（等同"新安装的机器"）
    let bytes = sanasta::template::build(&cfg);
    fs::write(&path, &bytes).expect("write template");
    let p = path.to_string_lossy().to_string();
    let mut patcher = Patcher::open(&p, cfg.clone()).expect("open template");

    // 2) 新建一部作品
    let mut sc = HashMap::new();
    for (k, v) in [("plot", 8.0), ("art", 9.0), ("character", 4.0), ("music", 4.0), ("voice", 5.0), ("sugar", 3.0), ("system", 4.0), ("sleep", 1.0)] {
        sc.insert(k.to_string(), v);
    }
    let ng = patcher.append_game("无WPS测试作", &sc, 0.0).expect("append game");
    println!("① 空表新增作品: row={} seq={} total={}", ng.row, ng.seq, ng.total);

    // 3) 放一张真实图片当立绘（用一张 png 字节）
    let img = min_png();
    let fav = patcher
        .append_favorite_card("无WPS测试作", "测试女主", Some(&img), "测试女主", 100, 140)
        .expect("append favorite with image");
    println!("② 空表插入单元格图片: row={} col={}", fav.image_row, fav.title_col);

    // 4) 图墙也放一张（走同一条 add_cell_image）
    let added = patcher.append_wall_images("白", &[(img.clone(), "测试".into(), 100, 140)]).expect("append wall");
    println!("③ 图墙插入: {:?}", added);

    patcher.save(&p).expect("save");
    drop(patcher);

    // 5) 复读：部件齐了吗
    let x = sanasta::zipxlsx::Xlsx::open(&p).expect("reopen");
    println!(
        "④ 部件: cellimages={} rels={} wb-rel={} ct={}",
        x.has("xl/cellimages.xml"),
        x.has("xl/_rels/cellimages.xml.rels"),
        String::from_utf8_lossy(&x.entry_bytes("xl/_rels/workbook.xml.rels").unwrap()).contains("cellimages.xml"),
        String::from_utf8_lossy(&x.entry_bytes("[Content_Types].xml").unwrap()).contains("/xl/cellimages.xml"),
    );
    let games = parse_games(&x, "评分表", &cfg).expect("parse games");
    let favs = parse_favorites(&x, "最喜爱女主").expect("parse favs");
    println!("⑤ 复读: 作品 {} 张、女主卡片 {} 张", games.len(), favs.len());
    let id = favs[0].image_id.clone().unwrap_or_default();
    println!("⑥ 图片可取回: {}", x.image_bytes_by_id(&id).is_some());
    let wb = sanasta::model::parse_wall(&x, "女主统计").expect("wall");
    println!("⑦ 图墙: {:?}", wb.iter().map(|r| format!("{}:{}", r.label, r.items.len())).collect::<Vec<_>>());
    println!("\n通过 → {}", p);
}

fn min_png() -> Vec<u8> {
    // 1x1 PNG
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
        0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
        0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
        0x42, 0x60, 0x82,
    ]
}
