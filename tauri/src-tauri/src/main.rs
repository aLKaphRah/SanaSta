// SanaSta (Tauri 2) —— 主程序
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sanasta::commands::{build_model, AppState, Shared};
use sanasta::store::Store;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Emitter, Manager};

/// 数据根目录：默认 %LOCALAPPDATA%\<identifier>；可用 SANASTA_DATA_DIR 覆盖（便携模式）
/// 是否由 --data-dir 显式指定（开发/测试实例），用于隔离配置
static EXPLICIT_DATA_DIR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 期望的窗口化默认尺寸（逻辑像素）；实际用时会按屏幕工作区收缩
const DEFAULT_WIN_W: f64 = 1660.0;
const DEFAULT_WIN_H: f64 = 960.0;
const MIN_WIN_W: f64 = 1120.0;
const MIN_WIN_H: f64 = 720.0;

/// 主显示器工作区（物理像素，已排除任务栏）
#[cfg(windows)]
fn work_area_physical() -> Option<(f64, f64)> {
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, pv: *mut core::ffi::c_void, init: u32) -> i32;
    }
    const SPI_GETWORKAREA: u32 = 0x0030;
    let mut r = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut Rect as *mut core::ffi::c_void, 0)
    };
    if ok == 0 {
        return None;
    }
    Some(((r.right - r.left) as f64, (r.bottom - r.top) as f64))
}

