//! Сверка Lua-скриптов из папки moonloader с каталогом arz-wiki.com.
//! Локально читаем script_name / script_version из .lua, на сайте берём название и версию из карточек каталога.
//! Сопоставление идёт по названию, поэтому результат — подсказка, а не точный ответ.
use crate::news::Item;
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, Default)]
pub struct LocalScript {
    pub file: String,
    pub name: String,
    pub version: String,
    /// Отключён: файл лежит как «имя.lua.off».
    pub off: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct ScriptState {
    pub file: String,
    pub name: String,
    pub local: String,
    pub site: String,
    /// "update" — на сайте версия новее, "ok" — версия та же или новее, "noversion" — нашли, но сравнить нечем, "nosite" — на сайте не нашли.
    pub status: String,
    pub title: String,
    pub url: String,
    pub off: bool,
}

/// Скрипты часто сохранены в Windows-1251, а не в UTF-8.
pub fn decode(b: &[u8]) -> String {
    let lossy = String::from_utf8_lossy(b);
    if lossy.matches('\u{FFFD}').count() <= 2 {
        return lossy.into_owned();
    }
    b.iter()
        .map(|&c| match c {
            0..=0x7f => c as char,
            0xA8 => 'Ё',
            0xB8 => 'ё',
            0xC0..=0xFF => char::from_u32(0x410 + (c as u32 - 0xC0)).unwrap_or(' '),
            _ => ' ',
        })
        .collect()
}

/// Строка из вызова вида script_name("…") или script_name '…'.
pub fn call_arg(text: &str, func: &str) -> String {
    let mut rest = text;
    while let Some(i) = rest.find(func) {
        let after = &rest[i + func.len()..];
        rest = after;
        let mut ch = after.chars().peekable();
        if matches!(ch.peek(), Some(c) if c.is_alphanumeric() || *c == '_') {
            continue; // script_version_number и т.п.
        }
        let mut seen_paren = false;
        let quote = loop {
            match ch.next() {
                Some(c) if c == ' ' || c == '\t' => {}
                Some('(') if !seen_paren => seen_paren = true,
                Some(c) if c == '"' || c == '\'' => break Some(c),
                _ => break None,
            }
        };
        let Some(q) = quote else { continue };
        let val: String = ch.take_while(|c| *c != q && *c != '\n').collect();
        if !val.trim().is_empty() {
            return val.trim().to_string();
        }
    }
    String::new()
}

/// Версия внутри названия: «MapIcons2.1» → 2.1, «Chat-Calculator v3» → 3.
pub fn ver_in(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_ascii_digit() {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            let tok: String = c[st..i].iter().collect();
            let tok = tok.trim_end_matches('.').to_string();
            let after_v = st > 0 && (c[st - 1] == 'v' || c[st - 1] == 'V') && (st < 2 || !c[st - 2].is_alphanumeric());
            if tok.contains('.') || after_v {
                return tok;
            }
        } else {
            i += 1;
        }
    }
    String::new()
}

fn strip_ver(s: &str) -> String {
    let v = ver_in(s);
    if v.is_empty() {
        return s.to_string();
    }
    for pat in [format!("v{v}"), format!("V{v}"), v.clone()] {
        if s.contains(&pat) {
            return s.replacen(&pat, " ", 1);
        }
    }
    s.to_string()
}

/// Название без меток в скобках, версии, пробелов и знаков: «[ARZ] CEF HUD Editor v2.0» → «cefhudeditor».
pub fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for ch in strip_ver(s).chars() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = (depth - 1).max(0),
            c if depth == 0 && c.is_alphanumeric() => out.extend(c.to_lowercase()),
            _ => {}
        }
    }
    out
}

fn nums(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect()
}

/// true — версия на сайте новее локальной.
pub fn newer(site: &str, local: &str) -> Option<bool> {
    let (a, b) = (nums(site), nums(local));
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let n = a.len().max(b.len());
    for i in 0..n {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return Some(x > y);
        }
    }
    Some(false)
}

