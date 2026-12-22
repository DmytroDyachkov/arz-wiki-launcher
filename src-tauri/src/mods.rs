//! Журнал MoonLoader и разбор вылетов, сторонние моды в корне игры,
//! экспорт и импорт сборки одним файлом (.arzbuild) и каталог сборок игроков на GitHub.
//! Файл сборки — zip: только моды (файлы, которых нет в официальном списке Аризоны, и изменённые
//! файлы игры) плюс arzbuild.json. Сама игра в него не входит: она ставится с CDN Аризоны.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

// ---------- журнал MoonLoader ----------
#[derive(Serialize, Clone, Debug, Default)]
pub struct MlScript {
    pub name: String,
    /// Имя файла в moonloader, если удалось сопоставить по строке «Loading script '…'».
    pub file: String,
    pub errors: u32,
    pub died: bool,
    /// Первая ошибка со стеком, коротко.
    pub first: String,
}

#[derive(Serialize, Debug, Default)]
pub struct MlLog {
    pub found: bool,
    /// Время последнего изменения журнала, мс.
    pub time_ms: u64,
    pub loaded: u32,
    pub scripts: Vec<MlScript>,
    /// Последние строки журнала для просмотра.
    pub tail: Vec<String>,
}

/// Строка записи: «[08:25:38.669450] (error)\tИмя: текст». Возвращает (уровень, текст).
fn entry(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix('[')?;
    let (_, rest) = rest.split_once("] (")?;
    let (level, text) = rest.split_once(')')?;
    Some((level, text.trim_start()))
}

pub fn parse_ml(text: &str) -> MlLog {
    let mut log = MlLog { found: true, ..Default::default() };
    let mut files: Vec<(String, String)> = vec![]; // имя скрипта → файл
    let mut pending_file = String::new();
    let mut last_err: Option<usize> = None;
    let lines: Vec<&str> = text.lines().collect();
    for line in &lines {
        match entry(line) {
            Some((level, t)) => {
                last_err = None;
                if level == "system" {
                    if let Some(p) = t.strip_prefix("Loading script '") {
                        let p = p.trim_end_matches("'...");
                        pending_file = p.rsplit(['\\', '/']).next().unwrap_or(p).to_string();
                    } else if let Some(name) = t.strip_suffix(": Loaded successfully.") {
                        log.loaded += 1;
                        if !pending_file.is_empty() {
                            files.push((name.to_string(), std::mem::take(&mut pending_file)));
                        }
                    }
                } else if level == "error" || level == "exception" {
                    let (name, msg) = t.split_once(": ").unwrap_or(("MoonLoader", t));
                    let name = name.trim().to_string();
                    if name.is_empty() || name.chars().count() > 80 {
                        continue;
                    }
                    let i = match log.scripts.iter().position(|s| s.name == name) {
                        Some(i) => i,
                        None => {
                            let file = files.iter().rev().find(|f| f.0 == name).map(|f| f.1.clone())
                                .or_else(|| (name.ends_with(".lua") || name.ends_with(".luac")).then(|| name.clone()))
                                .unwrap_or_default();
                            log.scripts.push(MlScript { name: name.clone(), file, ..Default::default() });
                            log.scripts.len() - 1
                        }
                    };
                    let s = &mut log.scripts[i];
                    if msg.starts_with("Script died due to an error") {
                        s.died = true;
                    } else {
                        s.errors += 1;
                        if s.first.is_empty() {
                            s.first = msg.chars().take(400).collect();
                            last_err = Some(i);
                        }
                    }
                }
            }
            None => {
                // продолжение записи: стек вызовов к первой ошибке скрипта
                if let Some(i) = last_err {
                    let s = &mut log.scripts[i];
                    if s.first.chars().count() < 900 {
                        s.first.push('\n');
                        s.first.push_str(line.trim_end());
                    }
                }
            }
        }
    }
    // скрипты, которые не загрузились из-за ошибки, но имя у них — имя файла
    for s in log.scripts.iter_mut().filter(|s| s.file.is_empty()) {
        if let Some(f) = files.iter().find(|f| f.0.eq_ignore_ascii_case(&s.name)) {
            s.file = f.1.clone();
        }
    }
    log.scripts.sort_by_key(|s| std::cmp::Reverse((s.died, s.errors)));
    log.tail = lines[lines.len().saturating_sub(300)..].iter().map(|l| l.to_string()).collect();
    log
}

