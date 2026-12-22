//! Проверка и докачка файлов игры по манифесту официального CDN Аризоны.
//! Манифест: <CDN>/game.json — дерево {data:[{type:"dir"|"file", name, size, date_change, hash(MD5), data}]}.
//! Файл качается с <CDN>/game/<путь>. Свои копии файлов игры мы не храним и не раздаём.
//! Порядок сверки как у официального лаунчера: размер → дата изменения → MD5.
use futures_util::StreamExt;
use md5::{Digest, Md5};
use serde::Serialize;
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const CDN: [&str; 2] = ["https://pc.az-ins.com/release", "https://arz-pc.react-group.tech/release"];

/// Эти папки и файлы игрок меняет сам — не сверяем и не перезаписываем.
const SKIP: [&str; 5] = ["moonloader/config", "moonloader/resources", "mods/mods.img", "azvoice/", "cef/cache"];

/// Тип записи в манифесте — как у официального лаунчера:
/// file — обычный файл; check — сверяется по MD5 всегда (core.asi, samp.dll, лимиты);
/// res — только докачать, если нет (игрок может его менять); delete — старый файл, Аризона его убрала.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { File, Check, Res, Delete }

#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub hash: String,
    pub date_change: i64,
    /// Имя файла на CDN. У вариантов текстур оно другое: trees.img_default ставится как trees.img.
    #[serde(skip)]
    pub src: String,
    #[serde(skip)]
    pub kind: Kind,
}

/// Имя из манифеста не должно выводить за пределы папки игры.
fn safe_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\\', ':'])
}

