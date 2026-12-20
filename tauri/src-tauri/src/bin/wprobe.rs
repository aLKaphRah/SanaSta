use std::fs;
fn main(){
    let dir = r"C:\dsh\gal统计\galstats\tauri\src-tauri\target\release\ctest_work";
    let _ = fs::create_dir_all(dir);
    for name in ["t1.txt","t2.xlsx","t3.xlsx.sanasta-tmp","t4.tmp"] {
        let p = format!("{dir}\\{name}");
        match fs::write(&p, b"hello") {
            Ok(_) => println!("OK   {name}"),
            Err(e) => println!("ERR  {name} -> {:?} (raw {:?})", e.kind(), e.raw_os_error()),
        }
    }
    // 覆盖已存在文件
    let p = format!("{dir}\\t2.xlsx");
    match fs::write(&p, b"hello2") { Ok(_) => println!("OK   overwrite t2.xlsx"), Err(e) => println!("ERR  overwrite t2.xlsx -> {:?}", e.kind()) }
}
