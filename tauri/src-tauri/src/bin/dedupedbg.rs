use sanasta::model::WeightsCfg;
use sanasta::patcher::Patcher;

fn dump_rows(path: &str) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return vec![] };
    let mut t = String::new();
    use std::io::Read;
    let Ok(mut f) = z.by_name("xl/worksheets/sheet1.xml") else { return vec![] };
    let _ = f.read_to_string(&mut t);
    let i = t.find("<sheetData").unwrap_or(0);
    let mut out = vec![];
    for seg in t[i..].split("<row ").skip(1) {
        let num: String = seg.chars().skip(3).take_while(|c| c.is_ascii_digit()).collect();
        let head: String = seg.chars().take(90).collect();
        out.push(format!("row{num} :: {head}"));
    }
    out
}

fn main() {
    let src = r"flow-test.xlsx";
    let out = "dedupe-test.xlsx";
    std::fs::copy(src, out).unwrap();
    println!("原始行:");
    for r in dump_rows(out) { println!("  {r}"); }
    let mut p = Patcher::open(out, WeightsCfg::default()).unwrap();
    let n = p.dedupe_for_test();
    println!("dedupe 返回: {n}");
    let r = p.normalize_for_test();
    println!("normalize 返回: {r:?}");
    p.save(out).unwrap();
    println!("保存后行:");
    for r in dump_rows(out) { println!("  {r}"); }
}