pub fn ml_log(dir: &Path) -> MlLog {
    let p = dir.join("moonloader").join("moonloader.log");
    let Ok(b) = std::fs::read(&p) else { return MlLog::default() };
    let mut log = parse_ml(&crate::scripts::decode(&b));
    log.time_ms = mtime_ms(&p);
    log
}

fn mtime_ms(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------- вылеты ----------
#[derive(Serialize, Clone, Debug)]
pub struct Frame {
    pub module: String,
    pub func: String,
}

#[derive(Serialize, Debug, Default)]
pub struct Crash {
    pub found: bool,
    pub time_ms: u64,
    pub file: String,
    pub reason: String,
    pub frames: Vec<Frame>,
    /// Сторонние моды, которые есть в стеке вызовов, — главные подозреваемые.
    pub suspects: Vec<String>,
    pub hint: String,
    /// Что предложить: "files" — проверить файлы, "safe" — запуск без скриптов, "mods" — отключить моды.
    pub action: String,
}

/// Официальные .asi в корне игры (на случай, если списка файлов с CDN нет: экономия трафика или нет связи).
pub const OFFICIAL_ASI: [&str; 23] = [
    "$fastman92limitadjuster.asi", "azvoice.asi", "frameratevigilante.sa.asi", "normalmapfix.asi", "realskybox.sa.asi", "sampfuncs.asi",
    "silentpatchsa.asi", "streammemfix.asi", "_coregame.asi", "_chat.asi", "arizona.asi", "arizona_configurator.asi", "azrtc.asi",
    "cleo.asi", "core.asi", "crashes.asi", "fixfth.asi", "libcef.asi", "modloader.asi", "mousefix.asi", "sa_widescreenfix_lite.asi",
    "skygrad.asi", "timecycle24.asi",
];

fn frame(line: &str) -> Option<Frame> {
    let (_, rest) = line.split_once(':')?;
    let rest = rest.trim();
    // «4c87b6 -> gta_sa.exe::CVehicleModelInfo::LoadEnvironmentMaps» или «0x6A967A78 in core.asi + 0x57A78»
    if let Some((_, r)) = rest.split_once("->") {
        let r = r.trim();
        let (m, f) = r.split_once("::").unwrap_or((r, ""));
        return Some(Frame { module: m.trim().to_string(), func: f.trim().to_string() });
    }
    let (_, r) = rest.split_once(" in ")?;
    let m = r.split('+').next().unwrap_or(r).trim();
    Some(Frame { module: m.to_string(), func: String::new() })
}

pub fn parse_crash(text: &str, official: &HashSet<String>, present: &dyn Fn(&str) -> bool) -> Crash {
    let mut c = Crash { found: true, ..Default::default() };
    for line in text.lines() {
        let l = line.trim();
        if let Some(r) = l.strip_prefix("Crash at:") {
            let code = r.rsplit(':').next().unwrap_or("").trim().to_lowercase();
            c.reason = match code.as_str() {
                "c0000005" => "нарушение прав доступа (обращение к недоступной памяти)".into(),
                "c00000fd" => "переполнение стека".into(),
                "0000046b" | "46b" => "игра завершилась аварийно".into(),
                "" => String::new(),
                x => format!("код {x}"),
            };
        } else if l.starts_with("Trace ") {
            if let Some(f) = frame(l) {
                c.frames.push(f);
            }
        }
    }
    for f in &c.frames {
        let m = f.module.to_lowercase();
        // MoonLoader.asi не подозреваем: вылет в нём — это скрипт, для этого ниже свой совет
        let mine = m.ends_with(".asi") && m != "moonloader.asi" && !official.contains(&m) && present(&f.module);
        if mine && !c.suspects.iter().any(|s| s.eq_ignore_ascii_case(&f.module)) {
            c.suspects.push(f.module.clone());
        }
    }
    let all = c.frames.iter().map(|f| format!("{}::{}", f.module, f.func).to_lowercase()).collect::<Vec<_>>().join(" ");
    let (hint, action) = if !c.suspects.is_empty() {
        (format!("В момент вылета работал сторонний мод: {}. Отключите его и запустите игру снова.", c.suspects.join(", ")), "mods")
    } else if all.contains("moonloader") || all.contains("sampfuncs") || all.contains("lua") {
        ("Вылет внутри MoonLoader или SAMPFUNCS — почти всегда виноват скрипт. Запустите игру без скриптов, а потом включайте их по одному.".into(), "safe")
    } else if all.contains("vehiclemodelinfo") || all.contains("loadenvironmentmaps") || all.contains("setupcommondata") {
        ("Вылет при загрузке машин. Обычно это моды на транспорт или неполное обновление игры. Проверьте файлы сборки, а если не поможет — уберите моды машин.".into(), "files")
    } else if all.contains("roadsign") || all.contains("cfileloader") || all.contains("cstreaming") || all.contains("colstore") || all.contains("loadobject") {
        ("Вылет при загрузке карты. Чаще всего из-за неполного обновления или модов карты. Проверьте файлы сборки.".into(), "files")
    } else if all.contains("core.asi") || all.contains("samp.dll") || all.contains("arizona.asi") {
        ("Вылет внутри клиента Аризоны. Чаще всего помогает проверка файлов сборки; если не помогло — отключите сторонние моды.".into(), "files")
    } else {
        ("Проверьте файлы сборки. Если не поможет, отключайте сторонние моды по одному.".into(), "files")
    };
    c.hint = hint;
    c.action = action.into();
    c
}

pub fn last_crash(dir: &Path, official: &HashSet<String>) -> Crash {
    let Ok(rd) = std::fs::read_dir(dir.join("crashlog")) else { return Crash::default() };
    let newest = rd.flatten().filter(|e| e.path().extension().map(|x| x == "log").unwrap_or(false)).max_by_key(|e| mtime_ms(&e.path()));
    let Some(e) = newest else { return Crash::default() };
    let Ok(b) = std::fs::read(e.path()) else { return Crash::default() };
    let present = |m: &str| dir.join(m).is_file();
    let mut c = parse_crash(&crate::scripts::decode(&b), official, &present);
    c.time_ms = mtime_ms(&e.path());
    c.file = e.file_name().to_string_lossy().to_string();
    c
}

// ---------- сторонние .asi в корне ----------
#[derive(Serialize, Debug)]
pub struct RootMod {
    pub file: String,
    pub on: bool,
    pub size: u64,
}

const OFF: &str = ".arzoff";

/// .asi в корне игры, которых нет в официальном списке. MoonLoader.asi не трогаем: для него есть «Запустить без скриптов».
pub fn root_mods(dir: &Path, official: &HashSet<String>) -> Vec<RootMod> {
    let mut v = vec![];
    let Ok(rd) = std::fs::read_dir(dir) else { return v };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let l = name.to_lowercase();
        let (base, on) = match l.strip_suffix(OFF) { Some(b) => (b.to_string(), false), None => (l.clone(), true) };
        if !base.ends_with(".asi") || base == "moonloader.asi" || official.contains(&base) || !e.path().is_file() {
            continue;
        }
        let file = if on { name } else { name[..name.len() - OFF.len()].to_string() };
        v.push(RootMod { file, on, size: e.metadata().map(|m| m.len()).unwrap_or(0) });
    }
    v.sort_by(|a, b| a.file.to_lowercase().cmp(&b.file.to_lowercase()));
    v
}

