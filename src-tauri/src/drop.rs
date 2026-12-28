//! Установка скачанного скрипта или мода в сборку: игрок бросает архив или файл на карточку сборки.
//! Сначала plan: что внутри, куда ляжет, что заменит и о чём спросить. Потом install делает ровно то же самое.
//! Ничего из архива не запускаем: exe, bat и подобное не ставим вовсе. rar и 7z распаковывает tar.exe из Windows.
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAX_BYTES: u64 = 4 << 30;
const MAX_FILES: usize = 20_000;

pub type Answers = BTreeMap<String, String>;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Opt {
    pub id: String,
    pub label: String,
    pub hint: String,
}

/// Вопрос игроку. pick — выбранный вариант (или наш совет, пока игрок не ответил). Пусто — без ответа не ставим.
#[derive(Serialize, Clone, Debug)]
pub struct Choice {
    pub id: String,
    pub title: String,
    pub hint: String,
    pub options: Vec<Opt>,
    pub pick: String,
    pub answered: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct Note {
    pub file: String,
    pub why: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Row {
    /// Куда ляжет, от папки игры.
    pub dest: String,
    pub size: u64,
    /// "new" — новый, "replace" — заменит старый, "same" — такой же уже стоит, "keep" — настройки игрока, не трогаем.
    pub state: String,
    /// Название и версии скрипта: «было → стало».
    pub name: String,
    pub old: String,
    pub new: String,
    /// Ставят версию старее той, что уже есть.
    pub down: bool,
    /// Заменяется файл самой игры (модели, данные).
    pub game: bool,
    /// Файлы, которые уйдут в точку отката вместе с заменой: выключенная копия, .luac рядом с .lua, старое имя.
    pub remove: Vec<String>,
    /// Сборщик arz-wiki, который сайт кладёт в архивы.
    pub service: bool,
    #[serde(skip)]
    idx: usize,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Pack {
    pub path: String,
    pub name: String,
    pub error: String,
    pub rows: Vec<Row>,
    pub notes: Vec<Note>,
    pub choices: Vec<Choice>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Plan {
    pub packs: Vec<Pack>,
    /// true — перед установкой надо показать окно.
    pub ask: bool,
}

// ---------- чтение архива ----------
enum Src {
    One(PathBuf),
    Zip(Box<zip::ZipArchive<std::fs::File>>),
    Dir(PathBuf),
}

struct Ent {
    name: String,
    size: u64,
    at: usize,
}

struct Package {
    src: Src,
    ents: Vec<Ent>,
}

/// Имена в старых zip записаны в кодировке DOS: «фикс.luac» иначе превращается в кашу.
fn zip_name(raw: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(raw) {
        return s.to_string();
    }
    raw.iter().map(|&b| match b {
        0..=0x7f => b as char,
        0x80..=0xAF => char::from_u32(0x410 + (b as u32 - 0x80)).unwrap_or('_'),
        0xE0..=0xEF => char::from_u32(0x440 + (b as u32 - 0xE0)).unwrap_or('_'),
        0xF0 => 'Ё',
        0xF1 => 'ё',
        0xFC => '№',
        _ => '_',
    }).collect()
}

fn dir_bytes(d: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(d) else { return 0 };
    rd.flatten().map(|e| match e.file_type() {
        Ok(t) if t.is_symlink() => 0,
        Ok(t) if t.is_dir() => dir_bytes(&e.path()),
        _ => e.metadata().map(|m| m.len()).unwrap_or(0),
    }).sum()
}

const TAR_FAIL: &str = "Windows не смогла открыть этот архив. Распакуйте его сами и бросьте на сборку распакованную папку.";

/// rar и 7z: распаковываем во временную папку лаунчера программой tar.exe, которая есть в Windows 10 и 11.
fn untar(path: &Path, cache: &Path) -> Result<PathBuf, String> {
    use md5::{Digest, Md5};
    use std::os::windows::process::CommandExt;
    let m = std::fs::metadata(path).map_err(|e| format!("Файл не открылся: {e}"))?;
    let stamp = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
    let key = hex::encode(Md5::digest(format!("{}|{}|{stamp}", path.display(), m.len())));
    let (work, out) = (cache.join(&key), cache.join(&key).join("x"));
    if work.join("ok").is_file() {
        return Ok(out);
    }
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let run = || -> Result<(), String> {
        // простое имя без русских букв: старым версиям tar.exe они мешают
        let copy = work.join("a.bin");
        if std::fs::hard_link(path, &copy).is_err() {
            std::fs::copy(path, &copy).map_err(|e| e.to_string())?;
        }
        let tar = Path::new(&std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("System32\\tar.exe");
        let nul = std::process::Stdio::null;
        let mut p = std::process::Command::new(tar).args(["-xf", "a.bin", "-C", "x"]).current_dir(&work)
            .stdin(nul()).stdout(nul()).stderr(nul()).creation_flags(0x0800_0000).spawn().map_err(|_| TAR_FAIL.to_string())?;
        let (start, mut seen) = (Instant::now(), Instant::now());
        loop {
            if let Some(s) = p.try_wait().map_err(|e| e.to_string())? {
                return if s.success() && std::fs::read_dir(&out).map(|mut d| d.next().is_some()).unwrap_or(false) { Ok(()) } else { Err(TAR_FAIL.into()) };
            }
            let big = seen.elapsed() > Duration::from_secs(1) && {
                seen = Instant::now();
                dir_bytes(&out) > MAX_BYTES
            };
            if big || start.elapsed() > Duration::from_secs(300) {
                let _ = p.kill();
                let _ = p.wait();
                return Err("Архив слишком большой".into());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    };
    let r = run();
    let _ = std::fs::remove_file(work.join("a.bin"));
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&work);
        return Err(e);
    }
    std::fs::write(work.join("ok"), b"1").map_err(|e| e.to_string())?;
    Ok(out)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) -> Result<(), String> {
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_symlink() {
            continue;
        }
        if t.is_dir() {
            walk(root, &e.path(), out)?;
        } else if let Ok(rel) = e.path().strip_prefix(root) {
            out.push((rel.to_string_lossy().replace('\\', "/"), e.metadata().map(|m| m.len()).unwrap_or(0)));
        }
        if out.len() > MAX_FILES {
            return Err("Слишком много файлов для одного мода".into());
        }
    }
    Ok(())
}

fn open(path: &Path, cache: &Path) -> Result<Package, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let m = std::fs::metadata(path).map_err(|e| format!("Файл не открылся: {e}"))?;
    let from_dir = |d: PathBuf| -> Result<Package, String> {
        let mut v = vec![];
        walk(&d, &d, &mut v)?;
        v.sort();
        let ents = v.into_iter().enumerate().map(|(at, (name, size))| Ent { name, size, at }).collect();
        Ok(Package { src: Src::Dir(d), ents })
    };
    let pack = if m.is_dir() {
        if path.join("gta_sa.exe").exists() {
            return Err("Это папка с игрой, а не мод. Чтобы добавить её как сборку, нажмите «Добавить папку с игрой».".into());
        }
        from_dir(path.to_path_buf())?
    } else {
        match ext(&name.to_lowercase()) {
            "zip" => {
                let f = std::fs::File::open(path).map_err(|e| format!("Файл не открылся: {e}"))?;
                let mut z = zip::ZipArchive::new(f).map_err(|_| "Архив повреждён или скачался не до конца. Скачайте его ещё раз.".to_string())?;
                let mut ents = vec![];
                for at in 0..z.len().min(MAX_FILES + 1) {
                    let e = z.by_index_raw(at).map_err(|e| format!("Архив не читается: {e}"))?;
                    if e.encrypted() {
                        return Err("Архив под паролем. Распакуйте его сами и бросьте на сборку распакованную папку.".into());
                    }
                    let name = zip_name(e.name_raw()).replace('\\', "/");
                    if !name.ends_with('/') && !e.is_symlink() {
                        ents.push(Ent { name, size: e.size(), at });
                    }
                }
                Package { src: Src::Zip(Box::new(z)), ents }
            }
            "rar" | "7z" => from_dir(untar(path, cache)?)?,
            "" | "off" | "arzoff" => return Err("Такой файл лаунчер ставить не умеет. Нужен архив zip, rar, 7z или сам скрипт.".into()),
            _ => Package { src: Src::One(path.to_path_buf()), ents: vec![Ent { name: site_name(&name), size: m.len(), at: 0 }] },
        }
    };
    if pack.ents.len() > MAX_FILES || pack.ents.iter().fold(0u64, |a, e| a.saturating_add(e.size)) > MAX_BYTES {
        return Err("Архив слишком большой для одного мода".into());
    }
    Ok(pack)
}

impl Package {
    fn reader<T>(&mut self, i: usize, f: impl FnOnce(&mut dyn Read) -> std::io::Result<T>) -> Result<T, String> {
        let e = &self.ents[i];
        let r = match &mut self.src {
            Src::One(p) => std::fs::File::open(p).and_then(|mut x| f(&mut x)),
            Src::Dir(d) => std::fs::File::open(d.join(e.name.replace('/', "\\"))).and_then(|mut x| f(&mut x)),
            Src::Zip(z) => match z.by_index(e.at) {
                Ok(mut x) => f(&mut x),
                Err(x) => return Err(format!("{}: {x}", e.name)),
            },
        };
        r.map_err(|x| format!("{}: {x}", e.name))
    }

    /// Начало файла: там лежат script_name и script_version.
    fn head(&mut self, i: usize) -> String {
        let mut b = vec![];
        let _ = self.reader(i, |r| r.take(256 * 1024).read_to_end(&mut b));
        crate::scripts::decode(&b)
    }

    fn same_as(&mut self, i: usize, file: &Path) -> bool {
        if std::fs::metadata(file).map(|m| m.len()).ok() != Some(self.ents[i].size) {
            return false;
        }
        let Ok(mut old) = std::fs::File::open(file) else { return false };
        self.reader(i, |r| {
            let (mut a, mut b) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
            loop {
                let n = r.read(&mut a)?;
                if n == 0 {
                    return Ok(old.read(&mut b)? == 0);
                }
                if old.read_exact(&mut b[..n]).is_err() || a[..n] != b[..n] {
                    return Ok(false);
                }
            }
        }).unwrap_or(false)
    }
}

// ---------- раскладка ----------
/// Папки, по которым понятно, где в архиве начинается игра.
const HOMES: [(&str, &str); 4] = [("moonloader", "moonloader"), ("cleo", "cleo"), ("sampfuncs", "SAMPFUNCS"), ("modloader", "modloader")];
/// Папки скрипта: рядом со скриптом они лежат в moonloader.
const LUA_DIRS: [&str; 5] = ["lib", "resource", "resources", "config", "fonts"];
/// Папки самой игры: ставим в её корень.
const GAME_DIRS: [&str; 13] = ["models", "data", "audio", "anim", "text", "frontend", "arizona", "cef", "scripts", "movies", "shaders", "enbseries", "reshade-shaders"];
/// Исходники и справка для авторов: в игре не нужны.
const SKIP_DIRS: [&str; 17] = ["source", "src", "docs", "doc", "examples", "example", "screenshots", "screens", "licenses", "license", "include", "tools", "reference", "cleo_sdk", "cleo_readme", "__macosx", "sampfuncs sdk"];
const DOCS: [&str; 13] = ["txt", "md", "rtf", "doc", "docx", "pdf", "url", "htm", "html", "nfo", "log", "db", "torrent"];
const IMAGES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "psd", "ico"];
const PROGRAMS: [&str; 17] = ["exe", "bat", "cmd", "com", "msi", "ps1", "vbs", "vbe", "wsf", "jse", "hta", "reg", "scr", "lnk", "jar", "sys", "pif"];
const SOURCES: [&str; 11] = ["cpp", "c", "h", "hpp", "sln", "vcxproj", "filters", "pdb", "lib", "py", "def"];
const ARCHIVES: [&str; 3] = ["zip", "rar", "7z"];
/// Файлы, которые arz-wiki.com сам кладёт в архивы. Это не «второй вариант скрипта».
pub const SERVICE: [&str; 3] = ["importantjua.luac", "importantlua.luac", "fourslua.luac"];
/// Клиент Аризоны: старая копия из архива ломает вход на сервер.
const CLIENT: [&str; 6] = ["gta_sa.exe", "samp.dll", "samp.exe", "samp.saa", "core.asi", "azvoice.asi"];

/// Расширение. Зовём от имени строчными буквами.
fn ext(n: &str) -> &str {
    n.rsplit('/').next().unwrap_or(n).rsplit_once('.').map(|x| x.1).unwrap_or("")
}

fn stem(n: &str) -> &str {
    let f = n.rsplit('/').next().unwrap_or(n);
    f.rsplit_once('.').map(|x| x.0).unwrap_or(f)
}

/// Имя одиночного файла без следов скачивания: «MMT (1).lua», «Rent Helper_1738499773_id_84141.lua».
fn site_name(name: &str) -> String {
    let name = crate::extras::strip_copy_no(name);
    if let Some((s, e)) = name.rsplit_once('.') {
        if let Some((a, id)) = s.rsplit_once("_id_") {
            if let Some((base, t)) = a.rsplit_once('_') {
                let digits = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit());
                if digits(id) && t.len() == 10 && digits(t) && !base.is_empty() {
                    return format!("{base}.{e}");
                }
            }
        }
    }
    name
}

/// Путь из архива → безопасный путь. Err — архив пытается выйти из папки, Ok(None) — Windows такого имени не допускает.
pub fn clean(name: &str) -> Result<Option<String>, String> {
    let n = name.replace('\\', "/");
    if n.starts_with('/') || n.contains(':') || n.split('/').any(|p| p.trim() == "..") {
        return Err(format!("В архиве опасный путь, не ставлю: {name}"));
    }
    let mut v = vec![];
    for p in n.split('/').filter(|p| !p.is_empty() && *p != ".") {
        // «gta_sa.exe.» и «gta_sa.exe » Windows откроет как gta_sa.exe
        let p = p.trim_end_matches(['.', ' ']);
        let base = p.split('.').next().unwrap_or("").trim().to_lowercase();
        let port = base.len() == 4 && (base.starts_with("com") || base.starts_with("lpt")) && base.ends_with(|c: char| c.is_ascii_digit());
        if p.is_empty() || port || ["con", "prn", "aux", "nul"].contains(&base.as_str()) || p.chars().any(|c| c.is_control() || "<>\"|?*".contains(c)) {
            return Ok(None);
        }
        v.push(p);
    }
    Ok((!v.is_empty()).then(|| v.join("/")))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind { Lua, Cleo, Asi, Sf }

fn kind(low: &str) -> Option<Kind> {
    match ext(low) {
        "lua" | "luac" => Some(Kind::Lua),
        "cs" | "cleo" | "cs3" | "cs4" | "cs5" => Some(Kind::Cleo),
        "asi" => Some(Kind::Asi),
        "sf" => Some(Kind::Sf),
        _ => None,
    }
}

fn home(k: Kind) -> &'static str {
    match k { Kind::Lua => "moonloader/", Kind::Cleo => "cleo/", Kind::Asi => "", Kind::Sf => "SAMPFUNCS/" }
}

fn readme(low: &str) -> bool {
    let n = low.rsplit('/').next().unwrap_or(low);
    ["readme", "read me", "read_me", "прочти", "прочит", "инструкц", "установ", "install", "changelog", "license", "лиценз", "важно", "автор"].iter().any(|w| n.contains(w))
}

/// Похожесть имён: без скобок, номеров версий, пробелов и знаков.
fn plain(s: &str) -> String {
    let (mut out, mut depth) = (String::new(), 0i32);
    let c: Vec<char> = s.to_lowercase().chars().collect();
    for (i, ch) in c.iter().enumerate() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = (depth - 1).max(0),
            'v' if c.get(i + 1).map(|x| x.is_ascii_digit()).unwrap_or(false) => {}
            x if depth == 0 && x.is_alphabetic() => out.push(*x),
            _ => {}
        }
    }
    out
}

