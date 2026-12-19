mod credentials;
mod extras;
mod launch;
mod news;
mod scripts;
mod self_update;
mod servers;
mod settings;
mod updater;
#[cfg(test)]
mod tests;

use settings::{same_dir, Account, Build, Settings, SettingsState};
use std::path::Path;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewWindow};

struct Net(reqwest::Client);
/// Кеш манифеста: (адрес CDN + вариант текстур, список файлов).
struct ManifestCache(Mutex<Option<(String, Vec<updater::Entry>)>>);
/// Флаг отмены копирования сборки и признак, что копирование идёт.
struct CopyState { cancel: std::sync::Arc<std::sync::atomic::AtomicBool>, busy: std::sync::Arc<std::sync::atomic::AtomicBool> }
/// Ссылки из загруженных баннеров: открыть можно только их.
struct AdUrls(Mutex<Vec<String>>);

fn new_id() -> String {
    format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis())
}

/// Старые настройки знали одну папку игры — делаем из неё первую сборку.
fn ensure_builds(s: &mut Settings) -> bool {
    if s.builds.is_empty() && !s.game_dir.trim().is_empty() {
        s.builds.push(Build { id: new_id(), name: "Основная".into(), dir: s.game_dir.clone(), ..Default::default() });
        return true;
    }
    false
}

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
    if ensure_builds(&mut s) {
        *st.data.lock().unwrap() = s.clone();
        let _ = st.save(&s);
    }
    s
}

