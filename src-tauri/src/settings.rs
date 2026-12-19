//! Настройки лаунчера: один JSON-файл в папке приложения (%APPDATA%\com.arzwiki.launcher).
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Account {
    pub id: String,
    pub nick: String,
    pub server: u32,
    pub note: String,
    /// Пароль лежит не здесь, а в Windows Credential Manager. Тут только отметка, что он сохранён.
    pub has_password: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub game_dir: String,
    pub nick: String,
    pub favorites: Vec<u32>,
    pub pinned: Vec<u32>,
    pub last_server: Option<u32>,
    /// Переключатели из окна настроек (ключ → вкл/выкл).
    pub opts: BTreeMap<String, bool>,
    /// 0 — основной CDN, 1 — резервный.
    pub cdn: u8,
    /// Пароль сервера для ключа -z (тестовые и закрытые серверы).
    pub server_password: String,
    pub mem: u32,
    pub accounts: Vec<Account>,
    /// id скрипта → последняя версия, которую игрок уже видел (для значка «новое»).
    pub seen_scripts: BTreeMap<String, String>,
    /// "full" — полное окно, "mini" — компактное окно быстрого запуска.
    pub ui_mode: String,
}

impl Default for Settings {
    fn default() -> Self {
        let mut opts = BTreeMap::new();
        for k in ["kill_hung", "fix_registry", "modern_scale"] {
            opts.insert(k.to_string(), true);
        }
        Settings {
            game_dir: String::new(),
            nick: String::new(),
            favorites: vec![],
            pinned: vec![],
            last_server: None,
            opts,
            cdn: 0,
            server_password: String::new(),
            mem: 2048,
            accounts: vec![],
            seen_scripts: BTreeMap::new(),
            ui_mode: "full".into(),
        }
    }
}

impl Settings {
    pub fn opt(&self, key: &str) -> bool {
        self.opts.get(key).copied().unwrap_or(false)
    }
}

pub struct SettingsState {
    pub path: PathBuf,
    pub data: Mutex<Settings>,
}

impl SettingsState {
    pub fn load(path: PathBuf) -> Self {
        let data = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        SettingsState { path, data: Mutex::new(data) }
    }

    pub fn save(&self, s: &Settings) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}
