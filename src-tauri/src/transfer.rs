//! Перенос настроек на другой ПК одним файлом. Пароли в файл не попадают: ни от аккаунтов, ни от закрытого сервера.
use crate::settings::{same_dir, Account, Build, Settings};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const FORMAT: &str = "arz-wiki-launcher";

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Pack {
    pub format: String,
    pub settings: Settings,
    /// Настройки вида лаунчера: ключ → вкл/выкл.
    pub ui: BTreeMap<String, bool>,
}

pub fn export(s: &Settings, ui: BTreeMap<String, bool>) -> Pack {
    let mut s = s.clone();
    s.server_password.clear();
    s.installing.clear();
    s.accounts.iter_mut().for_each(|a| a.has_password = false);
    Pack { format: FORMAT.into(), settings: s, ui }
}

pub fn read(path: &Path) -> Result<Pack, String> {
    const BAD: &str = "Это не файл настроек arz-wiki launcher";
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 5 << 20 {
        return Err(BAD.into());
    }
    let t = std::fs::read_to_string(path).map_err(|_| BAD)?;
    let p: Pack = serde_json::from_str(&t).map_err(|_| BAD)?;
    if p.format != FORMAT { Err(BAD.into()) } else { Ok(p) }
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Report {
    pub accounts: usize,
    pub builds: usize,
    /// Сборки, чьих папок на этом ПК нет.
    pub skipped: Vec<String>,
}

/// Добавляет перенесённое к тому, что уже есть. Своё не удаляет и пароли не трогает.
pub fn merge(s: &mut Settings, p: Settings, new_id: &mut dyn FnMut() -> String) -> Report {
    let mut r = Report::default();
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    for b in p.builds {
        let at = s.builds.iter().position(|x| same_dir(&x.dir, &b.dir)).or_else(|| s.builds.iter().position(|x| x.name == b.name));
        if let Some(i) = at {
            ids.insert(b.id, s.builds[i].id.clone());
            for set in b.sets {
                if !s.builds[i].sets.iter().any(|x| x.name == set.name) {
                    s.builds[i].sets.push(set);
                }
            }
        } else if Path::new(b.dir.trim()).join("gta_sa.exe").exists() {
            let id = new_id();
            ids.insert(b.id.clone(), id.clone());
            s.builds.push(Build { id, ..b });
            r.builds += 1;
        } else {
            r.skipped.push(b.name);
        }
    }
    for a in p.accounts {
        if a.nick.trim().is_empty() {
            continue;
        }
        let build = ids.get(&a.build).cloned().unwrap_or_default();
        if let Some(x) = s.accounts.iter_mut().find(|x| x.nick == a.nick && x.server == a.server) {
            if x.note.is_empty() { x.note = a.note; }
            if x.build.is_empty() { x.build = build; }
        } else {
            s.accounts.push(Account { id: new_id(), has_password: false, build, ..a });
            r.accounts += 1;
        }
    }
    let add = |to: &mut Vec<u32>, from: Vec<u32>| for n in from { if !to.contains(&n) { to.push(n) } };
    add(&mut s.favorites, p.favorites);
    add(&mut s.pinned, p.pinned);
    s.opts.extend(p.opts);
    s.cdn = p.cdn.min(1);
    s.mem = p.mem.clamp(512, 4096);
    s.payday_notify = p.payday_notify;
    if s.nick.is_empty() { s.nick = p.nick; }
    if s.last_server.is_none() { s.last_server = p.last_server; }
    if s.game_dir.trim().is_empty() { s.game_dir = s.builds.first().map(|b| b.dir.clone()).unwrap_or_default(); }
    r
}