#[derive(Serialize, Clone, Debug)]
pub struct Changed {
    pub path: String,
    pub size: u64,
    pub reason: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct ScanReport {
    pub cdn: String,
    pub total: usize,
    pub ok: usize,
    pub changed: Vec<Changed>,
    pub download_bytes: u64,
}

#[derive(Serialize, Clone)]
pub struct Progress {
    pub stage: String,
    pub done: u64,
    pub total: u64,
    pub file: String,
    /// Метка сборки, чтобы интерфейс понял, чей это прогресс.
    pub tag: String,
}

fn walk(node: &Value, prefix: &str, variant: &str, out: &mut Vec<Entry>) {
    let Some(arr) = node.get("data").and_then(|d| d.as_array()) else { return };
    for it in arr {
        let name = it.get("name").and_then(|x| x.as_str()).unwrap_or("");
        if !safe_name(name) {
            continue;
        }
        let path = if prefix.is_empty() { name.to_string() } else { format!("{prefix}/{name}") };
        match it.get("type").and_then(|x| x.as_str()).unwrap_or("") {
            "dir" => walk(it, &path, variant, out),
            "delete" => out.push(Entry { src: path.clone(), path, size: 0, hash: String::new(), date_change: 0, kind: Kind::Delete }),
            kind @ ("file" | "check" | "res") => {
                // variant_tag: "future" — новые текстуры, "default" — обычные.
                if let Some(tag) = it.get("variant_tag").and_then(|x| x.as_str()) {
                    if tag != variant {
                        continue;
                    }
                }
                let local = it.get("install_as").and_then(|x| x.as_str()).filter(|s| safe_name(s)).map(|s| {
                    if prefix.is_empty() { s.to_string() } else { format!("{prefix}/{s}") }
                });
                out.push(Entry {
                    src: path.clone(),
                    kind: match kind { "check" => Kind::Check, "res" => Kind::Res, _ => Kind::File },
                    path: local.unwrap_or(path),
                    size: it.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
                    hash: it.get("hash").and_then(|x| x.as_str()).unwrap_or("").to_lowercase(),
                    date_change: it.get("date_change").and_then(|x| x.as_i64()).unwrap_or(0),
                });
            }
            _ => {}
        }
    }
}

pub fn cdn_base(cdn: u8, test_branch: bool) -> String {
    let base = CDN[(cdn as usize).min(1)];
    if test_branch { base.replace("/release", "/staging") } else { base.to_string() }
}

pub async fn manifest(client: &reqwest::Client, base: &str, variant: &str) -> Result<Vec<Entry>, String> {
    let v: Value = client
        .get(format!("{base}/game.json"))
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let mut out = vec![];
    walk(&v, "", variant, &mut out);
    Ok(out)
}

pub fn md5_file(p: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Md5::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

fn skipped(path: &str) -> bool {
    let p = path.to_lowercase();
    SKIP.iter().any(|s| p.starts_with(s))
}

/// Сверка. only_base = true — только файлы в корне папки игры (быстрая «проверка базовых файлов»).
pub fn scan(emit: &(dyn Fn(Progress) + Sync), game_dir: &Path, entries: &[Entry], only_base: bool, cdn: &str) -> ScanReport {
    let list: Vec<&Entry> = entries
        .iter()
        .filter(|e| !skipped(&e.path) && (!only_base || !e.path.contains('/')))
        .collect();
    let total = list.len();
    let mut changed = vec![];
    let mut ok = 0;
    for (i, e) in list.iter().enumerate() {
        if i % 25 == 0 {
            emit(Progress { stage: "scan".into(), done: i as u64, total: total as u64, file: e.path.clone(), tag: String::new() });
        }
        let p: PathBuf = game_dir.join(e.path.replace('/', "\\"));
        let reason = match std::fs::metadata(&p) {
            Ok(m) if e.kind == Kind::Delete => m.is_file().then_some("старый файл, удалить"),
            Err(_) if e.kind == Kind::Delete => None,
            Ok(_) if e.kind == Kind::Res => None, // свой файл игрока не трогаем
            Err(_) => Some("нет файла"),
            Ok(m) if m.len() != e.size => Some("другой размер"),
            Ok(m) => {
                let mtime = filetime::FileTime::from_last_modification_time(&m).unix_seconds();
                if e.date_change != 0 && mtime == e.date_change {
                    None
                } else {
                    match md5_file(&p) {
                        Ok(h) if h == e.hash => {
                            let _ = filetime::set_file_mtime(&p, filetime::FileTime::from_unix_time(e.date_change, 0));
                            None
                        }
                        Ok(_) => Some("другой хеш"),
                        Err(_) => Some("не читается"),
                    }
                }
            }
        };
        match reason {
            None => ok += 1,
            Some(r) => changed.push(Changed { path: e.path.clone(), size: e.size, reason: r.into() }),
        }
    }
    emit(Progress { stage: "scan".into(), done: total as u64, total: total as u64, file: String::new(), tag: String::new() });
    let download_bytes = changed.iter().map(|c| c.size).sum();
    ScanReport { cdn: cdn.to_string(), total, ok, changed, download_bytes }
}

/// Куда качаем: временный файл рядом с настоящим. Имя целиком, чтобы AZVoice.asi и AZVoice.dll не столкнулись.
fn part_path(dst: &Path) -> PathBuf {
    let mut s = dst.as_os_str().to_owned();
    s.push(".arzpart");
    PathBuf::from(s)
}

pub const STOPPED: &str = "Загрузка остановлена";

/// Одна попытка: продолжаем недокачанный .arzpart, сверяем MD5, ставим на место. add — сколько байт прибавилось (или убавилось).
async fn fetch_once(client: &reqwest::Client, base: &str, dst: &Path, e: &Entry, cancel: &AtomicBool, add: &(dyn Fn(i64) + Sync), got: &mut i64) -> Result<(), String> {
    let part = part_path(dst);
    let mut h = Md5::new();
    let mut have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have > e.size {
        have = 0;
    }
    if have > 0 {
        let p = part.clone();
        h = tokio::task::spawn_blocking(move || -> std::io::Result<Md5> {
            let (mut f, mut h, mut buf) = (std::fs::File::open(p)?, Md5::new(), vec![0u8; 1 << 20]);
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 { return Ok(h); }
                h.update(&buf[..n]);
            }
        }).await.map_err(|x| x.to_string())?.map_err(|x| x.to_string())?;
    }
    let mut f;
    if have < e.size || e.size == 0 {
        let mut u = reqwest::Url::parse(&format!("{base}/game/")).map_err(|x| x.to_string())?;
        u.path_segments_mut().map_err(|_| "адрес CDN")?.pop_if_empty().extend(e.src.split('/'));
        let mut rq = client.get(u);
        if have > 0 {
            rq = rq.header("Range", format!("bytes={have}-"));
        }
        let resp = tokio::time::timeout(STALL, rq.send()).await.map_err(|_| "CDN не отвечает")?.map_err(|x| x.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("CDN ответил {}", resp.status()));
        }
        if have > 0 && resp.status().as_u16() != 206 {
            have = 0; // сервер отдал файл целиком
            h = Md5::new();
        }
        f = std::fs::OpenOptions::new().create(true).write(true).append(have > 0).truncate(have == 0).open(&part).map_err(|x| x.to_string())?;
        *got += have as i64;
        add(have as i64);
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = tokio::time::timeout(STALL, stream.next()).await.map_err(|_| "загрузка зависла")? {
            if cancel.load(Ordering::Relaxed) {
                return Err(STOPPED.into());
            }
            let chunk = chunk.map_err(|x| x.to_string())?;
            h.update(&chunk);
            std::io::Write::write_all(&mut f, &chunk).map_err(|x| format!("не записывается на диск: {x}"))?;
            *got += chunk.len() as i64;
            add(chunk.len() as i64);
        }
        drop(f);
    } else {
        *got += have as i64;
        add(have as i64);
    }
    if !e.hash.is_empty() && hex::encode(h.finalize()) != e.hash {
        let _ = std::fs::remove_file(&part);
        return Err("файл скачался с ошибкой, хеш не совпал".into());
    }
    std::fs::rename(&part, dst).map_err(|x| format!("файл не заменяется, возможно, игра запущена: {x}"))?;
    let _ = filetime::set_file_mtime(dst, filetime::FileTime::from_unix_time(e.date_change, 0));
    Ok(())
}