/// Скрипты в <папка игры>\moonloader (только верхний уровень).
pub fn scan_local(game_dir: &Path) -> Result<Vec<LocalScript>, String> {
    let dir = game_dir.join("moonloader");
    let rd = std::fs::read_dir(&dir).map_err(|_| "нет папки moonloader".to_string())?;
    let mut out = vec![];
    for e in rd.flatten().take(2000) {
        let p = e.path();
        let full = p.file_name().and_then(|x| x.to_str()).unwrap_or("").to_string();
        let off = full.to_lowercase().ends_with(".off");
        let file = if off { full[..full.len() - 4].to_string() } else { full };
        let ext = file.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
        if !p.is_file() || (ext != "lua" && ext != "luac") {
            continue;
        }
        let (mut name, mut version) = (String::new(), String::new());
        if ext == "lua" {
            if let Ok(mut f) = std::fs::File::open(&p) {
                let mut buf = vec![0u8; 256 * 1024];
                let n = std::io::Read::read(&mut f, &mut buf).unwrap_or(0);
                let text = decode(&buf[..n]);
                name = call_arg(&text, "script_name");
                version = call_arg(&text, "script_version");
            }
        }
        out.push(LocalScript { file, name, version, off });
    }
    out.sort_by(|a, b| a.file.to_lowercase().cmp(&b.file.to_lowercase()));
    Ok(out)
}

struct SiteScript<'a> {
    item: &'a Item,
    whole: String,
    parts: Vec<String>,
    version: String,
}

fn site_index(catalog: &[Item]) -> Vec<SiteScript<'_>> {
    catalog
        .iter()
        .map(|item| {
            let parts = item.title.split(['—', '–', '|']).flat_map(|x| x.split(" - ")).map(norm).filter(|x| !x.is_empty()).collect();
            let version = if item.version.is_empty() { ver_in(&item.title) } else { item.version.clone() };
            SiteScript { item, whole: norm(&item.title), parts, version }
        })
        .collect()
}

pub fn compare(local: &[LocalScript], catalog: &[Item]) -> Vec<ScriptState> {
    let idx = site_index(catalog);
    let mut out: Vec<ScriptState> = local
        .iter()
        .map(|l| {
            let stem = l.file.rsplit_once('.').map(|x| x.0).unwrap_or(&l.file);
            let keys: Vec<String> = [norm(&l.name), norm(stem)].into_iter().filter(|k| k.chars().count() >= 4).collect();
            // точное совпадение с частью заголовка важнее, чем вхождение в заголовок
            let mut best: Option<(usize, &SiteScript)> = None;
            for s in &idx {
                for k in &keys {
                    let score = if s.parts.iter().any(|p| p == k) {
                        1000 + k.chars().count()
                    } else if k.chars().count() >= 7 && s.whole.contains(k.as_str()) {
                        k.chars().count()
                    } else {
                        0
                    };
                    if score > 0 && best.map(|b| score > b.0).unwrap_or(true) {
                        best = Some((score, s));
                    }
                }
            }
            let local_ver = if l.version.is_empty() { ver_in(stem) } else { l.version.clone() };
            let name = if l.name.is_empty() { stem.to_string() } else { l.name.clone() };
            match best {
                None => ScriptState { file: l.file.clone(), name, local: local_ver, status: "nosite".into(), off: l.off, ..Default::default() },
                Some((_, s)) => {
                    let status = match newer(&s.version, &local_ver) {
                        Some(true) => "update",
                        Some(false) => "ok",
                        None => "noversion",
                    };
                    ScriptState { file: l.file.clone(), name, local: local_ver, site: s.version.clone(), status: status.into(), title: s.item.title.clone(), url: s.item.url.clone(), off: l.off }
                }
            }
        })
        .collect();
    let rank = |s: &str| match s { "update" => 0, "noversion" => 1, "ok" => 2, _ => 3 };
    out.sort_by_key(|x| rank(&x.status));
    out
}
