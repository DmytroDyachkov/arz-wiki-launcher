//! Уход за сборкой: точки отката, сравнение двух сборок, очистка мусора и настройки игры без запуска.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

// ---------- точки отката ----------
/// Папка внутри сборки: файлы, которые заменила установка модов. Лежит на том же диске, поэтому файлы переносятся мгновенно.
pub const BACKUP_DIR: &str = "_arzwiki_backup";
/// Сколько точек отката держим в одной сборке.
const KEEP: usize = 3;

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
struct SnapInfo {
    time: u64,
    title: String,
    /// Файлы, которые были до установки: их старые копии лежат в files/.
    replaced: Vec<String>,
    /// Файлы, которых до установки не было: при откате их удаляем.
    added: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Snap {
    pub id: String,
    pub time: u64,
    pub title: String,
    pub replaced: usize,
    pub added: usize,
    pub size: u64,
}

/// Путь из архива или из описания точки: только обычные имена, без «..» и дисков.
fn safe_rel(rel: &str) -> Option<PathBuf> {
    let p = PathBuf::from(rel.replace('/', "\\"));
    (!rel.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))).then_some(p)
}

fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    if to.exists() {
        std::fs::remove_file(to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to).map_err(|e| format!("{}: {e}", from.display()))?;
    std::fs::remove_file(from).map_err(|e| e.to_string())
}

pub struct SnapWriter {
    game: PathBuf,
    dir: PathBuf,
    info: SnapInfo,
    seen: BTreeSet<String>,
}

impl SnapWriter {
    pub fn new(game: &Path, title: &str, now_ms: u64) -> Self {
        SnapWriter {
            game: game.to_path_buf(),
            dir: game.join(BACKUP_DIR).join(now_ms.to_string()),
            info: SnapInfo { time: now_ms, title: title.chars().take(80).collect(), ..Default::default() },
            seen: BTreeSet::new(),
        }
    }

    /// Зовём перед тем, как записать файл rel в сборку: старый файл уходит в точку отката.
    pub fn before_write(&mut self, rel: &str) -> Result<(), String> {
        let rel = rel.replace('\\', "/");
        if !self.seen.insert(rel.to_lowercase()) {
            return Ok(());
        }
        let p = safe_rel(&rel).ok_or_else(|| format!("Опасный путь в файле: {rel}"))?;
        let cur = self.game.join(&p);
        if cur.is_file() {
            move_file(&cur, &self.dir.join("files").join(&p))?;
            self.info.replaced.push(rel);
        } else {
            self.info.added.push(rel);
        }
        Ok(())
    }

    fn save(&self) -> Result<bool, String> {
        if self.info.replaced.is_empty() && self.info.added.is_empty() {
            return Ok(false);
        }
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        std::fs::write(self.dir.join("info.json"), serde_json::to_vec(&self.info).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        Ok(true)
    }

    /// Записывает описание точки. Зовём и после ошибки установки: по точке можно вернуть сборку как была.
    pub fn finish(self) -> Result<bool, String> {
        let some = self.save()?;
        if some {
            prune(&self.game);
        }
        Ok(some)
    }

    /// Установка сорвалась: сразу возвращает сборку к прежнему виду. Старые точки отката остаются.
    pub fn undo(self) -> Result<(), String> {
        if self.save()? {
            restore(&self.game, &self.info.time.to_string())?;
        }
        Ok(())
    }
}

fn dir_size(p: &Path) -> (usize, u64) {
    let (mut n, mut b) = (0, 0);
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                let (n2, b2) = dir_size(&e.path());
                n += n2;
                b += b2;
            } else {
                n += 1;
                b += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    (n, b)
}

fn snap_id(id: &str) -> Result<(), String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err("Неверная точка отката".into());
    }
    Ok(())
}

/// Точки отката сборки, сначала свежие.
pub fn snaps(game: &Path) -> Vec<Snap> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(game.join(BACKUP_DIR)) {
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().to_string();
            let Some(info) = std::fs::read(e.path().join("info.json")).ok().and_then(|b| serde_json::from_slice::<SnapInfo>(&b).ok()) else { continue };
            if snap_id(&id).is_err() {
                continue;
            }
            v.push(Snap { id, time: info.time, title: info.title, replaced: info.replaced.len(), added: info.added.len(), size: dir_size(&e.path()).1 });
        }
    }
    v.sort_by(|a, b| b.time.cmp(&a.time));
    v
}

