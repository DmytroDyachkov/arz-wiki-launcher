mod care;
mod credentials;
mod drop;
mod extras;
mod install;
mod launch;
mod mods;
mod news;
mod scripts;
mod self_update;
mod servers;
mod sessions;
mod settings;
mod single;
mod transfer;
mod updater;
#[cfg(test)]
mod tests;

use settings::{same_dir, Account, Build, Settings, SettingsState};
use std::path::Path;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewWindow};

/// HTTP-клиент лаунчера. При включённой экономии трафика (opts.saver) любой выход в интернет запрещён.
struct Net { http: reqwest::Client, saver: std::sync::atomic::AtomicBool }
const SAVER_MSG: &str = "Включена экономия трафика: лаунчер не выходит в интернет. Выключите её в настройках.";
impl Net {
    fn off(&self) -> bool { self.saver.load(std::sync::atomic::Ordering::Relaxed) }
    fn c(&self) -> Result<&reqwest::Client, String> {
        if self.off() { Err(SAVER_MSG.into()) } else { Ok(&self.http) }
    }
}
/// Кеш манифеста: (адрес CDN + вариант текстур, список файлов).
struct ManifestCache(Mutex<Option<(String, String, Vec<updater::Entry>)>>);
/// Флаг отмены копирования сборки и признак, что копирование идёт.
struct CopyState { cancel: std::sync::Arc<std::sync::atomic::AtomicBool>, busy: std::sync::Arc<std::sync::atomic::AtomicBool> }
/// Установка игры с нуля: флаг остановки и признак, что она идёт.
struct InstallState { cancel: std::sync::Arc<std::sync::atomic::AtomicBool>, busy: std::sync::atomic::AtomicBool }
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
    s.installing = old.installing;
    // экономию трафика меняет только saver_set
    match old.opts.get("saver") { Some(v) => { s.opts.insert("saver".into(), *v); } None => { s.opts.remove("saver"); } }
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
    servers::fetch(net.c()?).await
}

/// Пингует все серверы параллельно; каждый результат сразу уходит в интерфейс событием "ping-result".
#[tauri::command]
async fn ping_servers(app: AppHandle, net: State<'_, Net>, list: Vec<(u32, String, u16)>) -> Result<Vec<servers::PingResult>, String> {
    net.c()?;
    let futs = list.into_iter().map(|(n, h, p)| {
        let app = app.clone();
        async move {
            let r = servers::ping(n, h, p).await;
            let _ = app.emit("ping-result", r.clone());
            r
        }
    });
    Ok(futures_util::future::join_all(futs).await)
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
fn launch_game(app: AppHandle, st: State<SettingsState>, log: State<sessions::Sessions>, host: String, port: u16, nick: String, server: Option<String>, safe: Option<bool>) -> Result<launch::LaunchResult, String> {
    let s = cur(&st);
    let mut r = launch::launch(&s, &host, port, &nick, safe.unwrap_or(false))?;
    let now = sessions::now_ms();
    log.add(sessions::Session {
        pid: r.pid, start: now, end: now, nick: nick.clone(), server: server.unwrap_or_default(),
        build: s.builds.iter().find(|b| same_dir(&b.dir, &s.game_dir)).map(|b| b.name.clone()).unwrap_or_default(), dir: s.game_dir.clone(),
    });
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
        build.sets = std::mem::take(&mut b.sets); // наборы меняются своими командами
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
    s.builds.push(Build { id: new_id(), name: name.trim().into(), dir: dst.to_string_lossy().to_string(), note, parent: from.name, sets: from.sets });
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

/// Открывает в проводнике папку moonloader сборки (если её нет — папку игры). sub — другая папка: cleo, SAMPFUNCS, modloader, "" — корень.
#[tauri::command]
fn build_open_dir(app: AppHandle, st: State<SettingsState>, id: String, sub: Option<String>) -> Result<bool, String> {
    use tauri_plugin_opener::OpenerExt;
    let s = cur(&st);
    let dir = Path::new(s.builds.iter().find(|b| b.id == id).ok_or("Сборка не найдена")?.dir.trim()).to_path_buf();
    let sub = sub.filter(|x| ["", "cleo", "SAMPFUNCS", "modloader"].contains(&x.as_str())).unwrap_or_else(|| "moonloader".into());
    let ml = if sub.is_empty() { dir.clone() } else { dir.join(sub) };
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

fn build_of<'a>(s: &'a mut Settings, id: &str) -> Result<&'a mut Build, String> {
    s.builds.iter_mut().find(|b| b.id == id).ok_or_else(|| "Сборка не найдена".into())
}

/// Запоминает, какие скрипты сейчас включены, под названием набора.
#[tauri::command]
fn set_save(st: State<SettingsState>, id: String, name: String) -> Result<Settings, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Дайте набору название, например «Для капта»".into());
    }
    let mut s = cur(&st);
    let b = build_of(&mut s, &id)?;
    let files = scripts::scan_local(Path::new(b.dir.trim()))?.into_iter().filter(|x| !x.off).map(|x| x.file).collect();
    let set = settings::ScriptSet { name, files };
    match b.sets.iter_mut().find(|x| x.name == set.name) {
        Some(x) => *x = set,
        None => b.sets.push(set),
    }
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