pub fn mod_toggle(dir: &Path, file: &str, on: bool) -> Result<(), String> {
    let l = file.to_lowercase();
    if file.is_empty() || file.contains(['/', '\\', ':']) || file.contains("..") || !l.ends_with(".asi") || l == "moonloader.asi" {
        return Err("Неверное имя мода".into());
    }
    let (from, to) = (dir.join(format!("{file}{OFF}")), dir.join(file));
    let (from, to) = if on { (from, to) } else { (to, from) };
    if !from.is_file() {
        return Err(format!("Нет файла {}", from.file_name().unwrap_or_default().to_string_lossy()));
    }
    std::fs::rename(&from, &to).map_err(|e| format!("Не удалось переименовать, возможно, игра запущена: {e}"))
}

// ---------- экспорт и импорт сборки ----------
pub const META: &str = "arzbuild.json";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Meta {
    pub format: u32,
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub launcher: String,
    /// Сборка на новых текстурах Аризоны.
    #[serde(default)]
    pub new_textures: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct Pick {
    pub path: String,
    pub size: u64,
    /// true — файл игры, изменённый модом; false — свой файл сборки, которого нет у Аризоны.
    pub changed: bool,
}

/// Что из папки сборки в файл не идёт: кеш, логи, дампы, отключённые моды и наши служебные файлы.
fn export_skip(rel: &str, with_config: bool) -> bool {
    let l = rel.to_lowercase();
    let name = l.rsplit('/').next().unwrap_or(&l);
    const DIRS: [&str; 6] = ["cef/cache/", "crashlog/", "azvoice/", "moonloader/.arz-wiki/", "userfiles/", "_arzwiki_backup/"];
    DIRS.iter().any(|d| l.starts_with(d))
        || (!with_config && l.starts_with("moonloader/config/"))
        || [".log", ".dmp", ".arzpart", ".arzoff", ".tmp", ".stackdump", ".bak"].iter().any(|e| name.ends_with(e))
        || ["startup.cfg", ".arz-wiki-install", "crashinfo.txt", "!gamelog.txt", "thumbs.db", "desktop.ini"].contains(&name)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let p = e.path();
        if ft.is_dir() {
            walk(root, &p, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push((rel.to_string_lossy().replace('\\', "/"), e.metadata().map(|m| m.len()).unwrap_or(0)));
        }
    }
}

/// Что попадёт в файл сборки. entries — официальный список файлов (вместе с check/res/delete).
/// changed — пути изменённых файлов игры (из сверки updater::scan).
pub fn export_plan(dir: &Path, entries: &[crate::updater::Entry], changed: &HashSet<String>, with_config: bool, with_changed: bool) -> Vec<Pick> {
    let official: HashSet<String> = entries.iter().map(|e| e.path.to_lowercase()).collect();
    let mut files = vec![];
    walk(dir, dir, &mut files);
    files.into_iter().filter_map(|(rel, size)| {
        if export_skip(&rel, with_config) {
            return None;
        }
        let l = rel.to_lowercase();
        if !official.contains(&l) {
            Some(Pick { path: rel, size, changed: false })
        } else if with_changed && changed.contains(&l) {
            Some(Pick { path: rel, size, changed: true })
        } else {
            None
        }
    }).collect()
}

pub fn export_zip(dir: &Path, picks: &[Pick], meta: &Meta, out: &Path, cancel: &AtomicBool, emit: &dyn Fn(u64, u64)) -> Result<u64, String> {
    let total: u64 = picks.iter().map(|p| p.size).sum();
    let tmp = out.with_extension("arzbuild.part");
    let run = || -> Result<(), String> {
        let f = std::fs::File::create(&tmp).map_err(|e| format!("Не удалось создать файл: {e}"))?;
        let mut z = zip::ZipWriter::new(std::io::BufWriter::new(f));
        let deflate = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
        let store = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
        z.start_file(META, deflate).map_err(|e| e.to_string())?;
        z.write_all(&serde_json::to_vec_pretty(meta).unwrap_or_default()).map_err(|e| e.to_string())?;
        let mut done = 0u64;
        let mut buf = vec![0u8; 1 << 20];
        for p in picks {
            // .img и архивы уже сжаты — кладём как есть, так быстрее
            let l = p.path.to_lowercase();
            let opt = if [".img", ".zip", ".rar", ".7z", ".png", ".jpg", ".mp3", ".ogg", ".txd"].iter().any(|e| l.ends_with(e)) { store } else { deflate };
            z.start_file(p.path.as_str(), opt).map_err(|e| e.to_string())?;
            let mut f = std::fs::File::open(dir.join(p.path.replace('/', "\\"))).map_err(|e| format!("{}: {e}", p.path))?;
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Остановлено".into());
                }
                let n = f.read(&mut buf).map_err(|e| format!("{}: {e}", p.path))?;
                if n == 0 {
                    break;
                }
                z.write_all(&buf[..n]).map_err(|e| format!("не записывается на диск: {e}"))?;
                done += n as u64;
                emit(done, total);
            }
        }
        z.finish().map_err(|e| e.to_string())?;
        Ok(())
    };
    if let Err(e) = run() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let _ = std::fs::remove_file(out);
    std::fs::rename(&tmp, out).map_err(|e| e.to_string())?;
    Ok(std::fs::metadata(out).map(|m| m.len()).unwrap_or(0))
}