fn prune(game: &Path) {
    for s in snaps(game).into_iter().skip(KEEP) {
        let _ = std::fs::remove_dir_all(game.join(BACKUP_DIR).join(s.id));
    }
}

/// Возвращает сборку к виду до установки: новые файлы удаляет, заменённые кладёт обратно. Откатить можно только свежую точку.
pub fn restore(game: &Path, id: &str) -> Result<(usize, usize), String> {
    snap_id(id)?;
    if snaps(game).first().map(|s| s.id.as_str()) != Some(id) {
        return Err("Сначала откатите более свежую установку".into());
    }
    let dir = game.join(BACKUP_DIR).join(id);
    let info: SnapInfo = serde_json::from_slice(&std::fs::read(dir.join("info.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let (mut back, mut gone) = (0, 0);
    for rel in &info.added {
        let Some(p) = safe_rel(rel) else { continue };
        let f = game.join(&p);
        if f.is_file() && std::fs::remove_file(&f).is_ok() {
            gone += 1;
        }
        // пустые папки, которые остались от мода
        let mut d = f.parent();
        while let Some(x) = d {
            if x == game || std::fs::remove_dir(x).is_err() {
                break;
            }
            d = x.parent();
        }
    }
    for rel in &info.replaced {
        let Some(p) = safe_rel(rel) else { continue };
        let old = dir.join("files").join(&p);
        if old.is_file() {
            move_file(&old, &game.join(&p))?;
            back += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    if snaps(game).is_empty() {
        let _ = std::fs::remove_dir(game.join(BACKUP_DIR));
    }
    Ok((back, gone))
}

// ---------- сравнение сборок ----------
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ModFile {
    /// Путь от папки игры, с «/».
    pub rel: String,
    pub size: u64,
    /// Версия Lua-скрипта, если она написана в файле.
    pub ver: String,
    pub off: bool,
}

fn ext_of(name: &str) -> &str {
    name.rsplit_once('.').map(|x| x.1).unwrap_or("")
}

/// Моды и скрипты сборки: то, чем сборки игроков обычно отличаются друг от друга.
pub fn mod_list(game: &Path) -> Vec<ModFile> {
    let mut v = vec![];
    let mut dir = |sub: &str, exts: &[&str], whole_dirs: bool| {
        let d = if sub.is_empty() { game.to_path_buf() } else { game.join(sub) };
        let Ok(rd) = std::fs::read_dir(&d) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(ft) = e.file_type() else { continue };
            let rel = if sub.is_empty() { name.clone() } else { format!("{sub}/{name}") };
            if ft.is_dir() {
                if whole_dirs {
                    v.push(ModFile { rel: rel + "/", size: dir_size(&e.path()).1, ver: String::new(), off: false });
                }
                continue;
            }
            let low = name.to_lowercase();
            // выключенный мод или скрипт лежит как «имя.asi.arzoff» или «имя.lua.off»
            let (base, off) = [".arzoff", ".off"].iter().find_map(|s| low.strip_suffix(s).map(|b| (b.to_string(), true))).unwrap_or((low.clone(), false));
            if exts.contains(&ext_of(&base)) {
                let shown = if off { rel[..rel.len() - (low.len() - base.len())].to_string() } else { rel };
                v.push(ModFile { rel: shown, size: e.metadata().map(|m| m.len()).unwrap_or(0), ver: String::new(), off });
            }
        }
    };
    dir("", &["asi"], false);
    dir("cleo", &["cs", "cleo"], false);
    dir("moonloader", &["lua", "luac"], false);
    dir("SAMPFUNCS", &["sf"], false);
    dir("modloader", &[], true);
    if let Ok(scripts) = crate::scripts::scan_local(game) {
        for s in scripts {
            let rel = format!("moonloader/{}", s.file).to_lowercase();
            let rel = rel.strip_suffix(".off").unwrap_or(&rel).to_string();
            if let Some(m) = v.iter_mut().find(|m| m.rel.to_lowercase() == rel) {
                m.ver = s.version;
            }
        }
    }
    v.sort_by_key(|a| a.rel.to_lowercase());
    v
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DiffRow {
    pub rel: String,
    /// "a" — есть только в первой, "b" — только во второй, "diff" — есть в обеих, но разные.
    pub kind: String,
    pub size_a: u64,
    pub size_b: u64,
    pub ver_a: String,
    pub ver_b: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Diff {
    pub rows: Vec<DiffRow>,
    pub same: usize,
}

pub fn compare(a: &[ModFile], b: &[ModFile]) -> Diff {
    let key = |m: &ModFile| m.rel.to_lowercase();
    let mb: BTreeMap<String, &ModFile> = b.iter().map(|m| (key(m), m)).collect();
    let ma: BTreeSet<String> = a.iter().map(key).collect();
    let (mut rows, mut same) = (vec![], 0);
    for x in a {
        match mb.get(&key(x)) {
            None => rows.push(DiffRow { rel: x.rel.clone(), kind: "a".into(), size_a: x.size, size_b: 0, ver_a: x.ver.clone(), ver_b: String::new() }),
            Some(y) if y.size != x.size || y.ver != x.ver => rows.push(DiffRow { rel: x.rel.clone(), kind: "diff".into(), size_a: x.size, size_b: y.size, ver_a: x.ver.clone(), ver_b: y.ver.clone() }),
            Some(_) => same += 1,
        }
    }
    for y in b.iter().filter(|y| !ma.contains(&key(y))) {
        rows.push(DiffRow { rel: y.rel.clone(), kind: "b".into(), size_a: 0, size_b: y.size, ver_a: String::new(), ver_b: y.ver.clone() });
    }
    rows.sort_by_key(|r| r.rel.to_lowercase());
    Diff { rows, same }
}

// ---------- очистка мусора ----------
#[derive(Serialize, Clone, Debug)]
pub struct Junk {
    pub key: String,
    pub title: String,
    pub hint: String,
    pub files: usize,
    pub size: u64,
    /// Отмечено по умолчанию.
    pub on: bool,
}

const JUNK: [(&str, &str, &str, bool); 4] = [
    ("logs", "Журналы и дампы вылетов", "Файлы .log и .dmp в папке игры и в moonloader, журналы встроенного браузера и папка crashlog. Игра создаст их заново. После очистки разбор прошлых вылетов будет пустым.", true),
    ("cef", "Кеш встроенного браузера игры", "Папка cef/cache: картинки и страницы интерфейса Аризоны. Игра скачает их заново при первом запуске, он может быть чуть дольше.", true),
    ("parts", "Недокачанные и временные файлы", "Обрывки загрузок .arzpart и .tmp, которые остались после остановленной установки или обновления.", true),
    ("backup", "Точки отката лаунчера", "Старые файлы, которые лаунчер сохранил перед установкой модов. После очистки вернуть сборку «как было» не получится.", false),
];

fn files_in(dir: &Path, deep: bool, pick: &dyn Fn(&str) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if deep {
                files_in(&e.path(), true, pick, out);
            }
        } else if pick(&e.file_name().to_string_lossy().to_lowercase()) {
            out.push(e.path());
        }
    }
}

fn junk_files(game: &Path, key: &str) -> Vec<PathBuf> {
    let mut v = vec![];
    let any = |_: &str| true;
    match key {
        "logs" => {
            let log = |n: &str| n.ends_with(".log") || n.ends_with(".dmp") || n.ends_with(".stackdump") || n == "crashinfo.txt" || n == "!gamelog.txt";
            files_in(game, false, &log, &mut v);
            files_in(&game.join("moonloader"), false, &log, &mut v);
            files_in(&game.join("cef"), false, &|n: &str| n.starts_with("!cef") && n.ends_with(".txt"), &mut v);
            files_in(&game.join("crashlog"), true, &any, &mut v);
        }
        "cef" => files_in(&game.join("cef").join("cache"), true, &any, &mut v),
        "parts" => {
            let part = |n: &str| n.ends_with(".arzpart") || n.ends_with(".tmp");
            files_in(game, false, &part, &mut v);
            for d in ["moonloader", "cleo", "models", "data", "audio", "cef"] {
                files_in(&game.join(d), true, &part, &mut v);
            }
            v.retain(|p| !p.starts_with(game.join("cef").join("cache")));
        }
        "backup" => files_in(&game.join(BACKUP_DIR), true, &any, &mut v),
        _ => {}
    }
    v
}

fn sum(files: &[PathBuf]) -> u64 {
    files.iter().map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum()
}

/// Что можно удалить в сборке и сколько места это вернёт. cache — папка загрузок самого лаунчера.
pub fn junk_scan(game: &Path, cache: &Path) -> Vec<Junk> {
    let mut v: Vec<Junk> = JUNK.iter().map(|(k, t, h, on)| {
        let f = junk_files(game, k);
        Junk { key: k.to_string(), title: t.to_string(), hint: h.to_string(), files: f.len(), size: sum(&f), on: *on }
    }).collect();
    let (n, b) = dir_size(cache);
    v.push(Junk { key: "dl".into(), title: "Скачанные архивы сборок".into(), hint: "Архивы из каталога сборок, которые лаунчер скачал перед установкой. Установленным сборкам они не нужны.".into(), files: n, size: b, on: true });
    v
}

fn drop_empty_dirs(dir: &Path) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                drop_empty_dirs(&e.path());
                let _ = std::fs::remove_dir(e.path());
            }
        }
    }
}

