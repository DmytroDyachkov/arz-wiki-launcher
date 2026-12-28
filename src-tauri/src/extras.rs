//! Копия сборки, установка и отключение скриптов, проверка «игра не запускается», галерея скриншотов.
//! Сайт отдаёт скрипты после капчи, поэтому файл скачивает сам игрок в браузере, а лаунчер только ставит его из «Загрузок».
use serde::Serialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ---------- копия сборки ----------
/// Кеш браузера игры копировать незачем — он создаётся заново.
fn copy_skip(rel: &Path) -> bool {
    let r = rel.to_string_lossy().replace('\\', "/").to_lowercase();
    r == "cef/cache" || r.starts_with("cef/cache/") || r == crate::care::BACKUP_DIR || r.starts_with("_arzwiki_backup/")
}

fn list_files(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, u64)>) -> Result<(), String> {
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        let rel = p.strip_prefix(root).unwrap_or(&p).to_path_buf();
        if ft.is_symlink() || copy_skip(&rel) {
            continue;
        }
        if ft.is_dir() {
            list_files(root, &p, out)?;
        } else {
            out.push((rel, e.metadata().map(|m| m.len()).unwrap_or(0)));
        }
    }
    Ok(())
}

pub fn free_space(p: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let w: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

pub fn gb(b: u64) -> String {
    format!("{:.1} ГБ", b as f64 / 1073741824.0)
}

/// Имя папки из названия сборки: запрещённые в Windows символы убираем.
pub fn folder_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.trim_matches(['.', ' ']).to_string()
}

/// Копирует папку игры в новую папку. Если копирование сорвалось или отменено, удаляет только созданную им папку.
pub fn copy_build(src: &Path, dst: &Path, cancel: &AtomicBool, emit: &dyn Fn(u64, u64, &str)) -> Result<u64, String> {
    if dst.exists() {
        return Err(format!("Папка {} уже есть. Выберите другое название или место.", dst.display()));
    }
    let parent = dst.parent().ok_or("Неверный путь")?;
    if !parent.is_dir() {
        return Err(format!("Нет папки {}", parent.display()));
    }
    if dst.starts_with(src) {
        return Err("Нельзя копировать сборку внутрь её же папки. Выберите другое место.".into());
    }
    let mut files = vec![];
    list_files(src, src, &mut files)?;
    let total: u64 = files.iter().map(|f| f.1).sum();
    if let Some(free) = free_space(parent) {
        if free < total + (500 << 20) {
            return Err(format!("Не хватает места: нужно {}, свободно {}", gb(total), gb(free)));
        }
    }
    std::fs::create_dir(dst).map_err(|e| format!("Не удалось создать папку: {e}"))?;
    let run = || -> Result<(), String> {
        let mut done = 0;
        for (i, (rel, size)) in files.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err("Копирование отменено".into());
            }
            let to = dst.join(rel);
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            std::fs::copy(src.join(rel), &to).map_err(|e| format!("{}: {e}", rel.display()))?;
            done += size;
            if i % 20 == 0 || *size > (20 << 20) {
                emit(done, total, &rel.to_string_lossy());
            }
        }
        Ok(())
    };
    if let Err(e) = run() {
        let _ = std::fs::remove_dir_all(dst);
        return Err(e);
    }
    emit(total, total, "");
    Ok(total)
}

// ---------- скрипты ----------
fn simple_name(f: &str) -> Result<(), String> {
    let l = f.to_lowercase();
    if f.is_empty() || f.contains(['/', '\\', ':']) || f.contains("..") || !(l.ends_with(".lua") || l.ends_with(".luac")) {
        return Err("Неверное имя скрипта".into());
    }
    Ok(())
}