#[tauri::command]
fn save_settings(st: State<SettingsState>, settings: Settings) -> Result<(), String> {
    let mut s = settings;
    // Аккаунты меняются только своими командами — не даём интерфейсу их затереть.
    let old = cur(&st);
    s.accounts = old.accounts;
    s.builds = old.builds;
    // папку поменяли в настройках — это папка активной сборки
    if !same_dir(&old.game_dir, &s.game_dir) && !s.builds.iter().any(|b| same_dir(&b.dir, &s.game_dir)) {
        if let Some(b) = s.builds.iter_mut().find(|b| same_dir(&b.dir, &old.game_dir)) {
            b.dir = s.game_dir.clone();
        }
    }
    ensure_builds(&mut s);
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
        account.id = new_id();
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

// ---------- сборки игры ----------
#[tauri::command]
fn build_save(st: State<SettingsState>, mut build: Build) -> Result<Settings, String> {
    build.name = build.name.trim().to_string();
    build.dir = build.dir.trim().to_string();
    if build.name.is_empty() {
        return Err("Дайте сборке название, например «Зимняя»".into());
    }
    if !Path::new(&build.dir).join("gta_sa.exe").exists() {
        return Err("В этой папке нет gta_sa.exe. Выберите папку, где лежит игра.".into());
    }
    let mut s = cur(&st);
    if s.builds.iter().any(|b| b.id != build.id && same_dir(&b.dir, &build.dir)) {
        return Err("Эта папка уже добавлена как другая сборка".into());
    }
    if build.id.is_empty() {
        build.id = new_id();
        if s.builds.is_empty() || s.game_dir.trim().is_empty() {
            s.game_dir = build.dir.clone();
        }
        s.builds.push(build);
    } else if let Some(b) = s.builds.iter_mut().find(|b| b.id == build.id) {
        if same_dir(&b.dir, &s.game_dir) {
            s.game_dir = build.dir.clone();
        }
        *b = build;
    }
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

/// Убирает сборку из списка. Файлы на диске не трогает.
#[tauri::command]
fn build_delete(st: State<SettingsState>, id: String) -> Result<Settings, String> {
    let mut s = cur(&st);
    let was_active = s.builds.iter().any(|b| b.id == id && same_dir(&b.dir, &s.game_dir));
    s.builds.retain(|b| b.id != id);
    if was_active {
        s.game_dir = s.builds.first().map(|b| b.dir.clone()).unwrap_or_default();
    }
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

#[tauri::command]
fn build_use(st: State<SettingsState>, id: String) -> Result<Settings, String> {
    let mut s = cur(&st);
    let b = s.builds.iter().find(|b| b.id == id).ok_or("Сборка не найдена")?;
    s.game_dir = b.dir.clone();
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

/// Папка для проверки файлов: активная или одна из сохранённых сборок (чужие пути не принимаем).
fn work_dir(s: &Settings, dir: &Option<String>) -> Result<std::path::PathBuf, String> {
    match dir {
        None => Ok(launch::game_exe(s)?.parent().unwrap().to_path_buf()),
        Some(d) => {
            let b = s.builds.iter().find(|b| same_dir(&b.dir, d)).ok_or("Такой сборки нет в списке")?;
            let p = Path::new(b.dir.trim());
            if !p.join("gta_sa.exe").exists() {
                return Err(format!("В папке {} нет gta_sa.exe", p.display()));
            }
            Ok(p.to_path_buf())
        }
    }
}

/// Копия сборки: новая папка <parent>\<название>, потом она появляется в списке сборок.
#[tauri::command]
async fn build_copy(app: AppHandle, st: State<'_, SettingsState>, cs: State<'_, CopyState>, id: String, name: String, parent: String, note: String) -> Result<Settings, String> {
    use std::sync::atomic::Ordering;
    let folder = extras::folder_name(&name);
    if folder.is_empty() {
        return Err("Дайте копии название, например «Зимняя»".into());
    }
    let s = cur(&st);
    let from = s.builds.iter().find(|b| b.id == id).ok_or("Сборка не найдена")?.clone();
    let src = from.dir.trim().to_string();
    let dst = Path::new(parent.trim()).join(&folder);
    if cs.busy.swap(true, Ordering::SeqCst) {
        return Err("Уже идёт копирование другой сборки".into());
    }
    cs.cancel.store(false, Ordering::SeqCst);
    let (cancel, to) = (cs.cancel.clone(), dst.clone());
    let r = tokio::task::spawn_blocking(move || {
        let emit = |done: u64, total: u64, file: &str| { let _ = app.emit("copy-progress", (done, total, file.to_string())); };
        extras::copy_build(Path::new(&src), &to, &cancel, &emit)
    }).await;
    cs.busy.store(false, Ordering::SeqCst);
    r.map_err(|e| e.to_string())??;
    let mut s = cur(&st);
    s.builds.push(Build { id: new_id(), name: name.trim().into(), dir: dst.to_string_lossy().to_string(), note, parent: from.name });
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

/// Открывает в проводнике папку moonloader сборки (если её нет — папку игры).
#[tauri::command]
fn build_open_dir(app: AppHandle, st: State<SettingsState>, id: String) -> Result<bool, String> {
    use tauri_plugin_opener::OpenerExt;
    let s = cur(&st);
    let dir = Path::new(s.builds.iter().find(|b| b.id == id).ok_or("Сборка не найдена")?.dir.trim()).to_path_buf();
    let ml = dir.join("moonloader");
    let (p, found) = if ml.is_dir() { (ml, true) } else { (dir, false) };
    app.opener().open_path(p.to_string_lossy().to_string(), None::<&str>).map_err(|e| e.to_string())?;
    Ok(found)
}

#[tauri::command]
fn build_copy_cancel(cs: State<CopyState>) {
    cs.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
}

// ---------- скрипты: вкл/выкл и установка скачанного файла ----------
#[tauri::command]
fn script_toggle(st: State<SettingsState>, dir: String, file: String, on: bool) -> Result<(), String> {
    extras::script_toggle(&work_dir(&cur(&st), &Some(dir))?, &file, on)
}

#[tauri::command]
fn script_downloads(app: AppHandle, since: u64) -> Result<Vec<extras::Found>, String> {
    let d = app.path().download_dir().map_err(|e| e.to_string())?;
    Ok(extras::new_downloads(&d, since))
}

#[tauri::command]
fn script_package(path: String) -> Result<Vec<String>, String> {
    extras::package_files(Path::new(&path))
}

#[tauri::command]
fn script_install(st: State<SettingsState>, dir: String, file: String, path: String) -> Result<extras::Installed, String> {
    if launch::game_count() > 0 {
        return Err("Сначала закройте игру: пока она запущена, скрипты менять нельзя.".into());
    }
    extras::install_script(&work_dir(&cur(&st), &Some(dir))?, &file, Path::new(&path), &new_id())
}

#[tauri::command]
async fn get_tools(net: State<'_, Net>) -> Result<Vec<news::Item>, String> {
    news::tools(&net.0).await
}

#[tauri::command]
async fn diagnose(st: State<'_, SettingsState>) -> Result<Vec<extras::Check>, String> {
    let dir = cur(&st).game_dir;
    tokio::task::spawn_blocking(move || extras::diagnose(&dir, launch::game_count())).await.map_err(|e| e.to_string())
}

// ---------- скриншоты ----------
fn shots_dirs(app: &AppHandle, st: &State<SettingsState>) -> Vec<std::path::PathBuf> {
    let b: Vec<String> = cur(st).builds.into_iter().map(|b| b.dir).collect();
    extras::shot_dirs(app.path().document_dir().ok(), &b)
}

#[tauri::command]
fn get_shots(app: AppHandle, st: State<SettingsState>) -> Vec<extras::Shot> {
    let dirs = shots_dirs(&app, &st);
    for d in &dirs {
        let _ = app.asset_protocol_scope().allow_directory(d, false);
    }
    extras::list_shots(&dirs)
}

/// Открывает проводник на снимке (только из папок скриншотов).
#[tauri::command]
fn show_shot(app: AppHandle, st: State<SettingsState>, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let p = Path::new(&path);
    if !shots_dirs(&app, &st).iter().any(|d| p.parent() == Some(d.as_path())) {
        return Err("Файл не из папки скриншотов".into());
    }
    app.opener().reveal_item_in_dir(p).map_err(|e| e.to_string())
}

/// Уведомление Windows о начале x2/x4 PayDay на выбранном сервере.
#[tauri::command]
fn win_notify(app: AppHandle, title: String, body: String) -> Result<(), String> {
    notify(&app, &title, &body)
}

/// Сверяет скрипты moonloader каждой сборки с каталогом arz-wiki.com. Каталог хранится на диске сутки.
#[derive(serde::Serialize)]
struct BuildScripts {
    dir: String,
    error: String,
    scripts: Vec<scripts::ScriptState>,
}

#[tauri::command]
async fn check_scripts(app: AppHandle, st: State<'_, SettingsState>, net: State<'_, Net>, force: bool) -> Result<Vec<BuildScripts>, String> {
    let s = cur(&st);
    let cache = app.path().app_config_dir().map_err(|e| e.to_string())?.join("scripts-catalog.json");
    let fresh = std::fs::metadata(&cache).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).map(|d| d.as_secs() < 24 * 3600).unwrap_or(false);
    let cached: Option<Vec<news::Item>> = std::fs::read_to_string(&cache).ok().and_then(|t| serde_json::from_str(&t).ok());
    let catalog = match (fresh && !force, cached) {
        (true, Some(c)) if !c.is_empty() => c,
        (_, old) => match news::scripts_catalog(&net.0).await {
            Ok(c) if !c.is_empty() => {
                let _ = std::fs::write(&cache, serde_json::to_vec(&c).unwrap_or_default());
                c
            }
            Ok(_) | Err(_) if old.as_ref().map(|o| !o.is_empty()).unwrap_or(false) => old.unwrap(),
            Ok(_) => return Err("Каталог скриптов на сайте пуст".into()),
            Err(e) => {
                eprintln!("каталог скриптов: {e}");
                return Err("Каталог скриптов arz-wiki.com сейчас недоступен. Проверьте интернет и попробуйте через минуту.".into());
            }
        },
    };
    Ok(s.builds.iter().map(|b| match scripts::scan_local(Path::new(b.dir.trim())) {
        Ok(l) => BuildScripts { dir: b.dir.clone(), error: String::new(), scripts: scripts::compare(&l, &catalog) },
        Err(e) => BuildScripts { dir: b.dir.clone(), error: e, scripts: vec![] },
    }).collect())
}

// ---------- баннер ----------
#[tauri::command]
async fn get_banners(net: State<'_, Net>, ads: State<'_, AdUrls>) -> Result<Vec<news::Banner>, String> {
    let list = news::fetch_banners(&net.0).await;
    *ads.0.lock().unwrap() = list.iter().map(|b| b.url.clone()).collect();
    Ok(list)
}

#[tauri::command]
fn open_ad(app: AppHandle, ads: State<AdUrls>, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !ads.0.lock().unwrap().contains(&url) {
        return Err("Ссылка не из списка баннеров".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

// ---------- напоминание о PayDay ----------
const APP_ID: &str = "com.arzwiki.launcher";

/// Чтобы Windows показывала уведомления с нашим названием и иконкой, а не от имени PowerShell.
fn register_toast_app(icon_dir: &Path) {
    let icon = icon_dir.join("toast-icon.png");
    if !icon.exists() {
        let _ = std::fs::create_dir_all(icon_dir);
        let _ = std::fs::write(&icon, include_bytes!("../icons/128x128.png"));
    }
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    if let Ok((k, _)) = hkcu.create_subkey(format!("Software\\Classes\\AppUserModelId\\{APP_ID}")) {
        let _ = k.set_value("DisplayName", &"arz-wiki launcher".to_string());
        let _ = k.set_value("IconUri", &icon.to_string_lossy().to_string());
    }
}

fn notify(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    app.notification().builder().title(title).body(body).show().map_err(|e| e.to_string())
}

fn local_hour_minute() -> (u16, u16) {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    (t.wHour, t.wMinute)
}

/// PayDay приходит в начале каждого часа. В :55 напоминаем, если это включено и игра не запущена.
fn payday_watch(app: AppHandle) {
    std::thread::spawn(move || {
        let mut done_hour = u16::MAX;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(15));
            let on = app.state::<SettingsState>().data.lock().unwrap().payday_notify;
            let (h, m) = local_hour_minute();
            if on && m == 55 && h != done_hour {
                done_hour = h;
                if launch::game_count() == 0 {
                    let _ = notify(&app, "До PayDay 5 минут", "Зайдите в игру, чтобы не пропустить зарплату.");
                }
            }
        }
    });
}

#[tauri::command]
fn payday_notify_set(app: AppHandle, st: State<SettingsState>, on: bool) -> Result<(), String> {
    let mut s = cur(&st);
    s.payday_notify = on;
    st.save(&s)?;
    *st.data.lock().unwrap() = s;
    if on {
        notify(&app, "Напоминание о PayDay включено", "За 5 минут до PayDay придёт такое уведомление. Лаунчер должен быть открыт или свёрнут в трей.")?;
    }
    Ok(())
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
async fn check_files(app: AppHandle, st: State<'_, SettingsState>, net: State<'_, Net>, cache: State<'_, ManifestCache>, only_base: bool, dir: Option<String>) -> Result<updater::ScanReport, String> {
    let s = cur(&st);
    let tag = dir.clone().unwrap_or_default();
    let dir = work_dir(&s, &dir)?;
    let (base, list) = get_manifest(&net, &cache, &s).await?;
    tokio::task::spawn_blocking(move || {
        let emit = |mut p: updater::Progress| { p.tag = tag.clone(); let _ = app.emit("upd-progress", p); };
        updater::scan(&emit, &dir, &list, only_base, &base)
    })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn download_files(app: AppHandle, st: State<'_, SettingsState>, net: State<'_, Net>, cache: State<'_, ManifestCache>, paths: Vec<String>, dir: Option<String>) -> Result<u32, String> {
    let s = cur(&st);
    let tag = dir.clone().unwrap_or_default();
    let dir = work_dir(&s, &dir)?;
    let (base, list) = get_manifest(&net, &cache, &s).await?;
    let emit = move |mut p: updater::Progress| { p.tag = tag.clone(); let _ = app.emit("upd-progress", p); };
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
        let _ = w.set_size(LogicalSize::new(1180.0, 760.0));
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
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            // ARZ_LAUNCHER_CONFIG — отдельная папка настроек для проверки, чтобы не трогать настройки игрока.
            let dir = match std::env::var_os("ARZ_LAUNCHER_CONFIG") { Some(d) => std::path::PathBuf::from(d), None => app.path().app_config_dir()? };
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
            app.manage(AdUrls(Mutex::new(vec![])));
            app.manage(CopyState { cancel: Default::default(), busy: Default::default() });
            register_toast_app(&dir);
            if !silent_update {
                payday_watch(app.handle().clone());
            }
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
            build_save,
            build_delete,
            build_use,
            build_copy,
            build_copy_cancel,
            build_open_dir,
            script_toggle,
            script_downloads,
            script_package,
            script_install,
            get_tools,
            diagnose,
            get_shots,
            show_shot,
            win_notify,
            check_scripts,
            get_banners,
            open_ad,
            payday_notify_set,
            start_tab
        ])
        .run(tauri::generate_context!())
        .expect("ошибка запуска лаунчера");
}
