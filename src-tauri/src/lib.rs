mod credentials;
mod launch;
mod news;
mod self_update;
mod servers;
mod settings;
mod updater;
#[cfg(test)]
mod tests;

use settings::{Account, Settings, SettingsState};
use std::path::Path;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewWindow};

struct Net(reqwest::Client);
/// Кеш манифеста: (адрес CDN + вариант текстур, список файлов).
struct ManifestCache(Mutex<Option<(String, Vec<updater::Entry>)>>);

fn cur(st: &State<SettingsState>) -> Settings {
    st.data.lock().unwrap().clone()
}

#[tauri::command]
fn get_settings(st: State<SettingsState>) -> Settings {
    let mut s = cur(&st);
    if s.game_dir.is_empty() {
        if let Some(d) = detect_game_dir() {
            s.game_dir = d;
            *st.data.lock().unwrap() = s.clone();
            let _ = st.save(&s);
        }
    }
    s
}

#[tauri::command]
fn save_settings(st: State<SettingsState>, settings: Settings) -> Result<(), String> {
    let mut s = settings;
    // Аккаунты меняются только своими командами — не даём интерфейсу их затереть.
    s.accounts = st.data.lock().unwrap().accounts.clone();
    st.save(&s)?;
    *st.data.lock().unwrap() = s;
    Ok(())
}