fn alike(a: &str, b: &str) -> bool {
    let (x, y) = (plain(a), plain(b));
    a.eq_ignore_ascii_case(b) || (x.chars().count().min(y.chars().count()) >= 3 && (x.starts_with(&y) || y.starts_with(&x)))
}

fn optional(dir: &str) -> bool {
    let l = dir.to_lowercase();
    ["желан", "optional", "вариант", "верси", "version", "для ", "без ", "с ", "только ", "lite", "sa-mp", "0.3"].iter().any(|w| l.contains(w))
        || (l.len() <= 3 && l.starts_with(['v', 'r']) && l.ends_with(|c: char| c.is_ascii_digit()))
}

#[derive(Default, Debug)]
pub struct Layout {
    /// (номер файла, путь от папки игры, файл сайта)
    pub files: Vec<(usize, String, bool)>,
    pub notes: Vec<Note>,
    pub choices: Vec<Choice>,
}

struct Ctx<'a> {
    key: String,
    /// Название архива: имя папки в modloader.
    pack: String,
    answers: &'a Answers,
    out: Layout,
}

impl Ctx<'_> {
    fn note(&mut self, file: &str, why: &str) {
        self.out.notes.push(Note { file: file.into(), why: why.into() });
    }
    fn choose(&mut self, id: &str, title: String, hint: &str, options: Vec<Opt>, def: &str) -> String {
        let id = format!("{}{id}", self.key);
        let ans = self.answers.get(&id).filter(|a| options.iter().any(|o| &o.id == *a)).cloned();
        let answered = ans.is_some();
        let pick = ans.unwrap_or_else(|| def.to_string());
        self.out.choices.push(Choice { id, title, hint: hint.into(), options, pick: pick.clone(), answered });
        pick
    }
    fn put(&mut self, i: usize, dest: String) {
        self.out.files.push((i, dest, false));
    }
}