#[derive(Serialize, Debug)]
pub struct ImportInfo {
    pub meta: Meta,
    pub files: usize,
    pub bytes: u64,
    pub programs: Vec<String>,
    pub scripts: usize,
    /// Обычный zip с модами, а не файл .arzbuild из лаунчера.
    pub plain: bool,
    /// Сколько файлов из архива не берём (файлы клиента Аризоны, логи, кеш).
    pub skipped: usize,
}

const PROGRAM_EXT: [&str; 7] = [".asi", ".dll", ".exe", ".cs", ".cleo", ".bat", ".cmd"];
/// Файлы клиента Аризоны: из чужого архива их не ставим, старые версии ломают игру.
const PLAIN_SKIP: [&str; 6] = ["gta_sa.exe", "samp.dll", "samp.exe", "samp.saa", "core.asi", "azvoice.asi"];
/// Папки, которые лежат в корне игры. По ним понимаем, где в архиве начинается игра.
const GAME_DIRS: [&str; 18] = ["moonloader", "cleo", "modloader", "models", "data", "audio", "anim", "text", "sampfuncs", "arizona", "cef", "lib", "mods", "movies", "resource", "enbseries", "scripts", "samp"];

fn safe_rel(name: &str) -> Option<String> {
    let n = name.replace('\\', "/");
    if n.is_empty() || n.starts_with('/') || n.contains(':') || n.split('/').any(|p| p == ".." || p == ".") {
        return None;
    }
    Some(n)
}