/// Путь к игре из настроек официального лаунчера (%APPDATA%\arizona-launcher\settings.json → arizona.gamePath).
#[tauri::command]
fn detect_game_dir() -> Option<String> {
    let appdata = std::env::var("APPDATA").ok()?;
    let txt = std::fs::read_to_string(Path::new(&appdata).join("arizona-launcher").join("settings.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&txt).ok()?;
    let p = v.get("arizona")?.get("gamePath")?.as_str()?.to_string();
    Path::new(&p).join("gta_sa.exe").exists().then_some(p)
}

#[tauri::command]
async fn get_servers(net: State<'_, Net>) -> Result<servers::ServerList, String> {
    servers::fetch(&net.0).await
}

/// Пингует все серверы параллельно; каждый результат сразу уходит в интерфейс событием "ping-result".
#[tauri::command]
async fn ping_servers(app: AppHandle, list: Vec<(u32, String, u16)>) -> Vec<servers::PingResult> {
    let futs = list.into_iter().map(|(n, h, p)| {
        let app = app.clone();
        async move {
            let r = servers::ping(n, h, p).await;
            let _ = app.emit("ping-result", r.clone());
            r
        }
    });
    futures_util::future::join_all(futs).await
}

fn mask(args: &[String]) -> String {
    let mut out = vec![];
    let mut hide = false;
    for a in args {
        out.push(if hide { "••••".to_string() } else if a.contains(' ') { format!("\"{a}\"") } else { a.clone() });
        hide = a == "-z";
    }
    format!("gta_sa.exe {}", out.join(" "))
}

#[tauri::command]
fn preview_command(st: State<SettingsState>, host: String, port: u16, nick: String) -> String {
    mask(&launch::build_args(&cur(&st), &host, port, &nick))
}

#[tauri::command]
fn launch_game(app: AppHandle, st: State<SettingsState>, host: String, port: u16, nick: String) -> Result<launch::LaunchResult, String> {
    let s = cur(&st);
    let mut r = launch::launch(&s, &host, port, &nick)?;
    r.command = mask(&launch::build_args(&s, &host, port, &nick));
    if s.opt("tray") {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.hide();
        }
    }
    Ok(r)
}

#[tauri::command]
fn account_save(st: State<SettingsState>, mut account: Account, password: Option<String>) -> Result<Settings, String> {
    if account.nick.trim().is_empty() {
        return Err("Укажите ник".into());
    }
    if account.id.is_empty() {
        account.id = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis());
    }
    if let Some(p) = password.filter(|p| !p.is_empty()) {
        credentials::save(&account.id, &account.nick, &p)?;
        account.has_password = true;
    }
    let mut s = cur(&st);
    match s.accounts.iter_mut().find(|a| a.id == account.id) {
        Some(a) => {
            account.has_password = account.has_password || a.has_password;
            *a = account;
        }
        None => s.accounts.push(account),
    }
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

#[tauri::command]
fn account_delete(st: State<SettingsState>, id: String) -> Result<Settings, String> {
    credentials::delete(&id);
    let mut s = cur(&st);
    s.accounts.retain(|a| a.id != id);
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

#[tauri::command]
fn account_password(id: String) -> Result<Option<String>, String> {
    credentials::read(&id)
}

async fn get_manifest(net: &Net, cache: &ManifestCache, s: &Settings) -> Result<(String, Vec<updater::Entry>), String> {
    let base = updater::cdn_base(s.cdn, s.opt("test_branch"));
    let variant = if s.opt("new_textures") { "future" } else { "default" };
    let key = format!("{base}|{variant}");
    if let Some((k, v)) = cache.0.lock().unwrap().as_ref() {
        if *k == key {
            return Ok((base, v.clone()));
        }
    }
    let list = updater::manifest(&net.0, &base, variant).await?;
    *cache.0.lock().unwrap() = Some((key, list.clone()));
    Ok((base, list))
}

#[tauri::command]
async fn check_files(app: AppHandle, st: State<'_, SettingsState>, net: State<'_, Net>, cache: State<'_, ManifestCache>, only_base: bool) -> Result<updater::ScanReport, String> {
    let s = cur(&st);
    let exe = launch::game_exe(&s)?;
    let dir = exe.parent().unwrap().to_path_buf();
    let (base, list) = get_manifest(&net, &cache, &s).await?;
    tokio::task::spawn_blocking(move || {
        let emit = |p: updater::Progress| { let _ = app.emit("upd-progress", p); };
        updater::scan(&emit, &dir, &list, only_base, &base)
    })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn download_files(app: AppHandle, st: State<'_, SettingsState>, net: State<'_, Net>, cache: State<'_, ManifestCache>, paths: Vec<String>) -> Result<u32, String> {
    let s = cur(&st);
    let exe = launch::game_exe(&s)?;
    let dir = exe.parent().unwrap().to_path_buf();
    let (base, list) = get_manifest(&net, &cache, &s).await?;
    let emit = move |p: updater::Progress| { let _ = app.emit("upd-progress", p); };
    updater::download(&emit, &net.0, &base, &dir, &list, &paths).await
}

#[tauri::command]
async fn get_feed(net: State<'_, Net>) -> Result<news::Feed, String> {
    Ok(news::fetch(&net.0).await)
}

#[tauri::command]
async fn get_official(net: State<'_, Net>) -> Result<news::Official, String> {
    Ok(news::fetch_official(&net.0).await)
}

#[tauri::command]
async fn check_update(net: State<'_, Net>) -> Result<self_update::CheckResult, String> {
    Ok(self_update::check(&net.0).await)
}

#[tauri::command]
async fn install_update(app: AppHandle, net: State<'_, Net>) -> Result<(), String> {
    let r = self_update::check(&net.0).await;
    let u = r.available.ok_or("Обновлений нет")?;
    self_update::install(&net.0, &u).await?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn game_count() -> u32 {
    launch::game_count()
}

#[tauri::command]
fn game_kill() -> u32 {
    launch::kill_all()
}

/// Ключи запуска лаунчера: --mini / --full (режим окна), --tab <play|news|accounts|files|settings>,
/// --update (тихо проверить и поставить обновление, окно не показывать).
fn arg_value(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}
fn has_arg(name: &str) -> bool {
    std::env::args().any(|x| x == name)
}

#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command]
fn start_tab() -> Option<String> {
    arg_value("--tab")
}

fn apply_mode(w: &WebviewWindow, mode: &str) {
    let _ = w.unmaximize();
    if mode == "mini" {
        let _ = w.set_min_size(None::<LogicalSize<f64>>);
        let _ = w.set_resizable(false);
        let _ = w.set_size(LogicalSize::new(660.0, 420.0));
    } else {
        let _ = w.set_resizable(true);
        let _ = w.set_min_size(Some(LogicalSize::new(980.0, 620.0)));
        let _ = w.set_size(LogicalSize::new(1180.0, 720.0));
    }
    let _ = w.center();
}

#[tauri::command]
fn set_mode(window: WebviewWindow, st: State<SettingsState>, mode: String) -> Result<(), String> {
    apply_mode(&window, &mode);
    let mut s = cur(&st);
    s.ui_mode = mode;
    st.save(&s)?;
    *st.data.lock().unwrap() = s;
    Ok(())
}

#[tauri::command]
fn win_action(window: WebviewWindow, action: String) {
    let _ = match action.as_str() {
        "minimize" => window.minimize(),
        "maximize" => {
            if window.is_maximized().unwrap_or(false) { window.unmaximize() } else { window.maximize() }
        }
        "close" => window.close(),
        _ => Ok(()),
    };
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            self_update::cleanup();
            let st = SettingsState::load(dir.join("settings.json"));
            if has_arg("--mini") || has_arg("--full") {
                let mut s = st.data.lock().unwrap();
                s.ui_mode = if has_arg("--mini") { "mini".into() } else { "full".into() };
            }
            let mode = st.data.lock().unwrap().ui_mode.clone();
            app.manage(st);
            let silent_update = has_arg("--update");
            if let Some(w) = app.get_webview_window("main") {
                apply_mode(&w, &mode);
                if !silent_update {
                    let _ = w.show();
                }
            }
            let client = reqwest::Client::builder()
                .user_agent(concat!("ARZ-Wiki-Launcher/", env!("CARGO_PKG_VERSION"), " (+https://arz-wiki.com)"))
                .connect_timeout(std::time::Duration::from_secs(6))
                .build()?;
            app.manage(Net(client));
            app.manage(ManifestCache(Mutex::new(None)));
            if silent_update {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let client = handle.state::<Net>().0.clone();
                    let r = self_update::check(&client).await;
                    if let Some(u) = r.available {
                        if let Err(e) = self_update::install(&client, &u).await {
                            eprintln!("обновление не установлено: {e}");
                        }
                    }
                    handle.exit(0);
                });
            }

            let show = MenuItem::with_id(app, "show", "Открыть лаунчер", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("arz-wiki launcher")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "show" => show_main(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            detect_game_dir,
            get_servers,
            ping_servers,
            preview_command,
            launch_game,
            account_save,
            account_delete,
            account_password,
            check_files,
            download_files,
            get_feed,
            get_official,
            check_update,
            install_update,
            game_count,
            game_kill,
            set_mode,
            win_action,
            app_version,
            start_tab
        ])
        .run(tauri::generate_context!())
        .expect("ошибка запуска лаунчера");
}