fn opt(id: &str, label: impl Into<String>, hint: impl Into<String>) -> Opt {
    Opt { id: id.into(), label: label.into(), hint: hint.into() }
}

fn few(names: &[&str]) -> String {
    let s = names.iter().take(4).map(|n| n.rsplit('/').next().unwrap_or(n)).collect::<Vec<_>>().join(", ");
    if names.len() > 4 { format!("{s} и ещё {}", names.len() - 4) } else { s }
}

type Item = (usize, String);

fn top(p: &str) -> Option<(&str, &str)> { p.split_once('/') }
fn home_of(dir: &str) -> Option<&'static str> { HOMES.iter().find(|h| h.0 == dir.to_lowercase()).map(|h| h.1) }
fn known_dir(dir: &str) -> bool {
    let l = dir.to_lowercase();
    home_of(dir).is_some() || LUA_DIRS.contains(&l.as_str()) || GAME_DIRS.contains(&l.as_str())
}

/// Есть ли в папке то, что игра загружает: скрипт, плагин или готовая структура moonloader/cleo.
fn loads(items: &[Item], dir: &str) -> bool {
    items.iter().filter_map(|(_, p)| top(p).filter(|t| t.0 == dir).map(|t| t.1)).any(|r| {
        kind(&r.to_lowercase()).is_some() || r.split('/').rev().skip(1).any(|d| home_of(d).is_some())
    })
}