/// Лишние внешние папки архива («Моя сборка/…»): начало пути, которое надо отрезать.
pub fn zip_prefix(names: &[String]) -> String {
    let mut prefix = String::new();
    for _ in 0..4 {
        let mut first: HashSet<&str> = HashSet::new();
        let mut file_here = false;
        for n in names.iter().filter_map(|n| n.strip_prefix(prefix.as_str())) {
            match n.split_once('/') {
                Some((a, _)) => { first.insert(a); }
                None => file_here = true,
            }
        }
        let Some(one) = first.iter().next().copied() else { break };
        if first.len() != 1 || file_here || GAME_DIRS.contains(&one.to_lowercase().as_str()) {
            break;
        }
        prefix = format!("{prefix}{one}/");
    }
    prefix
}

/// Как устроен архив: файл .arzbuild (есть arzbuild.json) или обычный zip с модами.
struct Layout {
    meta: Option<Meta>,
    prefix: String,
}

fn layout<R: Read + std::io::Seek>(z: &mut zip::ZipArchive<R>) -> Result<Layout, String> {
    if let Ok(mut m) = z.by_name(META) {
        let mut s = String::new();
        m.read_to_string(&mut s).map_err(|e| e.to_string())?;
        let meta = serde_json::from_str(&s).map_err(|_| "arzbuild.json повреждён".to_string())?;
        return Ok(Layout { meta: Some(meta), prefix: String::new() });
    }
    let mut names = vec![];
    for i in 0..z.len() {
        let e = z.by_index(i).map_err(|e| e.to_string())?;
        if !e.is_dir() {
            names.push(e.name().replace('\\', "/"));
        }
    }
    Ok(Layout { meta: None, prefix: zip_prefix(&names) })
}

/// Куда положить файл архива относительно папки игры. None — этот файл не берём.
fn entry_rel(name: &str, lay: &Layout) -> Result<Option<String>, String> {
    let n = safe_rel(name).ok_or_else(|| format!("В файле есть опасный путь: {name}"))?;
    if lay.meta.is_some() {
        return Ok((n != META).then_some(n));
    }
    let Some(rel) = n.strip_prefix(lay.prefix.as_str()) else { return Ok(None) };
    if rel.is_empty() || PLAIN_SKIP.contains(&rel.to_lowercase().as_str()) || export_skip(rel, true) {
        return Ok(None);
    }
    Ok(Some(rel.to_string()))
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("Файл не открылся: {e}"))?;
    zip::ZipArchive::new(f).map_err(|_| "Это не файл сборки: нужен .arzbuild или обычный zip. Архивы rar и 7z лаунчер не ставит.".to_string())
}