#[tauri::command]
fn set_delete(st: State<SettingsState>, id: String, name: String) -> Result<Settings, String> {
    let mut s = cur(&st);
    build_of(&mut s, &id)?.sets.retain(|x| x.name != name);
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

/// Включает набор. name = None — включить все скрипты.
#[tauri::command]
fn set_apply(st: State<SettingsState>, id: String, name: Option<String>) -> Result<(usize, usize), String> {
    let mut s = cur(&st);
    let b = build_of(&mut s, &id)?;
    let files = match &name {
        Some(n) => Some(b.sets.iter().find(|x| &x.name == n).ok_or("Набор не найден")?.files.clone()),
        None => None,
    };
    extras::apply_set(Path::new(b.dir.trim()), files.as_deref())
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

// ---------- файл или архив, брошенный на сборку ----------
/// Файлы клиента, которые нельзя заменить архивом: корень игры и всё, что Аризона проверяет при каждом входе.
fn client_files(cache: &ManifestCache) -> std::collections::HashSet<String> {
    let mut set = official_root(cache);
    if let Some((_, _, list)) = cache.0.lock().unwrap().as_ref() {
        set.extend(list.iter().filter(|e| e.kind == updater::Kind::Check).map(|e| e.path.to_lowercase()));
    }
    set
}

fn drop_cache(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app.path().app_cache_dir().map_err(|e| e.to_string())?.join("drop"))
}

/// Что внутри брошенных файлов и куда они лягут. Ничего не меняет.
#[tauri::command]
async fn drop_plan(app: AppHandle, st: State<'_, SettingsState>, cache: State<'_, ManifestCache>, id: String, paths: Vec<String>, answers: drop::Answers) -> Result<drop::Plan, String> {
    let (dir, client, tmp) = (build_dir(&st, &id)?, client_files(&cache), drop_cache(&app)?);
    let paths: Vec<std::path::PathBuf> = paths.into_iter().map(Into::into).collect();
    tokio::task::spawn_blocking(move || drop::plan(&dir, &paths, &answers, &client, &tmp)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn drop_install(app: AppHandle, st: State<'_, SettingsState>, cache: State<'_, ManifestCache>, cs: State<'_, CopyState>, id: String, paths: Vec<String>, answers: drop::Answers) -> Result<drop::Done, String> {
    use std::sync::atomic::Ordering;
    game_closed("скрипты и моды менять нельзя.")?;
    let (dir, client, tmp) = (build_dir(&st, &id)?, client_files(&cache), drop_cache(&app)?);
    let paths: Vec<std::path::PathBuf> = paths.into_iter().map(Into::into).collect();
    if cs.busy.swap(true, Ordering::SeqCst) {
        return Err("Дождитесь конца другой установки или копирования сборки".into());
    }
    let r = tokio::task::spawn_blocking(move || drop::install(&dir, &paths, &answers, &client, &tmp, sessions::now_ms())).await;
    cs.busy.store(false, Ordering::SeqCst);
    r.map_err(|e| e.to_string())?
}

/// Убирает временные файлы распакованных rar и 7z.
#[tauri::command]
fn drop_clean(app: AppHandle) {
    if let Ok(d) = drop_cache(&app) {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[tauri::command]
async fn get_tools(net: State<'_, Net>) -> Result<Vec<news::Item>, String> {
    news::tools(net.c()?).await
}

#[tauri::command]
async fn diagnose(st: State<'_, SettingsState>) -> Result<Vec<extras::Check>, String> {
    let dir = cur(&st).game_dir;
    tokio::task::spawn_blocking(move || extras::diagnose(&dir, launch::game_count())).await.map_err(|e| e.to_string())
}

// ---------- скриншоты ----------
fn shots_dirs(app: &AppHandle, st: &State<SettingsState>) -> Vec<(std::path::PathBuf, &'static str, String)> {
    let b: Vec<String> = cur(st).builds.into_iter().map(|b| b.dir).collect();
    extras::shot_dirs(app.path().document_dir().ok(), &b)
}

#[tauri::command]
fn get_shots(app: AppHandle, st: State<SettingsState>, log: State<sessions::Sessions>) -> Vec<extras::Shot> {
    let dirs = shots_dirs(&app, &st);
    for d in &dirs {
        let _ = app.asset_protocol_scope().allow_directory(&d.0, false);
    }
    let mut v = extras::list_shots(&dirs);
    sessions::tag(&mut v, &log.list.lock().unwrap());
    v
}

/// Открывает проводник на снимке (только из папок скриншотов).
#[tauri::command]
fn show_shot(app: AppHandle, st: State<SettingsState>, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let p = Path::new(&path);
    if !shots_dirs(&app, &st).iter().any(|d| p.parent() == Some(d.0.as_path())) {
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
    let catalog = if net.off() {
        // без интернета: сверяем с сохранённым каталогом, а если его нет — просто показываем свои скрипты
        cached.unwrap_or_default()
    } else { match (fresh && !force, cached) {
        (true, Some(c)) if !c.is_empty() => c,
        (_, old) => match news::scripts_catalog(net.c()?).await {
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
    } };
    Ok(s.builds.iter().map(|b| match scripts::scan_local(Path::new(b.dir.trim())) {
        Ok(l) => BuildScripts { dir: b.dir.clone(), error: String::new(), scripts: scripts::compare(&l, &catalog) },
        Err(e) => BuildScripts { dir: b.dir.clone(), error: e, scripts: vec![] },
    }).collect())
}

// ---------- откат, сравнение, очистка, настройки игры, статистика ----------
fn build_dir(st: &State<SettingsState>, id: &str) -> Result<std::path::PathBuf, String> {
    let s = cur(st);
    let b = s.builds.iter().find(|b| b.id == id).ok_or("Сборка не найдена")?;
    let d = std::path::PathBuf::from(b.dir.trim());
    if !d.is_dir() {
        return Err("Папка сборки не найдена на диске".into());
    }
    Ok(d)
}

fn game_closed(what: &str) -> Result<(), String> {
    if launch::game_count() > 0 {
        return Err(format!("Сначала закройте игру: {what}"));
    }
    Ok(())
}

/// Папка «Документы». В проверочном запуске её подменяет ARZ_LAUNCHER_DOCS, чтобы не трогать настройки настоящей игры.
fn docs_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    match std::env::var_os("ARZ_LAUNCHER_DOCS") {
        Some(d) => Ok(d.into()),
        None => app.path().document_dir().map_err(|e| e.to_string()),
    }
}

fn dl_cache(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app.path().app_cache_dir().map_err(|e| e.to_string())?.join("catalog"))
}

#[tauri::command]
fn build_snaps(st: State<SettingsState>, id: String) -> Result<Vec<care::Snap>, String> {
    Ok(care::snaps(&build_dir(&st, &id)?))
}

#[tauri::command]
async fn build_restore(st: State<'_, SettingsState>, id: String, snap: String) -> Result<(usize, usize), String> {
    game_closed("файлы сборки заняты.")?;
    let d = build_dir(&st, &id)?;
    tokio::task::spawn_blocking(move || care::restore(&d, &snap)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn build_compare(st: State<'_, SettingsState>, a: String, b: String) -> Result<care::Diff, String> {
    let (da, db) = (build_dir(&st, &a)?, build_dir(&st, &b)?);
    tokio::task::spawn_blocking(move || care::compare(&care::mod_list(&da), &care::mod_list(&db))).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn junk_scan(app: AppHandle, st: State<'_, SettingsState>, id: String) -> Result<Vec<care::Junk>, String> {
    let (d, c) = (build_dir(&st, &id)?, dl_cache(&app)?);
    tokio::task::spawn_blocking(move || care::junk_scan(&d, &c)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn junk_clean(app: AppHandle, st: State<'_, SettingsState>, id: String, keys: Vec<String>) -> Result<(usize, u64), String> {
    game_closed("она держит журналы и кеш открытыми.")?;
    let (d, c) = (build_dir(&st, &id)?, dl_cache(&app)?);
    tokio::task::spawn_blocking(move || care::junk_clean(&d, &c, &keys)).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn game_cfg_get(app: AppHandle) -> Result<care::GameCfg, String> {
    Ok(care::cfg_read(&docs_dir(&app)?))
}

#[tauri::command]
fn game_cfg_set(app: AppHandle, values: std::collections::BTreeMap<String, i32>, draw: Option<u8>) -> Result<care::GameCfg, String> {
    game_closed("при выходе она запишет свои настройки поверх.")?;
    let d = docs_dir(&app)?;
    care::cfg_write(&d, &values, draw)?;
    Ok(care::cfg_read(&d))
}

/// Журнал запусков игры для статистики: только время, ник, сервер и сборка. Лежит и считается на этом ПК.
#[tauri::command]
fn get_sessions(log: State<sessions::Sessions>) -> Vec<sessions::Session> {
    log.list.lock().unwrap().clone()
}

/// Избранные серверы с онлайном в меню значка у часов.
#[tauri::command]
fn tray_set(app: AppHandle, items: Vec<(u32, String)>, tip: String) -> Result<(), String> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    let Some(tray) = app.tray_by_id("main") else { return Ok(()) };
    let e = |x: tauri::Error| x.to_string();
    let menu = Menu::new(&app).map_err(e)?;
    for (n, label) in items.iter().take(10) {
        let text: String = label.chars().take(60).collect();
        menu.append(&MenuItem::with_id(&app, format!("srv:{n}"), text, true, None::<&str>).map_err(e)?).map_err(e)?;
    }
    if !items.is_empty() {
        menu.append(&PredefinedMenuItem::separator(&app).map_err(e)?).map_err(e)?;
    }
    menu.append(&MenuItem::with_id(&app, "show", "Открыть лаунчер", true, None::<&str>).map_err(e)?).map_err(e)?;
    menu.append(&MenuItem::with_id(&app, "quit", "Выход", true, None::<&str>).map_err(e)?).map_err(e)?;
    tray.set_menu(Some(menu)).map_err(e)?;
    let tip: String = tip.chars().take(120).collect();
    tray.set_tooltip(Some(if tip.is_empty() { "arz-wiki launcher".to_string() } else { tip })).map_err(e)
}

/// Уведомление Windows, по щелчку открывает страницу arz-wiki.com или нужный раздел лаунчера.
#[tauri::command]
fn notify_open(app: AppHandle, title: String, body: String, url: String, tab: String) -> Result<(), String> {
    if !url.is_empty() && !url.starts_with("https://arz-wiki.com/") {
        return Err("Уведомление может открыть только страницу arz-wiki.com".into());
    }
    if std::env::var_os("ARZ_LAUNCHER_MUTE").is_some() {
        eprintln!("уведомление (без показа): {title} | {body} | {url}{tab}");
        return Ok(());
    }
    let app2 = app.clone();
    tauri_winrt_notification::Toast::new(APP_ID)
        .title(&title)
        .text1(&body)
        .on_activated(move |_| {
            if url.is_empty() {
                show_main(&app2);
                let _ = app2.emit("notify-tab", tab.clone());
            } else {
                use tauri_plugin_opener::OpenerExt;
                let _ = app2.opener().open_url(url.clone(), None::<&str>);
            }
            Ok(())
        })
        .show()
        .map_err(|e| e.to_string())
}

// ---------- баннер ----------
#[tauri::command]
async fn get_banners(net: State<'_, Net>, ads: State<'_, AdUrls>) -> Result<Vec<news::Banner>, String> {
    let list = news::fetch_banners(net.c()?).await;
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

/// Раз в 15 секунд: отмечаем, что игра идёт, а когда она закрыта — возвращаем загрузчики скриптов.
fn game_watch(app: AppHandle) {
    std::thread::spawn(move || loop {
        let pids = launch::game_pids();
        if pids.is_empty() {
            let dirs: Vec<String> = app.state::<SettingsState>().data.lock().unwrap().builds.iter().map(|b| b.dir.clone()).collect();
            launch::scripts_restore_idle(&dirs);
        } else {
            app.state::<sessions::Sessions>().tick(&pids, sessions::now_ms());
        }
        std::thread::sleep(std::time::Duration::from_secs(15));
    });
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
    if let Some((k, b, v)) = cache.0.lock().unwrap().as_ref() {
        if *k == key {
            return Ok((b.clone(), v.clone()));
        }
    }
    let (base, list) = match updater::manifest(net.c()?, &base, variant).await {
        Ok(l) => (base, l),
        Err(e) => {
            // основной CDN не ответил — пробуем второй
            let alt = updater::cdn_base(1 - s.cdn.min(1), s.opt("test_branch"));
            (alt.clone(), updater::manifest(net.c()?, &alt, variant).await.map_err(|_| e)?)
        }
    };
    *cache.0.lock().unwrap() = Some((key, base.clone(), list.clone()));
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
    updater::download(&emit, net.c()?, &base, &dir, &list, &paths).await
}

// ---------- вышло ли обновление игры ----------
/// Метка версии списка файлов (ETag) на CDN и папки сборок, которые с ней уже сверены.
/// Метку узнаём коротким запросом HEAD; полный список (200 КБ) качаем только когда она сменилась.
struct GameSync { etag: Mutex<String>, synced: Mutex<std::collections::BTreeMap<String, String>>, path: std::path::PathBuf }

#[derive(serde::Serialize)]
struct GameUpdate {
    files: usize,
    bytes: u64,
    paths: Vec<String>,
}

#[tauri::command]
async fn game_update_check(st: State<'_, SettingsState>, net: State<'_, Net>, cache: State<'_, ManifestCache>, sync: State<'_, GameSync>, force: bool) -> Result<Option<GameUpdate>, String> {
    let s = cur(&st);
    let dir = s.game_dir.trim().to_string();
    if dir.is_empty() || !Path::new(&dir).join("gta_sa.exe").exists() {
        return Ok(None);
    }
    let base = updater::cdn_base(s.cdn, s.opt("test_branch"));
    let r = net.c()?.head(format!("{base}/game.json")).timeout(std::time::Duration::from_secs(10)).send().await.map_err(|e| e.to_string())?;
    let h = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let etag = format!("{}|{}|{}", h("etag"), h("last-modified"), s.opt("new_textures"));
    let key = dir.to_lowercase();
    if !force && sync.synced.lock().unwrap().get(&key) == Some(&etag) {
        return Ok(None);
    }
    if *sync.etag.lock().unwrap() != etag {
        *cache.0.lock().unwrap() = None; // список на CDN сменился — старый в памяти не годится
        *sync.etag.lock().unwrap() = etag.clone();
    }
    let (base, list) = get_manifest(&net, &cache, &s).await?;
    let d = std::path::PathBuf::from(&dir);
    let rep = tokio::task::spawn_blocking(move || updater::scan(&|_| {}, &d, &list, false, &base)).await.map_err(|e| e.to_string())?;
    if rep.changed.is_empty() {
        let mut m = sync.synced.lock().unwrap();
        m.insert(key, etag);
        let _ = std::fs::write(&sync.path, serde_json::to_vec(&*m).unwrap_or_default());
        return Ok(None);
    }
    Ok(Some(GameUpdate { files: rep.changed.len(), bytes: rep.download_bytes, paths: rep.changed.into_iter().map(|c| c.path).collect() }))
}

// ---------- журнал MoonLoader, вылеты, сторонние моды ----------
/// Официальные имена в корне игры: из списка CDN, если он уже скачан, иначе встроенный список .asi.
fn official_root(cache: &ManifestCache) -> std::collections::HashSet<String> {
    let mut set: std::collections::HashSet<String> = mods::OFFICIAL_ASI.iter().map(|s| s.to_string()).collect();
    if let Some((_, _, list)) = cache.0.lock().unwrap().as_ref() {
        set.extend(list.iter().filter(|e| !e.path.contains('/')).map(|e| e.path.to_lowercase()));
    }
    set
}

#[derive(serde::Serialize)]
struct Troubles {
    ml: mods::MlLog,
    crash: mods::Crash,
    mods: Vec<mods::RootMod>,
}

#[tauri::command]
fn troubles(st: State<SettingsState>, cache: State<ManifestCache>, dir: Option<String>) -> Result<Troubles, String> {
    let d = work_dir(&cur(&st), &dir)?;
    let off = official_root(&cache);
    Ok(Troubles { ml: mods::ml_log(&d), crash: mods::last_crash(&d, &off), mods: mods::root_mods(&d, &off) })
}

#[tauri::command]
fn mod_toggle(st: State<SettingsState>, dir: Option<String>, file: String, on: bool) -> Result<(), String> {
    mods::mod_toggle(&work_dir(&cur(&st), &dir)?, &file, on)
}

// ---------- сборка одним файлом и каталог ----------
#[derive(serde::Serialize)]
struct ExportPlan {
    files: usize,
    bytes: u64,
    changed: usize,
    changed_bytes: u64,
    config: bool,
    scripts: usize,
}

async fn export_picks(app: &AppHandle, net: &Net, cache: &ManifestCache, s: &Settings, b: &Build, with_config: bool, with_changed: bool) -> Result<Vec<mods::Pick>, String> {
    let (base, list) = get_manifest(net, cache, s).await?;
    let dir = std::path::PathBuf::from(b.dir.trim());
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let emit = |p: updater::Progress| { let _ = app.emit("xfer-progress", ("scan", p.done, p.total)); };
        // файлы клиента Аризоны (check: core.asi, samp.dll, gta_sa.exe, лимиты) не берём: официальный лаунчер
        // всё равно вернёт их, а старая версия из необновлённой сборки ломает игру у друга
        let client: std::collections::HashSet<String> = list.iter().filter(|e| e.kind == updater::Kind::Check).map(|e| e.path.to_lowercase()).collect();
        let changed: std::collections::HashSet<String> = if with_changed {
            updater::scan(&emit, &dir, &list, false, &base).changed.into_iter()
                .filter(|c| c.reason != "нет файла" && c.reason != "старый файл, удалить" && c.size > 0)
                .map(|c| c.path.to_lowercase()).filter(|p| !client.contains(p)).collect()
        } else {
            Default::default()
        };
        mods::export_plan(&dir, &list, &changed, with_config, with_changed)
    }).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn build_export_plan(app: AppHandle, st: State<'_, SettingsState>, net: State<'_, Net>, cache: State<'_, ManifestCache>, id: String, with_config: bool, with_changed: bool) -> Result<ExportPlan, String> {
    let s = cur(&st);
    let b = s.builds.iter().find(|b| b.id == id).ok_or("Сборка не найдена")?.clone();
    let picks = export_picks(&app, &net, &cache, &s, &b, with_config, with_changed).await?;
    let l = |p: &&mods::Pick| p.path.to_lowercase();
    Ok(ExportPlan {
        files: picks.len(),
        bytes: picks.iter().map(|p| p.size).sum(),
        changed: picks.iter().filter(|p| p.changed).count(),
        changed_bytes: picks.iter().filter(|p| p.changed).map(|p| p.size).sum(),
        config: std::path::Path::new(b.dir.trim()).join("moonloader").join("config").is_dir(),
        scripts: picks.iter().filter(|p| { let x = l(p); x.starts_with("moonloader/") && (x.ends_with(".lua") || x.ends_with(".luac")) }).count(),
    })
}

#[tauri::command]
async fn build_export(app: AppHandle, st: State<'_, SettingsState>, net: State<'_, Net>, cache: State<'_, ManifestCache>, cs: State<'_, CopyState>, id: String, path: String, with_config: bool, with_changed: bool, author: String) -> Result<u64, String> {
    use std::sync::atomic::Ordering;
    let s = cur(&st);
    let b = s.builds.iter().find(|b| b.id == id).ok_or("Сборка не найдена")?.clone();
    if cs.busy.swap(true, Ordering::SeqCst) {
        return Err("Уже идёт копирование или выгрузка другой сборки".into());
    }
    cs.cancel.store(false, Ordering::SeqCst);
    let run = async {
        let picks = export_picks(&app, &net, &cache, &s, &b, with_config, with_changed).await?;
        if picks.is_empty() {
            return Err("В сборке нет модов: она совпадает с чистой игрой".to_string());
        }
        let meta = mods::Meta {
            format: 1,
            name: b.name.clone(),
            note: b.note.clone(),
            author: author.trim().chars().take(40).collect(),
            created: chrono_today(),
            launcher: env!("CARGO_PKG_VERSION").into(),
            new_textures: s.opt("new_textures"),
        };
        let (dir, out, cancel, app2) = (std::path::PathBuf::from(b.dir.trim()), std::path::PathBuf::from(&path), cs.cancel.clone(), app.clone());
        tokio::task::spawn_blocking(move || {
            let emit = |d: u64, t: u64| { let _ = app2.emit("xfer-progress", ("pack", d, t)); };
            mods::export_zip(&dir, &picks, &meta, &out, &cancel, &emit)
        }).await.map_err(|e| e.to_string())?
    };
    let r = run.await;
    cs.busy.store(false, Ordering::SeqCst);
    r
}

fn chrono_today() -> String {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

#[tauri::command]
fn build_import_info(path: String) -> Result<mods::ImportInfo, String> {
    mods::import_info(Path::new(&path))
}

/// Ставит сборку из файла: into = id сборки — поверх неё; иначе делает копию сборки base и кладёт моды в копию.
#[tauri::command]
async fn build_import(app: AppHandle, st: State<'_, SettingsState>, cs: State<'_, CopyState>, path: String, base: String, name: String, into: Option<String>) -> Result<Settings, String> {
    use std::sync::atomic::Ordering;
    let info = mods::import_info(Path::new(&path))?;
    let s = cur(&st);
    if cs.busy.swap(true, Ordering::SeqCst) {
        return Err("Уже идёт копирование другой сборки".into());
    }
    cs.cancel.store(false, Ordering::SeqCst);
    let (cancel, app2, file) = (cs.cancel.clone(), app.clone(), std::path::PathBuf::from(&path));
    let target = match &into {
        Some(id) => Ok((s.builds.iter().find(|b| &b.id == id).ok_or("Сборка не найдена")?.dir.trim().to_string(), None)),
        None => {
            let from = s.builds.iter().find(|b| b.id == base).ok_or("Выберите сборку, на основе которой ставить").cloned();
            from.and_then(|f| {
                let nm = if name.trim().is_empty() { info.meta.name.clone() } else { name.trim().to_string() };
                let folder = extras::folder_name(&nm);
                if folder.is_empty() {
                    return Err("Дайте сборке название".into());
                }
                let parent = Path::new(f.dir.trim()).parent().ok_or("Неверная папка сборки")?.to_path_buf();
                Ok((parent.join(folder).to_string_lossy().to_string(), Some((nm, f))))
            })
        }
    };
    let run = async {
        let (dir, fresh) = target?;
        let d = std::path::PathBuf::from(&dir);
        let fresh2 = fresh.clone();
        let title = format!("Установка «{}»", info.meta.name);
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            if let Some((_, f)) = &fresh2 {
                let emit = |done: u64, total: u64, _: &str| { let _ = app2.emit("xfer-progress", ("copy", done, total)); };
                extras::copy_build(Path::new(f.dir.trim()), &d, &cancel, &emit)?;
            }
            let emit = |done: u64, total: u64| { let _ = app2.emit("xfer-progress", ("unpack", done, total)); };
            // ставим поверх своей сборки: заменённые файлы уходят в точку отката, чтобы можно было вернуть как было
            let mut snap = fresh2.is_none().then(|| care::SnapWriter::new(&d, &title, sessions::now_ms()));
            let r = mods::import_unpack(&file, &d, &cancel, &emit, snap.as_mut());
            if let Some(s) = snap {
                let _ = s.finish();
            }
            if r.is_err() && fresh2.is_some() {
                let _ = std::fs::remove_dir_all(&d); // своя новая папка: не оставляем полусборку
            }
            r.map(|_| ())
        }).await.map_err(|e| e.to_string())??;
        let mut s = cur(&st);
        if let Some((nm, f)) = fresh {
            let note = if info.meta.author.is_empty() { info.meta.note.clone() } else { format!("{} (автор: {})", info.meta.note, info.meta.author).trim().to_string() };
            s.builds.push(Build { id: new_id(), name: nm, dir, note, parent: f.name, sets: vec![] });
        }
        st.save(&s)?;
        *st.data.lock().unwrap() = s.clone();
        Ok(s)
    };
    let r = run.await;
    cs.busy.store(false, Ordering::SeqCst);
    r
}

/// Каталог сборок игроков: репозитории GitHub с меткой arz-wiki-build. Список держим 30 минут.
struct Catalog(Mutex<Option<(std::time::Instant, Vec<mods::CatalogItem>)>>);

#[tauri::command]
async fn catalog_list(net: State<'_, Net>, cat: State<'_, Catalog>, force: bool) -> Result<Vec<mods::CatalogItem>, String> {
    if !force {
        if let Some((t, l)) = cat.0.lock().unwrap().as_ref() {
            if t.elapsed() < std::time::Duration::from_secs(1800) {
                return Ok(l.clone());
            }
        }
    }
    let l = mods::catalog(net.c()?).await?;
    *cat.0.lock().unwrap() = Some((std::time::Instant::now(), l.clone()));
    Ok(l)
}

/// Скачивает файл сборки: по прямой ссылке из нашего списка или из последнего выпуска автора. Возвращает путь к файлу.
#[tauri::command]
async fn catalog_fetch(app: AppHandle, net: State<'_, Net>, cat: State<'_, Catalog>, id: String) -> Result<String, String> {
    let item = cat.0.lock().unwrap().as_ref().and_then(|(_, l)| l.iter().find(|x| x.id == id).cloned()).ok_or("Обновите каталог и попробуйте ещё раз")?;
    let a = if item.file.is_empty() {
        mods::latest_asset(net.c()?, &item.repo).await?
    } else {
        mods::Asset { url: item.file.clone(), name: item.name.clone(), size: item.size, tag: String::new() }
    };
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("catalog");
    let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let ext = if a.url.to_lowercase().ends_with(".arzbuild") || item.file.is_empty() { "arzbuild" } else { "zip" };
    let to = dir.join(format!("{safe}.{ext}"));
    let emit = |d: u64, t: u64| { let _ = app.emit("xfer-progress", ("download", d, t)); };
    mods::download(net.c()?, &a, &to, &emit).await?;
    Ok(to.to_string_lossy().to_string())
}

// ---------- установка игры с нуля ----------
#[derive(serde::Serialize)]
struct InstallInfo {
    dir: String,
    bytes: u64,
    files: usize,
    free: Option<u64>,
    /// Установка в эту папку уже начиналась.
    started: bool,
}

/// Ближайшая существующая папка: у новой папки место на диске иначе не узнать.
fn existing(p: &Path) -> &Path {
    p.ancestors().find(|x| x.is_dir()).unwrap_or(p)
}

/// Предлагаем диск, где больше свободного места.
#[tauri::command]
fn install_default_dir() -> String {
    let d = ('C'..='Z').map(|c| format!("{c}:\\")).filter(|d| Path::new(d).is_dir())
        .max_by_key(|d| extras::free_space(Path::new(d)).unwrap_or(0)).unwrap_or_else(|| "C:\\".into());
    format!("{d}Games\\Arizona RP")
}

#[tauri::command]
async fn install_info(st: State<'_, SettingsState>, net: State<'_, Net>, cache: State<'_, ManifestCache>, dir: String) -> Result<InstallInfo, String> {
    let p = updater::install_dir(&dir)?;
    let (_, list) = get_manifest(&net, &cache, &cur(&st)).await.map_err(|_| "Не получилось взять список файлов с CDN Аризоны. Проверьте интернет или VPN.")?;
    Ok(InstallInfo { bytes: list.iter().map(|e| e.size).sum(), files: list.len(), free: extras::free_space(existing(&p)), started: p.join(updater::MARK).exists(), dir: p.to_string_lossy().to_string() })
}

fn installing_set(st: &State<SettingsState>, dir: &str) -> Result<(), String> {
    let mut s = cur(st);
    s.installing = dir.into();
    st.save(&s)?;
    *st.data.lock().unwrap() = s;
    Ok(())
}

#[tauri::command]
async fn install_start(app: AppHandle, st: State<'_, SettingsState>, net: State<'_, Net>, cache: State<'_, ManifestCache>, ins: State<'_, InstallState>, dir: String, name: String) -> Result<Settings, String> {
    use std::sync::atomic::Ordering;
    let p = updater::install_dir(&dir)?;
    if ins.busy.swap(true, Ordering::SeqCst) {
        return Err("Установка уже идёт".into());
    }
    ins.cancel.store(false, Ordering::SeqCst);
    let run = async {
        *cache.0.lock().unwrap() = None; // список берём свежий: за время установки могло выйти обновление
        net.c()?;
        let (base, list) = get_manifest(&net, &cache, &cur(&st)).await.map_err(|_| "Не получилось взять список файлов с CDN Аризоны. Проверьте интернет или VPN.".to_string())?;
        installing_set(&st, &p.to_string_lossy())?;
        let emit = |x: updater::Progress| { let _ = app.emit("install-progress", x); };
        updater::install(&emit, net.c()?, &base, &p, &list, &ins.cancel).await
    };
    let r = run.await;
    ins.busy.store(false, Ordering::SeqCst);
    r?;
    let mut s = cur(&st);
    s.installing.clear();
    let d = p.to_string_lossy().to_string();
    if !s.builds.iter().any(|b| same_dir(&b.dir, &d)) {
        let name = if name.trim().is_empty() { "Основная".to_string() } else { name.trim().to_string() };
        s.builds.push(Build { id: new_id(), name, dir: d.clone(), ..Default::default() });
    }
    s.game_dir = d;
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(s)
}

#[tauri::command]
fn install_stop(ins: State<InstallState>) {
    ins.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Забыть незаконченную установку. Скачанные файлы остаются на диске.
#[tauri::command]
fn install_forget(st: State<SettingsState>) -> Result<(), String> {
    installing_set(&st, "")
}

/// Запускает установщик Microsoft из папки drivers активной сборки. Права администратора спросит сама Windows.
#[tauri::command]
fn run_driver(app: AppHandle, st: State<SettingsState>, kind: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let f = extras::DRIVERS.iter().find(|d| d.0 == kind).ok_or("Неизвестный установщик")?.1;
    let p = Path::new(cur(&st).game_dir.trim()).join(f);
    if !p.exists() {
        return Err("Установщика нет в папке игры".into());
    }
    app.opener().open_path(p.to_string_lossy().to_string(), None::<&str>).map_err(|e| e.to_string())
}

// ---------- перенос настроек ----------
#[tauri::command]
fn settings_export(st: State<SettingsState>, path: String, ui: std::collections::BTreeMap<String, bool>) -> Result<(), String> {
    if !path.to_lowercase().ends_with(".json") {
        return Err("Файл настроек должен заканчиваться на .json".into());
    }
    let v = serde_json::to_vec_pretty(&transfer::export(&cur(&st), ui)).map_err(|e| e.to_string())?;
    std::fs::write(path, v).map_err(|e| format!("Файл не записался: {e}"))
}

#[derive(serde::Serialize)]
struct Imported {
    settings: Settings,
    ui: std::collections::BTreeMap<String, bool>,
    report: transfer::Report,
}

#[tauri::command]
fn settings_import(st: State<SettingsState>, path: String) -> Result<Imported, String> {
    let p = transfer::read(Path::new(&path))?;
    let mut s = cur(&st);
    let (base, mut n) = (new_id(), 0);
    let report = transfer::merge(&mut s, p.settings, &mut || { n += 1; format!("{base}{n:x}") });
    st.save(&s)?;
    *st.data.lock().unwrap() = s.clone();
    Ok(Imported { settings: s, ui: p.ui, report })
}

// ---------- запуск вместе с Windows ----------
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

#[tauri::command]
fn autostart_get() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(RUN_KEY).and_then(|k| k.get_value::<String, _>(APP_ID)).is_ok()
}

#[tauri::command]
fn autostart_set(on: bool) -> Result<(), String> {
    let (k, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        k.set_value(APP_ID, &format!("\"{}\" --tray", exe.display())).map_err(|e| e.to_string())
    } else if k.get_value::<String, _>(APP_ID).is_ok() {
        k.delete_value(APP_ID).map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}

#[tauri::command]
async fn get_feed(net: State<'_, Net>) -> Result<news::Feed, String> {
    Ok(news::fetch(net.c()?).await)
}

#[tauri::command]
async fn get_official(net: State<'_, Net>) -> Result<news::Official, String> {
    Ok(news::fetch_official(net.c()?).await)
}

/// Экономия трафика: лаунчер перестаёт ходить в интернет совсем (новости, серверы, пинг, обновления).
#[tauri::command]
fn saver_set(st: State<SettingsState>, net: State<Net>, on: bool) -> Result<(), String> {
    let mut s = cur(&st);
    s.opts.insert("saver".into(), on);
    st.save(&s)?;
    *st.data.lock().unwrap() = s;
    net.saver.store(on, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
async fn check_update(net: State<'_, Net>) -> Result<self_update::CheckResult, String> {
    Ok(self_update::check(net.c()?).await)
}

#[tauri::command]
async fn install_update(app: AppHandle, net: State<'_, Net>) -> Result<(), String> {
    let r = self_update::check(net.c()?).await;
    let u = r.available.ok_or("Обновлений нет")?;
    let hidden = app.get_webview_window("main").map(|w| !w.is_visible().unwrap_or(true)).unwrap_or(false);
    let a = app.clone();
    self_update::install(net.c()?, &u, hidden, move |done, total| {
        let _ = a.emit("self-update-progress", (done, total));
    })
    .await?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn game_count() -> u32 {
    launch::game_count()
}

/// Первый запуск после установки: окно покажет, где теперь лаунчер.
#[tauri::command]
fn just_installed() -> bool {
    has_arg("--installed")
}

fn message_box(text: &str, flags: u32) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    unsafe { MessageBoxW(std::ptr::null_mut(), w(text).as_ptr(), w("arz-wiki launcher").as_ptr(), flags) }
}

fn uninstall_dialog() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO};
    if install::test_mode() {
        install::uninstall(); // проверочный запуск: без окон-вопросов
        return;
    }
    if !single::acquire(std::time::Duration::from_secs(0)) {
        message_box("Лаунчер сейчас открыт. Закройте его (если он в трее: правая кнопка по значку → «Выход») и удалите ещё раз.", MB_ICONINFORMATION);
        return;
    }
    if message_box("Удалить arz-wiki launcher с компьютера?\n\nИгра, сборки и скриншоты останутся. Настройки и аккаунты тоже сохранятся — на случай, если поставите лаунчер снова.", MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    install::uninstall();
    message_box("arz-wiki launcher удалён.", MB_ICONINFORMATION);
}

#[tauri::command]
fn game_state() -> launch::GameState {
    launch::game_state()
}

#[tauri::command]
fn game_kill() -> u32 {
    launch::kill_all()
}

/// Ключи запуска лаунчера: --mini / --full (режим окна), --tab <play|news|accounts|files|settings>,
/// --tray (запуск свёрнутым в трей), --after-update (старая версия ещё закрывается), --update (тихо проверить и поставить обновление, окно не показывать).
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
    // Проверочный запуск со своей папкой настроек и тихое обновление работают рядом с обычным лаунчером.
    let alone = std::env::var_os("ARZ_LAUNCHER_CONFIG").is_none() && !has_arg("--update");
    let installer = (alone || install::test_mode()) && !has_arg("--update");
    if has_arg("--uninstall") {
        uninstall_dialog();
        return;
    }
    // скачали и открыли из «Загрузок» — ставим себя на ПК и запускаемся уже оттуда
    if installer && !has_arg("--installed") && install::from_elsewhere() {
        return;
    }
    if alone && !single::acquire(std::time::Duration::from_secs(if has_arg("--after-update") { 15 } else { 0 })) {
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                if w.state::<SettingsState>().data.lock().unwrap().opt("tray_close") {
                    api.prevent_close();
                    let _ = w.hide();
                }
            }
        })
        .setup(move |app| {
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
            app.manage(sessions::Sessions::load(dir.join("sessions.json")));
            app.manage(InstallState { cancel: Default::default(), busy: Default::default() });
            let silent_update = has_arg("--update");
            if let Some(w) = app.get_webview_window("main") {
                apply_mode(&w, &mode);
                if !silent_update && !has_arg("--tray") {
                    let _ = w.show();
                }
            }
            let client = reqwest::Client::builder()
                .user_agent(concat!("ARZ-Wiki-Launcher/", env!("CARGO_PKG_VERSION"), " (+https://arz-wiki.com)"))
                .connect_timeout(std::time::Duration::from_secs(6))
                .build()?;
            let saver = app.state::<SettingsState>().data.lock().unwrap().opt("saver");
            app.manage(Net { http: client, saver: saver.into() });
            app.manage(ManifestCache(Mutex::new(None)));
            let sync_path = dir.join("game-sync.json");
            let synced = std::fs::read(&sync_path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            app.manage(GameSync { etag: Mutex::new(String::new()), synced: Mutex::new(synced), path: sync_path });
            app.manage(AdUrls(Mutex::new(vec![])));
            app.manage(Catalog(Mutex::new(None)));
            app.manage(CopyState { cancel: Default::default(), busy: Default::default() });
            register_toast_app(&dir);
            if installer {
                std::thread::spawn(|| install::settle(has_arg("--installed")));
            }
            if !silent_update {
                payday_watch(app.handle().clone());
                game_watch(app.handle().clone());
                if alone {
                    let h = app.handle().clone();
                    single::listen(move || show_main(&h));
                }
            }
            if silent_update {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if handle.state::<Net>().off() {
                        handle.exit(0);
                        return;
                    }
                    let client = handle.state::<Net>().http.clone();
                    let r = self_update::check(&client).await;
                    if let Some(u) = r.available {
                        if let Err(e) = self_update::install(&client, &u, false, |_, _| {}).await {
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
                    id if id.starts_with("srv:") => {
                        show_main(app);
                        let _ = app.emit("tray-server", id[4..].parse::<u32>().unwrap_or(0));
                    }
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
            saver_set,
            game_state,
            troubles,
            mod_toggle,
            build_export_plan,
            build_export,
            build_import_info,
            build_import,
            catalog_list,
            catalog_fetch,
            game_update_check,
            just_installed,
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
            set_save,
            set_delete,
            set_apply,
            install_default_dir,
            install_info,
            install_start,
            install_stop,
            install_forget,
            run_driver,
            settings_export,
            settings_import,
            autostart_get,
            autostart_set,
            script_downloads,
            script_package,
            script_install,
            drop_plan,
            drop_install,
            drop_clean,
            get_tools,
            diagnose,
            get_shots,
            show_shot,
            win_notify,
            check_scripts,
            get_banners,
            open_ad,
            payday_notify_set,
            build_snaps,
            build_restore,
            build_compare,
            junk_scan,
            junk_clean,
            game_cfg_get,
            game_cfg_set,
            get_sessions,
            tray_set,
            notify_open,
            start_tab
        ])
        .run(tauri::generate_context!())
        .expect("ошибка запуска лаунчера");
}