/// Удаляет выбранные виды мусора. Возвращает (файлов, байт). Файл, который занят, пропускаем.
pub fn junk_clean(game: &Path, cache: &Path, keys: &[String]) -> (usize, u64) {
    let (mut n, mut b) = (0, 0);
    let mut del = |files: Vec<PathBuf>| {
        for p in files {
            let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(&p).is_ok() {
                n += 1;
                b += size;
            }
        }
    };
    for k in keys {
        if k == "dl" {
            let mut f = vec![];
            files_in(cache, true, &|_| true, &mut f);
            del(f);
            drop_empty_dirs(cache);
            continue;
        }
        if !JUNK.iter().any(|j| j.0 == k) {
            continue;
        }
        del(junk_files(game, k));
        match k.as_str() {
            "cef" => drop_empty_dirs(&game.join("cef").join("cache")),
            "logs" => drop_empty_dirs(&game.join("crashlog")),
            "backup" => {
                drop_empty_dirs(&game.join(BACKUP_DIR));
                let _ = std::fs::remove_dir(game.join(BACKUP_DIR));
            }
            _ => {}
        }
    }
    (n, b)
}

// ---------- настройки игры без запуска ----------
/// Ключи sa-mp.cfg, которые меняем: (имя, минимум, максимум). fpslimit ещё принимает 0 — «как решит игра».
const CFG_KEYS: [(&str, i32, i32); 6] = [("fpslimit", 20, 90), ("pagesize", 10, 20), ("fontsize", -3, 5), ("timestamp", 0, 1), ("disableheadmove", 0, 1), ("multicore", 0, 1)];
/// Дальность прорисовки в arizona.set: число с плавающей точкой, от 0.925 до 1.8, как ползунок в меню игры.
const DRAW_AT: usize = 0xB2F;
const SET_LEN: usize = 2900;
pub const DRAW_MIN: f32 = 0.925;
pub const DRAW_MAX: f32 = 1.8;