/// names — пути файлов архива. key — начало номеров вопросов, чтобы у разных архивов они не совпадали.
pub fn layout(names: &[String], pack: &str, key: &str, answers: &Answers) -> Result<Layout, String> {
    let mut cx = Ctx { key: key.into(), pack: plain_folder(pack), answers, out: Layout::default() };
    let mut items: Vec<Item> = vec![];
    let single = names.len() == 1;
    let mut service: BTreeSet<&str> = BTreeSet::new();
    for (i, n) in names.iter().enumerate() {
        let Some(p) = clean(n)? else {
            cx.note(n, "недопустимое имя файла");
            continue;
        };
        let low = p.to_lowercase();
        let (file, e) = (low.rsplit('/').next().unwrap_or(&low), ext(&low));
        if low.split('/').rev().skip(1).any(|d| SKIP_DIRS[..].contains(&d) || d.starts_with(".git")) && !low.split('/').any(|d| home_of(d).is_some()) {
            cx.note(&p, "справка или исходники");
        } else if let (Some(s), false) = (SERVICE.iter().find(|s| **s == file), single) {
            if service.insert(s) {
                cx.out.files.push((i, format!("moonloader/{s}"), true));
            }
        } else if CLIENT.contains(&file) {
            cx.note(&p, "файл клиента Аризоны, его ставит сама игра");
        } else if PROGRAMS.contains(&e) {
            cx.note(&p, "программа: из архивов их не ставлю и не запускаю");
        } else if ["thumbs.db", "desktop.ini", ".ds_store"].contains(&file) || (SOURCES.contains(&e) && !low.split('/').any(|d| home_of(d).is_some())) {
            cx.note(&p, "справка или исходники");
        } else {
            items.push((i, p));
        }
    }
    place(&mut cx, items, "", 0);
    Ok(cx.out)
}

fn plain_folder(pack: &str) -> String {
    let f = crate::extras::folder_name(stem(pack));
    if f.is_empty() { "mod".into() } else { f }
}