/// 把默认窗口尺寸收进屏幕工作区：内尺寸 = min(1660, 工作区宽-16) × min(960, 工作区高-48)
fn fit_window_to_work_area(win: &tauri::WebviewWindow) {
    #[cfg(windows)]
    {
        let Some((sw, sh)) = work_area_physical() else { return };
        let scale = win
            .primary_monitor()
            .ok()
            .flatten()
            .map(|m| m.scale_factor())
            .unwrap_or(1.0);
        let lw = sw / scale;
        let lh = sh / scale;
        let w = DEFAULT_WIN_W.min((lw - 16.0).max(MIN_WIN_W));
        let h = DEFAULT_WIN_H.min((lh - 48.0).max(MIN_WIN_H));
        if w < DEFAULT_WIN_W - 1.0 || h < DEFAULT_WIN_H - 1.0 {
            eprintln!("[window] 工作区 {lw:.0}×{lh:.0}（scale {scale}），窗口收到 {w:.0}×{h:.0}");
            let _ = win.set_size(tauri::LogicalSize::new(w, h));
            let _ = win.center();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = win;
    }
}

fn data_root(app: &tauri::AppHandle) -> PathBuf {
    // 开发者/测试实例：--data-dir=<路径> 指定完全独立的数据目录
    for a in std::env::args().skip(1) {
        if let Some(v) = a.strip_prefix("--data-dir=") {
            let v = v.trim().trim_matches('"');
            if !v.is_empty() {
                EXPLICIT_DATA_DIR.store(true, std::sync::atomic::Ordering::Relaxed);
                return PathBuf::from(v);
            }
        }
    }
    if let Ok(v) = std::env::var("SANASTA_DATA_DIR") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    // 与 Electron 版共用同一个数据目录（%APPDATA%\SanaSta），无缝继承映射/缓存/备份
    dirs::config_dir()
        .map(|p| p.join("SanaSta"))
        .or_else(|| app.path().app_local_data_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 目录是否真的可写（存在 ≠ 可写）。用普通文件名探针，失败再换一个名字重试一次。
fn dir_writable(dir: &Path) -> bool {
    for name in ["sanasta-write-test.tmp", "sanasta-probe.txt"] {
        let probe = dir.join(name);
        match std::fs::write(&probe, b"x") {
            Ok(_) => {
                let _ = std::fs::remove_file(&probe);
                return true;
            }
            Err(_) => continue,
        }
    }
    false
}

/// 便携回退时，把 %APPDATA%\SanaSta 里的用户数据搬过来，避免"换了目录就丢映射/备份"
fn adopt_userdata_if_any(target: &Path) {
    let Some(roaming) = dirs::config_dir().map(|p| p.join("SanaSta")) else { return };
    if roaming == target {
        return;
    }
    for name in ["mapping.json", "cache.json", "config.json"] {
        let src = roaming.join(name);
        let dst = target.join(name);
        if src.exists() && !dst.exists() {
            if let Ok(b) = std::fs::read(&src) {
                let _ = std::fs::write(&dst, b);
                eprintln!("[setup] 已从 {:?} 复制 {}", src, name);
            }
        }
    }
    let (src_dir, dst_dir) = (roaming.join("cache").join("images"), target.join("cache").join("images"));
    if src_dir.is_dir() {
        let _ = std::fs::create_dir_all(&dst_dir);
        let mut n = 0;
        if let Ok(rd) = std::fs::read_dir(&src_dir) {
            for e in rd.flatten() {
                let d = dst_dir.join(e.file_name());
                if !d.exists() && std::fs::copy(e.path(), &d).is_ok() {
                    n += 1;
                }
            }
        }
        if n > 0 {
            eprintln!("[setup] 已从 %APPDATA% 复制 {n} 张图片缓存");
        }
    }
}

fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|s| s.to_str()).map(|s| s.to_lowercase()) {
        Some(e) if e == "png" => "image/png",
        Some(e) if e == "webp" => "image/webp",
        Some(e) if e == "gif" => "image/gif",
        _ => "image/jpeg",
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        // 图片协议：Windows 上映射为 http://galimg.localhost/i/<key>
        .register_uri_scheme_protocol("galimg", |ctx, request| {
            let path = request.uri().path().to_string();
            let key = path
                .trim_start_matches('/')
                .trim_start_matches("i/")
                .trim_end_matches('/')
                .to_string();
            let app = ctx.app_handle();
            let state = app.state::<Shared>();
            let found = match state.lock() {
                Ok(st) => st.store.find_image(&key),
                Err(_) => None,
            };
            match found {
                Some(p) => {
                    let mime = mime_of(&p);
                    let bytes = std::fs::read(&p).unwrap_or_default();
                    tauri::http::Response::builder()
                        .header("Content-Type", mime)
                        .header("Cache-Control", "no-cache")
                        .header("Access-Control-Allow-Origin", "*")
                        .body(bytes)
                        .unwrap()
                }
                None => tauri::http::Response::builder()
                    .status(404)
                    .header("Content-Type", "text/plain")
                    .body(b"404".to_vec())
                    .unwrap(),
            }
        })
        .setup(|app| {
            // 数据目录：优先 %APPDATA%\SanaSta（与 Electron 版共用）；
            // 不可写时自动回退到 程序目录\data（便携模式），再不行用临时目录。
            let preferred = data_root(&app.handle().clone());
            let mut root = preferred.clone();
            let _ = std::fs::create_dir_all(&root);
            if !dir_writable(&root) {
                let portable = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|d| d.join("data")))
                    .unwrap_or_else(|| std::path::PathBuf::from("data"));
                if std::fs::create_dir_all(&portable).is_ok() {
                    eprintln!("[setup] %APPDATA% 不可写，改用便携目录 {:?}", portable);
                    adopt_userdata_if_any(&portable);
                    root = portable;
                } else {
                    root = std::env::temp_dir().join("SanaSta-data");
                    std::fs::create_dir_all(&root)?;
                    eprintln!("[setup] 改用临时目录 {:?}", root);
                }
            }
            let udf = root.join("EBWebView");
            std::fs::create_dir_all(&udf)?;
            eprintln!("[setup] data_root = {:?}", root);

            let mut store = Store::open(&root)?;
            // 测试实例（--data-dir）：默认配置里的 xlsxPath 是硬编码的真实表格路径，
            // 必须改成自己目录下的空表，否则会直接读写用户的真实数据。
            if EXPLICIT_DATA_DIR.load(std::sync::atomic::Ordering::Relaxed)
                && !std::path::Path::new(&store.config.xlsx_path).starts_with(&root)
            {
                let own = root.join("评分表.xlsx");
                store.config.xlsx_path = own.to_string_lossy().to_string();
                store.save_config();
                eprintln!("[dev] 测试实例使用独立表格 -> {}", own.display());
            }
            // 首次运行 / 表格被移走：自动生成一份空的标准表格
            if let Some(p) = sanasta::template::ensure_default(
                &root,
                &store.config.weights_cfg(),
                &store.config.xlsx_path,
            ) {
                eprintln!("[setup] 未找到表格，已生成空表 {:?}", p);
                store.config.xlsx_path = p.to_string_lossy().to_string();
                store.save_config();
            }
            app.manage(Mutex::new(AppState { store, model: None, last_write_at: 0, pending: None, pending_edits: 0 }));

            let win = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
                .title("SanaSta · Galgame 游玩数据统计")
                .inner_size(DEFAULT_WIN_W, DEFAULT_WIN_H)
                .min_inner_size(1120.0, 720.0)
                .center()
                .data_directory(udf)
                .build()?;

            // 目标默认尺寸 1660×960，但屏幕（尤其 125% 缩放）放不下时 Windows 会把窗口钳到
            // 任务栏下面，底部按钮就点不到了。这里按当前显示器的工作区再收一次，
            // 保证窗口完整落在可用桌面内；大屏幕上仍然就是 1660×960。
            fit_window_to_work_area(&win);

            // 关闭窗口：按偏好决定"直接退出"还是"最小化到托盘"
            {
                let handle = app.handle().clone();
                let w = win.clone();
                win.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let mode = handle
                            .try_state::<sanasta::commands::Shared>()
                            .and_then(|st| st.lock().ok().map(|g| g.store.config.close_action.clone()))
                            .unwrap_or_else(|| "exit".into());
                        if mode == "tray" {
                            api.prevent_close();
                            let _ = w.hide();
                            eprintln!("[tray] 已最小化到托盘（偏好=托盘）");
                        }
                    }
                });
            }

            build_tray(app)?;

            spawn_watcher(app.handle().clone());

            // 调试钩子：SANASTA_PAGE=stats 切页；SANASTA_JS="..." 注入脚本（发布版仍可用，不影响正常启动）
            let page = std::env::var("SANASTA_PAGE").unwrap_or_default();
            let js = std::env::var("SANASTA_JS").unwrap_or_default();
            if !page.is_empty() || !js.is_empty() {
                eprintln!("[debug] 钩子已注册 page={:?} js_len={}", page, js.len());
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(6000));
                    eprintln!("[debug] 6s 到，取窗口");
                    match handle.get_webview_window("main") {
                      None => eprintln!("[debug] 找不到 main 窗口"),
                      Some(w) => {
                        if !page.is_empty() {
                            let code = format!("try{{go('{page}')}}catch(e){{console.error(e)}}");
                            eprintln!("[debug] eval page: {:?}", w.eval(&code));
                        }
                        if !js.is_empty() {
                            eprintln!("[debug] eval js 前 60 字: {:?}", js.chars().take(60).collect::<String>());
                            eprintln!("[debug] eval js 结果: {:?}", w.eval(&js));
                        }
                      }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            sanasta::commands::app_bootstrap,
            sanasta::commands::model_load,
            sanasta::commands::model_ensure,
            sanasta::commands::config_set,
            sanasta::commands::config_weights,
            sanasta::commands::dims_set,
            sanasta::commands::flush_writes,
            sanasta::commands::vndb_search,
            sanasta::commands::vndb_vn,
            sanasta::commands::vndb_primary_female,
            sanasta::commands::vndb_search_character,
            sanasta::commands::vndb_character,
            sanasta::commands::img_ensure,
            sanasta::commands::mapping_bind_game,
            sanasta::commands::mapping_bind_favorite,
            sanasta::commands::game_save,
            sanasta::commands::game_note,
            sanasta::commands::game_delete,
            sanasta::commands::game_rename,
            sanasta::commands::game_create_batch,
            sanasta::commands::profile_set,
            sanasta::commands::update_check,
            sanasta::commands::update_install,
            sanasta::commands::game_create,
            sanasta::commands::favorite_create,
            sanasta::commands::favorite_rename,
            sanasta::commands::favorite_rebind,
            sanasta::commands::wall_move,
            sanasta::commands::wall_append_for_game,
            sanasta::commands::wall_dedupe,
    sanasta::commands::wall_replace_image,
    sanasta::commands::wall_restore_image,
    sanasta::commands::wall_delete,
    sanasta::commands::game_set_cover,
    sanasta::commands::game_reset_cover,
    sanasta::commands::url_open,
            sanasta::commands::series_save,
            sanasta::commands::series_apply_single_favorite,
            sanasta::commands::achievements_reset,
            sanasta::commands::backup_list,
            sanasta::commands::backup_restore,
    sanasta::commands::backup_prune,
    sanasta::commands::backup_clear,
            sanasta::commands::cache_clear,
            sanasta::commands::dir_open,
            sanasta::commands::file_open_xlsx,
            sanasta::commands::dialog_pick_xlsx,
            sanasta::commands::dialog_pick_export_dir,
            sanasta::commands::export_save_png,
            sanasta::commands::debug_report,
            sanasta::commands::diag_write,
            sanasta::commands::debug_emit,
        ])
        .build(tauri::generate_context!())
        .map_err(|e| eprintln!("[SanaSta FATAL] {e:?}"))
        .map(|app| {
            app.run(|handle, event| {
                // 退出时把延迟写入模式下的暂存改动落盘，别让用户的编辑白做
                if let tauri::RunEvent::ExitRequested { .. } = event {
                    use tauri::Manager;
                    if let Some(state) = handle.try_state::<sanasta::commands::Shared>() {
                        if let Ok(mut st) = state.lock() {
                            if st.pending.is_some() {
                                eprintln!("[exit] 正在写入延迟保存的改动…");
                                match sanasta::commands::flush_pending(&mut st) {
                                    Ok(v) => eprintln!("[exit] 已写入: {}", v["flushed"]),
                                    Err(e) => eprintln!("[exit] 写入失败: {e}"),
                                }
                            }
                        }
                    }
                }
            });
        });
}