#[derive(Serialize, Clone, Debug, Default)]
pub struct GameCfg {
    /// Нашёлся ли sa-mp.cfg (появляется после первого запуска игры).
    pub found: bool,
    pub path: String,
    pub values: BTreeMap<String, i32>,
    /// Дальность прорисовки в процентах ползунка; None — файл настроек графики не найден или он другого вида.
    pub draw: Option<u8>,
}

fn cfg_path(docs: &Path) -> PathBuf {
    docs.join("GTA San Andreas User Files").join("SAMP").join("sa-mp.cfg")
}

fn set_path(docs: &Path) -> PathBuf {
    docs.join("GTA San Andreas User Files").join("arizona.set")
}

pub fn parse_cfg(text: &str) -> BTreeMap<String, i32> {
    let mut m = BTreeMap::new();
    for l in text.lines() {
        if let Some((k, v)) = l.split_once('=') {
            let k = k.trim().to_lowercase();
            if let (true, Ok(n)) = (CFG_KEYS.iter().any(|c| c.0 == k), v.trim().parse::<i32>()) {
                m.insert(k, n);
            }
        }
    }
    m
}

/// Меняет в тексте sa-mp.cfg только указанные ключи; остальные строки и их порядок остаются.
pub fn patch_cfg(text: &str, set: &BTreeMap<String, i32>) -> Result<String, String> {
    let mut left: BTreeMap<String, i32> = BTreeMap::new();
    for (k, v) in set {
        let k = k.to_lowercase();
        let Some(&(_, lo, hi)) = CFG_KEYS.iter().find(|c| c.0 == k) else { return Err(format!("Неизвестная настройка: {k}")) };
        left.insert(k.clone(), if k == "fpslimit" && *v == 0 { 0 } else { (*v).clamp(lo, hi) });
    }
    let mut out: Vec<String> = text.lines().map(|l| match l.split_once('=') {
        Some((k, _)) => match left.remove(&k.trim().to_lowercase()) {
            Some(v) => format!("{}={v}", k.trim()),
            None => l.to_string(),
        },
        None => l.to_string(),
    }).collect();
    out.extend(left.iter().map(|(k, v)| format!("{k}={v}")));
    Ok(out.join("\r\n") + "\r\n")
}