/// Что внутри файла сборки: показываем игроку до установки. Программы (.asi, .dll, .exe, .cs) перечисляем поимённо.
pub fn import_info(path: &Path) -> Result<ImportInfo, String> {
    let mut z = open_zip(path)?;
    let lay = layout(&mut z)?;
    let (mut files, mut bytes, mut programs, mut scripts, mut skipped) = (0, 0u64, vec![], 0, 0);
    for i in 0..z.len() {
        let e = z.by_index(i).map_err(|e| e.to_string())?;
        if e.is_dir() {
            continue;
        }
        let Some(n) = entry_rel(e.name(), &lay)? else {
            if e.name() != META {
                skipped += 1;
            }
            continue;
        };
        files += 1;
        bytes += e.size();
        let l = n.to_lowercase();
        if PROGRAM_EXT.iter().any(|x| l.ends_with(x)) {
            programs.push(n);
        } else if l.ends_with(".lua") || l.ends_with(".luac") {
            scripts += 1;
        }
    }
    if files == 0 {
        return Err("В архиве нет файлов для игры".into());
    }
    let plain = lay.meta.is_none();
    let meta = lay.meta.unwrap_or_else(|| Meta { name: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), ..Default::default() });
    Ok(ImportInfo { meta, files, bytes, programs, scripts, plain, skipped })
}

/// Распаковывает моды поверх папки игры. Только пути внутри папки; arzbuild.json не кладём.
/// snap — точка отката: в неё уходят файлы сборки, которые архив заменяет.
pub fn import_unpack(path: &Path, dir: &Path, cancel: &AtomicBool, emit: &dyn Fn(u64, u64), mut snap: Option<&mut crate::care::SnapWriter>) -> Result<usize, String> {
    let mut z = open_zip(path)?;
    let lay = layout(&mut z)?;
    let mut total = 0u64;
    for i in 0..z.len() {
        let e = z.by_index(i).map_err(|e| e.to_string())?;
        if !e.is_dir() && entry_rel(e.name(), &lay)?.is_some() {
            total += e.size();
        }
    }
    let (mut done, mut n) = (0u64, 0);
    let mut buf = vec![0u8; 1 << 20];
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        if e.is_dir() {
            continue;
        }
        let Some(rel) = entry_rel(e.name(), &lay)? else { continue };
        let to = dir.join(rel.replace('/', "\\"));
        if !to.starts_with(dir) {
            return Err(format!("Опасный путь в файле: {}", e.name()));
        }
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        if let Some(s) = snap.as_deref_mut() {
            s.before_write(&rel)?;
        }
        let mut out = std::fs::File::create(&to).map_err(|x| format!("{rel}: {x}"))?;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Остановлено".into());
            }
            let k = e.read(&mut buf).map_err(|x| format!("{rel}: {x}"))?;
            if k == 0 {
                break;
            }
            out.write_all(&buf[..k]).map_err(|x| format!("не записывается на диск: {x}"))?;
            done += k as u64;
            emit(done, total);
        }
        n += 1;
    }
    Ok(n)
}

/// Метка (topic) репозитория, по которой лаунчер находит сборки игроков.
pub const TOPIC: &str = "arz-wiki-build";

#[derive(Serialize, Clone, Debug)]
pub struct CatalogItem {
    pub repo: String,
    pub name: String,
    pub description: String,
    pub owner: String,
    pub avatar: String,
    pub stars: u64,
    pub updated: String,
    pub url: String,
    pub image: String,
    /// Чем сборку узнаёт лаунчер: «owner/repo» для GitHub или «list:N» для записи из нашего списка.
    pub id: String,
    /// Прямая ссылка на файл (.arzbuild или .zip). Пусто — файл берётся из последнего выпуска репозитория.
    pub file: String,
    pub size: u64,
    pub tags: Vec<String>,
}