const STALL: Duration = Duration::from_secs(30);
const TRIES: usize = 5;

/// Скачивает файлы в 4 потока. Обрыв связи не страшен: каждый файл пробуем до пяти раз, через раз с запасного CDN.
/// Остановленную загрузку можно продолжить с того же места. done0 — сколько байт уже было на диске.
pub async fn fetch_all(
    emit: &(dyn Fn(Progress) + Sync),
    client: &reqwest::Client,
    base: &str,
    game_dir: &Path,
    list: &[&Entry],
    cancel: &AtomicBool,
    done0: u64,
) -> Result<u32, String> {
    let total: u64 = done0 + list.iter().map(|e| e.size).sum::<u64>();
    let done = AtomicI64::new(done0 as i64);
    let last = Mutex::new(Instant::now() - Duration::from_secs(1));
    let alt = if base.contains("//pc.az-ins.com") { CDN[1] } else { CDN[0] };
    let alt = if base.ends_with("/staging") { alt.replace("/release", "/staging") } else { alt.to_string() };
    let one = |e: Entry| {
        let (alt, done, last) = (alt.clone(), &done, &last);
        async move {
            let dst = game_dir.join(e.path.replace('/', "\\"));
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d).map_err(|x| format!("{}: {x}", d.display()))?;
            }
            let add = |n: i64| {
                let now = done.fetch_add(n, Ordering::Relaxed) + n;
                let mut l = last.lock().unwrap();
                if l.elapsed() >= Duration::from_millis(200) || now as u64 >= total {
                    *l = Instant::now();
                    emit(Progress { stage: "download".into(), done: now.max(0) as u64, total, file: e.path.clone(), tag: String::new() });
                }
            };
            let mut err = String::new();
            for i in 0..TRIES {
                if cancel.load(Ordering::Relaxed) {
                    return Err(STOPPED.to_string());
                }
                if i > 0 {
                    tokio::time::sleep(Duration::from_secs(i as u64)).await;
                }
                let mut got = 0;
                match fetch_once(client, if i % 2 == 1 { &alt } else { base }, &dst, &e, cancel, &add, &mut got).await {
                    Ok(()) => return Ok(()),
                    Err(x) => {
                        add(-got); // скачанное осталось в .arzpart, следующая попытка посчитает его заново
                        err = x;
                    }
                }
            }
            Err(if err == STOPPED { err } else { format!("{}: {err}", e.path) })
        }
    };
    let mut st = futures_util::stream::iter(list.iter().map(|e| one((*e).clone())).collect::<Vec<_>>()).buffer_unordered(4);
    let mut count = 0;
    while let Some(r) = st.next().await {
        r?;
        count += 1;
    }
    Ok(count)
}

/// Докачка изменённых файлов.
pub async fn download(
    emit: &(dyn Fn(Progress) + Sync),
    client: &reqwest::Client,
    base: &str,
    game_dir: &Path,
    entries: &[Entry],
    paths: &[String],
) -> Result<u32, String> {
    let (gone, list): (Vec<&Entry>, Vec<&Entry>) = entries.iter().filter(|e| paths.contains(&e.path)).partition(|e| e.kind == Kind::Delete);
    let mut n = 0;
    for e in gone {
        let p = game_dir.join(e.path.replace('/', "\\"));
        if p.is_file() {
            std::fs::remove_file(&p).map_err(|x| format!("{}: не удаляется, возможно, игра запущена: {x}", e.path))?;
            n += 1;
        }
    }
    Ok(n + fetch_all(emit, client, base, game_dir, &list, &AtomicBool::new(false), 0).await?)
}