fn read_draw(set: &[u8]) -> Option<f32> {
    if set.len() != SET_LEN || set[..4] != [6, 0, 0, 0] {
        return None;
    }
    let f = f32::from_le_bytes(set[DRAW_AT..DRAW_AT + 4].try_into().ok()?);
    (f.is_finite() && (0.5..=3.0).contains(&f)).then_some(f)
}

pub fn draw_pct(f: f32) -> u8 {
    (((f - DRAW_MIN) / (DRAW_MAX - DRAW_MIN)).clamp(0.0, 1.0) * 100.0).round() as u8
}

pub fn draw_value(pct: u8) -> f32 {
    DRAW_MIN + (DRAW_MAX - DRAW_MIN) * (pct.min(100) as f32 / 100.0)
}

/// Возвращает новый arizona.set с другой дальностью прорисовки; None — файл не того вида, его не трогаем.
pub fn patch_draw(set: &[u8], pct: u8) -> Option<Vec<u8>> {
    read_draw(set)?;
    let mut v = set.to_vec();
    v[DRAW_AT..DRAW_AT + 4].copy_from_slice(&draw_value(pct).to_le_bytes());
    Some(v)
}

pub fn cfg_read(docs: &Path) -> GameCfg {
    let p = cfg_path(docs);
    let text = std::fs::read(&p).ok().map(|b| crate::scripts::decode(&b));
    GameCfg {
        found: text.is_some(),
        path: p.to_string_lossy().to_string(),
        values: text.map(|t| parse_cfg(&t)).unwrap_or_default(),
        draw: std::fs::read(set_path(docs)).ok().and_then(|b| read_draw(&b)).map(draw_pct),
    }
}

pub fn cfg_write(docs: &Path, set: &BTreeMap<String, i32>, draw: Option<u8>) -> Result<(), String> {
    let p = cfg_path(docs);
    if !set.is_empty() {
        let old = std::fs::read(&p).map_err(|_| "Файл sa-mp.cfg ещё не создан. Запустите игру один раз и закройте её.".to_string())?;
        // файл в Windows-1251 может держать русские буквы (шрифт чата): меняем только строки с нашими ключами, байты остальных не трогаем
        let text: String = old.iter().map(|&b| b as char).collect();
        let new: Vec<u8> = patch_cfg(&text, set)?.chars().map(|c| c as u32 as u8).collect();
        std::fs::write(&p, new).map_err(|e| format!("sa-mp.cfg не записывается: {e}"))?;
    }
    if let Some(pct) = draw {
        let sp = set_path(docs);
        let old = std::fs::read(&sp).map_err(|_| "Файл настроек графики ещё не создан. Запустите игру один раз и закройте её.".to_string())?;
        let new = patch_draw(&old, pct).ok_or("Файл настроек графики другого вида, дальность прорисовки поменяйте в меню игры.")?;
        let bak = sp.with_extension("set.arzwiki.bak");
        if !bak.exists() {
            let _ = std::fs::copy(&sp, &bak);
        }
        std::fs::write(&sp, new).map_err(|e| format!("Настройки графики не записываются: {e}"))?;
    }
    Ok(())
}