/// Отключённый скрипт получает окончание .off — MoonLoader такие файлы не загружает.
pub fn script_toggle(game_dir: &Path, file: &str, on: bool) -> Result<(), String> {
    simple_name(file)?;
    let dir = game_dir.join("moonloader");
    let (a, b) = (dir.join(file), dir.join(format!("{file}.off")));
    let (from, to) = if on { (b, a) } else { (a, b) };
    if !from.exists() {
        return Err("Файл скрипта не найден. Нажмите «Проверить скрипты» ещё раз.".into());
    }
    if to.exists() {
        return Err(format!("Файл {} уже есть", to.file_name().unwrap_or_default().to_string_lossy()));
    }
    std::fs::rename(from, to).map_err(|e| format!("Не получилось: {e}. Возможно, игра запущена."))
}

/// Включает скрипты из списка и выключает остальные. files = None — включить все. Возвращает (включено, выключено).
pub fn apply_set(game_dir: &Path, files: Option<&[String]>) -> Result<(usize, usize), String> {
    let (mut on, mut off, mut bad) = (0, 0, vec![]);
    for s in crate::scripts::scan_local(game_dir)? {
        let want = files.map(|l| l.iter().any(|f| f.to_lowercase() == s.file.to_lowercase())).unwrap_or(true);
        if want == s.off {
            if let Err(e) = script_toggle(game_dir, &s.file, want) {
                bad.push(format!("{}: {e}", s.file));
                continue;
            }
        }
        if want { on += 1 } else { off += 1 }
    }
    if bad.is_empty() { Ok((on, off)) } else { Err(bad.join("\n")) }
}

#[derive(Serialize, Clone, Debug)]
pub struct Found {
    pub path: String,
    pub name: String,
}

/// Новые файлы скриптов в «Загрузках», появившиеся после since (мс).
pub fn new_downloads(dir: &Path, since_ms: u64) -> Vec<Found> {
    let since = UNIX_EPOCH + Duration::from_millis(since_ms);
    let mut v: Vec<(SystemTime, Found)> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let m = e.metadata().ok()?;
        let name = e.file_name().to_string_lossy().to_string();
        let ext = Path::new(&name).extension()?.to_str()?.to_lowercase();
        let t = m.modified().ok()?.max(m.created().ok()?);
        (m.is_file() && m.len() > 0 && t >= since && ["lua", "luac", "zip", "rar", "7z"].contains(&ext.as_str()))
            .then(|| (t, Found { path: e.path().to_string_lossy().to_string(), name }))
    }).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

fn is_lua(p: &str) -> bool {
    let l = p.to_lowercase();
    l.ends_with(".lua") || l.ends_with(".luac")
}

/// Что из архива куда класть: (номер файла в архиве, путь внутри moonloader).
pub fn plan_zip(names: &[String]) -> Result<Vec<(usize, String)>, String> {
    let clean: Vec<(usize, String)> = names.iter().enumerate()
        .map(|(i, n)| (i, n.replace('\\', "/")))
        .filter(|(_, n)| !n.ends_with('/') && !n.starts_with('/') && !n.contains(':') && !n.split('/').any(|p| p == ".." || p == "."))
        .collect();
    let after = |n: &str| {
        let parts: Vec<&str> = n.split('/').collect();
        let i = parts.iter().position(|p| p.eq_ignore_ascii_case("moonloader"))?;
        let r = parts[i + 1..].join("/");
        (!r.is_empty()).then_some(r)
    };
    let mut out: Vec<(usize, String)> = clean.iter().filter_map(|(i, n)| after(n).map(|r| (*i, r))).collect();
    if out.is_empty() {
        // нет папки moonloader: берём .lua из самой верхней папки, где они есть, и соседние папки скрипта
        let root = clean.iter().filter(|(_, n)| is_lua(n)).map(|(_, n)| n.rsplit_once('/').map(|x| x.0.to_string()).unwrap_or_default())
            .min_by_key(|d| if d.is_empty() { 0 } else { d.split('/').count() }).ok_or("В архиве нет Lua-скрипта")?;
        let pre = if root.is_empty() { String::new() } else { format!("{root}/") };
        const DIRS: [&str; 5] = ["lib", "config", "resource", "resources", "fonts"];
        out = clean.iter().filter_map(|(i, n)| {
            let r = n.strip_prefix(&pre)?;
            let ok = match r.split_once('/') {
                None => is_lua(r),
                Some((d, _)) => DIRS.contains(&d.to_lowercase().as_str()),
            };
            ok.then(|| (*i, r.to_string()))
        }).collect();
    }
    if !out.iter().any(|(_, r)| !r.contains('/') && is_lua(r)) {
        return Err("В архиве нет Lua-скрипта для папки moonloader".into());
    }
    Ok(out)
}

