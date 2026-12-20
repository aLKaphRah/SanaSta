use sanasta::model::WeightsCfg;
use sanasta::patcher::Patcher;
use sanasta::zipxlsx::Xlsx;

fn n2_count(path: &str) -> (usize, usize) {
    let Ok(bytes) = std::fs::read(path) else { return (0, 0) };
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return (0, 0) };
    let mut t = String::new();
    { use std::io::Read; if let Ok(mut f) = z.by_name("xl/worksheets/sheet1.xml") { let _ = f.read_to_string(&mut t); } }
    (t.matches("<c r=\"N2\"").count(), t.matches("</row>").count())
}

fn main() {
    // 1) 内存里修一次，落盘后再数
    let src = "fresh-test/评分表.xlsx";
    let out = "repair-test2.xlsx";
    std::fs::copy(src, out).unwrap();
    println!("复制后 N2/行数: {:?}", n2_count(out));
    let mut p = Patcher::open(out, WeightsCfg::default()).unwrap();
    let r = p.fix_misplaced_for_test();
    println!("fix_misplaced -> {:?}", r);
    let mem = p.cell_for_test("N2");
    println!("内存 N2: {:?}", mem.map(|s| s.chars().take(60).collect::<String>()));
    p.save(out).unwrap();
    println!("落盘后 N2/行数: {:?}", n2_count(out));
    let x = Xlsx::open(out).unwrap();
    if let Some(c) = x.cell_xml("评分表", "N2") {
        println!("重开后 N2 首处: {}", c.chars().take(70).collect::<String>());
    }
}
