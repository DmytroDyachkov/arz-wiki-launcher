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
use std::time::Duration;

pub const CDN: [&str; 2] = ["https://pc.az-ins.com/release", "https://arz-pc.react-group.tech/release"];

/// Эти папки и файлы игрок меняет сам — не сверяем и не перезаписываем.
const SKIP: [&str; 5] = ["moonloader/config", "moonloader/resources", "mods/mods.img", "azvoice", "cef/cache"];

#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub hash: String,
    pub date_change: i64,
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
        let path = if prefix.is_empty() { name.to_string() } else { format!("{prefix}/{name}") };
        match it.get("type").and_then(|x| x.as_str()).unwrap_or("") {
            "dir" => walk(it, &path, variant, out),
            "file" => {
                // variant_tag: "future" — новые текстуры, "default" — обычные.
                if let Some(tag) = it.get("variant_tag").and_then(|x| x.as_str()) {
                    if tag != variant {
                        continue;
                    }
                }
                let local = it.get("install_as").and_then(|x| x.as_str()).map(|s| {
                    if prefix.is_empty() { s.to_string() } else { format!("{prefix}/{s}") }
                });
                out.push(Entry {
                    path: local.unwrap_or(path),
                    size: it.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
                    hash: it.get("hash").and_then(|x| x.as_str()).unwrap_or("").to_lowercase(),
                    date_change: it.get("date_change").and_then(|x| x.as_i64()).unwrap_or(0),
                });
            }
            _ => {} // res / check / delete — пока не обрабатываем (см. план)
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

/// Докачка изменённых файлов: .part → проверка MD5 → замена → дата как в манифесте.
pub async fn download(
    emit: &(dyn Fn(Progress) + Sync),
    client: &reqwest::Client,
    base: &str,
    game_dir: &Path,
    entries: &[Entry],
    paths: &[String],
) -> Result<u32, String> {
    let total: u64 = entries.iter().filter(|e| paths.contains(&e.path)).map(|e| e.size).sum();
    let mut done: u64 = 0;
    let mut count = 0;
    for e in entries.iter().filter(|e| paths.contains(&e.path)) {
        let dst = game_dir.join(e.path.replace('/', "\\"));
        if let Some(d) = dst.parent() {
            tokio::fs::create_dir_all(d).await.map_err(|x| x.to_string())?;
        }
        let part = dst.with_extension("arzpart");
        let url = format!("{base}/game/{}", e.path);
        let resp = client.get(&url).send().await.map_err(|x| format!("{url}: {x}"))?;
        if !resp.status().is_success() {
            return Err(format!("{url}: HTTP {}", resp.status()));
        }
        let mut f = std::fs::File::create(&part).map_err(|x| x.to_string())?;
        let mut stream = resp.bytes_stream();
        let mut h = Md5::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|x| x.to_string())?;
            h.update(&chunk);
            std::io::Write::write_all(&mut f, &chunk).map_err(|x| x.to_string())?;
            done += chunk.len() as u64;
            emit(Progress { stage: "download".into(), done, total, file: e.path.clone(), tag: String::new() });
        }
        drop(f);
        let got = hex::encode(h.finalize());
        if !e.hash.is_empty() && got != e.hash {
            let _ = std::fs::remove_file(&part);
            return Err(format!("{}: хеш не совпал после скачивания", e.path));
        }
        std::fs::rename(&part, &dst).map_err(|x| x.to_string())?;
        let _ = filetime::set_file_mtime(&dst, filetime::FileTime::from_unix_time(e.date_change, 0));
        count += 1;
    }
    Ok(count)
}