/// «MMT (1).lua» → «MMT.lua»: браузер дописывает номер, если файл с таким именем уже скачан.
pub fn strip_copy_no(name: &str) -> String {
    if let Some((stem, ext)) = name.rsplit_once('.') {
        if let Some((base, n)) = stem.rsplit_once(" (") {
            if n.strip_suffix(')').map(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())).unwrap_or(false) {
                return format!("{base}.{ext}");
            }
        }
    }
    name.to_string()
}

const MAX_UNPACKED: u64 = 300 << 20;

fn read_package(path: &Path, with_data: bool) -> Result<Vec<(String, Vec<u8>)>, String> {
    let name = path.file_name().and_then(|x| x.to_str()).unwrap_or("").to_string();
    let l = name.to_lowercase();
    if is_lua(&l) {
        let data = if with_data { std::fs::read(path).map_err(|e| e.to_string())? } else { vec![] };
        return Ok(vec![(strip_copy_no(&name), data)]);
    }
    if !l.ends_with(".zip") {
        return Err("Архивы .rar и .7z лаунчер не открывает. Распакуйте файл и перенесите скрипт в папку moonloader сами.".into());
    }
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("Архив не открывается: {e}"))?;
    let names: Vec<String> = (0..z.len()).map(|i| z.name_for_index(i).unwrap_or("").to_string()).collect();
    let mut out = vec![];
    let mut left = MAX_UNPACKED;
    for (i, rel) in plan_zip(&names)? {
        let mut data = vec![];
        if with_data {
            let e = z.by_index(i).map_err(|e| format!("{rel}: {e}"))?;
            e.take(left + 1).read_to_end(&mut data).map_err(|e| format!("{rel}: {e}"))?;
            if data.len() as u64 > left {
                return Err("Архив слишком большой".into());
            }
            left -= data.len() as u64;
        }
        out.push((rel, data));
    }
    Ok(out)
}

/// Список файлов, которые попадут в moonloader (показываем игроку до установки).
pub fn package_files(path: &Path) -> Result<Vec<String>, String> {
    Ok(read_package(path, false)?.into_iter().map(|x| x.0).collect())
}

#[derive(Serialize, Clone, Debug)]
pub struct Installed {
    pub files: Vec<String>,
    pub backup: String,
}

/// Ставит скрипт в moonloader. Заменяемые файлы и прежняя версия уходят в moonloader\arz-wiki-backup\<метка>.
/// Существующие настройки (папка config) не перезаписываем.
pub fn install_script(game_dir: &Path, old_file: &str, package: &Path, stamp: &str) -> Result<Installed, String> {
    simple_name(old_file)?;
    let ml = game_dir.join("moonloader");
    if !ml.is_dir() {
        return Err("В сборке нет папки moonloader".into());
    }
    let files = read_package(package, true)?; // сначала читаем всё, потом меняем файлы
    let backup = ml.join("arz-wiki-backup").join(stamp);
    let save = |rel: &str| -> Result<(), String> {
        let from = ml.join(rel);
        if !from.exists() {
            return Ok(());
        }
        let to = backup.join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::rename(&from, &to).map_err(|e| format!("{rel}: {e}. Возможно, игра запущена."))
    };
    save(old_file)?;
    save(&format!("{old_file}.off"))?;
    let mut done = vec![];
    for (rel, data) in files {
        let to = ml.join(&rel);
        if rel.to_lowercase().starts_with("config/") && to.exists() {
            continue;
        }
        save(&rel)?;
        std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut f = std::fs::File::create(&to).map_err(|e| format!("{rel}: {e}"))?;
        f.write_all(&data).map_err(|e| format!("{rel}: {e}"))?;
        done.push(rel);
    }
    Ok(Installed { files: done, backup: backup.to_string_lossy().to_string() })
}