/// Наш список сборок: catalog.json в репозитории лаунчера. В него сборку может добавить любой через запрос на GitHub.
pub const LIST_URL: &str = "https://raw.githubusercontent.com/DmytroDyachkov/arz-wiki-launcher/main/catalog.json";

/// Откуда лаунчер согласен качать файл сборки.
pub fn ok_file(u: &str) -> bool {
    ["https://github.com/", "https://raw.githubusercontent.com/", "https://arz-wiki.com/"].iter().any(|p| u.starts_with(p) && u.len() > p.len())
        || (std::env::var_os("ARZ_LAUNCHER_CATALOG").is_some() && u.starts_with("http://127.0.0.1"))
}

/// Разбор catalog.json. Записи без названия или без годной ссылки пропускаем.
pub fn parse_list(v: &serde_json::Value) -> Vec<CatalogItem> {
    let s = |x: &serde_json::Value| x.as_str().unwrap_or("").trim().to_string();
    let https = |u: String| if u.starts_with("https://") || ok_file(&u) { u } else { String::new() };
    v["builds"].as_array().cloned().unwrap_or_default().iter().enumerate().filter_map(|(i, it)| {
        let (name, repo, file) = (s(&it["name"]), s(&it["repo"]), s(&it["file"]));
        let repo = if valid_repo(&repo) { repo } else { String::new() };
        let file = if ok_file(&file) { file } else { String::new() };
        if name.is_empty() || (repo.is_empty() && file.is_empty()) {
            return None;
        }
        let mut image = https(s(&it["image"]));
        if image.is_empty() && !repo.is_empty() {
            image = format!("https://opengraph.githubassets.com/1/{repo}");
        }
        let mut url = https(s(&it["page"]));
        if url.is_empty() && !repo.is_empty() {
            url = format!("https://github.com/{repo}");
        }
        Some(CatalogItem {
            name,
            description: s(&it["description"]),
            owner: s(&it["author"]),
            avatar: String::new(),
            stars: 0,
            updated: s(&it["updated"]),
            url,
            image,
            id: format!("list:{i}"),
            file,
            size: it["size"].as_u64().unwrap_or(0),
            tags: it["tags"].as_array().map(|a| a.iter().map(|t| s(t)).filter(|t| !t.is_empty()).take(4).collect()).unwrap_or_default(),
            repo,
        })
    }).collect()
}

pub async fn catalog_list(client: &reqwest::Client) -> Result<Vec<CatalogItem>, String> {
    let url = std::env::var("ARZ_LAUNCHER_CATALOG").unwrap_or_else(|_| LIST_URL.to_string());
    let r = client.get(&url).timeout(std::time::Duration::from_secs(15)).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("Список сборок: сервер ответил {}", r.status()));
    }
    let v: serde_json::Value = r.json().await.map_err(|e| format!("catalog.json: {e}"))?;
    Ok(parse_list(&v))
}

/// Весь каталог: сначала наш список, потом репозитории GitHub с меткой. Один источник не ответил — показываем другой.
pub async fn catalog(client: &reqwest::Client) -> Result<Vec<CatalogItem>, String> {
    let (list, topic) = futures_util::future::join(catalog_list(client), catalog_topic(client)).await;
    if let (Err(_), Err(e)) = (&list, &topic) {
        return Err(e.clone());
    }
    let mut all = list.unwrap_or_default();
    let have: HashSet<String> = all.iter().filter(|x| !x.repo.is_empty()).map(|x| x.repo.to_lowercase()).collect();
    all.extend(topic.unwrap_or_default().into_iter().filter(|x| !have.contains(&x.repo.to_lowercase())));
    Ok(all)
}

fn gh(client: &reqwest::Client, url: &str) -> reqwest::RequestBuilder {
    client.get(url).header("Accept", "application/vnd.github+json").header("X-GitHub-Api-Version", "2022-11-28").timeout(std::time::Duration::from_secs(20))
}

