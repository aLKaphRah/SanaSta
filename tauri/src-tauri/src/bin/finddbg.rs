use sanasta::zipxlsx::{find_cell_span, Xlsx};

fn main() {
    let x = Xlsx::open("fresh-test/评分表.xlsx").unwrap();
    let rows = x.read_sheet("评分表").unwrap();
    for row in rows.iter().filter(|r| r.r == 2) {
        println!("单元格数: {}", row.cells.len());
        let mut ks: Vec<_> = row.cells.keys().cloned().collect();
        ks.sort();
        println!("列: {ks:?}");
        if let Some(c) = row.cells.get(&14) {
            println!("N 列: num={:?} str={:?} formula={:?}", c.as_f64(), c.as_str(), c.formula);
        }
    }
    // 直接找 N2 的第一处
    let raw = std::fs::read("fresh-test/评分表.xlsx").unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(raw)).unwrap();
    let mut t = String::new();
    use std::io::Read;
    z.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut t).unwrap();
    if let Some((a, b)) = find_cell_span(&t, "N2") {
        println!("find_cell_span 第一处: {}", &t[a..(b).min(a + 150)]);
    }
    let positions: Vec<usize> = t.match_indices("<c r=\"N2\"").map(|(i, _)| i).collect();
    println!("N2 出现位置: {positions:?}");
    for p in positions {
        println!("  -> {}", &t[p..(p + 120).min(t.len())]);
    }
}
