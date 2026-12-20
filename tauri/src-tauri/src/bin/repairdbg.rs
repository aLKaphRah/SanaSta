use sanasta::model::WeightsCfg;
use sanasta::patcher::Patcher;

fn rows_of(path: &str) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return vec![] };
    let mut t = String::new();
    use std::io::Read;
    let Ok(mut f) = z.by_name("xl/worksheets/sheet1.xml") else { return vec![] };
    let _ = f.read_to_string(&mut t);
    let mut out = vec![];
    let mut i = 0;
    while let Some(k) = t[i..].find("<row r=\"") {
        let start = i + k;
        let rest = &t[start..];
        let end = rest.find("</row>").map(|e| e + 6).unwrap_or(rest.len());
        let seg = &rest[..end];
        let num: String = seg.chars().skip(8).take_while(|c| c.is_ascii_digit()).collect();
        out.push(num);
        i = start + end;
    }
    out
}

fn main() {
    let src = r"C:\Apps\SanaStaDev\评分表.xlsx";
    let out = "repair-test.xlsx";
    std::fs::copy(src, out).unwrap();
    println!("复制后行号: {:?}", rows_of(out));
    let mut p = Patcher::open(out, WeightsCfg::default()).unwrap();
    let n = p.repair_tail_columns().unwrap();
    println!("搬运条数: {n}");
    p.save(out).unwrap();
    println!("保存后行号: {:?}", rows_of(out));
}
