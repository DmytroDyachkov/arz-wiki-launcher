//! Автообновление самого лаунчера (файлы игры мы НЕ хостим).
//! update.json и exe лежат в последнем релизе на GitHub, запасной адрес — arz-wiki.com. Каждый exe подписан ed25519
//! (examples/sign.rs). Лаунчер ставит обновление только если совпали SHA-256 и подпись,
//! поэтому подменённый файл на сервере не установится.
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::Duration;

pub const UPDATE_URLS: [&str; 2] = [
    "https://github.com/DmytroDyachkov/arz-wiki-launcher/releases/latest/download/update.json",
    "https://arz-wiki.com/launcher/update.json",
];
/// Открытый ключ. Закрытый хранится только у автора, в git его нет.
const PUBKEY: &str = "117fe83adfae6865cacaa0d9d3d1b07dcbe35962de50fea77111fab983516a7c";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub signature: String,
    pub notes: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct CheckResult {
    pub current: String,
    pub available: Option<UpdateInfo>,
    /// Пусто — всё хорошо (в том числе когда файла обновлений на сервере ещё нет).
    pub error: String,
}

fn ver(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches('v').split('.').map(|x| x.parse().unwrap_or(0)).collect()
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    ver(remote) > ver(local)
}

pub fn verify(data: &[u8], sha256_hex: &str, sig_hex: &str, pubkey_hex: &str) -> Result<(), String> {
    let got = hex::encode(Sha256::digest(data));
    if !got.eq_ignore_ascii_case(sha256_hex.trim()) {
        return Err("SHA-256 не совпал".into());
    }
    let pk: [u8; 32] = hex::decode(pubkey_hex).map_err(|e| e.to_string())?.try_into().map_err(|_| "ключ")?;
    let sig: [u8; 64] = hex::decode(sig_hex.trim()).map_err(|e| e.to_string())?.try_into().map_err(|_| "длина подписи")?;
    VerifyingKey::from_bytes(&pk)
        .map_err(|e| e.to_string())?
        .verify(data, &Signature::from_bytes(&sig))
        .map_err(|_| "подпись не совпала".to_string())
}

pub async fn check(client: &reqwest::Client) -> CheckResult {
    let current = env!("CARGO_PKG_VERSION").to_string();
    // ARZ_LAUNCHER_UPDATE — подмена адреса для проверки на локальном сервере.
    let urls = match std::env::var("ARZ_LAUNCHER_UPDATE") {
        Ok(u) => vec![u],
        Err(_) => UPDATE_URLS.iter().map(|u| u.to_string()).collect(),
    };
    let mut error = String::new();
    for url in urls {
        match client.get(&url).timeout(Duration::from_secs(8)).send().await {
            Ok(r) if r.status().is_success() => match r.json::<UpdateInfo>().await {
                Ok(u) => {
                    let ok = is_newer(&u.version, &current) && (u.url.starts_with("https://") || u.url.starts_with("http://127.0.0.1"));
                    return CheckResult { current, available: ok.then_some(u), error: String::new() };
                }
                Err(e) => error = format!("update.json: {e}"),
            },
            // 404 — по этому адресу ещё ничего не выложено, пробуем следующий.
            Ok(_) => {}
            Err(e) => error = e.to_string(),
        }
    }
    CheckResult { current, available: None, error }
}

fn exe_path() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

/// При старте убираем старый exe, оставшийся после обновления.
pub fn cleanup() {
    if let Ok(exe) = exe_path() {
        let _ = std::fs::remove_file(exe.with_extension("old.exe"));
    }
}

/// Скачать, проверить подпись, заменить exe и запустить новую версию. Вызывающий после этого закрывает приложение.
pub async fn install(client: &reqwest::Client, u: &UpdateInfo, hidden: bool, progress: impl Fn(u64, u64)) -> Result<(), String> {
    let mut r = client
        .get(&u.url)
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let total = r.content_length().filter(|&n| n > 0).unwrap_or(u.size);
    let mut data = Vec::with_capacity(total as usize);
    let mut last = std::time::Instant::now();
    progress(0, total);
    while let Some(c) = r.chunk().await.map_err(|e| e.to_string())? {
        data.extend_from_slice(&c);
        // Не чаще 4 раз в секунду, чтобы не заваливать окно событиями.
        if last.elapsed() >= Duration::from_millis(250) {
            last = std::time::Instant::now();
            progress(data.len() as u64, total.max(data.len() as u64));
        }
    }
    progress(data.len() as u64, data.len() as u64);
    verify(&data, &u.sha256, &u.signature, PUBKEY)?;
    let exe = exe_path()?;
    let new = exe.with_extension("new.exe");
    let old = exe.with_extension("old.exe");
    std::fs::write(&new, &data).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&old);
    // Запущенный exe в Windows можно переименовать, но не перезаписать.
    std::fs::rename(&exe, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(e.to_string());
    }
    // Новая версия не запустилась — возвращаем старую, чтобы у игрока остался рабочий лаунчер.
    if let Err(e) = std::process::Command::new(&exe).arg("--after-update").args(if hidden { &["--tray"][..] } else { &[] }).spawn() {
        let _ = std::fs::rename(&exe, exe.with_extension("bad.exe"));
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("новая версия не запустилась, оставили старую: {e}"));
    }
    Ok(())
}