fn place(cx: &mut Ctx, mut items: Vec<Item>, scope: &str, depth: usize) {
    let doc = |p: &str| { let l = p.to_lowercase(); DOCS.contains(&ext(&l)) || IMAGES.contains(&ext(&l)) };
    // папка-обёртка с названием скрипта: снимаем, если всё нужное лежит в ней одной
    for _ in 0..6 {
        let firsts: BTreeSet<Option<String>> = items.iter().filter(|(_, p)| p.contains('/') || !doc(p)).map(|(_, p)| top(p).map(|t| t.0.to_string())).collect();
        let Some(Some(d)) = (firsts.len() == 1).then(|| firsts.into_iter().next().unwrap()) else { break };
        if known_dir(&d) {
            break;
        }
        items = items.into_iter().filter_map(|(i, p)| match top(&p) {
            Some((_, r)) => Some((i, r.to_string())),
            None => { cx.note(&p, "описание или картинка"); None }
        }).collect();
    }
    let dirs: Vec<String> = {
        let mut seen = vec![];
        for (_, p) in &items {
            if let Some((d, _)) = top(p) {
                if !known_dir(d) && !seen.iter().any(|x| x == d) { seen.push(d.to_string()); }
            }
        }
        seen
    };
    let loose_main = items.iter().any(|(_, p)| !p.contains('/') && kind(&p.to_lowercase()).is_some());
    let anchored = items.iter().any(|(_, p)| top(p).and_then(|t| home_of(t.0)).is_some());
    let has_top = loose_main || anchored;
    // рядом с moonloader или cleo: начало архива и есть папка игры
    let at_root = anchored && !loose_main;
    let active: Vec<String> = dirs.iter().filter(|d| loads(&items, d)).cloned().collect();
    let sub = |items: &[Item], d: &str| -> Vec<Item> { items.iter().filter_map(|(i, p)| top(p).filter(|t| t.0 == d).map(|t| (*i, t.1.to_string()))).collect() };
    let listing = |items: &[Item], d: &str| { let v: Vec<&str> = items.iter().filter(|(_, p)| top(p).map(|t| t.0 == d).unwrap_or(false) && kind(&p.to_lowercase()).is_some()).map(|(_, p)| p.as_str()).collect(); few(&v) };

    if !has_top && !active.is_empty() && depth < 5 {
        // сам мод лежит в папках: одна папка — берём её, несколько — это варианты, спрашиваем
        let pick = if active.len() == 1 { active[0].clone() } else {
            let opts = active.iter().map(|d| opt(d, d.clone(), listing(&items, d))).collect();
            cx.choose(&format!("var{scope}"), "В архиве несколько вариантов. Какой поставить?".into(), "Обычно нужен один: два варианта одного скрипта мешают друг другу.", opts, &active[0])
        };
        let common: Vec<Item> = items.iter().filter(|(_, p)| match top(p) { Some((d, _)) => known_dir(d), None => !doc(p) }).cloned().collect();
        for (_, p) in items.iter().filter(|(_, p)| match top(p) { Some((d, _)) => !known_dir(d) && !active.iter().any(|a| a == d), None => doc(p) }) {
            cx.note(p, "описание или картинка");
        }
        let mut v = sub(&items, &pick);
        v.extend(common);
        place(cx, v, &format!("{scope}/{pick}"), depth + 1);
        return;
    }

    // рядом с основным модом лежит папка с ещё одним плагином или вариантом
    let lua_top = items.iter().any(|(_, p)| !p.contains('/') && kind(&p.to_lowercase()) == Some(Kind::Lua));
    for d in &active {
        let inner = sub(&items, d);
        let clash = inner.iter().any(|(_, r)| items.iter().any(|(_, p)| !p.contains('/') && kind(&p.to_lowercase()).is_some() && alike(stem(p), stem(r)) && r.split('/').count() == 1));
        let plugin = inner.iter().any(|(_, r)| matches!(kind(&r.to_lowercase()), Some(Kind::Asi | Kind::Cleo | Kind::Sf)) || r.split('/').rev().skip(1).any(|x| home_of(x).is_some()));
        if lua_top && !clash && !plugin && !optional(d) {
            continue; // собственная папка скрипта с модулями: PhoneApps/app_store.lua
        }
        let pick = cx.choose(&format!("add{scope}/{d}"), format!("В архиве есть ещё папка «{d}»: {}", listing(&items, d)), "Это может быть другой вариант или дополнение.",
            vec![opt("no", "Поставить только основное", ""), opt("only", format!("Поставить только «{d}»"), ""), opt("both", "Поставить и то и другое", "")], "no");
        match pick.as_str() {
            "only" => { place(cx, inner, &format!("{scope}/{d}"), depth + 1); return; }
            "both" => place(cx, inner, &format!("{scope}/{d}"), depth + 1),
            _ => {}
        }
        items.retain(|(_, p)| top(p).map(|t| t.0 != d.as_str()).unwrap_or(true));
    }

    // похожие файлы рядом: «chathider R1.lua» и «chathider R3.lua»
    let place_of = |p: &str| -> Option<String> {
        match top(p) {
            None => Some(String::new()),
            Some((d, r)) if !r.contains('/') && home_of(d).map(|h| h != "modloader").unwrap_or(false) => Some(d.to_lowercase()),
            _ => None,
        }
    };
    // один и тот же скрипт положили и рядом, и в moonloader: второй раз не спрашиваем
    let mut dests: BTreeSet<String> = BTreeSet::new();
    items.retain(|(_, p)| match (kind(&p.to_lowercase()), place_of(p)) {
        (Some(k), Some(_)) => dests.insert(if p.contains('/') { p.to_lowercase() } else { format!("{}{p}", home(k)).to_lowercase() }),
        _ => true,
    });
    let mains: Vec<Item> = items.iter().filter(|(_, p)| kind(&p.to_lowercase()).is_some() && place_of(p).is_some()).cloned().collect();
    let mut used: BTreeSet<usize> = BTreeSet::new();
    for (i, p) in &mains {
        if used.contains(i) {
            continue;
        }
        let near = |q: &str| (place_of(q) == place_of(p)) || stem(q).eq_ignore_ascii_case(stem(p));
        let g: Vec<Item> = mains.iter().filter(|(j, q)| !used.contains(j) && near(q) && alike(stem(p), stem(q))).cloned().collect();
        if g.len() < 2 {
            continue;
        }
        used.extend(g.iter().map(|x| x.0));
        let mut opts: Vec<Opt> = g.iter().map(|(_, q)| opt(q, q.rsplit('/').next().unwrap_or(q), "")).collect();
        opts.push(opt("*", "Поставить все", "если это части одного мода"));
        let pick = cx.choose(&format!("alike{scope}/{p}"), "В архиве похожие файлы. Какой поставить?".into(), "Часто это один мод для разных версий игры. Подсказка обычно есть на странице скрипта.", opts, &g[0].1);
        if pick != "*" {
            items.retain(|(j, q)| *q == pick || !g.iter().any(|x| x.0 == *j));
        }
    }

    // одиночные файлы и папки
    let kinds: BTreeSet<Kind> = items.iter().filter(|(_, p)| !p.contains('/')).filter_map(|(_, p)| kind(&p.to_lowercase())).collect();
    let stems: Vec<(String, Kind)> = items.iter().filter(|(_, p)| !p.contains('/')).filter_map(|(_, p)| kind(&p.to_lowercase()).map(|k| (stem(p).to_string(), k))).collect();
    let mut strange: Vec<Item> = vec![];
    let mut folders: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for (i, p) in items {
        let low = p.to_lowercase();
        let e = ext(&low);
        let owner = stems.iter().find(|(s, _)| alike(s, top(&p).map(|t| t.0).unwrap_or(stem(&p)))).map(|x| x.1);
        let only = (kinds.len() == 1).then(|| *kinds.iter().next().unwrap());
        if let Some((d, r)) = top(&p) {
            let dl = d.to_lowercase();
            if let Some(h) = home_of(d) {
                let direct = !r.contains('/');
                if direct && (readme(&low) || ["md", "url", "rtf", "doc", "docx", "pdf"].contains(&e)) {
                    cx.note(&p, "описание или картинка");
                } else {
                    cx.put(i, format!("{h}/{r}"));
                }
            } else if LUA_DIRS.contains(&dl.as_str()) && (only != Some(Kind::Asi) || dl == "lib") {
                cx.put(i, format!("moonloader/{dl}/{r}"));
            } else if GAME_DIRS.contains(&dl.as_str()) && !(only == Some(Kind::Lua) && ["data", "audio", "text", "scripts", "shaders"].contains(&dl.as_str())) {
                cx.put(i, format!("{dl}/{r}"));
            } else if optional(d) {
                folders.entry(d.to_string()).or_default().push((i, p));
            } else if at_root {
                cx.put(i, p);
            } else {
                match owner.or(only) {
                    Some(Kind::Cleo) if owner.is_none() => folders.entry(d.to_string()).or_default().push((i, p)),
                    Some(k) => cx.put(i, format!("{}{p}", home(k))),
                    None => folders.entry(d.to_string()).or_default().push((i, p)),
                }
            }
            continue;
        }
        if let Some(k) = kind(&low) {
            cx.put(i, format!("{}{p}", home(k)));
        } else if e == "fxt" {
            cx.put(i, format!("cleo/cleo_text/{p}"));
        } else if ARCHIVES.contains(&e) {
            cx.note(&p, "архив внутри архива: если он нужен, достаньте его и бросьте на сборку отдельно");
        } else if IMAGES.contains(&e) && owner.map(|k| k == Kind::Lua).unwrap_or(true) {
            cx.note(&p, "описание или картинка");
        } else if DOCS.contains(&e) && !(["html", "db"].contains(&e) && kinds.contains(&Kind::Lua)) {
            cx.note(&p, "описание или картинка");
        } else if e == "dll" && only == Some(Kind::Lua) {
            cx.put(i, format!("moonloader/lib/{p}"));
        } else if e == "ini" && owner.or(only) == Some(Kind::Lua) {
            cx.put(i, format!("moonloader/config/{p}"));
        } else if let Some(k) = owner.or(only).filter(|k| *k != Kind::Lua) {
            cx.put(i, format!("{}{p}", home(k))); // настройки и данные плагина лежат рядом с ним
        } else if at_root {
            cx.put(i, p);
        } else {
            strange.push((i, p));
        }
    }
    let sort = |cx: &mut Ctx, id: String, what: String, v: Vec<Item>, def: &str| {
        let ml = format!("modloader/{}", cx.pack);
        let pick = cx.choose(&id, format!("Куда положить {what}?"), "Место этих файлов по архиву не понять. Посмотрите описание на странице скрипта.",
            vec![opt("no", "Не ставить", ""), opt("moonloader", "В папку moonloader", "рядом со скриптами"), opt("cleo", "В папку cleo", ""), opt("modloader", format!("В {ml}"), "замена моделей, текстур и данных игры"), opt("root", "В папку игры", "рядом с gta_sa.exe")], def);
        for (i, p) in v {
            match pick.as_str() {
                "moonloader" => cx.put(i, format!("moonloader/{p}")),
                "cleo" => cx.put(i, format!("cleo/{p}")),
                "modloader" => cx.put(i, format!("{ml}/{p}")),
                "root" => cx.put(i, p),
                _ => cx.note(&p, "непонятно, куда класть"),
            }
        }
    };
    let model = |v: &[Item]| v.iter().all(|(_, p)| ["dff", "txd", "col", "ifp", "ide", "ipl", "dat", "cfg", "img", "wav"].contains(&ext(&p.to_lowercase())));
    if !strange.is_empty() {
        let names: Vec<&str> = strange.iter().map(|x| x.1.as_str()).collect();
        let def = if kinds.contains(&Kind::Lua) { "moonloader" } else if model(&strange) { "modloader" } else { "" };
        let what = format!("файлы: {}", few(&names));
        sort(cx, format!("file{scope}"), what, strange, def);
    }
    for (d, v) in folders {
        let def = if optional(&d) || kinds.is_empty() { "no" } else if kinds.contains(&Kind::Lua) { "moonloader" } else { "cleo" };
        sort(cx, format!("dir{scope}/{d}"), format!("папку «{d}» (файлов: {})", v.len()), v, def);
    }
}