/// 托盘图标：左键显示主窗口，右键菜单「显示 / 退出」
fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let show_item = MenuItem::with_id(app, "tray-show", "显示主窗口", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "tray-quit", "退出 SanaSta", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("sanasta-tray")
        .tooltip("SanaSta · Galgame 游玩数据统计")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "tray-show" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
            "tray-quit" => {
                // 走正常退出流程 → ExitRequested 里会把延迟写入的数据落盘
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                let app = tray.app_handle();
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    eprintln!("[tray] 托盘已创建");
    Ok(())
}

/// 监听 xlsx 变化 → 重建模型并推给前端
fn spawn_watcher(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        use notify::Watcher;
        let (path, file_name, dir) = {
            let state = app.state::<Shared>();
            let Ok(st) = state.lock() else { return };
            let p = st.store.config.xlsx_path.clone();
            let fname = Path::new(&p)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let dir = Path::new(&p).parent().map(|x| x.to_path_buf());
            (p, fname, dir)
        };
        let Some(dir) = dir else { return };
        eprintln!("[watch] 启动 目录={:?} 文件={:?}", dir, file_name);
        let _ = path;
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let want = file_name.clone();
        let mut watcher = match notify::recommended_watcher(move |res: Result<notify::Event, notify::Error>| {
            if let Ok(ev) = res {
                let hit = ev.paths.iter().any(|p| {
                    p.file_name().map(|f| f.to_string_lossy().to_string()) == Some(want.clone())
                });
                if hit {
                    eprintln!("[watch] 捕获事件 paths={:?}", ev.paths);
                    let _ = tx.send(());
                }
            }
        }) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("[watch] 初始化失败: {e}");
                return;
            }
        };
        if let Err(e) = watcher.watch(&dir, notify::RecursiveMode::NonRecursive) {
            eprintln!("[watch] 监听失败: {e}");
            return;
        }
        loop {
            if rx.recv().is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(700));
            while rx.try_recv().is_ok() {}
            let state = app.state::<Shared>();
            let mut guard = match state.lock() {
                Ok(g) => g,
                Err(_) => continue,
            };
            eprintln!("[watch] 处理事件, 距上次写入 {}ms", sanasta::store::now_ms() - guard.last_write_at);
            if sanasta::store::now_ms() - guard.last_write_at < 2500 {
                continue; // 自己刚写的，忽略
            }
            match build_model(&mut guard) {
                Ok(model) => {
                    eprintln!("[watch] 模型重建成功, emit push_model");
                    drop(guard);
                    let _ = app.emit("push_model", model);
                    let _ = app.emit("push_external", serde_json::json!({ "at": 0 }));
                }
                Err(e) => eprintln!("[watch] 重载失败: {e}"),
            }
        }
    });
}