// ---------- установка игры с нуля ----------
/// Метка незаконченной установки: по ней узнаём свою папку и продолжаем с того же места.
pub const MARK: &str = ".arz-wiki-install";

/// Можно ли ставить игру в эту папку. Возвращает путь без лишних пробелов.
pub fn install_dir(dir: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(dir.trim().trim_end_matches(['\\', '/']));
    let s = p.to_string_lossy().to_lowercase().replace('/', "\\");
    if !p.is_absolute() || p.parent().is_none() || s.len() < 4 || s.split('\\').any(|x| x == "..") {
        return Err("Укажите полный путь к папке, например D:\\Games\\Arizona RP".into());
    }
    if !s.is_ascii() {
        return Err("Выберите путь без русских букв: из-за них игра и старые моды могут не работать. Например, D:\\Games\\Arizona RP".into());
    }
    if s.contains("\\program files") || s.contains("\\onedrive") || s.contains("\\windows\\") {
        return Err("В Program Files, OneDrive и Windows игра работает с ошибками. Выберите другую папку, например D:\\Games\\Arizona RP".into());
    }
    if p.join("gta_sa.exe").exists() && !p.join(MARK).exists() {
        return Err("В этой папке уже есть игра. Добавьте её как сборку.".into());
    }
    let busy = std::fs::read_dir(&p).map(|mut r| r.next().is_some()).unwrap_or(false);
    if busy && !p.join(MARK).exists() {
        return Err("В этой папке уже лежат другие файлы. Выберите пустую или новую папку.".into());
    }
    Ok(p)
}

/// Что осталось скачать: (список, байт уже на диске). Готовый файл узнаём по размеру и дате, иначе сверяем MD5.
/// gta_sa.exe идёт последним: пока его нет, папка не считается готовой игрой.
pub fn install_left<'a>(dir: &Path, entries: &'a [Entry]) -> (Vec<&'a Entry>, u64) {
    let (mut left, mut have) = (vec![], 0);
    for e in entries.iter().filter(|e| e.kind != Kind::Delete) {
        let p = dir.join(e.path.replace('/', "\\"));
        let ready = std::fs::metadata(&p).map(|m| {
            m.len() == e.size && (filetime::FileTime::from_last_modification_time(&m).unix_seconds() == e.date_change || md5_file(&p).map(|h| h == e.hash).unwrap_or(false))
        }).unwrap_or(false);
        if ready { have += e.size } else { left.push(e) }
    }
    left.sort_by_key(|e| e.path.eq_ignore_ascii_case("gta_sa.exe"));
    (left, have)
}

pub async fn install(emit: &(dyn Fn(Progress) + Sync), client: &reqwest::Client, base: &str, dir: &Path, entries: &[Entry], cancel: &AtomicBool) -> Result<u32, String> {
    if !entries.iter().any(|e| e.path.eq_ignore_ascii_case("gta_sa.exe")) {
        return Err("В списке файлов CDN нет gta_sa.exe. Попробуйте позже.".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Не удалось создать папку: {e}"))?;
    std::fs::write(dir.join(MARK), b"arz-wiki launcher").map_err(|e| format!("Нет прав на запись в эту папку: {e}"))?;
    let (left, have) = install_left(dir, entries);
    let need: u64 = left.iter().map(|e| e.size).sum();
    if let Some(free) = crate::extras::free_space(dir) {
        if free < need + (1 << 30) {
            return Err(format!("Не хватает места: нужно {}, свободно {}", crate::extras::gb(need + (1 << 30)), crate::extras::gb(free)));
        }
    }
    let (exe, rest): (Vec<&Entry>, Vec<&Entry>) = left.into_iter().partition(|e| e.path.eq_ignore_ascii_case("gta_sa.exe"));
    let exe_size: u64 = exe.iter().map(|e| e.size).sum();
    let n = fetch_all(emit, client, base, dir, &rest, cancel, have).await?;
    let m = fetch_all(emit, client, base, dir, &exe, cancel, have + need - exe_size).await?;
    let _ = std::fs::remove_file(dir.join(MARK));
    Ok(n + m)
}