// ---------- план: что уже стоит в сборке ----------
struct Have {
    file: String,
    off: bool,
    name: String,
    ver: String,
}

fn version(name: &str, head: &str) -> String {
    let v = crate::scripts::call_arg(head, "script_version");
    if v.is_empty() { crate::scripts::ver_in(stem(name)) } else { v }
}

fn have(game: &Path) -> Vec<Have> {
    crate::scripts::scan_local(game).unwrap_or_default().into_iter().map(|s| {
        let ver = if s.version.is_empty() { crate::scripts::ver_in(stem(&s.file)) } else { s.version };
        Have { file: s.file, off: s.off, name: s.name, ver }
    }).collect()
}

/// Настройки игрока: такие файлы не перезаписываем.
fn is_config(dest: &str) -> bool {
    let l = dest.to_lowercase();
    (l.starts_with("moonloader/") && l.split('/').rev().skip(1).any(|d| d == "config"))
        || (l.ends_with(".ini") && !l.starts_with("modloader/"))
}

fn build(game: &Path, paths: &[PathBuf], answers: &Answers, client: &HashSet<String>, cache: &Path) -> (Plan, Vec<Option<Package>>) {
    let mut plan = Plan::default();
    let mut srcs = vec![];
    let mine = have(game);
    for (n, path) in paths.iter().enumerate() {
        let mut out = Pack { path: path.to_string_lossy().to_string(), name: path.file_name().unwrap_or_default().to_string_lossy().to_string(), ..Default::default() };
        match pack_rows(game, path, n, answers, client, cache, &mine, &mut out) {
            Ok(p) => srcs.push(Some(p)),
            Err(e) => {
                out.error = e;
                out.rows.clear();
                srcs.push(None);
            }
        }
        plan.ask |= out.choices.iter().any(|c| !c.answered) || out.rows.iter().any(|r| r.down || (r.game && r.state == "replace"));
        plan.packs.push(out);
    }
    (plan, srcs)
}