pub async fn catalog_topic(client: &reqwest::Client) -> Result<Vec<CatalogItem>, String> {
    let url = format!("https://api.github.com/search/repositories?q=topic:{TOPIC}+fork:true&sort=updated&order=desc&per_page=60");
    let r = gh(client, &url).send().await.map_err(|e| e.to_string())?;
    if r.status().as_u16() == 403 || r.status().as_u16() == 429 {
        return Err("GitHub просит подождать: слишком много запросов. Попробуйте через минуту.".into());
    }
    if !r.status().is_success() {
        return Err(format!("GitHub ответил {}", r.status()));
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    let s = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();
    Ok(v["items"].as_array().cloned().unwrap_or_default().iter().filter_map(|it| {
        let repo = s(&it["full_name"]);
        valid_repo(&repo).then(|| CatalogItem {
            name: s(&it["name"]).replace(['-', '_'], " "),
            description: s(&it["description"]),
            owner: s(&it["owner"]["login"]),
            avatar: s(&it["owner"]["avatar_url"]),
            stars: it["stargazers_count"].as_u64().unwrap_or(0),
            updated: s(&it["pushed_at"]),
            url: s(&it["html_url"]),
            image: format!("https://opengraph.githubassets.com/1/{repo}"),
            id: repo.clone(),
            file: String::new(),
            size: 0,
            tags: vec![],
            repo,
        })
    }).collect())
}

pub fn valid_repo(r: &str) -> bool {
    let ok = |p: &str| !p.is_empty() && p.len() <= 100 && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && p != "." && p != "..";
    matches!(r.split_once('/'), Some((a, b)) if ok(a) && ok(b) && !b.contains('/'))
}

#[derive(Serialize, Clone, Debug)]
pub struct Asset {
    pub url: String,
    pub name: String,
    pub size: u64,
    pub tag: String,
}

pub async fn latest_asset(client: &reqwest::Client, repo: &str) -> Result<Asset, String> {
    if !valid_repo(repo) {
        return Err("Неверное имя репозитория".into());
    }
    let r = gh(client, &format!("https://api.github.com/repos/{repo}/releases/latest")).send().await.map_err(|e| e.to_string())?;
    if r.status().as_u16() == 404 {
        return Err("У автора пока нет выпуска (release) с файлом сборки".into());
    }
    if !r.status().is_success() {
        return Err(format!("GitHub ответил {}", r.status()));
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    let a = v["assets"].as_array().cloned().unwrap_or_default().into_iter()
        .find(|a| a["name"].as_str().unwrap_or("").to_lowercase().ends_with(".arzbuild"))
        .ok_or("В последнем выпуске нет файла .arzbuild")?;
    let url = a["browser_download_url"].as_str().unwrap_or("").to_string();
    if !url.starts_with("https://github.com/") {
        return Err("Странная ссылка на файл, не качаю".into());
    }
    Ok(Asset { url, name: a["name"].as_str().unwrap_or("").into(), size: a["size"].as_u64().unwrap_or(0), tag: v["tag_name"].as_str().unwrap_or("").into() })
}

/// Качает файл сборки во временную папку лаунчера. Больше 4 ГБ не берём.
pub async fn download(client: &reqwest::Client, a: &Asset, to: &PathBuf, emit: &(dyn Fn(u64, u64) + Sync)) -> Result<(), String> {
    use futures_util::StreamExt;
    const MAX: u64 = 4 << 30;
    if a.size > MAX {
        return Err("Файл сборки больше 4 ГБ — такие не ставим".into());
    }
    let r = client.get(&a.url).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("Файл не скачался: сервер ответил {}", r.status()));
    }
    let total = r.content_length().unwrap_or(a.size);
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let part = to.with_extension("part");
    let mut f = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut done = 0u64;
    let mut st = r.bytes_stream();
    while let Some(c) = tokio::time::timeout(std::time::Duration::from_secs(30), st.next()).await.map_err(|_| "загрузка зависла")? {
        let c = c.map_err(|e| e.to_string())?;
        done += c.len() as u64;
        if done > MAX {
            drop(f);
            let _ = std::fs::remove_file(&part);
            return Err("Файл сборки больше 4 ГБ — такие не ставим".into());
        }
        f.write_all(&c).map_err(|e| format!("не записывается на диск: {e}"))?;
        emit(done, total);
    }
    drop(f);
    std::fs::rename(&part, to).map_err(|e| e.to_string())
}