// ---------- игра не запускается ----------
#[derive(Serialize, Clone, Debug)]
pub struct Check {
    /// "ok", "warn" или "bad"
    pub level: String,
    pub title: String,
    pub text: String,
    /// Кнопка в интерфейсе: "kill", "files", "build", "scripts" или ссылка https://…
    pub action: String,
}

fn chk(level: &str, title: &str, text: String, action: &str) -> Check {
    Check { level: level.into(), title: title.into(), text, action: action.into() }
}

/// Имена скриптов с ошибками из moonloader.log: строки вида «[..] (error) Имя: …».
pub fn log_errors(log: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for line in log.lines() {
        let Some(i) = line.find("(error)") else { continue };
        let rest = line[i + 7..].trim();
        let name = rest.split(':').next().unwrap_or("").trim();
        if !name.is_empty() && name.chars().count() < 80 && !v.iter().any(|x| x == name) {
            v.push(name.to_string());
        }
    }
    v
}

/// Установщики Microsoft, которые лежат в папке игры (их кладёт туда сама Аризона).
pub const DRIVERS: [(&str, &str); 2] = [("vc", "drivers\\vc_redist17.x86.exe"), ("dx", "drivers\\dxwebsetup.exe")];

pub fn diagnose(game_dir: &str, running: u32) -> Vec<Check> {
    let mut v = vec![];
    let dir = Path::new(game_dir.trim());
    if game_dir.trim().is_empty() || !dir.join("gta_sa.exe").exists() {
        v.push(chk("bad", "Не найдена игра", "В выбранной папке нет gta_sa.exe. Укажите папку, где лежит игра.".into(), "build"));
        return v;
    }
    v.push(chk("ok", "Игра найдена", game_dir.trim().to_string(), ""));
    if running > 0 {
        v.push(chk("warn", "Игра уже запущена", format!("Процессов gta_sa.exe: {running}. Если окна не видно, игра зависла — закройте её и запустите снова."), "kill"));
    }
    if !game_dir.is_ascii() {
        v.push(chk("warn", "В пути есть русские буквы", "Старые моды и скрипты могут из-за этого не работать. Надёжнее держать игру в папке вроде D:\\Games\\Arizona.".into(), ""));
    }
    let low = game_dir.to_lowercase();
    if low.contains("\\program files") || low.contains("\\onedrive") || low.contains("\\windows\\") {
        v.push(chk("warn", "Неудачное место для игры", "В Program Files и OneDrive Windows мешает игре менять свои файлы. Перенесите игру в обычную папку.".into(), ""));
    }
    let probe = dir.join(".arz-launcher-write-test");
    match std::fs::write(&probe, b"1") {
        Ok(_) => { let _ = std::fs::remove_file(&probe); }
        Err(_) => v.push(chk("bad", "Нет прав на запись в папку игры", "Игра не сможет сохранить настройки и обновиться. Перенесите её в обычную папку или проверьте антивирус.".into(), "")),
    }
    match free_space(dir) {
        Some(f) if f < (3u64 << 30) => v.push(chk("warn", "Мало места на диске", format!("Свободно {}. Освободите хотя бы 3 ГБ.", gb(f)), "")),
        Some(f) => v.push(chk("ok", "Места на диске хватает", format!("Свободно {}", gb(f)), "")),
        None => {}
    }
    let hklm = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    let vc = ["SOFTWARE\\WOW6432Node\\Microsoft\\VisualStudio\\14.0\\VC\\Runtimes\\x86", "SOFTWARE\\Microsoft\\VisualStudio\\14.0\\VC\\Runtimes\\x86"]
        .iter().any(|k| hklm.open_subkey(k).and_then(|k| k.get_value::<u32, _>("Installed")).map(|x| x == 1).unwrap_or(false));
    if vc {
        v.push(chk("ok", "Visual C++ x86 установлен", "Библиотеки 2015–2022 на месте.".into(), ""));
    } else {
        v.push(chk("bad", "Нет Visual C++ x86", "Игре нужны 32-битные библиотеки Visual C++ 2015–2022.".into(), if dir.join(DRIVERS[0].1).exists() { "driver:vc" } else { "https://aka.ms/vs/17/release/vc_redist.x86.exe" }));
    }
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    if Path::new(&win).join("SysWOW64\\d3dx9_43.dll").exists() || Path::new(&win).join("SysWOW64\\d3dx9_25.dll").exists() {
        v.push(chk("ok", "DirectX 9 установлен", "Библиотеки d3dx9 найдены.".into(), ""));
    } else {
        v.push(chk("warn", "Не найден DirectX 9", "Если игра вылетает с ошибкой d3dx9, установите DirectX End-User Runtime.".into(), if dir.join(DRIVERS[1].1).exists() { "driver:dx" } else { "https://www.microsoft.com/download/details.aspx?id=35" }));
    }
    if let Ok(b) = std::fs::read(dir.join("moonloader").join("moonloader.log")) {
        let e = log_errors(&crate::scripts::decode(&b));
        if e.is_empty() {
            v.push(chk("ok", "Ошибок скриптов нет", "В последнем журнале MoonLoader всё чисто.".into(), ""));
        } else {
            let more = if e.len() > 6 { format!(" и ещё {}", e.len() - 6) } else { String::new() };
            v.push(chk("warn", "Скрипты с ошибками", format!("{}{more}. Попробуйте отключить их и запустить игру.", e.iter().take(6).cloned().collect::<Vec<_>>().join(", ")), "scripts"));
        }
    }
    v
}