#[allow(clippy::too_many_arguments)]
fn pack_rows(game: &Path, path: &Path, n: usize, answers: &Answers, client: &HashSet<String>, cache: &Path, mine: &[Have], out: &mut Pack) -> Result<Package, String> {
    let mut p = open(path, cache)?;
    let names: Vec<String> = p.ents.iter().map(|e| e.name.clone()).collect();
    let lay = layout(&names, &out.name, &format!("{n}:"), answers)?;
    out.notes = lay.notes;
    out.choices = lay.choices;
    let fresh: HashSet<String> = lay.files.iter().map(|f| f.1.to_lowercase()).collect();
    let mut dests: HashSet<String> = HashSet::new();
    for (i, dest, service) in lay.files {
        let low = dest.to_lowercase();
        let file = game.join(dest.replace('/', "\\"));
        if !file.starts_with(game) {
            return Err(format!("В архиве опасный путь, не ставлю: {dest}"));
        }
        if client.contains(&low) || CLIENT.contains(&low.as_str()) {
            out.notes.push(Note { file: dest, why: "файл клиента Аризоны, его ставит сама игра".into() });
            continue;
        }
        if !dests.insert(low.clone()) {
            continue;
        }
        let mut row = Row { dest: dest.clone(), size: p.ents[i].size, idx: i, service, state: "new".into(), ..Default::default() };
        let top_script = low.strip_prefix("moonloader/").filter(|r| !r.contains('/') && kind(r) == Some(Kind::Lua)).is_some();
        if top_script {
            let short = &dest["moonloader/".len()..];
            let head = if low.ends_with(".lua") { p.head(i) } else { String::new() };
            row.name = crate::scripts::call_arg(&head, "script_name");
            row.new = version(short, &head);
            if service && mine.iter().any(|h| h.off && h.file.eq_ignore_ascii_case(short)) {
                out.notes.push(Note { file: dest, why: "вы его отключили, обратно не включаю".into() });
                continue;
            }
            let key = crate::scripts::norm(stem(short));
            let mut old_ver = None;
            for h in mine {
                let real = format!("moonloader/{}{}", h.file, if h.off { ".off" } else { "" });
                if h.file.eq_ignore_ascii_case(short) {
                    old_ver = Some(h.ver.clone());
                    if h.off {
                        row.remove.push(real); // иначе останется вторым экземпляром
                    }
                    continue;
                }
                if service || fresh.contains(&format!("moonloader/{}", h.file.to_lowercase())) {
                    continue;
                }
                let twin = stem(&h.file).eq_ignore_ascii_case(stem(short));
                let named = !row.name.is_empty() && h.name == row.name;
                let similar = key.chars().count() >= 4 && crate::scripts::norm(stem(&h.file)) == key;
                if !twin && !named && !similar {
                    continue;
                }
                let gone = twin || {
                    let id = format!("{n}:old/{}/{}", short, h.file);
                    let pick = answers.get(&id).filter(|a| ["yes", "no"].contains(&a.as_str())).cloned();
                    let answered = pick.is_some();
                    let pick = pick.unwrap_or_else(|| "yes".into());
                    let v = |x: &str| if x.is_empty() { String::new() } else { format!(", версия {x}") };
                    out.choices.push(Choice {
                        id,
                        title: format!("В сборке уже есть похожий скрипт: {}{}. Убрать его?", h.file, v(&h.ver)),
                        hint: format!("Ставлю {short}{}. Два экземпляра одного скрипта мешают друг другу.", v(&row.new)),
                        options: vec![opt("yes", "Заменить старый", "его можно вернуть откатом"), opt("no", "Оставить оба", "")],
                        pick: pick.clone(),
                        answered,
                    });
                    pick == "yes"
                };
                if gone {
                    old_ver = old_ver.or(Some(h.ver.clone()));
                    row.remove.push(real);
                }
            }
            if let Some(v) = old_ver {
                row.state = "replace".into();
                row.down = crate::scripts::newer(&v, &row.new) == Some(true);
                row.old = v;
            }
        } else if low.ends_with(".asi") && !low.contains('/') {
            for off in [format!("{dest}.arzoff"), format!("{dest}.off")] {
                if game.join(&off).is_file() {
                    row.remove.push(off);
                    row.state = "replace".into();
                }
            }
        }
        if file.is_dir() {
            return Err(format!("В сборке есть папка с именем {dest}, файл туда не поставить"));
        }
        if file.is_file() {
            row.state = if p.same_as(i, &file) { "same" } else if is_config(&dest) { "keep" } else { "replace" }.into();
            row.game = low.split_once('/').map(|x| GAME_DIRS.contains(&x.0)).unwrap_or(false);
            row.down &= row.state == "replace";
        }
        out.rows.push(row);
    }
    if !out.rows.iter().any(|r| !r.service) && !out.choices.iter().any(|c| !c.answered || c.pick == "no") {
        let why = out.notes.first().map(|x| format!(" {}: {}.", x.file, x.why)).unwrap_or_default();
        return Err(format!("Не нашёл, что поставить в игру.{why}"));
    }
    Ok(p)
}

