//! Журнал запусков игры: когда, с каким ником, сервером и сборкой играли. Нужен, чтобы подписать скриншоты:
//! в самих снимках игра ничего, кроме даты, не хранит. Журнал лежит только на этом ПК.
use crate::extras::Shot;
use crate::settings::same_dir;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Session {
    pub pid: u32,
    /// Время в мс. end двигаем, пока игра запущена.
    pub start: u64,
    pub end: u64,
    pub nick: String,
    pub server: String,
    pub build: String,
    pub dir: String,
}

pub struct Sessions {
    pub path: PathBuf,
    pub list: Mutex<Vec<Session>>,
}

const KEEP: usize = 3000;
/// После перерыва дольше этого тот же PID уже может быть у другой игры.
const RESUME: u64 = 12 * 3600 * 1000;

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl Sessions {
    pub fn load(path: PathBuf) -> Self {
        let list = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Sessions { path, list: Mutex::new(list) }
    }

    fn save(&self, l: &[Session]) {
        let tmp = self.path.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec(l).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    pub fn add(&self, s: Session) {
        let mut l = self.list.lock().unwrap();
        l.push(s);
        let extra = l.len().saturating_sub(KEEP);
        l.drain(..extra);
        self.save(&l);
    }

    /// Отмечаем, что игра ещё идёт: у каждого живого PID двигаем конец его последнего запуска.
    pub fn tick(&self, pids: &[u32], now: u64) {
        let mut l = self.list.lock().unwrap();
        let mut hit = false;
        for pid in pids {
            if let Some(s) = l.iter_mut().rev().find(|s| s.pid == *pid) {
                if now.saturating_sub(s.end) < RESUME {
                    s.end = now;
                    hit = true;
                }
            }
        }
        if hit {
            self.save(&l);
        }
    }
}

/// Подписывает снимки. Если в этот момент шло несколько игр с разными данными, неясное поле оставляем пустым.
pub fn tag(shots: &mut [Shot], list: &[Session]) {
    for s in shots {
        let fit: Vec<&Session> = list.iter().filter(|x| s.time + 5000 >= x.start && s.time <= x.end + 30_000)
            .filter(|x| s.dir.is_empty() || same_dir(&s.dir, &x.dir)).collect();
        let one = |f: fn(&Session) -> &String| match fit.first() {
            Some(a) if fit.iter().all(|b| f(b) == f(a)) => f(a).clone(),
            _ => String::new(),
        };
        s.nick = one(|x| &x.nick);
        s.server = one(|x| &x.server);
        s.build = one(|x| &x.build);
    }
}