// ---------- скриншоты ----------
#[derive(Serialize, Clone, Debug)]
pub struct Shot {
    pub path: String,
    pub name: String,
    pub time: u64,
    /// "f8" — снимок экрана, "camera" — фото игровой камерой.
    pub kind: String,
    /// Папка сборки, если снимок лежит в ней.
    pub dir: String,
    pub nick: String,
    pub server: String,
    pub build: String,
}

/// Папки, где игра и SA-MP хранят снимки: «Документы» и папки сборок.
/// Папки снимков: (папка, вид, папка сборки).
pub fn shot_dirs(documents: Option<PathBuf>, builds: &[String]) -> Vec<(PathBuf, &'static str, String)> {
    let mut v = vec![];
    if let Some(d) = documents {
        let u = d.join("GTA San Andreas User Files");
        v.push((u.join("SAMP").join("screens"), "f8", String::new()));
        v.push((u.join("Gallery"), "camera", String::new()));
    }
    for b in builds {
        v.push((Path::new(b.trim()).join("SAMP").join("screens"), "f8", b.trim().to_string()));
        v.push((Path::new(b.trim()).join("screens"), "f8", b.trim().to_string()));
    }
    v.retain(|p| p.0.is_dir());
    v
}

pub fn list_shots(dirs: &[(PathBuf, &str, String)]) -> Vec<Shot> {
    let mut v: Vec<Shot> = dirs.iter().flat_map(|d| std::fs::read_dir(&d.0).into_iter().flatten().flatten().map(move |e| (e, d.1, &d.2))).filter_map(|(e, kind, dir)| {
        let p = e.path();
        let ext = p.extension()?.to_str()?.to_lowercase();
        let m = e.metadata().ok()?;
        if !m.is_file() || m.len() == 0 || !["png", "jpg", "jpeg", "webp", "bmp"].contains(&ext.as_str()) {
            return None;
        }
        let time = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
        Some(Shot { path: p.to_string_lossy().to_string(), name: e.file_name().to_string_lossy().to_string(), time, kind: kind.into(), dir: dir.clone(), nick: String::new(), server: String::new(), build: String::new() })
    }).collect();
    v.sort_by(|a, b| b.time.cmp(&a.time));
    v.truncate(5000);
    v
}