pub fn plan(game: &Path, paths: &[PathBuf], answers: &Answers, client: &HashSet<String>, cache: &Path) -> Plan {
    build(game, paths, answers, client, cache).0
}

#[derive(Serialize, Debug, Default)]
pub struct Done {
    pub packs: Vec<Pack>,
    pub written: usize,
    /// Папка, которую открыть кнопкой: moonloader, cleo, SAMPFUNCS или корень игры.
    pub folder: String,
}

/// Ставит файлы. Всё заменённое уходит в точку отката; если что-то сорвалось, сборка возвращается как была.
pub fn install(game: &Path, paths: &[PathBuf], answers: &Answers, client: &HashSet<String>, cache: &Path, now_ms: u64) -> Result<Done, String> {
    let (plan, mut srcs) = build(game, paths, answers, client, cache);
    if plan.packs.iter().any(|p| p.choices.iter().any(|c| c.pick.is_empty())) {
        return Err("Сначала выберите, что и куда поставить".into());
    }
    if plan.packs.iter().all(|p| p.rows.is_empty()) {
        return Err(plan.packs.iter().find(|p| !p.error.is_empty()).map(|p| p.error.clone()).unwrap_or_else(|| "Ставить нечего: всё отмечено «Не ставить»".into()));
    }
    let names: Vec<&str> = plan.packs.iter().filter(|p| !p.rows.is_empty()).map(|p| p.name.as_str()).collect();
    let mut snap = crate::care::SnapWriter::new(game, &format!("Установка «{}»", names.join("», «")), now_ms);
    let mut written = 0;
    let mut left = MAX_BYTES;
    let mut run = || -> Result<(), String> {
        for (pack, src) in plan.packs.iter().zip(srcs.iter_mut()) {
            let Some(src) = src else { continue };
            for r in &pack.rows {
                for old in &r.remove {
                    if game.join(old).is_file() {
                        snap.before_write(old).map_err(|e| busy(old, &e))?;
                    }
                }
                if r.state == "same" || r.state == "keep" {
                    continue;
                }
                snap.before_write(&r.dest).map_err(|e| busy(&r.dest, &e))?;
                let to = game.join(r.dest.replace('/', "\\"));
                std::fs::create_dir_all(to.parent().unwrap_or(game)).map_err(|e| busy(&r.dest, &e.to_string()))?;
                let mut f = std::fs::File::create(&to).map_err(|e| busy(&r.dest, &e.to_string()))?;
                let n = src.reader(r.idx, |x| std::io::copy(&mut x.take(left + 1), &mut f))?;
                f.flush().map_err(|e| e.to_string())?;
                if n > left {
                    return Err("Архив слишком большой для одного мода".into());
                }
                left -= n;
                written += 1;
            }
        }
        Ok(())
    };
    if let Err(e) = run() {
        return Err(match snap.undo() {
            Ok(()) => format!("{e} Сборка осталась как была."),
            Err(u) => format!("{e} Вернуть всё назад сразу не вышло ({u}): нажмите «Вернуть как было» у сборки."),
        });
    }
    snap.finish()?;
    let main = plan.packs.iter().flat_map(|p| &p.rows).find(|r| !r.service).map(|r| r.dest.as_str()).unwrap_or("");
    let folder = top(main).map(|t| t.0).filter(|d| home_of(d).is_some()).unwrap_or("").to_string();
    Ok(Done { packs: plan.packs, written, folder })
}

fn busy(file: &str, e: &str) -> String {
    format!("Файл {file} не записывается: возможно, запущена игра или его держит антивирус. Закройте игру и попробуйте ещё раз. ({e})")
}
